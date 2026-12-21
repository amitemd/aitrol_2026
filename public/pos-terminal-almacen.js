(() => {
    'use strict';
    const BASE = 'aitrol-pos-terminal';
    const TABLA = 'registros';
    const PERFIL = 'perfil';
    const AJUSTES = 'existencias-confirmadas';
    const ESTADO = 'vigencia-local';
    const VERSION = 1;
    const codificar = new TextEncoder();
    const decodificar = new TextDecoder('utf-8', {fatal:true});

    function abrirBase() {
        return new Promise((resolver, rechazar) => {
            const solicitud = indexedDB.open(BASE, VERSION);
            solicitud.onupgradeneeded = () => solicitud.result.createObjectStore(TABLA, {keyPath:'clave'});
            solicitud.onsuccess = () => resolver(solicitud.result);
            solicitud.onerror = () => rechazar(solicitud.error);
            solicitud.onblocked = () => rechazar(new Error('Cierra las otras ventanas de la terminal.'));
        });
    }

    function leerTodo(base) {
        return new Promise((resolver, rechazar) => {
            const tx = base.transaction(TABLA, 'readonly');
            const solicitud = tx.objectStore(TABLA).getAll();
            tx.oncomplete = () => resolver(solicitud.result);
            tx.onabort = () => rechazar(tx.error || new Error('No se pudo leer la terminal.'));
        });
    }

    function escribir(base, operacion) {
        return new Promise((resolver, rechazar) => {
            const tx = base.transaction(TABLA, 'readwrite', {durability:'strict'});
            tx.oncomplete = () => resolver();
            tx.onabort = () => rechazar(tx.error || new Error('No se guardó la operación.'));
            try { operacion(tx.objectStore(TABLA)); }
            catch (error) { tx.abort(); rechazar(error); }
        });
    }

    async function derivar(frase, sal) {
        const material = await crypto.subtle.importKey('raw', codificar.encode(frase), 'PBKDF2', false, ['deriveKey']);
        return crypto.subtle.deriveKey({name:'PBKDF2', hash:'SHA-256', salt:sal, iterations:600000}, material,
            {name:'AES-GCM', length:256}, false, ['encrypt','decrypt']);
    }

    const aad = clave => codificar.encode(`aitrol-terminal:${VERSION}:${clave}`);
    async function cifrar(llave, clave, datos) {
        const iv = crypto.getRandomValues(new Uint8Array(12));
        const contenido = await crypto.subtle.encrypt({name:'AES-GCM', iv, additionalData:aad(clave)}, llave, codificar.encode(JSON.stringify(datos)));
        return {clave, version:VERSION, iv, contenido};
    }
    async function descifrar(llave, registro) {
        if (registro.version !== VERSION) throw new Error('Versión de almacenamiento incompatible.');
        const contenido = await crypto.subtle.decrypt({name:'AES-GCM', iv:registro.iv, additionalData:aad(registro.clave)}, llave, registro.contenido);
        return JSON.parse(decodificar.decode(contenido));
    }

    function claveVenta(venta) {
        const clave = venta?.datos?.clave_operacion;
        if (typeof clave !== 'string' || !/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(clave)) throw new Error('Referencia de venta local inválida.');
        return 'venta.' + clave;
    }

    class TerminalAlmacen {
        constructor(base) {
            this.base = base;
            this.llave = null;
            this.perfil = null;
            this.ventas = new Map();
            this.catalogo = new Map();
            this.ajustes = new Map();
            this.bloqueo = '';
        }

        static async abrir() { return new TerminalAlmacen(await abrirBase()); }

        async existe() {
            const registros = await leerTodo(this.base);
            if (registros.length && !registros.some(r => r.clave === PERFIL)) throw new Error('La terminal tiene operaciones sin perfil. Conserva los datos y solicita su revisión.');
            return registros.some(r => r.clave === PERFIL);
        }

        async preparar(perfil, frase) {
            if (frase.length < 12 || frase.length > 128) throw new Error('Usa una frase local de entre 12 y 128 caracteres.');
            if (await this.existe()) throw new Error('Desbloquea la terminal que ya está preparada.');
            const sal = crypto.getRandomValues(new Uint8Array(32));
            const llave = await derivar(frase, sal);
            const registro = {...await cifrar(llave, PERFIL, perfil), sal};
            await escribir(this.base, tabla => tabla.add(registro));
            this.cargar(llave, perfil, [], [], '');
        }

        async desbloquear(frase) {
            if (frase.length < 12 || frase.length > 128) throw new Error('Ingresa la frase de acceso local.');
            const registros = await leerTodo(this.base);
            const registro = registros.find(r => r.clave === PERFIL);
            if (!registro) throw new Error('La terminal todavía no está preparada.');
            const llave = await derivar(frase, registro.sal);
            let perfil;
            try { perfil = await descifrar(llave, registro); }
            catch { throw new Error('Frase incorrecta o datos de terminal ilegibles. Los registros conservados no se han modificado.'); }
            const ventas = [];
            let ajustes = [];
            let bloqueo = '';
            for (const r of registros) {
                if (r.clave === PERFIL) continue;
                if (r.clave === AJUSTES) {
                    ajustes = await descifrar(llave, r);
                    continue;
                }
                if (r.clave === ESTADO) {
                    bloqueo = await descifrar(llave, r);
                    continue;
                }
                let venta;
                try { venta = await descifrar(llave, r); }
                catch { throw new Error('Una venta guardada no se pudo recuperar. Conserva la terminal para su revisión.'); }
                if (claveVenta(venta) !== r.clave || venta.datos.contexto !== perfil.identidad.contexto) throw new Error('Una referencia local no corresponde a esta terminal.');
                ventas.push(venta);
            }
            this.cargar(llave, perfil, ventas, ajustes, bloqueo);
        }

        cargar(llave, perfil, ventas, ajustes, bloqueo) {
            this.llave = llave;
            this.perfil = perfil;
            this.ventas = new Map(ventas.map(v => [v.datos.clave_operacion, v]));
            this.ajustes = new Map(ajustes);
            this.bloqueo = bloqueo;
            this.catalogo = new Map(perfil.productos.map(p => [p.id, this.descontar(p,this.ajustes.get(p.id) || 0)]));
        }

        descontar(producto, cantidad) {
            return producto.stock == null ? producto : {...producto,stock:Math.max(0,producto.stock-cantidad)};
        }

        async guardar(venta) {
            if (!this.llave || venta.datos.contexto !== this.perfil.identidad.contexto ||
                Number(venta.datos.id_cierre) !== this.perfil.caja.id || Number(venta.datos.id_bodega) !== this.perfil.bodega.id) return false;
            try {
                const registro = await cifrar(this.llave, claveVenta(venta), venta);
                await escribir(this.base, tabla => tabla.put(registro));
                this.ventas.set(venta.datos.clave_operacion, structuredClone(venta));
                return true;
            } catch { return false; }
        }

        listar() { return [...this.ventas.values()].sort((a,b) => a.capturada.localeCompare(b.capturada)).map(v=>structuredClone(v)); }

        async eliminar(clave) {
            const venta = this.ventas.get(clave);
            if (!venta) return;
            // La venta confirmada reduce también la existencia del catálogo preparado.
            // La baja de la cola y el acumulado se conservan en una transacción.
            const ajustes = new Map(this.ajustes);
            for (const linea of venta.datos.lineas) {
                const cantidad = Math.round(Number(linea.cantidad)*1000);
                ajustes.set(linea.id_producto,(ajustes.get(linea.id_producto)||0)+cantidad);
            }
            const registro = await cifrar(this.llave, AJUSTES, [...ajustes]);
            await escribir(this.base, tabla => {tabla.put(registro); tabla.delete('venta.' + clave);});
            this.ventas.delete(clave);
            this.ajustes = ajustes;
            for (const linea of venta.datos.lineas) {
                const producto = this.catalogo.get(linea.id_producto);
                if (producto) this.catalogo.set(producto.id,this.descontar(producto,Math.round(Number(linea.cantidad)*1000)));
            }
        }

        guardarProductos(productos, bodega) {
            if (bodega !== this.perfil.bodega.id) return;
            for (const p of productos) this.catalogo.set(p.id, p);
        }

        async guardarBloqueo(mensaje) {
            if (mensaje === this.bloqueo) return;
            const registro = await cifrar(this.llave, ESTADO, mensaje);
            await escribir(this.base, tabla => tabla.put(registro));
            this.bloqueo = mensaje;
        }

        buscar(texto, bodega) {
            if (bodega !== this.perfil.bodega.id) return [];
            const termino = texto.toLocaleLowerCase('es');
            return [...this.catalogo.values()].filter(p => [p.codigo,p.nombre,p.codigo_barras].some(v => v?.toLocaleLowerCase('es').includes(termino)))
                .sort((a,b) => Number([b.codigo,b.codigo_barras].some(v=>v?.toLocaleLowerCase('es')===termino)) - Number([a.codigo,a.codigo_barras].some(v=>v?.toLocaleLowerCase('es')===termino)))
                .slice(0,20);
        }

        async retirarPerfil() {
            if (!this.llave || this.ventas.size || (await leerTodo(this.base)).some(r => ![PERFIL,AJUSTES,ESTADO].includes(r.clave))) throw new Error('Sincroniza todas las ventas antes de retirar este turno.');
            await escribir(this.base, tabla => {tabla.delete(PERFIL);tabla.delete(AJUSTES);tabla.delete(ESTADO);});
            this.llave = null;
            this.perfil = null;
            this.catalogo.clear();
            this.ajustes.clear();
            this.bloqueo = '';
        }
    }
    globalThis.AitrolTerminalAlmacen = TerminalAlmacen;
})();
