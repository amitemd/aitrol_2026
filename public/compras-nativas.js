(() => {
    'use strict';
    const formulario = document.querySelector('[data-retencion-importar], [data-nota-credito-importar]');
    if (!formulario) return;
    const nota = formulario.matches('[data-nota-credito-importar]');
    const campoXml = nota ? 'xml' : 'xml_retencion';
    const aviso = formulario.querySelector('[data-retencion-importar-error], [data-nota-credito-error]');
    const boton = formulario.querySelector('button[type="submit"]');
    const distribucion = formulario.querySelector('[data-nc-distribucion]');
    const listadoCuentas = formulario.querySelector('[data-nc-cuentas]');
    if (nota && distribucion && listadoCuentas) {
        const factura = formulario.elements.id_documento_origen;
        let solicitud = 0;
        const cargarCuentas = async () => {
            const actual = ++solicitud;
            distribucion.hidden = true;
            listadoCuentas.replaceChildren();
            if (!/^[1-9][0-9]*$/.test(factura.value)) return;
            try {
                const respuesta = await fetch('/compras/notas-credito/importar/cuentas/' + factura.value,
                    {headers: {Accept: 'application/json'}});
                const resultado = await respuesta.json();
                if (!respuesta.ok || actual !== solicitud) return;
                const cuentas = resultado.data ?? [];
                if (cuentas.length < 2) return;
                for (const cuenta of cuentas) {
                    const etiqueta = document.createElement('label');
                    etiqueta.className = 'col-md-6';
                    etiqueta.textContent = cuenta.codigo + ' · ' + cuenta.nombre;
                    const input = document.createElement('input');
                    input.type = 'number';
                    input.min = '0';
                    input.max = String(cuenta.disponible);
                    input.step = '0.01';
                    input.className = 'form-control mt-1';
                    input.dataset.ncCuenta = cuenta.id;
                    input.placeholder = 'Disponible ' + cuenta.disponible;
                    etiqueta.append(input);
                    listadoCuentas.append(etiqueta);
                }
                distribucion.hidden = false;
            } catch {
                // El servidor también valida cualquier distribución requerida.
            }
        };
        factura.addEventListener('change', cargarCuentas);
        if (window.jQuery) window.jQuery(factura).on('select2:select select2:clear', cargarCuentas);
        cargarCuentas();
    }
    formulario.addEventListener('submit', async evento => {
        evento.preventDefault();
        aviso.hidden = true;
        const archivo = formulario.elements[campoXml].files[0];
        const clave = formulario.elements.clave_acceso.value.trim();
        if (Boolean(archivo) === Boolean(clave)) {
            aviso.textContent = 'Selecciona un XML o escribe la clave de acceso.';
            aviso.hidden = false;
            return;
        }
        const limite = nota ? 1024 : 1900;
        if (archivo && (!archivo.name.toLowerCase().endsWith('.xml') || archivo.size > limite * 1024)) {
            aviso.textContent = `Selecciona un archivo XML de hasta ${limite} KB.`;
            aviso.hidden = false;
            return;
        }
        boton.disabled = true;
        try {
            const datos = new FormData();
            if (nota) {
                datos.append('id_documento_origen', formulario.elements.id_documento_origen.value);
                const importes = {};
                for (const campo of formulario.querySelectorAll('[data-nc-cuenta]')) {
                    if (campo.value !== '') importes[campo.dataset.ncCuenta] = campo.value;
                }
                if (Object.keys(importes).length) datos.append('distribucion', JSON.stringify(importes));
            }
            if (archivo) datos.append(campoXml, archivo);
            else datos.append('clave_acceso', clave);
            const respuesta = await fetch(formulario.action, {method: 'POST', headers: {Accept: 'application/json'}, body: datos});
            const resultado = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok) throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo registrar el comprobante.');
            const id = String(resultado.data?.id ?? '');
            if (!/^[1-9][0-9]*$/.test(id)) throw new Error('Revisa el listado para confirmar el registro.');
            location.assign((nota ? '/compras/notas-credito/' : '/ventas/retenciones/') + id);
        } catch (error) {
            aviso.textContent = error.message;
            aviso.hidden = false;
            boton.disabled = false;
        }
    });
})();

(() => {
    'use strict';
    const formulario = document.querySelector('[data-respaldo-compra], [data-cobro-venta]');
    if (!formulario) return;
    const aviso = formulario.querySelector('[data-respaldo-error]');
    const guardar = formulario.querySelector('button[type="submit"]');
    formulario.addEventListener('submit', async (evento) => {
        evento.preventDefault();
        if (guardar.disabled) return;
        aviso.hidden = true;
        guardar.disabled = true;
        try {
            let datos = Object.fromEntries(new FormData(formulario));
            if (formulario.matches('[data-respaldo-compra]')) {
                const archivo = formulario.elements.archivo.files[0];
                if (!archivo || archivo.size > 10 * 1024 * 1024) {
                    throw new Error('Selecciona un archivo de hasta 10 MB.');
                }
                const contenido = await new Promise((resolve, reject) => {
                    const lector = new FileReader();
                    lector.onload = () => resolve(lector.result.split(',')[1]);
                    lector.onerror = () => reject(new Error('No se pudo leer el archivo seleccionado.'));
                    lector.readAsDataURL(archivo);
                });
                datos = { archivo: contenido };
            }
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                body: JSON.stringify(datos),
            });
            const resultado = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok) {
                throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo guardar la operación.');
            }
            window.location.assign(formulario.matches('[data-cobro-venta]') ? '/ventas/documentos' : '/compras/documentos');
        } catch (error) {
            aviso.textContent = error.message;
            aviso.hidden = false;
            guardar.disabled = false;
        }
    });
})();

(() => {
    'use strict';

    const anulacion = document.querySelector('[data-anulacion-nativa]');
    if (anulacion) {
        anulacion.addEventListener('submit', async evento => {
            evento.preventDefault();
            const boton = anulacion.querySelector('button[type="submit"]');
            const aviso = anulacion.querySelector('[role="alert"]');
            if (boton.disabled) return;
            boton.disabled = true;
            aviso.hidden = true;
            try {
                const respuesta = await fetch(anulacion.action, {
                    method: 'POST',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                    body: JSON.stringify({ motivo: anulacion.elements.motivo.value.trim() }),
                });
                const resultado = await respuesta.json();
                if (!respuesta.ok) {
                    throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo anular el documento.');
                }
                window.location.assign(anulacion.action.replace(/\/anular$/, ''));
            } catch (error) {
                aviso.textContent = error instanceof Error && !(error instanceof SyntaxError)
                    ? error.message : 'No se pudo confirmar la anulación. Revisa el estado del documento.';
                aviso.hidden = false;
                boton.disabled = false;
            }
        });
    }

    const devolucion = document.querySelector('[data-devolucion-compra]');
    if (devolucion?.querySelector('button[type="submit"]')) {
        devolucion.addEventListener('submit', async evento => {
            evento.preventDefault();
            const boton = devolucion.querySelector('button[type="submit"]');
            const aviso = devolucion.querySelector('[role="alert"]');
            if (boton.disabled) return;
            boton.disabled = true;
            aviso.hidden = true;
            try {
                const lineas = Array.from(devolucion.querySelectorAll('[data-devolucion-cantidad]'))
                    .filter(campo => campo.value.trim())
                    .map(campo => ({ id_linea_recepcion: campo.dataset.devolucionCantidad, cantidad: campo.value }));
                if (!lineas.length) throw new Error('Indica al menos una cantidad para devolver.');
                const respuesta = await fetch(devolucion.action, {
                    method: 'POST',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                    body: JSON.stringify({ numero: devolucion.elements.numero.value.trim(),
                        motivo: devolucion.elements.motivo.value.trim(), lineas }),
                });
                const resultado = await respuesta.json();
                if (!respuesta.ok) {
                    throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo registrar la devolución.');
                }
                window.location.assign(devolucion.action);
            } catch (error) {
                aviso.textContent = error instanceof Error && !(error instanceof SyntaxError)
                    ? error.message : 'Revisa el historial antes de volver a guardar la devolución.';
                aviso.hidden = false;
                boton.disabled = false;
            }
        });
    }

    const formulario = document.querySelector('[data-compra-nativa], [data-venta-nativa], [data-retencion-nativa]');
    if (!formulario) return;

    const lineas = formulario.querySelector('[data-compra-lineas]');
    const plantilla = formulario.querySelector('[data-compra-plantilla]');
    const compra = formulario.hasAttribute('data-compra-nativa');
    const retencion = formulario.hasAttribute('data-retencion-nativa');
    const resumenVenta = formulario.querySelector('[data-venta-resumen]');
    const basesRetencion = formulario.querySelector('[data-retencion-venta-bases]');
    const aviso = formulario.querySelector('[data-compra-error]');
    const guardar = formulario.querySelector('button[type="submit"]');

    const moneda = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });
    function seleccionarTercero(selector, id, texto) {
        const valor = String(id);
        const opcion = [...selector.options].find(item => item.value === valor);
        if (opcion) opcion.text = texto;
        else selector.add(new Option(texto, valor));
        selector.value = valor;
        window.jQuery?.(selector).trigger('change.select2');
        selector.dispatchEvent(new Event('change', { bubbles: true }));
    }

    function prepararTercero(selector, url, alta, editar) {
        const campo = window.jQuery?.(selector);
        if (!campo) return;
        campo.on('select2:selecting', async evento => {
            const opcion = evento.params.args.data;
            if (!opcion.origen && opcion.activo !== false) return;
            evento.preventDefault();
            campo.select2('close');
            if (opcion.origen === 'nuevo') {
                alta?.click();
                return;
            }
            if (opcion.activo === false) {
                if (editar) {
                    editar.href = `/proveedores/${encodeURIComponent(opcion.id)}/edit`;
                    editar.click();
                }
                return;
            }
            if (selector.disabled || opcion.origen !== 'persona') return;
            selector.disabled = true;
            const estabaBloqueado = guardar.disabled;
            guardar.disabled = true;
            aviso.hidden = true;
            try {
                const respuesta = await fetch(url, {
                    method: 'POST',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                    body: JSON.stringify({ persona: opcion.id.slice('persona:'.length) }),
                });
                const resultado = await respuesta.json();
                if (!respuesta.ok) throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo vincular la persona.');
                const datos = resultado.data;
                seleccionarTercero(selector, datos.id, `${datos.identificacion} · ${datos.nombre}`);
            } catch (error) {
                aviso.textContent = error instanceof SyntaxError ? 'No se pudo confirmar el vínculo. Vuelve a seleccionar la persona.' : error.message;
                aviso.hidden = false;
            } finally {
                selector.disabled = false;
                guardar.disabled = estabaBloqueado;
            }
        });
    }

    let tarifasVenta = null;
    function unidades(campo, escala) {
        const valor = Math.round(campo.valueAsNumber * escala);
        return Number.isSafeInteger(valor) && valor > 0 ? BigInt(valor) : 0n;
    }

    function actualizarResumenCompra() {
        let subtotal = 0n;
        let impuesto = 0n;
        let requiereBodega = false;
        for (const fila of lineas.children) {
            const producto = fila.querySelector('[name="id_producto"]');
            const opcion = producto.selectedOptions[0];
            requiereBodega ||= Boolean(producto.value) && opcion?.dataset.inventariable === 'si';
            const tasa = fila.querySelector('[data-compra-tasa]');
            const avisoIva = fila.querySelector('[data-factura-iva-origen]');
            tasa.value = opcion?.dataset.tasa ?? '';
            avisoIva.hidden = !producto.value || tasa.value !== '';
            producto.setCustomValidity(avisoIva.hidden ? '' : avisoIva.textContent);

            const cantidad = unidades(fila.querySelector('[name="cantidad"]'), 1000);
            const precio = unidades(fila.querySelector('[name="precio"]'), 10000);
            const descuento = fila.querySelector('[name="descuento"]');
            const descuentoCentavos = unidades(descuento, 100);
            const bruto = (cantidad * precio + 50000n) / 100000n;
            descuento.setCustomValidity(descuentoCentavos > bruto ? 'El descuento no puede superar el importe de la línea.' : '');
            const base = descuentoCentavos <= bruto ? bruto - descuentoCentavos : 0n;
            const tributo = (base * unidades(tasa, 100) + 5000n) / 10000n;
            fila.querySelector('[data-compra-linea-total]').textContent = moneda.format(Number(base + tributo) / 100);
            subtotal += base;
            impuesto += tributo;
        }
        const bodega = formulario.querySelector('[data-compra-bodega]');
        bodega.value = requiereBodega ? bodega.dataset.bodegaPrincipal : 'No aplica';
        for (const [campo, centavos] of Object.entries({ subtotal, impuesto, total: subtotal + impuesto })) {
            formulario.querySelector(`[data-compra-total="${campo}"]`).textContent = moneda.format(Number(centavos) / 100);
        }
    }

    let ivaTemporal = null;

    function actualizarResumenVenta() {
        let bruto = 0n;
        let descuento = 0n;
        let iva = 0n;
        let pendiente = false;
        for (const fila of lineas.children) {
            const producto = fila.querySelector('[name="id_producto"]');
            const selectorIva = fila.querySelector('[name="iva_codigo"]');
            const avisoIva = fila.querySelector('[data-factura-iva-origen]');
            for (const opcion of selectorIva.options) {
                opcion.disabled = !producto.value && !!tarifasVenta && !!opcion.value && !(opcion.value in tarifasVenta);
            }
            const codigoHabitual = producto.value ? producto.dataset.ivaCodigo ?? '' : selectorIva.value;
            const aplicaTemporal = producto.value && ivaTemporal
                && Object.hasOwn(tarifasVenta, codigoHabitual)
                && ['2', '3', '4', '10'].includes(codigoHabitual)
                && (ivaTemporal.codigo !== 8 || producto.dataset.ivaTuristico === 'si');
            const codigo = aplicaTemporal ? String(ivaTemporal.codigo) : codigoHabitual;
            if (producto.value) {
                selectorIva.value = codigo;
                window.jQuery?.(selectorIva).trigger('change.select2');
            }
            const tasa = aplicaTemporal ? ivaTemporal.tasa : tarifasVenta?.[codigo];
            const mensaje = codigo ? 'El IVA seleccionado no está vigente en esta fecha.' : 'Configura el IVA en la ficha del producto.';
            avisoIva.hidden = !producto.value;
            avisoIva.textContent = tasa === undefined && tarifasVenta ? mensaje
                : (aplicaTemporal ? 'IVA temporal por fecha de emisión' : 'IVA de la ficha');
            producto.setCustomValidity(producto.value && tarifasVenta && tasa === undefined ? mensaje : '');
            selectorIva.setCustomValidity(!producto.value && codigo && tarifasVenta && tasa === undefined ? mensaje : '');

            const cantidad = unidades(fila.querySelector('[name="cantidad"]'), 1000);
            const precio = unidades(fila.querySelector('[name="precio"]'), 10000);
            const campoDescuento = fila.querySelector('[name="descuento"]');
            const descuentoLinea = unidades(campoDescuento, 100);
            const brutoLinea = (cantidad * precio + 50000n) / 100000n;
            const valido = descuentoLinea <= brutoLinea;
            campoDescuento.setCustomValidity(valido ? '' : 'El descuento no puede superar el importe de la línea.');
            const baseLinea = valido ? brutoLinea - descuentoLinea : 0n;
            const ivaLinea = (baseLinea * BigInt(tasa ?? 0) + 50n) / 100n;
            const sinCalcular = brutoLinea > 0n && (!valido || tasa === undefined);
            fila.querySelector('[data-venta-linea-total]').textContent = sinCalcular ? '—' : moneda.format(Number(baseLinea + ivaLinea) / 100);
            pendiente ||= sinCalcular;
            bruto += brutoLinea;
            descuento += valido ? descuentoLinea : brutoLinea;
            iva += ivaLinea;
        }
        const base = bruto - descuento;
        const propina = formulario.elements.aplicar_propina.checked ? (base + 5n) / 10n : 0n;
        const total = bruto - descuento + iva + propina;
        for (const [campo, centavos] of Object.entries({ bruto, descuento, base, iva, propina, total })) {
            resumenVenta.querySelector(`[data-venta-total="${campo}"]`).textContent =
                pendiente && (campo === 'iva' || campo === 'total') ? '—' : moneda.format(Number(centavos) / 100);
        }
    }

    function actualizarResumenRetencion() {
        const origen = formulario.elements.id_documento_origen;
        const datos = origen.selectedOptions[0]?.dataset;
        const bases = {renta: datos?.baseRenta ?? '', iva: datos?.baseIva ?? ''};
        basesRetencion.hidden = !origen.value || bases.renta === '';
        for (const [tipo, valor] of Object.entries(bases)) {
            basesRetencion.querySelector(`[data-retencion-venta-base="${tipo}"]`).textContent = moneda.format(Number(valor));
        }
        let total = 0n;
        for (const fila of lineas.children) {
            const tipo = fila.querySelector('[data-retencion-tipo]').value;
            const base = fila.querySelector('[data-retencion-venta-base-linea]');
            base.value = bases[tipo];
            const porcentaje = unidades(fila.querySelector('[data-retencion-campo="porcentaje_retencion"]'), 100);
            const retenido = (unidades(base, 100) * porcentaje + 5000n) / 10000n;
            fila.querySelector('[data-retencion-venta-total-linea]').textContent = moneda.format(Number(retenido) / 100);
            total += retenido;
        }
        formulario.querySelector('[data-retencion-venta-total]').textContent = moneda.format(Number(total) / 100);
    }

    function prepararCampos() {
        const filas = [...lineas.children];
        for (const [indice, fila] of filas.entries()) {
            fila.querySelector('[data-compra-quitar]').disabled = filas.length < 2;
            if (retencion) {
                fila.querySelectorAll('[data-retencion-campo]').forEach(campo => {
                    campo.name = `lineas[${indice}][${campo.dataset.retencionCampo}]`;
                });
                continue;
            }
            if (!compra) {
                const producto = fila.querySelector('[name="id_producto"]');
                const iva = fila.querySelector('[data-venta-iva]');
                const bodega = fila.querySelector('[data-venta-bodega]');
                if (!resumenVenta) iva.classList.toggle('d-none', !!producto.value);
                iva.querySelector('select').disabled = !!producto.value;
                const inventariable = !!producto.value && producto.dataset.inventariable !== 'no';
                if (resumenVenta) bodega.hidden = !inventariable;
                else bodega.classList.toggle('d-none', !inventariable);
                const selector = bodega.querySelector('select');
                selector.disabled = !inventariable;
                selector.required = inventariable;
                if (!inventariable) selector.value = '';
                window.jQuery?.(selector).trigger('change.select2');
            }
        }
        formulario.querySelector('[data-compra-agregar]').disabled = filas.length >= 100;
        if (compra) actualizarResumenCompra();
        if (resumenVenta) actualizarResumenVenta();
        if (basesRetencion) actualizarResumenRetencion();
    }

    function agregarLinea() {
        const linea = plantilla.content.cloneNode(true);
        if (formulario.matches('[data-venta-nativa]')) lineas.prepend(linea);
        else lineas.append(linea);
        prepararCampos();
    }

    formulario.querySelector('[data-compra-agregar]').addEventListener('click', agregarLinea);
    lineas.addEventListener('change', prepararCampos);
    if (basesRetencion) {
        const origen = formulario.elements.id_documento_origen;
        lineas.addEventListener('input', actualizarResumenRetencion);
        origen.addEventListener('change', actualizarResumenRetencion);
        window.jQuery?.(origen).on('select2:select', ({ params }) => {
            const opcion = origen.selectedOptions[0];
            opcion.dataset.baseRenta = params.data.base_renta ?? '';
            opcion.dataset.baseIva = params.data.base_iva ?? '';
            actualizarResumenRetencion();
        });
    }
    if (!retencion && window.jQuery) {
        window.jQuery(lineas).on('select2:select select2:clear', '[name="id_producto"]', evento => {
            const datos = evento.params?.data;
            if (compra) {
                const opcion = evento.target.selectedOptions[0];
                if (evento.target.value && opcion) {
                    opcion.dataset.tasa = datos?.tasa ?? '';
                    opcion.dataset.inventariable = datos?.inventariable ? 'si' : 'no';
                }
            } else {
                if (resumenVenta) {
                    const iva = evento.target.closest('fieldset').querySelector('[name="iva_codigo"]');
                    if (evento.target.value && !iva.disabled) iva.dataset.manual = iva.value;
                    if (!evento.target.value) {
                        iva.value = iva.dataset.manual ?? '';
                        window.jQuery?.(iva).trigger('change.select2');
                    }
                    evento.target.dataset.ivaCodigo = datos?.iva_codigo ?? '';
                    evento.target.dataset.ivaTuristico = datos?.iva_turistico ? 'si' : 'no';
                }
                evento.target.dataset.inventariable = datos?.inventariable === false ? 'no' : 'si';
            }
            prepararCampos();
        });
    }
    const adicionalesVenta = formulario.querySelector('[data-venta-adicionales]');
    if (resumenVenta) {
        lineas.addEventListener('input', actualizarResumenVenta);
        formulario.elements.aplicar_propina.addEventListener('change', actualizarResumenVenta);
        let consultaTarifas;
        const fecha = formulario.elements.fecha;
        const estadoTarifas = resumenVenta.querySelector('[data-venta-tarifas-estado]');
        async function cargarTarifas() {
            consultaTarifas?.abort();
            tarifasVenta = null;
            ivaTemporal = null;
            estadoTarifas.hidden = true;
            actualizarResumenVenta();
            if (!fecha.value || !fecha.validity.valid) return;
            const consulta = consultaTarifas = new AbortController();
            try {
                const parametros = new URLSearchParams({ fecha: fecha.value, detalle: '1' });
                const respuesta = await fetch(`/ventas/documentos/opciones/tarifas?${parametros}`, {signal: consulta.signal});
                if (!respuesta.ok) throw new Error();
                const tarifas = await respuesta.json();
                if (consulta.signal.aborted) return;
                tarifasVenta = tarifas.habituales ?? tarifas;
                ivaTemporal = tarifas.temporal ?? null;
                actualizarResumenVenta();
            } catch {
                if (!consulta.signal.aborted) estadoTarifas.hidden = false;
            }
        }
        fecha.addEventListener('change', cargarTarifas);
        cargarTarifas();

        const cliente = formulario.elements.id_tercero;
        const contacto = formulario.querySelector('[data-venta-contacto]');
        prepararTercero(cliente, '/ventas/documentos/clientes/vincular-persona', formulario.querySelector('[data-venta-abrir-cliente]'));
        document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-saved', ({ detail }) => {
            const seleccionado = detail.data;
            if (seleccionado?.origen !== 'factura') return;
            seleccionarTercero(cliente, seleccionado.id, seleccionado.text);
        });
        let consultaContacto;
        cliente.addEventListener('change', async () => {
            consultaContacto?.abort();
            contacto.hidden = true;
            if (!cliente.value) return;
            const consulta = consultaContacto = new AbortController();
            try {
                const respuesta = await fetch(`/ventas/documentos/cliente/${encodeURIComponent(cliente.value)}/contacto`, {signal: consulta.signal});
                if (!respuesta.ok) return;
                const datos = await respuesta.json();
                if (consulta.signal.aborted) return;
                for (const campo of contacto.querySelectorAll('[data-venta-contacto-campo]')) {
                    campo.value = datos[campo.dataset.ventaContactoCampo] ?? '';
                }
                contacto.hidden = false;
            } catch {
                // La consulta de contacto acompaña al selector y se recupera al elegir un cliente.
            }
        });

        const agregarDato = formulario.querySelector('[data-venta-adicional-agregar]');
        const plantillaDato = formulario.querySelector('[data-venta-adicional-plantilla]');
        agregarDato.addEventListener('click', () => {
            if (adicionalesVenta.children.length >= 5) return;
            adicionalesVenta.append(plantillaDato.content.cloneNode(true));
            adicionalesVenta.lastElementChild.querySelector('input').focus();
            agregarDato.disabled = adicionalesVenta.children.length >= 5;
        });
        adicionalesVenta.addEventListener('click', evento => {
            const quitar = evento.target.closest('[data-venta-adicional-quitar]');
            if (!quitar) return;
            quitar.closest('[data-venta-adicional]').remove();
            agregarDato.disabled = false;
            agregarDato.focus();
        });
    }
    if (compra) {
        lineas.addEventListener('input', actualizarResumenCompra);
        const proveedor = formulario.elements.id_tercero;
        const editar = formulario.querySelector('[data-compra-editar-proveedor]');
        prepararTercero(proveedor, '/compras/documentos/proveedores/vincular-persona', formulario.querySelector('[data-compra-crear-proveedor]'), editar);
        proveedor.addEventListener('change', () => {
            if (!editar) return;
            editar.hidden = !proveedor.value;
            editar.href = proveedor.value ? `/proveedores/${encodeURIComponent(proveedor.value)}/edit` : '#';
        });
    }
    lineas.addEventListener('click', evento => {
        const quitar = evento.target.closest('[data-compra-quitar]');
        if (!quitar || lineas.children.length < 2) return;
        quitar.closest('fieldset').remove();
        prepararCampos();
    });

    formulario.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (guardar.disabled) return;
        const campos = region => Object.fromEntries([...region.querySelectorAll('[name]:enabled:not([type=checkbox]), [name]:enabled:checked')]
            .map(campo => [campo.dataset.retencionCampo || campo.name, campo.value.trim()]).filter(([, valor]) => valor !== ''));
        const cabecera = campos(formulario);
        for (const campo of lineas.querySelectorAll('[name]')) delete cabecera[campo.dataset.retencionCampo || campo.name];
        const datos = { ...cabecera, lineas: [...lineas.children].map(campos) };
        if (adicionalesVenta?.children.length) {
            datos.informacion_adicional = [...adicionalesVenta.children].map(fila => Object.fromEntries(
                [...fila.querySelectorAll('[data-venta-adicional-campo]')].map(campo => [campo.dataset.ventaAdicionalCampo, campo.value.trim()])
            ));
        }
        aviso.hidden = true;
        guardar.disabled = true;
        let id = '';

        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                body: JSON.stringify(datos),
            });
            const resultado = await respuesta.json();
            if (!respuesta.ok) {
                throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo registrar el documento.');
            }
            id = String(resultado.data.id);
            if (!/^[1-9][0-9]*$/.test(id)) throw new Error('El servidor devolvió un identificador inválido. Revisa el listado antes de volver a guardar.');
            window.location.assign(`${formulario.action}/${id}`);
        } catch (error) {
            aviso.textContent = error instanceof Error && !(error instanceof SyntaxError)
                ? error.message : 'No se pudo confirmar el guardado. Revisa el listado antes de volver a intentar.';
            aviso.hidden = false;
            aviso.scrollIntoView({ block: 'nearest' });
            guardar.disabled = false;
        }
    });

    agregarLinea();
})();

(() => {
    'use strict';

    const dialogo = document.querySelector('[data-ajax-dialog]');
    const compra = document.querySelector('[data-compra-nativa]');
    if (!dialogo || !compra) return;
    let selectorAlta = null;

    document.addEventListener('click', evento => {
        const enlace = evento.target.closest('[data-compra-crear-producto]');
        if (!enlace || dialogo.open || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        selectorAlta = enlace.closest('[data-xml-producto], fieldset')?.querySelector('select[data-select2-url]');
    }, true);
    dialogo.addEventListener('aitrol:form-ready', ({ target }) => {
        if (!selectorAlta?.isConnected || !target.matches('[data-ficha-producto]')) return;
        const nombre = target.elements.namedItem('nombre');
        const concepto = selectorAlta.dataset.descripcionXml;
        if (concepto && !nombre.value && concepto.length <= nombre.maxLength) nombre.value = concepto;
    });
    dialogo.addEventListener('close', () => { selectorAlta = null; });
    dialogo.addEventListener('aitrol:form-saved', ({ detail }) => {
        const selector = selectorAlta;
        selectorAlta = null;
        const datos = detail.data;
        if (!selector?.isConnected || !datos?.id || !datos.tipo_producto) return;
        const opcion = new Option(`${datos.codigo} · ${datos.nombre}`, String(datos.id), true, true);
        opcion.dataset.tasa = datos.tasa ?? '';
        opcion.dataset.inventariable = datos.tipo_producto === 'producto' ? 'si' : 'no';
        [...selector.options].find(anterior => anterior.value === opcion.value)?.remove();
        selector.append(opcion);
        selector.dispatchEvent(new Event('change', { bubbles: true }));
    });
})();

(() => {
    'use strict';

    const panel = document.querySelector('[data-compra-xml]');
    if (!panel) return;
    const carga = panel.querySelector('[data-xml-carga]');
    const sri = panel.querySelector('[data-xml-sri]');
    const clave = sri.elements.clave_compra;
    const confirmar = panel.querySelector('[data-xml-confirmar]');
    const manual = document.querySelector('[data-compra-nativa]');
    const archivo = carga.querySelector('input[type=file]');
    const revisar = carga.querySelector('button[type=submit]');
    const consultar = sri.querySelector('button[type=submit]');
    const registrar = confirmar.querySelector('button[type=submit]');
    const cancelar = confirmar.querySelector('[data-xml-cancelar]');
    const error = panel.querySelector('[data-xml-error]');
    const filas = panel.querySelector('[data-xml-lineas]');
    const plantilla = panel.querySelector('[data-xml-fila]');
    const vista = panel.querySelector('[data-xml-consulta]');
    let contenido = null;
    let factura = null;
    let seguimiento = null;
    let consulta = 0;
    const activarCotejo = confirmar.querySelector('[data-cotejo-activar]');
    const cotejo = confirmar.querySelector('[data-cotejo]');
    const orden = cotejo?.querySelector('[data-cotejo-orden]');
    const recepciones = cotejo?.querySelector('[data-cotejo-recepciones]');
    const buscarOrden = cotejo?.querySelector('[data-cotejo-buscar]');

    function mostrarDestino(selector) {
        const destino = selector.closest('[data-xml-producto]').querySelector('[data-xml-destino]');
        const opcion = selector.selectedOptions[0];
        const select2 = window.jQuery?.(selector);
        const datos = select2?.data('select2') ? select2.select2('data')[0] : null;
        const inventariable = datos?.inventariable ?? (opcion?.dataset.inventariable === 'si');
        destino.textContent = !selector.value ? 'Gasto · Sin producto vinculado'
            : inventariable ? 'Inventario · Bodega principal' : 'Producto o servicio sin movimiento de inventario';
        destino.classList.toggle('text-body-secondary', !!selector.value);
        destino.classList.toggle('text-warning-emphasis', !selector.value);
    }
    filas.addEventListener('change', evento => {
        if (evento.target.matches('[data-xml-producto] select')) mostrarDestino(evento.target);
    });

    async function leer(url) {
        const respuesta = await fetch(url, { headers: { Accept: 'application/json' } });
        const resultado = await respuesta.json();
        if (!respuesta.ok) {
            throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudieron consultar las recepciones.');
        }
        return resultado;
    }

    function recepcionesElegidas() {
        return Array.from(recepciones?.querySelectorAll('input:checked') ?? [], campo => campo.value);
    }

    function mostrarSaldos() {
        const elegidas = new Set(recepcionesElegidas());
        for (const fila of filas.children) {
            const id = fila.querySelector('[data-cotejo-linea]').value;
            const linea = seguimiento?.lineas.find(linea => linea.id === id);
            const saldo = fila.querySelector('[data-cotejo-saldo]');
            if (!linea) {
                saldo.textContent = '';
                continue;
            }
            const disponible = linea.saldo_servicio ?? linea.recepciones
                .filter(partida => elegidas.has(partida.id_recepcion))
                .reduce((total, partida) => total + partida.cantidad, 0);
            saldo.textContent = `Saldo ${(disponible / 1000).toFixed(3)} · Precio orden ${linea.precio} · IVA ${linea.tasa} %`;
        }
    }

    function limpiarSeguimiento() {
        seguimiento = null;
        recepciones?.replaceChildren();
        for (const select of filas.querySelectorAll('[data-cotejo-linea]')) {
            select.replaceChildren(new Option('Seleccionar línea de la orden', ''));
            window.jQuery?.(select).trigger('change.select2');
        }
        mostrarSaldos();
    }

    async function listarOrdenes() {
        if (!factura || !activarCotejo.checked) return;
        const actual = ++consulta;
        error.hidden = true;
        limpiarSeguimiento();
        orden.replaceChildren(new Option('Seleccionar orden', ''));
        window.jQuery?.(orden).trigger('change.select2');
        buscarOrden.disabled = true;
        const params = new URLSearchParams({
            ruc: factura.ruc,
            q: cotejo.querySelector('[data-cotejo-busqueda]').value,
        });
        try {
            const resultado = await leer(`/compras/documentos/opciones/ordenes-cotejo?${params}`);
            if (actual !== consulta) return;
            for (const opcion of resultado.results) orden.append(new Option(opcion.text, opcion.id));
            if (resultado.results.length === 0) {
                const texto = document.createElement('p');
                texto.className = 'text-body-secondary small mb-0';
                texto.textContent = resultado.searchRequired ? 'Escribe parte del número de orden y vuelve a buscar.' : 'No hay órdenes vigentes con recepciones para este proveedor.';
                recepciones.append(texto);
            }
        } catch (fallo) {
            if (actual === consulta) mostrarError(fallo);
        } finally {
            if (actual === consulta) buscarOrden.disabled = false;
        }
    }

    async function cargarRecepciones() {
        const actual = ++consulta;
        error.hidden = true;
        limpiarSeguimiento();
        if (!orden.value || !activarCotejo.checked) return;
        try {
            const resultado = await leer(`/compras/ordenes-compra/${orden.value}/recepciones`);
            if (actual !== consulta) return;
            if (resultado.data.ruc !== factura.ruc) throw new Error('La orden pertenece a otro proveedor.');
            seguimiento = resultado.data;
            if (seguimiento.recepciones.length === 0) {
                const texto = document.createElement('p');
                texto.className = 'text-body-secondary small mb-0';
                texto.textContent = 'La orden no tiene recepciones pendientes de facturar.';
                recepciones.append(texto);
            }
            for (const recepcion of seguimiento.recepciones) {
                const etiqueta = document.createElement('label');
                etiqueta.className = 'd-flex align-items-center gap-2';
                const campo = document.createElement('input');
                campo.className = 'form-check-input mt-0';
                campo.type = 'checkbox';
                campo.value = recepcion.id;
                etiqueta.append(campo, `${recepcion.numero} · ${recepcion.fecha}`);
                recepciones.append(etiqueta);
            }
            for (const [indice, select] of [...filas.querySelectorAll('[data-cotejo-linea]')].entries()) {
                const codigo = factura.lineas[indice].codigo.toLowerCase();
                const sugeridas = seguimiento.lineas.filter(linea => codigo && linea.codigo?.toLowerCase() === codigo);
                for (const linea of seguimiento.lineas) {
                    const elegida = sugeridas.length === 1 && sugeridas[0].id === linea.id;
                    select.append(new Option(linea.codigo ? `${linea.codigo} · ${linea.descripcion}` : linea.descripcion, linea.id, false, elegida));
                }
                window.jQuery?.(select).trigger('change.select2');
            }
            mostrarSaldos();
        } catch (fallo) {
            if (actual === consulta) mostrarError(fallo);
        }
    }

    function cambiarModo() {
        const activo = !!activarCotejo?.checked;
        cotejo?.classList.toggle('d-none', !activo);
        if (cotejo) cotejo.disabled = !activo;
        confirmar.querySelector('[data-xml-columna]').textContent = activo ? 'Línea de la orden' : 'Producto de Aitrol';
        confirmar.querySelector('[data-xml-ayuda]').textContent = activo
            ? 'Las recepciones seleccionadas se aplicarán a la factura. El cotejo conserva los movimientos de inventario ya registrados.'
            : 'Los productos inventariables vinculados ingresan a la bodega principal. Las líneas sin producto se registran como gasto.';
        for (const fila of filas.children) {
            fila.querySelector('[data-xml-producto]').classList.toggle('d-none', activo);
            fila.querySelector('[data-cotejo-vinculo]').classList.toggle('d-none', !activo);
            const select = fila.querySelector('[data-cotejo-linea]');
            select.disabled = !activo;
            select.required = activo;
        }
    }

    activarCotejo?.addEventListener('change', () => {
        cambiarModo();
        if (activarCotejo.checked) listarOrdenes();
        else {
            ++consulta;
            limpiarSeguimiento();
        }
    });
    buscarOrden?.addEventListener('click', listarOrdenes);
    cotejo?.querySelector('[data-cotejo-busqueda]').addEventListener('keydown', evento => {
        if (evento.key === 'Enter') {
            evento.preventDefault();
            listarOrdenes();
        }
    });
    orden?.addEventListener('change', cargarRecepciones);
    recepciones?.addEventListener('change', mostrarSaldos);
    filas.addEventListener('change', mostrarSaldos);


    async function enviar(url, datos) {
        const respuesta = await fetch(url, {
            method: 'POST',
            headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
            body: JSON.stringify(datos),
        });
        const resultado = await respuesta.json();
        if (!respuesta.ok) {
            throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo procesar el XML.');
        }
        return resultado.data;
    }

    function mostrarError(fallo) {
        error.textContent = fallo instanceof Error && !(fallo instanceof SyntaxError)
            ? fallo.message : 'No se pudo confirmar la respuesta. Revisa el listado antes de volver a intentar.';
        error.hidden = false;
    }

    function mostrarOriginal(datos, fuente) {
        const cabecera = vista.querySelector('[data-xml-datos]');
        const detalle = vista.querySelector('[data-xml-detalle]');
        const totales = vista.querySelector('[data-xml-totales]');
        const pagos = vista.querySelector('[data-xml-pagos]');
        for (const zona of [cabecera, detalle, totales, pagos]) zona.replaceChildren();
        vista.querySelector('[data-xml-motivo]').textContent = datos.motivo;
        function dato(destino, nombre, valor, clase) {
            if (!valor) return;
            const grupo = document.createElement('div');
            grupo.className = clase;
            const titulo = document.createElement('dt');
            titulo.textContent = nombre;
            const contenido = document.createElement('dd');
            contenido.className = 'mb-0 text-break';
            contenido.textContent = valor;
            grupo.append(titulo, contenido);
            destino.append(grupo);
        }
        const nombreImpuesto = i => [i.codigo === '2' ? 'IVA' : 'Impuesto ' + i.codigo, i.tarifa && i.tarifa + '%'].filter(Boolean).join(' ');
        dato(cabecera, fuente, datos.numero, 'col-md-4');
        dato(cabecera, 'Fecha de emisión', datos.fecha, 'col-md-3');
        dato(cabecera, 'Proveedor', datos.proveedor + ' · ' + datos.ruc, 'col-md-5');
        dato(cabecera, 'Clave de acceso', datos.clave_acceso, 'col-md-7');
        dato(cabecera, 'Comprador', [datos.comprador, datos.identificacion].filter(Boolean).join(' · '), 'col-md-5');
        // Los importes llegan como texto. No convertir a Number ni recalcular los totales del emisor.
        for (const [indice, linea] of datos.lineas.entries()) {
            const fila = detalle.insertRow();
            fila.insertCell().textContent = indice + 1;
            fila.insertCell().textContent = [linea.codigo, linea.descripcion].filter(Boolean).join(' · ');
            const impuestos = linea.impuestos.map(i => nombreImpuesto(i) + ' · ' + i.valor).join(' / ');
            for (const valor of [linea.cantidad, linea.precio, linea.descuento, linea.subtotal, impuestos]) {
                const celda = fila.insertCell();
                celda.className = 'text-end text-nowrap';
                celda.textContent = valor || '—';
            }
        }
        for (const pago of datos.pagos) {
            const item = document.createElement('li');
            const forma = Array.from(confirmar.elements.forma_pago.options).find(opcion => opcion.value === pago.codigo);
            item.textContent = [forma?.textContent || pago.codigo, pago.importe, [pago.plazo, pago.unidad].join(' ').trim()].filter(Boolean).join(' · ');
            pagos.append(item);
        }
        if (!datos.pagos.length) pagos.textContent = 'Sin formas de pago en el XML.';
        dato(totales, 'Descuento', datos.descuento, '');
        dato(totales, 'Subtotal sin impuestos', datos.subtotal, '');
        for (const impuesto of datos.impuestos) dato(totales, nombreImpuesto(impuesto), impuesto.valor, '');
        dato(totales, 'Propina', datos.propina, '');
        dato(totales, ['Total', datos.moneda].filter(Boolean).join(' · '), datos.total, 'factura-total');
        manual.classList.add('d-none');
        vista.hidden = false;
    }

    function limpiarRevision() {
        contenido = null;
        factura = null;
        if (vista) vista.hidden = true;
        ++consulta;
        if (activarCotejo) activarCotejo.checked = false;
        limpiarSeguimiento();
        cambiarModo();
        error.hidden = true;
        confirmar.classList.add('d-none');
        manual.classList.remove('d-none');
        filas.replaceChildren();
    }

    function controlesOcupados(ocupado) {
        for (const campo of [revisar, consultar, archivo, clave, cancelar]) campo.disabled = ocupado;
    }

    async function revisarFactura(evento) {
        evento.preventDefault();
        if (revisar.disabled) return;
        const consultarSri = evento.currentTarget === sri;
        limpiarRevision();
        controlesOcupados(true);
        try {
            let xml = '';
            if (!consultarSri) {
                const fichero = archivo.files[0];
                if (!fichero || fichero.size === 0 || fichero.size > 1024 * 1024) {
                    throw new Error('Selecciona un archivo XML de hasta 1 MB.');
                }
                try {
                    xml = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(await fichero.arrayBuffer());
                } catch {
                    throw new Error('Selecciona un XML con codificación UTF-8.');
                }
            }
            const datos = await enviar(carga.action, consultarSri ? { clave_compra: clave.value } : { xml_compra: xml });
            const fuente = consultarSri ? 'XML autorizado recibido del SRI' : 'XML del proveedor cargado';
            if (datos.solo_consulta) {
                if (!vista) throw new Error('Actualiza la página para ver los valores originales del comprobante.');
                mostrarOriginal(datos, fuente);
                return;
            }
            panel.querySelector('[data-xml-factura]').textContent =
                `${fuente} · ${datos.numero} · ${datos.fecha} · ${datos.proveedor} (${datos.ruc}) · USD ${datos.total}`;
            for (const [indice, linea] of datos.lineas.entries()) {
                const fila = plantilla.content.cloneNode(true);
                const [concepto, cantidad, precio, base, iva] = fila.querySelectorAll('td');
                concepto.textContent = linea.codigo ? `${linea.codigo} · ${linea.descripcion}` : linea.descripcion;
                cantidad.textContent = linea.cantidad;
                precio.textContent = linea.precio;
                base.textContent = linea.subtotal;
                iva.textContent = linea.iva;
                const selector = fila.querySelector('[data-xml-producto] select');
                selector.dataset.descripcionXml = linea.descripcion;
                selector.setAttribute('aria-label', `Producto de la línea ${indice + 1}`);
                if (linea.producto) {
                    const opcion = new Option(linea.producto.nombre, String(linea.producto.id), true, true);
                    opcion.dataset.inventariable = linea.producto.inventariable ? 'si' : 'no';
                    selector.append(opcion);
                }
                mostrarDestino(selector);
                filas.append(fila);
            }
            confirmar.querySelector('[data-xml-pago]').classList.toggle('d-none', !datos.requiere_pago);
            confirmar.elements.forma_pago.disabled = !datos.requiere_pago;
            confirmar.elements.forma_pago.required = datos.requiere_pago;
            confirmar.classList.remove('d-none');
            manual.classList.add('d-none');
            contenido = consultarSri ? datos.xml_compra : xml;
            factura = datos;
            cambiarModo();
        } catch (fallo) {
            mostrarError(fallo);
        } finally {
            controlesOcupados(false);
        }
    }
    archivo.addEventListener('change', limpiarRevision);
    clave.addEventListener('input', () => {
        if (factura || vista?.hidden === false || !error.hidden) limpiarRevision();
    });
    carga.addEventListener('submit', revisarFactura);
    sri.addEventListener('submit', revisarFactura);
    function empezarOtra() {
        carga.reset();
        sri.reset();
        confirmar.reset();
        limpiarRevision();
    }
    cancelar.addEventListener('click', empezarOtra);
    vista?.querySelector('[data-xml-cerrar]').addEventListener('click', empezarOtra);

    confirmar.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (registrar.disabled || contenido === null) return;
        error.hidden = true;
        controlesOcupados(true);
        registrar.disabled = true;
        try {
            const parametros = {
                xml_compra: contenido,
                forma_pago: confirmar.elements.forma_pago.disabled ? null : confirmar.elements.forma_pago.value,
                plazo_dias: confirmar.elements.plazo_dias.value,
                observacion: confirmar.elements.observacion.value,
            };
            for (const [nombre, valor] of new FormData(confirmar)) {
                if (nombre === 'revision_campos' || nombre === 'id_proyecto' || nombre.startsWith('campos_personalizados[')) parametros[nombre] = valor;
            }
            let ruta = confirmar.action;
            if (activarCotejo?.checked) {
                const seleccion = recepcionesElegidas();
                if (!seguimiento || !orden.value || seleccion.length < 1 || seleccion.length > 25) {
                    throw new Error('Selecciona una orden y entre una y 25 recepciones.');
                }
                ruta = `/compras/ordenes-compra/${orden.value}/recepciones/facturar`;
                parametros.recepciones = seleccion;
                parametros.lineas_orden = Array.from(filas.querySelectorAll('[data-cotejo-linea]'), select => select.value);
                parametros.motivo_diferencia = confirmar.elements.motivo_diferencia.value;
            } else {
                parametros.productos = Array.from(filas.querySelectorAll('[data-xml-producto] select'), selector => selector.value || null);
            }
            const datos = await enviar(ruta, parametros);
            const id = String(datos.id);
            if (!/^[1-9][0-9]*$/.test(id)) throw new Error('Revisa el listado para confirmar si se guardó la compra.');
            window.location.assign(`${confirmar.action}/${id}`);
        } catch (fallo) {
            mostrarError(fallo);
            registrar.disabled = false;
            controlesOcupados(false);
        }
    });
})();
