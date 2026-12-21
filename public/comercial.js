(() => {
    'use strict';

    const moneda = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });

    function prepararCuentaTesoreria(formulario) {
        const movimiento = formulario?.querySelector('[data-cb-movimiento-tipo]');
        if (movimiento && !movimiento.dataset.cbPreparado) {
            movimiento.dataset.cbPreparado = '1';
            movimiento.addEventListener('change', () => {
                const cuenta = formulario.elements.id_cuenta;
                cuenta.value = '';
                window.jQuery?.(cuenta).trigger('change.select2');
            });
        }
        const tipo = formulario?.querySelector('[data-cb-tipo]');
        if (!tipo || tipo.dataset.cbPreparado) return;
        tipo.dataset.cbPreparado = '1';
        const divisa = formulario.elements.moneda;
        const banco = formulario.elements.id_cuenta_bancaria;
        const digitos = formulario.elements.ultimos_digitos;
        const actualizar = () => {
            const tarjeta = tipo.value === 'tarjeta_credito' || tipo.value === 'tarjeta_debito';
            for (const grupo of formulario.querySelectorAll('[data-cb-tipos]')) {
                const visible = grupo.dataset.cbTipos.split(' ').includes(tipo.value);
                grupo.hidden = !visible;
                for (const control of grupo.querySelectorAll('input, select')) {
                    control.disabled = !visible;
                    control.required = visible && control.hasAttribute('data-cb-requerido');
                }
            }
            digitos.required = tarjeta;
            for (const opcion of divisa.options) opcion.disabled = tipo.value === 'tarjeta_credito' && opcion.value !== 'USD';
            if (tipo.value === 'tarjeta_credito' && divisa.value !== 'USD') {
                divisa.value = 'USD';
                banco.value = '';
                window.jQuery?.(banco).trigger('change.select2');
            }
            window.jQuery?.(divisa).trigger('change.select2');
        };
        tipo.addEventListener('change', actualizar);
        divisa.addEventListener('change', () => {
            banco.value = '';
            window.jQuery?.(banco).trigger('change.select2');
            actualizar();
        });
        actualizar();
    }
    document.querySelectorAll('.ficha-caja-bancos').forEach(prepararCuentaTesoreria);
    document.addEventListener('aitrol:form-ready', ({target}) => prepararCuentaTesoreria(target));
    document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-ready', ({target}) => prepararCuentaTesoreria(target));

    function unidades(entrada, escala) {
        const valor = Math.round(entrada.valueAsNumber * escala);
        return Number.isSafeInteger(valor) && valor > 0 ? BigInt(valor) : 0n;
    }

    function actualizarResumenCompras(formulario) {
        if (!formulario?.matches('[data-compras-resumen]')) return;
        let subtotal = 0n, impuesto = 0n;
        for (const linea of formulario.querySelectorAll('[data-comercial-linea]')) {
            const cantidad = unidades(linea.querySelector('[name$="[cantidad]"]'), 1000);
            const precio = unidades(linea.querySelector('[name$="[precio]"]'), 10000);
            const tasa = unidades(linea.querySelector('[name$="[tasa]"]'), 100);
            const base = (cantidad * precio + 50000n) / 100000n;
            subtotal += base;
            impuesto += (base * tasa + 5000n) / 10000n;
        }
        formulario.querySelector('[data-compras-subtotal]').textContent = moneda.format(Number(subtotal) / 100);
        formulario.querySelector('[data-compras-impuesto]').textContent = moneda.format(Number(impuesto) / 100);
        formulario.querySelector('[data-compras-total]').textContent = moneda.format(Number(subtotal + impuesto) / 100);
    }
    document.querySelectorAll('[data-compras-resumen]').forEach(actualizarResumenCompras);
    document.addEventListener('aitrol:form-ready', ({ target }) => actualizarResumenCompras(target));
    document.addEventListener('input', ({ target }) => actualizarResumenCompras(target.form));

    function actualizarLiquidacionRrhh(formulario) {
        if (!formulario?.matches('[data-liquidacion-rrhh]')) return;
        const sumar = selector => Array.from(formulario.querySelectorAll(selector)).reduce((total, entrada) => total + unidades(entrada, 100), 0n);
        const bruto = sumar('[data-liq-ingreso]');
        const descuentos = sumar('[data-liq-deduccion]');
        formulario.querySelector('[data-liq-bruto]').textContent = moneda.format(Number(bruto) / 100);
        formulario.querySelector('[data-liq-descuento]').textContent = moneda.format(Number(descuentos) / 100);
        formulario.querySelector('[data-liq-neto]').textContent = moneda.format(Number(bruto - descuentos) / 100);
    }
    document.querySelectorAll('[data-liquidacion-rrhh]').forEach(actualizarLiquidacionRrhh);
    document.addEventListener('aitrol:form-ready', ({ target }) => actualizarLiquidacionRrhh(target));
    document.addEventListener('input', ({ target }) => actualizarLiquidacionRrhh(target.form));

    function actualizarNotaDebito(formulario) {
        if (!formulario?.matches('[data-nota-debito]') || !formulario.elements.importe) return;
        const base = unidades(formulario.elements.importe, 100);
        const tasa = BigInt(formulario.elements.codigo_iva.selectedOptions[0]?.dataset.tasa || 0);
        const iva = (base * tasa + 50n) / 100n;
        formulario.querySelector('[data-nd-base]').textContent = moneda.format(Number(base) / 100);
        formulario.querySelector('[data-nd-iva]').textContent = moneda.format(Number(iva) / 100);
        formulario.querySelector('[data-nd-total]').textContent = moneda.format(Number(base + iva) / 100);
    }
    document.querySelectorAll('[data-nota-debito]').forEach(actualizarNotaDebito);
    document.addEventListener('input', ({ target }) => actualizarNotaDebito(target.form));
    document.addEventListener('change', ({ target }) => actualizarNotaDebito(target.form));

    function sugerirBaseRetencion(linea) {
        const base = linea.querySelector('[data-retencion-campo="base_retencion"]');
        const tipo = linea.querySelector('[data-retencion-tipo]').value;
        const { baseRenta, baseIva } = base.form.dataset;
        base.value = tipo === 'iva' ? baseIva : baseRenta;
    }

    function actualizarRetencion(formulario) {
        let total = 0n;
        for (const linea of formulario.querySelectorAll('[data-comercial-linea]')) {
            const base = unidades(linea.querySelector('[data-retencion-campo="base_retencion"]'), 100);
            const tasa = unidades(linea.querySelector('[data-retencion-campo="porcentaje_retencion"]'), 100);
            const retenido = (base * tasa + 5000n) / 10000n;
            linea.querySelector('[data-retencion-linea-total]').textContent = moneda.format(Number(retenido) / 100);
            total += retenido;
        }
        formulario.querySelector('[data-retencion-total]').textContent = moneda.format(Number(total) / 100);
    }

    document.querySelectorAll('[data-formulario-retencion]').forEach(actualizarRetencion);
    document.addEventListener('aitrol:form-ready', ({ target }) => {
        if (target.matches('[data-formulario-retencion]')) actualizarRetencion(target);
    });
    document.addEventListener('input', ({ target }) => {
        if (target.matches('[data-retencion-campo]')) actualizarRetencion(target.form);
    });

    function actualizarCompra(formulario) {
        if (!formulario.matches('[data-compra]')) return;
        let subtotal = 0n;
        let impuesto = 0n;
        const bodega = formulario.querySelector('[data-compra-bodega]');
        const requiereBodega = [...formulario.querySelectorAll('[data-compra-producto]')].some((campo) =>
            campo.value && campo.selectedOptions[0]?.dataset.tipoProducto === 'producto');
        bodega.value = requiereBodega ? bodega.dataset.bodegaPrincipal : 'No aplica';
        for (const linea of formulario.querySelectorAll('[data-comercial-linea]')) {
            const cantidad = unidades(linea.querySelector('[data-compra-campo="cantidad"]'), 1000);
            const precio = unidades(linea.querySelector('[data-compra-campo="precio"]'), 10000);
            const tasa = unidades(linea.querySelector('[data-compra-campo="tasa"]'), 100);
            const descuento = unidades(linea.querySelector('[data-compra-campo="descuento"]'), 100);
            const bruto = (cantidad * precio + 50000n) / 100000n;
            const base = descuento <= bruto ? bruto - descuento : 0n;
            const tributo = (base * tasa + 5000n) / 10000n;
            subtotal += base;
            impuesto += tributo;
            linea.querySelector('[data-compra-linea-total]').textContent = moneda.format(Number(base + tributo) / 100);
        }
        for (const [campo, centavos] of Object.entries({ subtotal, impuesto, total: subtotal + impuesto })) {
            formulario.querySelector('[data-compra-total="' + campo + '"]').textContent = moneda.format(Number(centavos) / 100);
        }
    }

    function actualizarIvaCompra(selector) {
        if (selector.form.elements.importacion_compra) return;
        const linea = selector.closest('[data-comercial-linea]');
        const entrada = linea.querySelector('[data-compra-campo="tasa"]');
        const aviso = linea.querySelector('[data-compra-iva-aviso]');
        const tasa = selector.selectedOptions[0]?.dataset.tasaCompra ?? '';
        const faltaIva = Boolean(selector.value) && tasa === '';
        entrada.value = tasa;
        aviso.hidden = !faltaIva;
        selector.setCustomValidity(faltaIva ? aviso.textContent.trim() : '');
    }

    async function vincularPersonaDocumento(selector, opcion, informar, seleccionar, datos = {}) {
        if (selector.disabled) return;
        const formulario = selector.form;
        const bloquearEnvio = evento => evento.preventDefault();
        formulario.addEventListener('submit', bloquearEnvio);
        selector.disabled = true;
        informar('Vinculando persona…');
        try {
            const respuesta = await fetch(selector.dataset.vincularPersona, {
                method: 'POST',
                headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-CSRF-TOKEN': formulario.elements._token.value },
                body: JSON.stringify({ persona: opcion.id.slice('persona:'.length), ...datos }),
            });
            const resultado = await respuesta.json();
            if (!respuesta.ok) {
                informar(Object.values(resultado.errors ?? {}).flat()[0] ?? resultado.message ?? 'No se pudo vincular la persona.');
                return;
            }
            informar();
            seleccionar(resultado.data);
        } catch {
            informar('No se pudo confirmar el registro. Vuelve a seleccionar la persona.');
        } finally {
            selector.disabled = false;
            formulario.removeEventListener('submit', bloquearEnvio);
        }
    }

    function prepararProveedorCompra(formulario) {
        const selector = formulario.querySelector('[data-compra-proveedor]');
        if (!selector || !window.jQuery?.fn.select2) return;
        const campo = window.jQuery(selector);
        const alta = formulario.querySelector('[data-compra-proveedor-alta]');
        const editar = formulario.querySelector('[data-compra-proveedor-editar]');
        const aviso = formulario.querySelector('[data-compra-proveedor-aviso]');
        const contacto = formulario.querySelector('[data-compra-proveedor-contacto]');
        const pendiente = document.querySelector('[data-compra-proveedor-pendiente]');

        function informar(mensaje = '') {
            aviso.textContent = mensaje;
            aviso.hidden = !mensaje;
        }

        function activarEdicion() {
            if (!editar) return;
            editar.classList.toggle('d-none', !selector.value);
            if (selector.value) editar.href = editar.dataset.url.replace('__proveedor__', selector.value);
        }

        function abrir(enlace, url) {
            const original = enlace.href;
            enlace.href = url;
            enlace.click();
            enlace.href = original;
        }

        campo.on('change', activarEdicion);
        campo.on('select2:selecting', (evento) => {
            const opcion = evento.params.args.data;
            informar();
            if (opcion.origen === 'persona' && selector.dataset.vincularPersona) {
                evento.preventDefault();
                campo.select2('close');
                vincularPersonaDocumento(selector, opcion, informar, seleccionarProveedor, {
                    importacion_compra: formulario.elements.importacion_compra?.value ?? null,
                });
            } else if (opcion.origen === 'nuevo' && alta) {
                evento.preventDefault();
                campo.select2('close');
                const url = new URL(alta.href);
                if (!contacto) {
                    const termino = opcion.termino;
                    if (/^\d{3,30}$/.test(termino)) {
                        url.searchParams.set('identificacion', termino);
                        if (termino.length === 13) url.searchParams.set('tipo_identificacion', 'ruc');
                    } else {
                        url.searchParams.set('nombres', termino);
                    }
                }
                abrir(alta, url);
            } else if (opcion.activo === false && editar) {
                evento.preventDefault();
                campo.select2('close');
                abrir(editar, editar.dataset.url.replace('__proveedor__', opcion.id));
            }
        });

        function seleccionarProveedor(proveedor) {
            if (!proveedor?.id) return;
            const { id, identificacion, tipo_identificacion, nombre, activo } = proveedor;
            const existente = [...selector.options].find(opcion => opcion.value === String(id));
            if (!activo || (contacto && (tipo_identificacion !== 'ruc' || identificacion !== contacto.dataset.ruc))) {
                if (existente) {
                    existente.remove();
                    campo.trigger('change');
                    if (contacto) contacto.replaceChildren();
                    if (pendiente) pendiente.hidden = false;
                }
                informar(activo ? 'Selecciona al proveedor con el RUC del comprobante importado.' : 'El proveedor está inactivo. Actívalo para usarlo en esta compra.');
                return;
            }
            existente?.remove();
            selector.add(new Option(identificacion + ' · ' + nombre, id, true, true));
            campo.trigger('change');
            informar();
            if (pendiente) pendiente.hidden = true;
            if (contacto) {
                const datos = [proveedor.direccion, proveedor.email, [proveedor.telefono, proveedor.celular].filter(Boolean).join(' · ')];
                contacto.replaceChildren(...datos.filter(Boolean).map(valor => {
                    const linea = document.createElement('div');
                    linea.textContent = valor;
                    return linea;
                }));
            }
        }

        document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-saved', ({ detail }) => seleccionarProveedor(detail.data));
    }

    function prepararAltaProducto() {
        const dialogo = document.querySelector('[data-compra-producto-dialogo]');
        if (!dialogo) return;

        const formulario = dialogo.querySelector('form');
        const guardar = formulario.querySelector('button[type="submit"]');
        const error = formulario.querySelector('[data-compra-producto-error]');
        let producto;

        document.querySelector('[data-compra]').addEventListener('click', (evento) => {
            const boton = evento.target.closest('[data-compra-crear-producto]');
            if (!boton) return;

            const linea = boton.closest('[data-comercial-linea]');
            producto = linea.querySelector('select');
            formulario.reset();
            formulario.elements.codigo.value = boton.dataset.codigo;
            formulario.elements.nombre.value = linea.querySelector('input[name$="[descripcion]"]').value.slice(0, 160);
            formulario.elements.costo_unitario_referencia.value = linea.querySelector('[data-compra-campo="precio"]').value;
            formulario.elements.iva_codigo.value = boton.dataset.iva;
            window.jQuery?.(formulario.elements.iva_codigo).trigger('change.select2');
            error.hidden = true;
            dialogo.showModal();
            formulario.elements.codigo.focus();
        });

        dialogo.querySelectorAll('[data-compra-cerrar-producto]').forEach((boton) => {
            boton.addEventListener('click', () => {
                if (!guardar.disabled) dialogo.close();
            });
        });
        dialogo.addEventListener('cancel', (evento) => {
            if (guardar.disabled) evento.preventDefault();
        });

        formulario.addEventListener('submit', async (evento) => {
            evento.preventDefault();
            if (guardar.disabled) return;
            guardar.disabled = true;
            error.hidden = true;

            try {
                const respuesta = await fetch(formulario.action, {
                    method: 'POST',
                    headers: { Accept: 'application/json' },
                    body: new FormData(formulario),
                });
                const datos = await respuesta.json();
                if (!respuesta.ok || !datos.data?.id) {
                    throw new Error(Object.values(datos.errors ?? {}).flat().join(' ') || datos.message);
                }

                const creado = datos.data;
                const opcion = new Option(creado.codigo + ' · ' + creado.nombre, creado.id, true, true);
                opcion.dataset.tipoProducto = creado.tipo_producto;
                producto.add(opcion);
                producto.dispatchEvent(new Event('change', { bubbles: true }));
                dialogo.close();
            } catch (fallo) {
                error.textContent = fallo instanceof SyntaxError || fallo instanceof TypeError
                    ? 'No se pudo guardar el producto. Revisa la conexión e inténtalo nuevamente.'
                    : fallo.message || 'No se pudo guardar el producto.';
                error.hidden = false;
            } finally {
                guardar.disabled = false;
            }
        });
    }

    function actualizarFactura(formulario) {
        if (!formulario?.matches('[data-factura]')) return;
        const totales = { bruto: 0n, descuento: 0n, base: 0n, iva: 0n, propina: 0n, total: 0n };
        for (const linea of formulario.querySelectorAll('[data-comercial-linea]')) {
            const valor = (campo, escala) => {
                const entrada = linea.querySelector('[data-factura-campo="' + campo + '"]');
                return unidades(entrada, escala);
            };
            const bruto = (valor('cantidad', 1000) * valor('precio', 10000) + 50000n) / 100000n;
            const rebaja = valor('descuento', 100);
            const descuento = rebaja > bruto ? bruto : rebaja;
            const base = bruto - descuento;
            const tasa = BigInt(linea.querySelector('[data-factura-iva]').selectedOptions[0]?.dataset.tasa || 0);
            const iva = (base * tasa + 50n) / 100n;
            totales.bruto += bruto;
            totales.descuento += descuento;
            totales.base += base;
            totales.iva += iva;
            totales.total += base + iva;
            linea.querySelector('[data-factura-linea-total]').textContent = moneda.format(Number(base + iva) / 100);
        }
        if (formulario.querySelector('#factura-propina').checked) {
            totales.propina = (totales.base + 5n) / 10n;
            totales.total += totales.propina;
        }
        for (const [campo, centavos] of Object.entries(totales)) {
            formulario.querySelector('[data-factura-total="' + campo + '"]').textContent = moneda.format(Number(centavos) / 100);
        }
    }

    function actualizarProducto(linea) {
        const producto = linea.querySelector('[data-factura-producto]');
        const opcion = producto.selectedOptions[0]?.dataset;
        const fisico = producto.value && opcion?.tipoProducto === 'producto';
        const bodega = linea.querySelector('[data-factura-bodega]');
        const iva = linea.querySelector('[data-factura-iva]');
        const origenIva = linea.querySelector('[data-factura-iva-origen]');
        bodega.closest('[data-factura-bodega-bloque]').hidden = !fisico;
        bodega.required = Boolean(fisico);
        bodega.disabled = !fisico;
        if (!fisico) bodega.value = '';
        iva.disabled = Boolean(producto.value);
        iva.required = !producto.value;
        origenIva.hidden = !producto.value;
        if (producto.value) {
            iva.value = opcion?.ivaCodigo ?? '';
            origenIva.textContent = iva.value === '' ? 'Configura el IVA en la ficha.' : 'IVA de la ficha';
        }
    }

    function actualizarRecurrencia(formulario) {
        const frecuencia = formulario.querySelector('[data-factura-frecuencia]');
        if (!frecuencia) return;
        const bloque = formulario.querySelector('[data-factura-programacion]');
        bloque.hidden = !frecuencia.value;
        bloque.querySelector('input').required = !bloque.hidden;
        bloque.querySelector('input').disabled = bloque.hidden;
    }

    function prepararContactoFactura(formulario) {
        const cliente = formulario.querySelector('[data-factura-cliente]');
        const bloque = formulario.querySelector('[data-factura-contacto]');
        const campos = [...bloque.querySelectorAll('[data-contacto-campo]')];
        const guardar = bloque.querySelector('[data-contacto-guardar]');
        const estado = bloque.querySelector('[data-contacto-estado]');
        let solicitud;
        let guardando = false;

        const hayCambios = () => campos.some(campo => campo.value !== campo.defaultValue);
        const url = () => cliente.dataset.contactoUrl.replace('__CLIENTE__', encodeURIComponent(cliente.value));

        cliente.onchange = async () => {
            solicitud?.abort();
            bloque.hidden = !cliente.value;
            if (guardar) guardar.disabled = true;
            for (const campo of campos) {
                campo.value = campo.defaultValue = '';
                campo.disabled = true;
            }
            if (!cliente.value) return;

            const actual = new AbortController();
            solicitud = actual;
            estado.textContent = 'Cargando datos del cliente…';
            try {
                const respuesta = await fetch(url(), { headers: { Accept: 'application/json' }, signal: actual.signal });
                if (!respuesta.ok) throw new Error();
                const datos = await respuesta.json();
                if (actual.signal.aborted) return;
                for (const campo of campos) {
                    campo.value = campo.defaultValue = datos[campo.dataset.contactoCampo] ?? '';
                    campo.disabled = false;
                }
                estado.textContent = '';
            } catch {
                if (!actual.signal.aborted) estado.textContent = 'No se pudieron cargar los datos. Vuelve a seleccionar el cliente.';
            }
        };

        if (!guardar) return;
        bloque.addEventListener('input', () => { guardar.disabled = guardando || !hayCambios(); });
        guardar.addEventListener('click', async () => {
            if (!cliente.value || !hayCambios() || guardando || !campos.every(campo => campo.reportValidity())) return;
            guardando = true;
            guardar.disabled = true;
            estado.textContent = 'Guardando datos…';
            const contactoUrl = url();
            const carga = solicitud;
            const datos = Object.fromEntries(campos.map(campo => [campo.dataset.contactoCampo, campo.value.trim() || null]));
            try {
                const respuesta = await fetch(contactoUrl, {
                    method: 'PATCH',
                    headers: {
                        Accept: 'application/json',
                        'Content-Type': 'application/json',
                        'X-CSRF-TOKEN': formulario.elements._token.value,
                    },
                    body: JSON.stringify(datos),
                });
                const resultado = await respuesta.json();
                if (bloque.hidden || carga !== solicitud) return;
                if (!respuesta.ok) {
                    estado.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? 'No se pudieron actualizar los datos del cliente.';
                    return;
                }
                for (const campo of campos) {
                    const valorGuardado = datos[campo.dataset.contactoCampo] ?? '';
                    if (campo.value.trim() === valorGuardado) campo.value = valorGuardado;
                    campo.defaultValue = valorGuardado;
                }
                estado.textContent = resultado.message;
            } catch {
                if (!bloque.hidden && carga === solicitud) estado.textContent = 'No se pudieron actualizar los datos. Intenta de nuevo.';
            } finally {
                guardando = false;
                guardar.disabled = !hayCambios();
            }
        });
        formulario.addEventListener('submit', (evento) => {
            if (!guardando && !hayCambios()) return;
            evento.preventDefault();
            estado.textContent = guardando ? 'Espera a que se guarden los datos.' : 'Pulsa Actualizar datos del cliente antes de registrar la factura.';
            guardar.focus();
        });
    }

    function prepararAltaClienteFactura(formulario) {
        const bloque = formulario.querySelector('[data-factura-alta-cliente]');
        if (!bloque || !window.jQuery?.fn.select2) return;

        const cliente = formulario.querySelector('[data-factura-cliente]');
        const selector = window.jQuery(cliente);
        const aviso = formulario.querySelector('[data-factura-vincular-aviso]');
        const guardar = bloque.querySelector('[data-alta-cliente-guardar]');
        const cancelar = bloque.querySelector('[data-alta-cliente-cancelar]');
        const estado = bloque.querySelector('[data-alta-cliente-estado]');
        const campos = Object.fromEntries([...bloque.querySelectorAll('[data-alta-cliente-campo]')]
            .map(campo => [campo.dataset.altaClienteCampo, campo]));
        let guardando = false;

        function cerrar() {
            bloque.hidden = bloque.disabled = true;
        }

        function informar(mensaje = '') {
            aviso.textContent = mensaje;
            aviso.hidden = !mensaje;
        }

        function seleccionarCliente({ id, identificacion, nombre }) {
            const opcion = [...cliente.options].find(item => item.value === String(id))
                ?? cliente.appendChild(new Option(identificacion + ' · ' + nombre, id));
            opcion.selected = true;
            cerrar();
            cliente.dispatchEvent(new Event('change', { bubbles: true }));
        }

        function abrirAlta(opcion) {
            const termino = opcion.termino ?? '';
            const numerico = /^\d+$/.test(termino);
            const esDocumento = /^[a-z0-9][a-z0-9-]*$/i.test(termino) && /\d/.test(termino);
            bloque.hidden = bloque.disabled = false;
            estado.textContent = '';
            Object.values(campos).forEach(campo => { campo.value = ''; });
            campos.tipo_identificacion.value = numerico && termino.length === 13 ? 'ruc' : (esDocumento && !numerico ? 'pasaporte' : 'cedula');
            campos.identificacion.value = esDocumento ? termino : '';
            campos.nombres.value = esDocumento ? '' : termino;
            (esDocumento ? campos.nombres : campos.identificacion).focus();
        }

        cancelar.addEventListener('click', () => {
            cerrar();
            selector.select2('open');
        });
        selector.on('select2:selecting', (evento) => {
            if (guardando) {
                evento.preventDefault();
                return;
            }
            const opcion = evento.params.args.data;
            informar();
            if (!opcion.origen) return;
            evento.preventDefault();
            selector.select2('close');
            if (opcion.origen === 'persona') {
                cerrar();
                vincularPersonaDocumento(cliente, opcion, informar, seleccionarCliente);
            } else {
                abrirAlta(opcion);
            }
        }).on('select2:select', cerrar);

        guardar.addEventListener('click', async () => {
            if (guardando || !Object.values(campos).every(campo => campo.reportValidity())) return;
            const datos = Object.fromEntries(Object.entries(campos).map(([nombre, campo]) => [nombre, campo.value.trim() || null]));
            guardando = guardar.disabled = cancelar.disabled = true;
            estado.textContent = 'Guardando cliente.';
            try {
                const respuesta = await fetch(bloque.dataset.facturaAltaCliente, {
                    method: 'POST',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-CSRF-TOKEN': formulario.elements._token.value },
                    body: JSON.stringify(datos),
                });
                const resultado = await respuesta.json();
                if (!respuesta.ok) {
                    estado.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? resultado.message ?? 'No se pudo guardar el cliente.';
                    return;
                }
                seleccionarCliente(resultado.data);
            } catch {
                estado.textContent = 'No se pudo guardar el cliente. Intenta de nuevo.';
            } finally {
                guardando = guardar.disabled = cancelar.disabled = false;
            }
        });
        formulario.addEventListener('submit', (evento) => {
            if (bloque.hidden) return;
            evento.preventDefault();
            estado.textContent = 'Guarda el cliente o cancela su registro antes de facturar.';
        });
    }

    for (const formulario of document.querySelectorAll('[data-factura]')) {
        formulario.querySelectorAll('[data-comercial-linea]').forEach(actualizarProducto);
        actualizarFactura(formulario);
        actualizarRecurrencia(formulario);
        prepararContactoFactura(formulario);
        formulario.addEventListener('input', () => actualizarFactura(formulario));
        formulario.addEventListener('change', (event) => {
            if (event.target.matches('[data-factura-producto]')) {
                actualizarProducto(event.target.closest('[data-comercial-linea]'));
            }
            actualizarFactura(formulario);
            actualizarRecurrencia(formulario);
        });
    }

    for (const formulario of document.querySelectorAll('[data-compra]')) {
        formulario.querySelectorAll('[data-compra-producto]').forEach(selector => actualizarIvaCompra(selector));
        actualizarCompra(formulario);
        formulario.addEventListener('input', () => actualizarCompra(formulario));
        formulario.addEventListener('change', () => actualizarCompra(formulario));
    }
    prepararAltaProducto();

    document.addEventListener('DOMContentLoaded', () => {
        document.querySelectorAll('[data-compra]').forEach(prepararProveedorCompra);
        document.querySelectorAll('[data-factura]').forEach(prepararAltaClienteFactura);
        window.jQuery?.(document)
            .on('select2:select select2:clear', '[data-retencion-origen]', function (evento) {
                const origen = evento.type === 'select2:select' ? evento.params.data : null;
                this.form.dataset.baseRenta = origen?.base_renta ?? '';
                this.form.dataset.baseIva = origen?.base_iva ?? '';
                this.form.querySelector('[data-retencion-bases]').hidden = !origen;
                if (origen) {
                    this.form.querySelector('[data-retencion-base-renta]').textContent = 'USD ' + origen.base_renta;
                    this.form.querySelector('[data-retencion-base-iva]').textContent = 'USD ' + origen.base_iva;
                }
                this.form.querySelectorAll('[data-comercial-linea]').forEach(sugerirBaseRetencion);
                actualizarRetencion(this.form);
            })
            .on('change', '[data-retencion-tipo]', function () {
                sugerirBaseRetencion(this.closest('[data-comercial-linea]'));
                actualizarRetencion(this.form);
            });
        window.jQuery?.('[data-compra]')
            .on('select2:select', '[data-compra-producto]', function (evento) {
                this.selectedOptions[0].dataset.tipoProducto = evento.params.data.tipo_producto;
                this.selectedOptions[0].dataset.tasaCompra = evento.params.data.tasa_compra ?? '';
                actualizarIvaCompra(this);
                actualizarCompra(this.form);
            })
            .on('select2:clear', '[data-compra-producto]', function () {
                queueMicrotask(() => {
                    actualizarIvaCompra(this);
                    actualizarCompra(this.form);
                });
            });
        window.jQuery?.('[data-factura]')
            .on('select2:select', '[data-factura-producto]', function (event) {
                const linea = this.closest('[data-comercial-linea]');
                const producto = event.params.data;
                this.selectedOptions[0].dataset.tipoProducto = producto.tipo_producto;
                this.selectedOptions[0].dataset.ivaCodigo = producto.iva_codigo ?? '';
                if (producto.precio != null) linea.querySelector('[data-factura-campo="precio"]').value = producto.precio;
                actualizarProducto(linea);
                actualizarFactura(this.closest('[data-factura]'));
            })
            .on('select2:clear', '[data-factura-producto]', function () {
                const linea = this.closest('[data-comercial-linea]');
                linea.querySelector('[data-factura-iva]').value = '';
                actualizarProducto(linea);
                actualizarFactura(this.closest('[data-factura]'));
            });
    });

    document.addEventListener('click', (event) => {
        const boton = event.target.closest('[data-factura-adicional-agregar], [data-factura-adicional-quitar]');
        const formulario = boton?.closest('[data-factura]');
        if (!formulario) return;

        const contenedor = formulario.querySelector('[data-factura-adicionales]');
        const agregar = formulario.querySelector('[data-factura-adicional-agregar]');
        if (boton === agregar) {
            if (contenedor.children.length >= 5) return;
            contenedor.append(formulario.querySelector('[data-factura-adicional-plantilla]').content.cloneNode(true));
            contenedor.lastElementChild.querySelector('input').focus();
        } else {
            boton.closest('[data-factura-adicional]').remove();
            agregar.disabled = false;
            agregar.focus();
        }
        [...contenedor.children].forEach((fila, indice) => {
            for (const entrada of fila.querySelectorAll('input')) {
                entrada.name = entrada.name.replace(/^informacion_adicional\[[^\]]+\]/, 'informacion_adicional[' + indice + ']');
            }
        });
        agregar.disabled = contenedor.children.length >= 5;
    });

    document.addEventListener('click', (event) => {
        const boton = event.target.closest('[data-comercial-agregar], [data-comercial-quitar]');
        const formulario = boton?.closest('[data-comercial-documento]');
        if (!formulario) return;

        const contenedor = formulario.querySelector('[data-comercial-lineas]');
        if (boton.hasAttribute('data-comercial-agregar')) {
            if (contenedor.children.length >= 100) return;

            const plantilla = formulario.querySelector('[data-comercial-plantilla]');
            const indice = Number(formulario.dataset.siguienteLinea ?? contenedor.children.length);
            formulario.dataset.siguienteLinea = String(indice + 1);
            const linea = plantilla.content.cloneNode(true);
            for (const campo of linea.querySelectorAll('[id], [for], [name]')) {
                for (const atributo of ['id', 'for', 'name']) {
                    const valor = campo.getAttribute(atributo);
                    if (valor) campo.setAttribute(atributo, valor.replace('__INDICE__', indice));
                }
            }
            const nuevaLinea = linea.firstElementChild;
            if (formulario.matches('[data-compra], [data-factura]')) {
                contenedor.prepend(linea);
                if (formulario.matches('[data-factura]')) actualizarProducto(nuevaLinea);
                const producto = nuevaLinea.querySelector('[data-compra-producto], [data-factura-producto]');
                requestAnimationFrame(() => {
                    if (!producto.isConnected) return;
                    const selector = window.jQuery?.(producto);
                    if (selector?.data('select2')) selector.select2('open');
                    else producto.focus();
                });
            } else {
                contenedor.append(linea);
                if (formulario.matches('[data-formulario-retencion]')) sugerirBaseRetencion(nuevaLinea);
                nuevaLinea.querySelector('input')?.focus();
            }
        } else {
            if (contenedor.children.length <= Number(formulario.dataset.minLineas ?? 1)) return;

            formulario.dataset.siguienteLinea ??= String(contenedor.children.length);
            boton.closest('[data-comercial-linea]').remove();
            formulario.querySelector('[data-comercial-agregar]').focus();
        }

        Array.from(contenedor.children).forEach((linea, indice) => {
            for (const campo of linea.querySelectorAll('[name]')) {
                campo.name = campo.name.replace(/^lineas\[\d+\]/, 'lineas[' + indice + ']');
            }
        });
        actualizarFactura(formulario);
        actualizarCompra(formulario);
        actualizarResumenCompras(formulario);
        if (formulario.matches('[data-formulario-retencion]')) actualizarRetencion(formulario);
    });
})();
(() => {
    const selector = '[data-trazabilidad-diagrama]';
    const enlaceSelector = '[data-traza-enlace]';
    const claseActiva = 'trazabilidad-diagrama__resaltado';
    const estadoDiagramas = new WeakMap();
    const svg = 'http://www.w3.org/2000/svg';

    function destino(diagrama, enlace) {
        return enlace && diagrama.querySelector('#' + CSS.escape(enlace.hash.slice(1)));
    }

    function trazar(diagrama) {
        const lienzo = diagrama.querySelector('.trazabilidad-diagrama__lienzo');
        const conexiones = lienzo.querySelector('.trazabilidad-diagrama__conexiones > g');
        const origen = lienzo.querySelector('.trazabilidad-diagrama__nodo--origen').getBoundingClientRect();
        const contabilidad = lienzo.querySelector(':scope > .trazabilidad-diagrama__contabilidad');
        const marco = conexiones.ownerSVGElement.getBoundingClientRect();
        const ramas = lienzo.querySelectorAll(':scope > .trazabilidad-diagrama__rama, :scope > .trazabilidad-diagrama__relaciones');
        const estado = estadoDiagramas.get(diagrama);
        estado.lineas.clear();
        const largoPunta = 12;
        const anchoPunta = 7;
        const margenPunta = 2;

        const lineas = Array.from(ramas, (rama) => {
            const llegada = rama.getBoundingClientRect();
            const esDirectorio = rama.classList.contains('trazabilidad-diagrama__relaciones');
            const salida = esDirectorio && contabilidad ? contabilidad.getBoundingClientRect() : origen;
            const izquierda = llegada.right < salida.left;
            const lateral = izquierda || llegada.left > salida.right;
            const grupo = document.createElementNS(svg, 'g');
            const linea = document.createElementNS(svg, 'path');
            const punta = document.createElementNS(svg, 'path');
            let camino;
            let flecha;

            if (lateral) {
                const sentido = izquierda ? -1 : 1;
                const x = (izquierda ? salida.left : salida.right) - marco.left;
                const finX = (izquierda ? llegada.right : llegada.left) - marco.left - sentido * margenPunta;
                const baseX = finX - sentido * largoPunta;
                const cabecera = rama.querySelector(':scope > h3')?.getBoundingClientRect() ?? llegada;
                const finY = cabecera.top + cabecera.height / 2 - marco.top;
                const mitadOrigen = salida.top + salida.height / 2 - marco.top;
                const y = mitadOrigen + Math.max(-38, Math.min(38, (finY - mitadOrigen) * .24));
                const giroX = (x + baseX) / 2;
                const radio = Math.min(9, Math.abs(baseX - x) / 2, Math.abs(finY - y) / 2);
                const radioX = sentido * radio;
                const radioY = Math.sign(finY - y) * radio;
                camino = `M ${x} ${y} H ${giroX - radioX} Q ${giroX} ${y} ${giroX} ${y + radioY}
                    V ${finY - radioY} Q ${giroX} ${finY} ${giroX + radioX} ${finY} H ${baseX + sentido}`;
                flecha = `M ${finX} ${finY} L ${baseX} ${finY - anchoPunta} V ${finY + anchoPunta} Z`;
            } else {
                const y = salida.bottom - marco.top;
                const finY = llegada.top - marco.top - margenPunta;
                const baseY = finY - largoPunta;
                if (baseY <= y) return null;
                const x = salida.left + salida.width / 2 - marco.left;
                const finX = Math.max(llegada.left + 10, Math.min(llegada.right - 10, x + marco.left)) - marco.left;
                const mitad = (y + baseY) / 2;
                camino = `M ${x} ${y} C ${x} ${mitad}, ${finX} ${mitad}, ${finX} ${baseY + 1}`;
                flecha = `M ${finX} ${finY} L ${finX - anchoPunta} ${baseY} H ${finX + anchoPunta} Z`;
            }

            linea.setAttribute('d', camino);
            punta.setAttribute('d', flecha);
            grupo.classList.add('trazabilidad-diagrama__conexion');
            grupo.append(linea, punta);
            estado.lineas.set(rama, grupo);
            return grupo;
        });
        conexiones.replaceChildren(...lineas.filter(Boolean));
        resaltar(diagrama);
    }

    function resaltar(diagrama) {
        const estado = estadoDiagramas.get(diagrama);
        if (!estado) return;

        estado.resaltados.forEach((elemento) => elemento.classList.remove(claseActiva));
        const enlace = estado.cursor || estado.teclado;
        const ficha = destino(diagrama, enlace);
        const rama = ficha?.closest('.trazabilidad-diagrama__lienzo > .trazabilidad-diagrama__rama');
        estado.resaltados = [enlace, ficha, rama, estado.lineas.get(rama)].filter(Boolean);
        estado.resaltados.forEach((elemento) => elemento.classList.add(claseActiva));
    }

    const observar = new ResizeObserver((entradas) => {
        const diagramas = new Set();
        for (const { target } of entradas) {
            const diagrama = target.closest(selector);
            if (diagrama?.open && diagrama.isConnected) diagramas.add(diagrama);
            else observar.unobserve(target);
        }
        diagramas.forEach(trazar);
    });

    function abrir(diagrama) {
        if (!estadoDiagramas.has(diagrama)) {
            estadoDiagramas.set(diagrama, { lineas: new Map(), resaltados: [] });
            for (const enlace of diagrama.querySelectorAll('[data-traza-paso]')) {
                const ficha = destino(diagrama, enlace);
                if (ficha && !ficha.dataset.trazaOrden) ficha.dataset.trazaOrden = enlace.dataset.trazaPaso;
            }
        }
        diagrama.querySelectorAll('.trazabilidad-diagrama__lienzo, .trazabilidad-diagrama__lienzo > .trazabilidad-diagrama__rama, .trazabilidad-diagrama__nodo--origen').forEach((elemento) => observar.observe(elemento));
    }

    document.addEventListener('toggle', ({ target }) => {
        if (target.matches?.(selector) && target.open) abrir(target);
    }, true);
    document.querySelectorAll(selector + '[open]').forEach(abrir);
    document.addEventListener('aitrol:form-ready', ({ target }) => {
        target.querySelectorAll(selector + '[open]').forEach(abrir);
    });

    for (const [evento, campo, salir] of [
        ['pointerover', 'cursor', false], ['pointerout', 'cursor', true],
        ['focusin', 'teclado', false], ['focusout', 'teclado', true],
    ]) {
        document.addEventListener(evento, (interaccion) => {
            const enlace = interaccion.target.closest?.(enlaceSelector);
            const diagrama = enlace?.closest(selector);
            const estado = estadoDiagramas.get(diagrama);
            if (!estado || enlace.contains(interaccion.relatedTarget)) return;
            estado[campo] = salir ? null : enlace;
            resaltar(diagrama);
        });
    }
})();

(() => {
    const moneda = new Intl.NumberFormat("es-EC", {style: "currency", currency: "USD"});
    const inicializados = new WeakSet();

    function preparar(formulario) {
        if (inicializados.has(formulario)) return;
        inicializados.add(formulario);
        const lista = formulario.querySelector("[data-orden-lineas]");
        const plantilla = formulario.querySelector("[data-orden-plantilla]");
        const agregar = formulario.querySelector("[data-orden-agregar]");
        const error = formulario.querySelector("[data-orden-error]");
        const totales = Object.fromEntries([...formulario.querySelectorAll("[data-orden-total]")].map(campo => [campo.dataset.ordenTotal, campo]));
        const presupuesto = formulario.querySelector("[data-orden-presupuesto]");
        const mostrar = centavos => moneda.format(Number(centavos) / 100);

        function filas() { return [...lista.querySelectorAll("[data-orden-linea]")]; }

        function recalcular() {
            let base = 0n;
            let iva = 0n;
            for (const fila of filas()) {
                const leer = (campo, escala) => {
                    const dato = fila.querySelector('[data-orden-campo="' + campo + '"]');
                    const entero = Math.round((dato?.valueAsNumber ?? 0) * escala);
                    return Number.isSafeInteger(entero) && entero > 0 ? BigInt(entero) : 0n;
                };
                const bruto = (leer("cantidad", 1000) * leer("precio", 10000) + 50000n) / 100000n;
                const descuento = leer("descuento", 100);
                const neto = bruto > descuento ? bruto - descuento : 0n;
                base += neto;
                const impuesto = (neto * leer("tasa", 100) + 5000n) / 10000n;
                iva += impuesto;
                fila.querySelector("[data-orden-linea-total]").textContent = mostrar(neto + impuesto);
            }
            const total = base + iva;
            totales.subtotal.textContent = mostrar(base);
            totales.impuesto.textContent = mostrar(iva);
            totales.total.textContent = mostrar(total);
            if (presupuesto) {
                const disponible = BigInt(presupuesto.dataset.ordenPresupuesto) - total;
                presupuesto.querySelector("[data-orden-disponible]").textContent = mostrar(disponible);
                formulario.querySelector("[data-orden-aviso-presupuesto]").hidden = disponible >= 0n;
            }
        }

        function actualizarHistorial(fila) {
            const boton = fila.querySelector("[data-orden-historial]");
            if (!boton) return;
            const producto = fila.querySelector('[data-orden-campo="id_producto"]').value;
            const resultados = fila.querySelector("[data-orden-historial-resultados]");
            boton.disabled = !producto;
            resultados.hidden = true;
            resultados.replaceChildren();
        }

        async function consultarHistorial(boton) {
            const fila = boton.closest("[data-orden-linea]");
            const selector = fila.querySelector('[data-orden-campo="id_producto"]');
            const producto = selector.value;
            const resultados = fila.querySelector("[data-orden-historial-resultados]");
            if (!producto || boton.disabled) return;
            boton.disabled = true;
            resultados.hidden = false;
            resultados.textContent = "Consultando referencias de compra…";
            try {
                const respuesta = await fetch(`/compras/ordenes-compra/historial-precios/${encodeURIComponent(producto)}`, {headers: {Accept: "application/json"}});
                if (!respuesta.ok) throw new Error("No se pudo consultar el historial.");
                const {data} = await respuesta.json();
                if (!fila.isConnected || selector.value !== producto) return;
                resultados.replaceChildren();
                if (!Array.isArray(data) || data.length === 0) {
                    resultados.textContent = "Sin compras vigentes de este producto en la sucursal.";
                    return;
                }
                const titulo = document.createElement("p");
                titulo.className = "small fw-semibold mb-2";
                titulo.textContent = "Últimas referencias por proveedor · Precio unitario sin IVA";
                resultados.append(titulo);
                const lista = document.createElement("div");
                lista.className = "list-group";
                for (const referencia of data) {
                    const item = document.createElement("div");
                    item.className = "list-group-item d-flex flex-wrap justify-content-between align-items-center gap-2";
                    const detalle = document.createElement("div");
                    const proveedor = document.createElement("strong");
                    proveedor.className = "d-block";
                    proveedor.textContent = referencia.proveedor;
                    const fuente = document.createElement("small");
                    fuente.className = "text-body-secondary";
                    fuente.textContent = `${referencia.fecha} · ${referencia.numero} · USD ${referencia.precio}`;
                    detalle.append(proveedor, fuente);
                    const usar = document.createElement("button");
                    usar.type = "button";
                    usar.className = "btn btn-sm btn-outline-primary";
                    usar.textContent = "Usar precio";
                    usar.addEventListener("click", () => {
                        if (selector.value !== producto) return;
                        fila.querySelector('[data-orden-campo="precio"]').value = referencia.precio;
                        recalcular();
                    });
                    item.append(detalle, usar);
                    lista.append(item);
                }
                resultados.append(lista);
            } catch {
                if (fila.isConnected && selector.value === producto) resultados.textContent = "No se pudo consultar el historial de precios.";
            } finally {
                if (fila.isConnected) boton.disabled = !selector.value;
            }
        }

        function actualizarFilas() {
            const actuales = filas();
            for (const fila of actuales) fila.querySelector("[data-orden-quitar]").disabled = actuales.length === 1;
            agregar.disabled = actuales.length >= 100;
            recalcular();
        }

        actualizarFilas();
        formulario.addEventListener("input", recalcular);
        // Select2 emite eventos jQuery para los cambios de producto.
        if (window.jQuery) {
            window.jQuery(formulario).on("change.ordenHistorial", '[data-orden-campo="id_producto"]', function () {
                actualizarHistorial(this.closest("[data-orden-linea]"));
            });
        } else {
            formulario.addEventListener("change", evento => {
                if (evento.target.matches('[data-orden-campo="id_producto"]')) actualizarHistorial(evento.target.closest("[data-orden-linea]"));
            });
        }
        agregar.addEventListener("click", () => {
            const nueva = plantilla.content.cloneNode(true);
            lista.append(nueva);
            const fila = filas().at(-1);
            actualizarFilas();
            fila.querySelector('input[data-orden-campo="descripcion"]').focus();
        });
        lista.addEventListener("click", evento => {
            const historial = evento.target.closest("[data-orden-historial]");
            if (historial) { consultarHistorial(historial); return; }
            const quitar = evento.target.closest("[data-orden-quitar]");
            if (!quitar || filas().length === 1) return;
            const fila = quitar.closest("[data-orden-linea]");
            const selector = fila.querySelector(".select2-hidden-accessible");
            if (selector) window.jQuery(selector).select2("destroy");
            fila.remove();
            actualizarFilas();
            agregar.focus();
        });

        formulario.addEventListener("submit", async evento => {
            evento.preventDefault();
            const boton = formulario.querySelector('button[type="submit"]');
            if (boton.disabled) return;
            error.hidden = true;
            const datos = Object.fromEntries(new FormData(formulario));
            datos.lineas = filas().map(fila => Object.fromEntries([...fila.querySelectorAll("[data-orden-campo]")]
                .map(campo => [campo.dataset.ordenCampo, campo.value])));
            boton.disabled = true;
            try {
                const respuesta = await fetch(formulario.action, {
                    method: "POST", headers: {Accept: "application/json", "Content-Type": "application/json"},
                    body: JSON.stringify(datos),
                });
                const resultado = await respuesta.json().catch(() => ({}));
                if (!respuesta.ok || !resultado.data?.url) {
                    error.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? resultado.message ?? "No se pudo guardar el documento.";
                    error.hidden = false;
                    return;
                }
                window.location.assign(resultado.data.url);
            } catch {
                error.textContent = "No se pudo confirmar el guardado. Consulta el listado antes de repetirlo.";
                error.hidden = false;
            } finally {
                boton.disabled = false;
            }
        });
    }

    document.querySelectorAll("[data-orden-compra]").forEach(preparar);
    document.addEventListener("aitrol:form-ready", ({target}) => {
        if (target.matches("[data-orden-compra]")) preparar(target);
    });
})();
