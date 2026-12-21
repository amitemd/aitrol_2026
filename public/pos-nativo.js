(() => {
    'use strict';
    document.querySelector('[data-pos-imprimir]')?.addEventListener('click', () => window.print());
    const reembolso = document.querySelector('[data-pos-reembolso]');
    if (reembolso) {
        const cuenta = reembolso.elements.id_cuenta;
        const monto = reembolso.elements.importe;
        const error = reembolso.querySelector('[data-pos-reembolso-error]');
        cuenta.addEventListener('change', () => {
            const maximo = cuenta.selectedOptions[0]?.dataset.maximo;
            if (maximo) { monto.max = maximo; monto.value = maximo; }
        });
        reembolso.addEventListener('submit', async evento => {
            evento.preventDefault();
            const boton = reembolso.querySelector('button[type="submit"]');
            if (boton.disabled) return;
            boton.disabled = true;
            error.hidden = true;
            try {
                const respuesta = await fetch(reembolso.action, {method:'POST',headers:{Accept:'application/json','Content-Type':'application/json'},body:JSON.stringify(Object.fromEntries(new FormData(reembolso)))});
                const datos = await respuesta.json().catch(() => ({}));
                if (!respuesta.ok) throw new Error(Object.values(datos.errors ?? {}).flat().join(' ') || datos.message || 'No se pudo confirmar el reembolso.');
                if (!/^\/caja-bancos\/movimientos\/[1-9]\d*$/.test(datos.data?.url || '')) throw new Error('Consulta los movimientos para confirmar el reembolso.');
                location.assign(datos.data.url);
            } catch (aviso) {
                error.textContent = aviso.message;
                error.hidden = false;
                boton.disabled = false;
            }
        });
    }
    const panel = document.querySelector('[data-pos]');
    if (!panel) return;

    const campo = nombre => panel.querySelector(`[data-pos-${nombre}]`);
    const carrito = new Map();
    const buscador = campo('buscar');
    const aviso = campo('error');
    const boton = campo('cobrar');
    const pagos = campo('pagos');
    const moneda = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });
    const importe = centavos => moneda.format(centavos / 100);
    const decimal = centavos => (centavos / 100).toFixed(2);
    const centavos = valor => /^\d+(?:\.\d{1,2})?$/.test(valor) ? Math.round(Number(valor) * 100) : 0;
    let resultados = [];
    let consulta;
    let temporizador;
    let ocupado = false;
    let completado = false;
    let conectado = navigator.onLine;
    let sincronizando = false;
    let almacenamiento;
    try { almacenamiento = window.localStorage; } catch { almacenamiento = null; }
    const persistencia = new globalThis.AitrolPosPersistencia(panel.dataset.contexto, almacenamiento);
    const fechaCaptura = panel.dataset.fecha;
    const contexto = panel.dataset.contexto;

    function nuevaClave() {
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        const h = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
        return [h.slice(0,8),h.slice(8,12),h.slice(12,16),h.slice(16,20),h.slice(20)].join('-');
    }

    function pintarPendientes() {
        const pendientes = persistencia.listar();
        campo('estado-conexion').textContent = conectado ? 'Conectado' : 'Sin conexión al servidor';
        campo('conexion').className = 'alert ' + (conectado ? 'alert-info' : 'alert-warning') + ' d-flex flex-wrap justify-content-between align-items-center gap-2 py-2';
        campo('numero-pendientes').textContent = pendientes.length ? pendientes.length + ' venta(s) pendientes' : '';
        campo('sincronizar').disabled = sincronizando || ocupado || !pendientes.length || !navigator.onLine;
        campo('panel-pendientes').hidden = !pendientes.length;
        const lista = campo('pendientes');
        lista.replaceChildren();
        for (const venta of pendientes) {
            const fila = document.createElement('div');
            fila.className = 'border rounded p-2 mb-2 d-flex flex-wrap align-items-center justify-content-between gap-2';
            const info = document.createElement('div');
            const titulo = document.createElement('strong');
            titulo.textContent = importe(venta.total) + ' · ' + (venta.estado === 'revisar' ? 'Requiere revisión' : 'Pendiente de confirmación');
            const ref = document.createElement('small');
            ref.className = 'd-block text-body-secondary';
            ref.textContent = venta.datos.fecha_operacion + ' · Referencia ' + venta.datos.clave_operacion.slice(0,12);
            info.append(titulo, ref);
            if (venta.error) {
                const detalle = document.createElement('small');
                detalle.className = 'd-block text-danger';
                detalle.textContent = venta.error;
                info.append(detalle);
            }
            const botones = document.createElement('div');
            botones.className = 'd-flex gap-2 flex-wrap';
            const reintentar = document.createElement('button');
            reintentar.type = 'button';
            reintentar.className = 'btn btn-sm btn-outline-primary';
            reintentar.textContent = 'Reintentar';
            reintentar.disabled = sincronizando || ocupado || !navigator.onLine || (campo('clave').value === venta.datos.clave_operacion && carrito.size > 0);
            reintentar.addEventListener('click', () => sincronizar(venta.datos.clave_operacion));
            botones.append(reintentar);
            if (venta.estado === 'revisar') {
                const revisar = document.createElement('button');
                revisar.type = 'button';
                revisar.className = 'btn btn-sm btn-outline-secondary';
                revisar.textContent = 'Revisar carrito';
                revisar.disabled = sincronizando || ocupado || !navigator.onLine || carrito.size > 0;
                revisar.addEventListener('click', () => revisarPendiente(venta));
                botones.append(revisar);
            }
            fila.append(info, botones);
            lista.append(fila);
        }
    }

    window.addEventListener('offline', () => { conectado = false; pintarPendientes(); });
    window.addEventListener('online', () => { conectado = true; pintarPendientes(); sincronizar(); });
    window.addEventListener('beforeunload', evento => {
        if (persistencia.listar().length) { evento.preventDefault(); evento.returnValue = ''; }
    });
    window.addEventListener('storage', evento => {
        if (evento.key?.startsWith(persistencia.prefijo)) pintarPendientes();
    });


    function mensaje(texto) {
        aviso.textContent = texto;
        aviso.hidden = !texto;
    }

    function totalizar() {
        let subtotal = 0;
        let iva = 0;
        for (const linea of carrito.values()) {
            const base = Math.round(linea.cantidad * linea.precio / 1000);
            subtotal += base;
            iva += Math.round(base * linea.iva / 10000);
        }
        campo('subtotal').textContent = importe(subtotal);
        campo('iva').textContent = importe(iva);
        campo('total').textContent = importe(subtotal + iva);
        return subtotal + iva;
    }

    function actualizarPagos(ajustar = false) {
        const total = totalizar();
        const filas = [...pagos.querySelectorAll('[data-pos-pago]')];
        if (ajustar && filas.length === 1 && filas[0].dataset.manual !== 'true') {
            const fila = filas[0];
            fila.querySelector('[data-pos-importe]').value = decimal(total);
            if (fila.dataset.entregado !== 'true') fila.querySelector('[data-pos-entregado]').value = decimal(total);
        }
        let pagado = 0;
        for (const fila of filas) {
            const efectivo = fila.querySelector('[data-pos-forma]').value === '01';
            const monto = centavos(fila.querySelector('[data-pos-importe]').value);
            const recibido = centavos(fila.querySelector('[data-pos-entregado]').value);
            fila.querySelector('[data-pos-cuenta-label]').hidden = efectivo;
            fila.querySelector('[data-pos-referencia-label]').hidden = efectivo;
            fila.querySelector('[data-pos-entregado-label]').hidden = !efectivo;
            fila.querySelector('[data-pos-cambio]').textContent = efectivo ? `Cambio: ${importe(Math.max(0, recibido - monto))}` : '';
            fila.querySelector('[data-pos-retirar-pago]').disabled = ocupado || completado || filas.length === 1;
            pagado += monto;
        }
        campo('pendiente').textContent = importe(total - pagado);
        boton.disabled = ocupado || completado || !campo('caja').value || total <= 0 || total !== pagado;
        pintarPendientes();
        return total;
    }

    function celda(fila, texto, clase = '') {
        const td = document.createElement('td');
        td.textContent = texto;
        td.className = clase;
        fila.append(td);
        return td;
    }

    function mostrarCarrito() {
        const cuerpo = campo('carrito');
        cuerpo.replaceChildren();
        if (!carrito.size) {
            const fila = cuerpo.insertRow();
            const vacia = celda(fila, 'Escanea o busca los productos para comenzar.', 'text-center text-body-secondary py-4');
            vacia.colSpan = 5;
        }
        for (const linea of carrito.values()) {
            const fila = cuerpo.insertRow();
            const producto = celda(fila, `${linea.codigo} · ${linea.nombre}`);
            if (linea.inventariable && linea.stock != null) {
                const stock = document.createElement('small');
                stock.className = 'd-block text-body-secondary';
                stock.textContent = 'Existencia consultada: ' + (linea.stock / 1000).toFixed(3);
                producto.append(stock);
            }
            const cantidad = document.createElement('input');
            Object.assign(cantidad, { type: 'number', min: '0.001', max: '1000000', step: '0.001', value: String(linea.cantidad / 1000), className: 'form-control form-control-sm' });
            cantidad.setAttribute('aria-label', `Cantidad de ${linea.nombre}`);
            celda(fila, '').append(cantidad);
            celda(fila, importe(linea.precio), 'text-end text-nowrap');
            const total = celda(fila, '', 'text-end text-nowrap fw-bold');
            const mostrarTotal = () => {
                const base = Math.round(linea.cantidad * linea.precio / 1000);
                total.textContent = importe(base + Math.round(base * linea.iva / 10000));
            };
            mostrarTotal();
            cantidad.addEventListener('change', () => {
                if (!cantidad.checkValidity() || !cantidad.value) {
                    cantidad.value = String(linea.cantidad / 1000);
                    mensaje('Ingresa una cantidad válida.');
                    return;
                }
                const unidades = Math.round(Number(cantidad.value) * 1000);
                if (linea.inventariable && linea.stock != null && unidades > linea.stock) {
                    cantidad.value = String(linea.cantidad / 1000);
                    mensaje('La cantidad supera la existencia consultada de este producto.');
                    return;
                }
                linea.cantidad = unidades;
                mostrarTotal();
                actualizarPagos(true);
            });
            const retirar = document.createElement('button');
            Object.assign(retirar, { type: 'button', className: 'btn btn-sm btn-outline-danger', title: 'Retirar producto' });
            retirar.setAttribute('aria-label', `Retirar ${linea.nombre}`);
            const icono = document.createElement('i');
            icono.className = 'bi bi-trash';
            retirar.append(icono);
            celda(fila, '').append(retirar);
            retirar.addEventListener('click', () => {
                carrito.delete(linea.id);
                mostrarCarrito();
            });
        }
        actualizarPagos(true);
    }

    function agregar(producto) {
        if (ocupado || completado) return;
        if (!Number.isSafeInteger(producto.precio) || producto.precio <= 0 || !Number.isInteger(producto.iva)) {
            mensaje('Configura el precio y el IVA del producto antes de venderlo.');
            return;
        }
        mensaje('');
        const anterior = carrito.get(producto.id);
        const cantidad = (anterior?.cantidad ?? 0) + 1000;
        if (producto.inventariable && producto.stock != null && cantidad > producto.stock) {
            mensaje('No hay suficiente existencia consultada para otra unidad.');
            return;
        }
        if (anterior) anterior.cantidad = cantidad;
        else carrito.set(producto.id, { ...producto, cantidad: 1000 });
        mostrarCarrito();
        buscador.value = '';
        campo('resultados').replaceChildren();
        resultados = [];
        buscador.focus();
    }

    async function buscar(agregarRapido = false) {
        consulta?.abort();
        consulta = new AbortController();
        const actual = consulta;
        const texto = buscador.value.trim();
        campo('resultados').replaceChildren();
        resultados = [];
        if (!texto) return;
        const bodega = Number(campo('bodega').value || 0);
        try {
            let catalogo;
            if (conectado && navigator.onLine) {
                try {
                    const respuesta = await fetch(`/ventas/punto-de-venta/productos?q=${encodeURIComponent(texto)}&bodega=${bodega}`, { headers: { Accept: 'application/json' }, signal: actual.signal });
                    if (!respuesta.ok) throw new Error('No se pudo buscar en el catálogo.');
                    const datos = await respuesta.json();
                    if (actual !== consulta || texto !== buscador.value.trim()) return;
                    catalogo = datos.results ?? [];
                    persistencia.guardarProductos(catalogo, bodega);
                } catch (error) {
                    if (error.name === 'AbortError') return;
                    if (!(error instanceof TypeError)) throw error;
                    conectado = false;
                    pintarPendientes();
                }
            }
            if (!catalogo) {
                const pendientes = persistencia.listar().filter(v => Number(v.datos.id_bodega) === bodega && v.datos.clave_operacion !== campo('clave').value);
                catalogo = persistencia.buscar(texto, bodega).map(producto => {
                    if (producto.stock == null) return producto;
                    const reservado = pendientes.flatMap(v => v.datos.lineas).filter(l => l.id_producto === producto.id)
                        .reduce((suma,l) => suma + Math.round(Number(l.cantidad) * 1000),0);
                    return {...producto,stock:Math.max(0,producto.stock-reservado)};
                });
            }
            if (actual !== consulta || texto !== buscador.value.trim()) return;
            resultados = catalogo;
            const exacto = resultados.find(producto => [producto.codigo, producto.codigo_barras].some(codigo => codigo?.toLowerCase() === texto.toLowerCase()));
            if (agregarRapido && (exacto || resultados.length === 1)) {
                agregar(exacto || resultados[0]);
                return;
            }
            for (const producto of resultados) {
                const columna = document.createElement('div');
                columna.className = 'col-sm-6 col-lg-4';
                const opcion = document.createElement('button');
                Object.assign(opcion, { type: 'button', className: 'btn btn-outline-primary w-100 text-start' });
                opcion.textContent = `${producto.nombre} · ${producto.codigo} · ${importe(producto.precio ?? 0)}`;
                if (producto.inventariable && producto.stock != null) {
                    const stock = document.createElement('small');
                    stock.className = 'd-block';
                    stock.textContent = 'Existencia consultada: ' + (producto.stock / 1000).toFixed(3);
                    opcion.append(stock);
                }
                opcion.addEventListener('click', () => agregar(producto));
                columna.append(opcion);
                campo('resultados').append(columna);
            }
            if (!resultados.length) campo('resultados').textContent = conectado
                ? 'No se encontraron productos.' : 'El producto no está disponible en el catálogo guardado.';
        } catch (error) {
            if (error.name !== 'AbortError') mensaje(error.message);
        }
    }

    buscador.addEventListener('input', () => {
        clearTimeout(temporizador);
        temporizador = setTimeout(buscar, 200);
    });
    buscador.addEventListener('keydown', evento => {
        if (evento.key !== 'Enter') return;
        evento.preventDefault();
        clearTimeout(temporizador);
        buscar(true);
    });

    function agregarPago() {
        if (pagos.children.length >= 8 || ocupado || completado) return;
        const fila = campo('plantilla-pago').content.firstElementChild.cloneNode(true);
        pagos.append(fila);
        const monto = fila.querySelector('[data-pos-importe]');
        const recibido = fila.querySelector('[data-pos-entregado]');
        monto.addEventListener('input', () => {
            fila.dataset.manual = 'true';
            if (fila.dataset.entregado !== 'true') recibido.value = monto.value;
            actualizarPagos();
        });
        recibido.addEventListener('input', () => { fila.dataset.entregado = 'true'; actualizarPagos(); });
        fila.querySelector('[data-pos-forma]').addEventListener('change', () => actualizarPagos());
        fila.querySelector('[data-pos-retirar-pago]').addEventListener('click', () => { fila.remove(); actualizarPagos(true); });
        actualizarPagos(true);
    }
    campo('agregar-pago').addEventListener('click', agregarPago);
    async function resumenCaja() {
        const caja = campo('caja').value;
        const resumen = campo('resumen-caja');
        if (!caja) { resumen.textContent = 'Selecciona una caja para consultar el turno.'; return; }
        if (!conectado) { resumen.textContent = 'Resumen del turno pendiente de actualizar.'; return; }
        try {
            const respuesta = await fetch('/ventas/punto-de-venta/cajas/'+caja+'/resumen', {headers:{Accept:'application/json'}});
            if (caja !== campo('caja').value) return;
            if (!respuesta.ok) throw new Error();
            const d = (await respuesta.json()).data;
            resumen.textContent = `Ventas vigentes: ${d.ventas} · USD ${d.ventas_total} | Efectivo: apertura ${d.apertura}, ingresos ${d.ingresos}, egresos ${d.egresos}, saldo ${d.saldo}`;
        } catch { resumen.textContent = 'No se pudo consultar el resumen del turno.'; }
    }
    campo('caja').addEventListener('change', () => { actualizarPagos(); resumenCaja(); });
    campo('bodega').addEventListener('change', () => {
        // La existencia anterior corresponde a otra bodega; se vuelve a comprobar al cobrar.
        for (const linea of carrito.values()) linea.stock = null;
        mostrarCarrito();
        buscar();
    });
    const consumidorFinal = campo('consumidor-final');
    consumidorFinal.addEventListener('change', () => {
        campo('cliente-label').hidden = consumidorFinal.checked;
        mensaje('');
        actualizarPagos();
    });

    function bloquearVenta(bloqueada) {
        for (const control of panel.querySelectorAll('input, select, button')) {
            if (control.closest('[data-pos-panel-pendientes]') || control === campo('sincronizar')) continue;
            if (control === campo('emitir-sri') && control.closest('[hidden]')) continue;
            control.disabled = bloqueada;
        }
        actualizarPagos();
    }

    function limpiarVenta() {
        completado = false;
        carrito.clear();
        buscador.value = '';
        campo('resultados').replaceChildren();
        consumidorFinal.checked = false;
        campo('cliente-label').hidden = false;
        campo('cliente').value = '';
        if (window.jQuery) window.jQuery(campo('cliente')).trigger('change');
        campo('clave').value = nuevaClave();
        pagos.replaceChildren();
        bloquearVenta(false);
        agregarPago();
        mostrarCarrito();
        buscador.focus();
    }

    function mostrarResultado(venta, registrada) {
        const comprobante = campo('comprobante');
        comprobante.hidden = false;
        comprobante.className = registrada ? 'alert alert-success mt-3' : 'alert alert-warning mt-3';
        const texto = document.createElement('p');
        texto.textContent = registrada
            ? `Venta ${registrada.numero} registrada por USD ${registrada.total}.`
            : `Venta de ${importe(venta.total)} guardada localmente. Pendiente de confirmación, contabilización y comprobante fiscal.`;
        comprobante.replaceChildren(texto);
        if (!registrada) {
            limpiarVenta();
            return;
        }
        completado = true;
        const id = String(registrada.id);
        for (const [url, etiqueta] of [
            [`/ventas/documentos/${id}`, 'Ver factura'],
            [`/tributario/comprobantes-electronicos/facturas/${id}`, 'Comprobante electrónico'],
            [`/ventas/punto-de-venta/${id}/ticket`, 'Imprimir ticket'],
        ]) {
            const enlace = document.createElement('a');
            Object.assign(enlace, { className: 'btn btn-outline-success me-2 my-1', href: url, textContent: etiqueta });
            if (etiqueta === 'Imprimir ticket') { enlace.target = '_blank'; enlace.rel = 'noopener'; }
            comprobante.append(enlace);
        }
        const nueva = document.createElement('a');
        Object.assign(nueva, { className: 'btn btn-success', href: '/ventas/punto-de-venta', textContent: 'Nueva venta' });
        nueva.addEventListener('click', evento => {
            evento.preventDefault();
            comprobante.hidden = true;
            limpiarVenta();
        });
        comprobante.append(nueva);
        bloquearVenta(true);
    }

    async function solicitarVenta(venta) {
        const controlador = new AbortController();
        const limite = setTimeout(() => controlador.abort(), 20000);
        try {
            const respuesta = await fetch('/ventas/punto-de-venta', {
                method: 'POST', headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                body: JSON.stringify(venta.datos), signal: controlador.signal
            });
            const resultado = await respuesta.json().catch(() => ({}));
            conectado = true;
            if (!respuesta.ok) {
                const error = Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'Revisa la venta en el servidor.';
                return { estado: respuesta.status >= 500 ? 'pendiente' : 'revisar', error };
            }
            if (!/^[1-9]\d*$/.test(String(resultado.data?.id ?? ''))) {
                return { estado: 'pendiente', error: 'Respuesta incompleta. Reintenta con la referencia original.' };
            }
            return { estado: 'registrada', data: resultado.data };
        } catch {
            conectado = false;
            return { estado: 'pendiente', error: 'Sin confirmación del servidor. Se conserva la referencia de la venta.' };
        } finally {
            clearTimeout(limite);
            pintarPendientes();
        }
    }

    async function emitirSiSolicitado(venta, registrada, destino = campo('comprobante')) {
        if (!venta.emitir) return;
        const estado = document.createElement('p');
        estado.className = 'small mt-2';
        estado.textContent = 'Procesando comprobante electrónico...';
        destino.append(estado);
        try {
            const respuesta = await fetch(`/tributario/comprobantes-electronicos/facturas/${registrada.id}/accion/reprocesar`, {
                method: 'POST', headers: {Accept:'application/json','Content-Type':'application/json'}, body: '{}'
            });
            const resultado = await respuesta.json().catch(() => ({}));
            estado.textContent = respuesta.ok ? (resultado.message || 'Consulta el estado del comprobante electrónico.')
                : 'Venta contabilizada. Revisa el envío desde el comprobante electrónico.';
        } catch {
            estado.textContent = 'Venta contabilizada. El envío fiscal continúa pendiente de consulta.';
        }
    }

    async function sincronizar(clave = null) {
        if (sincronizando || ocupado || !navigator.onLine) return;
        sincronizando = true;
        pintarPendientes();
        const registradas = [];
        try {
            for (const venta of persistencia.listar()) {
                if (clave ? venta.datos.clave_operacion !== clave : venta.estado !== 'pendiente') continue;
                if (carrito.size && campo('clave').value === venta.datos.clave_operacion) continue;
                const resultado = await solicitarVenta(venta);
                if (resultado.estado === 'registrada') {
                    persistencia.eliminar(venta.datos.clave_operacion);
                    const detalle = document.createElement('div');
                    const enlace = document.createElement('a');
                    enlace.href = `/ventas/punto-de-venta/${resultado.data.id}/ticket`;
                    enlace.target = '_blank';
                    enlace.rel = 'noopener';
                    enlace.textContent = `Venta ${resultado.data.numero} · USD ${resultado.data.total}`;
                    detalle.append(enlace);
                    // Una incidencia fiscal posterior a la venta no vuelve a crear el cobro.
                    await emitirSiSolicitado(venta, resultado.data, detalle);
                    registradas.push(detalle);
                } else {
                    venta.estado = resultado.estado;
                    venta.error = resultado.error;
                    persistencia.guardar(venta);
                    if (!conectado) break;
                }
            }
            if (registradas.length) {
                resumenCaja();
                const caja = campo('comprobante');
                caja.className = 'alert alert-success mt-3';
                caja.hidden = false;
                const resumen = document.createElement('p');
                resumen.textContent = `${registradas.length} venta(s) pendiente(s) confirmadas en el servidor.`;
                const historial = document.createElement('a');
                historial.href = '/ventas/punto-de-venta/historial';
                historial.textContent = 'Ver historial y comprobantes';
                if (!completado) caja.replaceChildren(resumen, ...registradas, historial);
                else caja.append(resumen, ...registradas, historial);
            }
        } finally {
            sincronizando = false;
            pintarPendientes();
        }
    }

    async function revisarPendiente(venta) {
        if (ocupado || sincronizando || carrito.size) return;
        if (venta.datos.fecha_operacion !== fechaCaptura) {
            mensaje('La venta corresponde a otra fecha. Conserva su referencia y revisa el registro contable y fiscal con el responsable de caja.');
            return;
        }
        try {
            const respuesta = await fetch(`/ventas/punto-de-venta/operaciones/${venta.datos.clave_operacion}?contexto=${encodeURIComponent(contexto)}`, {headers:{Accept:'application/json'}});
            if (respuesta.ok) {
                const registro = (await respuesta.json()).data;
                persistencia.eliminar(venta.datos.clave_operacion);
                mostrarResultado(venta, registro);
                return;
            }
            if (respuesta.status !== 404) throw new Error('No se pudo confirmar si la referencia ya está registrada.');
            limpiarVenta();
            campo('clave').value = venta.datos.clave_operacion;
            campo('caja').value = String(venta.datos.id_cierre);
            campo('bodega').value = String(venta.datos.id_bodega ?? '');
            consumidorFinal.checked = venta.datos.consumidor_final;
            campo('cliente-label').hidden = consumidorFinal.checked;
            if (venta.datos.id_cliente) {
                const cliente = campo('cliente');
                if (![...cliente.options].some(o => o.value === String(venta.datos.id_cliente))) {
                    cliente.add(new Option('Cliente registrado #'+venta.datos.id_cliente, venta.datos.id_cliente));
                }
                cliente.value = String(venta.datos.id_cliente);
                if (window.jQuery) window.jQuery(cliente).trigger('change');
            }
            for (const linea of venta.productos) carrito.set(linea.id, {...linea});
            pagos.replaceChildren();
            for (const pago of venta.datos.pagos) {
                agregarPago();
                const fila = pagos.lastElementChild;
                fila.dataset.manual = 'true';
                fila.dataset.entregado = 'true';
                fila.querySelector('[data-pos-forma]').value = pago.forma_pago;
                fila.querySelector('[data-pos-importe]').value = pago.importe;
                fila.querySelector('[data-pos-entregado]').value = pago.recibido;
                fila.querySelector('[data-pos-cuenta]').value = pago.id_cuenta;
                fila.querySelector('[data-pos-referencia]').value = pago.referencia ?? '';
            }
            if (!campo('emitir-sri').disabled) campo('emitir-sri').checked = venta.emitir;
            mostrarCarrito();
            mensaje('Revisa la venta rechazada y corrige el carrito o la caja. Conserva la referencia y los pagos ya recibidos.');
        } catch (error) { mensaje(error.message); }
    }

    boton.addEventListener('click', async () => {
        if (ocupado || completado) return;
        mensaje('');
        try {
            if (!consumidorFinal.checked && !campo('cliente').value) throw new Error('Selecciona un cliente.');
            if (consumidorFinal.checked && totalizar() > 5000) throw new Error('Para importes superiores a USD 50,00 selecciona un cliente identificado.');
            if (Array.from(carrito.values()).some(linea => linea.inventariable) && !campo('bodega').value) throw new Error('Selecciona la bodega de salida.');
            const formas = [...pagos.querySelectorAll('[data-pos-pago]')].map(fila => {
                const forma = fila.querySelector('[data-pos-forma]').value;
                const monto = fila.querySelector('[data-pos-importe]');
                const recibido = fila.querySelector('[data-pos-entregado]');
                const cuenta = fila.querySelector('[data-pos-cuenta]').value;
                const referencia = fila.querySelector('[data-pos-referencia]').value.trim();
                if (!monto.checkValidity() || centavos(monto.value) <= 0) throw new Error('Ingresa un importe positivo para cada pago.');
                if (forma === '01' && (!recibido.checkValidity() || centavos(recibido.value) < centavos(monto.value))) throw new Error('El efectivo recibido debe cubrir el importe.');
                if (forma !== '01' && (!cuenta || !referencia)) throw new Error('Selecciona la cuenta e ingresa la referencia de autorización o transferencia confirmada.');
                return { forma_pago: forma, importe: monto.value, recibido: recibido.value, id_cuenta: cuenta, referencia: forma === '01' ? '' : referencia };
            });
            if (!conectado && formas.some(f => f.forma_pago !== '01')) throw new Error('Durante la contingencia solo se admiten nuevos cobros en efectivo.');
            const datos = {
                clave_operacion: campo('clave').value, contexto, fecha_operacion: fechaCaptura,
                id_cierre: campo('caja').value, id_cliente: consumidorFinal.checked ? null : campo('cliente').value, consumidor_final: consumidorFinal.checked, id_bodega: campo('bodega').value,
                lineas: [...carrito.values()].map(linea => ({ id_producto: linea.id, cantidad: (linea.cantidad / 1000).toFixed(3), precio: decimal(linea.precio), iva: linea.iva })), pagos: formas
            };
            const venta = {datos, capturada:new Date().toISOString(), productos:[...carrito.values()].map(l=>({...l})), total:totalizar(),
                emitir:!campo('emitir-sri').disabled && campo('emitir-sri').checked, estado:'pendiente'};
            const durable = persistencia.guardar(venta);
            if (!conectado || !navigator.onLine) {
                if (!durable) { persistencia.eliminar(datos.clave_operacion); throw new Error('Habilita el almacenamiento del navegador para guardar ventas sin conexión.'); }
                mostrarResultado(venta, null);
                pintarPendientes();
                return;
            }
            ocupado = true;
            bloquearVenta(true);
            const resultado = await solicitarVenta(venta);
            if (resultado.estado === 'registrada') {
                persistencia.eliminar(datos.clave_operacion);
                mostrarResultado(venta, resultado.data);
                resumenCaja();
                await emitirSiSolicitado(venta, resultado.data);
            } else {
                venta.estado = resultado.estado;
                venta.error = resultado.error;
                const guardada = persistencia.guardar(venta);
                if (resultado.estado === 'pendiente') {
                    mostrarResultado(venta, null);
                    if (!guardada) mensaje('La venta pendiente se conserva únicamente en esta pestaña. Manténla abierta y sincroniza cuando regrese la conexión.');
                } else mensaje(resultado.error);
            }
        } catch (error) {
            mensaje(error.message);
        } finally {
            ocupado = false;
            if (!completado) bloquearVenta(false);
            actualizarPagos();
        }
    });

    campo('sincronizar').addEventListener('click', () => sincronizar());
    pintarPendientes();
    if (conectado) { sincronizar(); resumenCaja(); }

    agregarPago();
    mostrarCarrito();
})();
