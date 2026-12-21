(() => {
    'use strict';
    const RUTA = '/ventas/punto-de-venta/terminal';
    const acceso = document.querySelector('[data-terminal-acceso]');
    const preparacion = document.querySelector('[data-terminal-preparar]');
    const desbloqueo = document.querySelector('[data-terminal-desbloquear]');
    const estado = document.querySelector('[data-terminal-estado]');
    const error = document.querySelector('[data-terminal-error]');
    const reintentar = document.querySelector('[data-terminal-reintentar]');
    const operacion = document.querySelector('[data-terminal-operacion]');
    const vigencia = document.querySelector('[data-terminal-vigencia]');
    const campo = nombre => document.querySelector(`#terminal-${nombre}`);
    const mostrarError = mensaje => { error.textContent = mensaje; error.hidden = !mensaje; };
    const fechaLocal = () => {
        const partes = new Intl.DateTimeFormat('en-CA',{timeZone:'America/Guayaquil',year:'numeric',month:'2-digit',day:'2-digit'}).formatToParts(new Date());
        return ['year','month','day'].map(clave=>partes.find(p=>p.type===clave).value).join('-');
    };
    let almacen;
    let identidadPreparada;
    let pos;
    let bloqueada = true;
    let bloqueo = '';
    let consulta = null;

    async function consultar(parametros = '') {
        const controlador = new AbortController();
        const limite = setTimeout(()=>controlador.abort(),15000);
        try {
            const respuesta = await fetch(RUTA+'/preparar'+parametros,{headers:{Accept:'application/json'},cache:'no-store',credentials:'same-origin',signal:controlador.signal});
            const resultado = await respuesta.json().catch(()=>({}));
            if (!respuesta.ok || !resultado.data) {
                const mensaje = respuesta.status===401 ? 'Inicia sesión en Aitrol con el cajero original.' : Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo confirmar la sesión del punto de venta.';
                const fallo = new Error(mensaje);
                fallo.status = respuesta.status;
                throw fallo;
            }
            return resultado.data;
        } finally { clearTimeout(limite); }
    }

    const cambiarOpciones = (selector, filas, rotulo) => {
        selector.replaceChildren(new Option(rotulo,''),...filas.map(f=>new Option(f.nombre,String(f.id))));
    };

    async function cargarPreparacion() {
        reintentar.hidden = true;
        estado.textContent = 'Consultando cajas y bodegas autorizadas…';
        mostrarError('');
        try {
            const datos = await consultar();
            identidadPreparada = datos.identidad;
            cambiarOpciones(campo('caja'),datos.cajas,'Selecciona una caja');
            cambiarOpciones(campo('bodega'),datos.bodegas,'Selecciona una bodega');
            estado.textContent = `${datos.identidad.empresa} · ${datos.identidad.sucursal} · ${datos.identidad.cajero}`;
            if (!datos.identidad.periodo_abierto) throw new Error('Abre el período contable de la fecha operativa antes de preparar la terminal.');
            if (!datos.cajas.length || !datos.bodegas.length) throw new Error('Abre una caja y configura una bodega en la sucursal antes de preparar la terminal.');
            preparacion.hidden = false;
        } catch (fallo) {
            estado.textContent = 'La preparación inicial requiere conexión y una sesión válida.';
            mostrarError(fallo.message);
            reintentar.hidden = false;
        }
    }

    function hayColaAnterior(contexto) {
        try {
            const prefijo = 'aitrol.pos.v1.'+contexto+'.venta.';
            for (let i=0;i<localStorage.length;i++) if (localStorage.key(i)?.startsWith(prefijo)) return true;
        } catch { /* La nueva terminal usa su propio almacenamiento cifrado. */ }
        return false;
    }

    async function preparar(evento) {
        evento.preventDefault();
        const boton = preparacion.querySelector('button[type=submit]');
        boton.disabled = true;
        mostrarError('');
        try {
            if (campo('frase').value !== campo('confirmar').value) throw new Error('Las frases de acceso no coinciden.');
            if (hayColaAnterior(identidadPreparada.contexto)) throw new Error('Sincroniza primero las ventas pendientes del punto de venta conectado.');
            const valores = new URLSearchParams({cierre:campo('caja').value,bodega:campo('bodega').value});
            estado.textContent = 'Descargando y cifrando los datos del turno…';
            const datos = await consultar('?'+valores);
            if (datos.identidad.contexto!==identidadPreparada.contexto || datos.identidad.fecha!==identidadPreparada.fecha) throw new Error('Cambió el contexto operativo. Carga nuevamente las cajas y bodegas.');
            if (hayColaAnterior(datos.identidad.contexto)) throw new Error('Sincroniza primero las ventas pendientes del punto de venta conectado.');
            await almacen.preparar(datos,campo('frase').value);
            preparacion.reset();
            await navigator.storage?.persist?.().catch(()=>false);
            abrirTerminal();
        } catch (fallo) { mostrarError(fallo.message); estado.textContent = 'No se completó la preparación.'; }
        finally { boton.disabled = false; }
    }

    async function desbloquear(evento) {
        evento.preventDefault();
        const boton = desbloqueo.querySelector('button[type=submit]');
        boton.disabled = true;
        mostrarError('');
        try {
            estado.textContent = 'Verificando la frase y recuperando las ventas…';
            await almacen.desbloquear(campo('abrir-frase').value);
            desbloqueo.reset();
            abrirTerminal();
        } catch (fallo) { mostrarError(fallo.message); estado.textContent = 'Terminal bloqueada.'; }
        finally { boton.disabled = false; }
    }

    function actualizarVigencia() {
        if (!almacen?.perfil) return;
        const fecha = almacen.perfil.identidad.fecha;
        const caducada = fecha !== fechaLocal();
        vigencia.textContent = caducada ? `Turno del ${fecha}. Conserva y sincroniza las pendientes antes de preparar el nuevo día.`
            : bloqueo || `Turno del ${fecha} · Catálogo y ventas pendientes cifrados en este dispositivo.`;
        vigencia.className = 'small '+(caducada || bloqueo || bloqueada ? 'text-danger' : 'text-body-secondary');
    }

    function puedeCapturar() {
        return !bloqueada && !bloqueo && almacen.perfil.identidad.fecha===fechaLocal();
    }

    function sinConexion() {
        bloqueada = !!bloqueo;
        actualizarVigencia();
    }

    async function fijarBloqueo(mensaje) {
        bloqueo = mensaje;
        bloqueada = !!mensaje;
        await almacen.guardarBloqueo(mensaje);
    }

    async function verificarConexion() {
        if (consulta) return consulta;
        consulta = (async()=>{
            if (!navigator.onLine) {sinConexion(); return {conectado:false,enviar:false,mensaje:bloqueo};}
            bloqueada = true;
            try {
                const datos = await consultar();
                const perfil = almacen.perfil;
                if (datos.identidad.contexto !== perfil.identidad.contexto) {
                    await fijarBloqueo('Selecciona el cajero, la empresa y la sucursal originales para sincronizar.');
                    return {conectado:true,enviar:false,mensaje:bloqueo};
                }
                if (!datos.identidad.periodo_abierto) {
                    await fijarBloqueo('El período contable del turno está cerrado o fuera de la fecha operativa. Revisa las ventas pendientes antes de continuar.');
                } else if (datos.identidad.fecha !== perfil.identidad.fecha || datos.identidad.periodo !== perfil.identidad.periodo) {
                    await fijarBloqueo('La fecha o el período del turno preparado cambió. Revisa las ventas pendientes antes de abrir otro turno.');
                } else if (!datos.cajas.some(c=>c.id===perfil.caja.id) || !datos.bodegas.some(b=>b.id===perfil.bodega.id)) {
                    await fijarBloqueo('La caja o la bodega preparada ya no está disponible. Revisa las ventas pendientes con el responsable.');
                } else await fijarBloqueo('');
                return {conectado:true,enviar:true,mensaje:bloqueo};
            } catch (fallo) {
                if (fallo.name==='AbortError' || fallo instanceof TypeError || fallo.status>=500) {
                    sinConexion();
                    return {conectado:false,enviar:false,mensaje:bloqueo};
                }
                bloqueo = fallo.message || 'No se pudo verificar el turno.';
                bloqueada = true;
                try { await almacen.guardarBloqueo(bloqueo); } catch { /* Se mantiene el bloqueo en esta sesión. */ }
                return {conectado:true,enviar:false,mensaje:bloqueo};
            } finally {actualizarVigencia();}
        })();
        try { return await consulta; } finally {consulta = null;}
    }

    function imprimirPendiente(venta) {
        document.querySelector('.terminal-ticket')?.remove();
        const ticket = document.createElement('section');
        ticket.className = 'terminal-ticket';
        const texto = (etiqueta,valor) => {const nodo=document.createElement(etiqueta);nodo.textContent=valor;ticket.append(nodo);};
        const importe = centavos => (centavos/100).toFixed(2);
        texto('h2',almacen.perfil.identidad.empresa);
        texto('p',`${almacen.perfil.identidad.sucursal} · ${almacen.perfil.caja.nombre}`);
        texto('h3','Constancia provisional de cobro');
        texto('p','Pendiente de registro y comprobante electrónico.');
        texto('p',`Referencia: ${venta.datos.clave_operacion}`);
        texto('p',`Capturada: ${new Date(venta.capturada).toLocaleString('es-EC',{timeZone:'America/Guayaquil'})}`);
        const tabla=document.createElement('table');
        const fila=(nombre,total,encabezado=false)=>{
            const tr=tabla.insertRow();
            for(const valor of [nombre,total]) {const celda=document.createElement(encabezado?'th':'td');celda.textContent=valor;tr.append(celda);}
        };
        fila('Producto','USD',true);
        for(const p of venta.productos){const base=Math.round(p.cantidad*p.precio/1000);fila(`${p.nombre} × ${(p.cantidad/1000).toFixed(3)}`,importe(base+Math.round(base*p.iva/10000)));}
        ticket.append(tabla);
        texto('h3',`Total USD ${importe(venta.total)}`);
        const recibido=venta.datos.pagos.reduce((s,p)=>s+Math.round(Number(p.recibido||0)*100),0);
        texto('p',`Recibido USD ${importe(recibido)} · Cambio USD ${importe(Math.max(0,recibido-venta.total))}`);
        documentoImpresion(ticket);
    }

    function documentoImpresion(ticket) {
        document.body.append(ticket);
        document.body.classList.add('terminal-imprimiendo');
        const limpiar=()=>{ticket.remove();document.body.classList.remove('terminal-imprimiendo');};
        window.addEventListener('afterprint',limpiar,{once:true});
        window.print();
    }

    function abrirTerminal() {
        const perfil = almacen.perfil;
        bloqueo = almacen.bloqueo;
        bloqueada = navigator.onLine || !!bloqueo;
        const panel = operacion.querySelector('[data-pos]');
        const posCampo = nombre=>panel.querySelector(`[data-pos-${nombre}]`);
        panel.dataset.contexto = perfil.identidad.contexto;
        panel.dataset.fecha = perfil.identidad.fecha;
        posCampo('periodo').textContent = `${perfil.identidad.fecha} · Período ${perfil.identidad.periodo} · USD`;
        posCampo('caja').replaceChildren(new Option(perfil.caja.nombre,perfil.caja.id,true,true));
        posCampo('bodega').replaceChildren(new Option(perfil.bodega.nombre,perfil.bodega.id,true,true));
        posCampo('clave').value = crypto.randomUUID();
        const emitir = posCampo('emitir-sri');
        emitir.disabled = !perfil.puede_emitir;
        emitir.closest('.form-check').hidden = !perfil.puede_emitir;
        emitir.checked = perfil.puede_emitir;
        const cliente = posCampo('cliente');
        cliente.removeAttribute('data-select2-url');
        cliente.removeAttribute('data-tercero-vincular');
        // La búsqueda de clientes utiliza exclusivamente el catálogo cifrado recuperado.
        const clientes = perfil.clientes.map(c=>({id:String(c.id),text:c.text}));
        window.jQuery(cliente).select2({width:'100%',placeholder:'Buscar por nombre o identificación',allowClear:true,
            ajax:{delay:100,transport:(parametros,exito)=>{
                const termino=(parametros.data?.q||'').toLocaleLowerCase('es');
                const pagina=Number(parametros.data?.page||1);
                const coincidencias=clientes.filter(c=>c.text.toLocaleLowerCase('es').includes(termino));
                exito({results:coincidencias.slice((pagina-1)*30,pagina*30),pagination:{more:coincidencias.length>pagina*30}});
                return {abort(){}};
            }}});
        document.querySelector('[data-terminal-identidad]').textContent = `${perfil.identidad.empresa} · ${perfil.identidad.sucursal} · ${perfil.identidad.cajero} · ${perfil.caja.nombre}`;
        acceso.hidden = true;
        operacion.hidden = false;
        actualizarVigencia();
        pos = window.AitrolIniciarPos(panel,{terminal:true,persistencia:almacen,puedeCapturar,verificarConexion,sinConexion,imprimirPendiente});
        setInterval(()=>{actualizarVigencia();pos.actualizar();},60000);
        let ultimaActividad=Date.now();
        for(const evento of ['pointerdown','keydown']) window.addEventListener(evento,()=>{ultimaActividad=Date.now();});
        setInterval(()=>{if(Date.now()-ultimaActividad>=15*60*1000 && pos.puedeCerrar()) location.reload();},60000);
    }

    preparacion.addEventListener('submit',preparar);
    desbloqueo.addEventListener('submit',desbloquear);
    reintentar.addEventListener('click',cargarPreparacion);
    document.querySelector('[data-terminal-bloquear]').addEventListener('click',()=>{
        if (!pos?.puedeCerrar()) {alert('Completa el carrito o espera la sincronización en curso para bloquear la terminal.');return;}
        location.reload();
    });
    document.querySelector('[data-terminal-renovar]').addEventListener('click',async()=>{
        if (!pos?.puedeCerrar() || almacen.listar().length) {alert('Confirma las ventas pendientes y completa el carrito antes de preparar otro turno.');return;}
        if (!navigator.onLine || !confirm('¿Retirar el catálogo local del turno preparado y comenzar otro?')) return;
        try {await almacen.retirarPerfil();location.reload();}
        catch (fallo) {alert(fallo.message);}
    });

    async function adquirirTerminal() {
        return new Promise((resolver,rechazar)=>{
            navigator.locks.request('aitrol-pos-terminal',{ifAvailable:true},async bloqueo=>{
                resolver(!!bloqueo);
                if (bloqueo) await new Promise(fin=>window.addEventListener('pagehide',fin,{once:true}));
            }).catch(rechazar);
        });
    }

    async function prepararRecursos() {
        const actual = await navigator.serviceWorker.getRegistration(RUTA);
        if (!actual?.active) await navigator.serviceWorker.register('/pos-terminal-sw.js',{scope:RUTA});
        let temporizador;
        let registro;
        try {
            registro=await Promise.race([navigator.serviceWorker.ready,new Promise((_,rechazar)=>{temporizador=setTimeout(()=>rechazar(new Error('No se completó la descarga de la terminal. Reabre esta página con conexión.')),30000);})]);
        } finally {clearTimeout(temporizador);}
        const canal = new MessageChannel();
        let espera;
        try {
            const listo=await new Promise(resolver=>{
                canal.port1.onmessage=evento=>resolver(evento.data===true);
                espera=setTimeout(()=>resolver(false),30000);
                registro.active.postMessage('verificar-recursos',[canal.port2]);
            });
            if (!listo) throw new Error('No está disponible la copia local de la terminal. Reabre la página con conexión.');
        } finally {clearTimeout(espera);canal.port1.close();}
    }

    async function iniciar() {
        try {
            if (!window.isSecureContext || !crypto.subtle || !navigator.serviceWorker || !navigator.locks || !window.indexedDB) throw new Error('La recuperación segura requiere un navegador compatible y conexión HTTPS (o localhost). El punto de venta conectado conserva su modo de contingencia habitual.');
            if (!await adquirirTerminal()) throw new Error('Ya hay otra ventana de la terminal abierta en este navegador. Ciérrala o vuelve a ella.');
            await prepararRecursos();
            almacen = await window.AitrolTerminalAlmacen.abrir();
            if (await almacen.existe()) {estado.textContent='Desbloquea el turno y las ventas guardadas en este dispositivo.';desbloqueo.hidden=false;}
            else await cargarPreparacion();
        } catch (fallo) {estado.textContent='Terminal no disponible.';mostrarError(fallo.message);}
    }
    window.addEventListener('pageshow',evento=>{if(evento.persisted) location.reload();});
    iniciar();
})();
