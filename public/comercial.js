(() => {
    'use strict';

    const moneda = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });

    function unidades(entrada, escala) {
        const valor = Math.round(entrada.valueAsNumber * escala);
        return Number.isSafeInteger(valor) && valor > 0 ? BigInt(valor) : 0n;
    }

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
            if (opcion.origen && alta) {
                evento.preventDefault();
                campo.select2('close');
                const url = new URL(alta.href);
                if (opcion.origen === 'persona') {
                    url.search = new URLSearchParams({ identificacion: opcion.identificacion, tipo_identificacion: opcion.tipo_identificacion });
                } else if (!contacto) {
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

        document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-saved', ({ detail }) => {
            const proveedor = detail.data;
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
        });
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
        if (!bloque) return;

        const cliente = formulario.querySelector('[data-factura-cliente]');
        const abrirAlta = formulario.querySelector('[data-factura-registrar-cliente]');
        const titulo = bloque.querySelector('[data-alta-cliente-titulo]');
        const guardar = bloque.querySelector('[data-alta-cliente-guardar]');
        const cancelar = bloque.querySelector('[data-alta-cliente-cancelar]');
        const estado = bloque.querySelector('[data-alta-cliente-estado]');
        const campos = Object.fromEntries([...bloque.querySelectorAll('[data-alta-cliente-campo]')]
            .map(campo => [campo.dataset.altaClienteCampo, campo]));
        let consulta;
        let persona;
        let guardando = false;

        function cerrar() {
            consulta?.abort();
            bloque.hidden = bloque.disabled = true;
            persona = null;
        }

        const enviar = (url, datos, signal) => fetch(url, {
            method: 'POST', signal,
            headers: {Accept: 'application/json', 'Content-Type': 'application/json', 'X-CSRF-TOKEN': formulario.elements._token.value},
            body: JSON.stringify(datos),
        });

        async function abrir(opcion = {}) {
            if (guardando) return;
            consulta?.abort();
            persona = opcion.origen === 'persona' ? opcion : null;
            const termino = opcion.termino ?? '';
            const numerico = /^\d+$/.test(termino);
            const esDocumento = /^[a-z0-9][a-z0-9-]*$/i.test(termino) && /\d/.test(termino);
            const tipo = numerico && termino.length === 13 ? 'ruc' : (esDocumento && !numerico ? 'pasaporte' : 'cedula');
            bloque.hidden = bloque.disabled = false;
            titulo.textContent = persona ? 'Registrar persona como cliente' : 'Registrar cliente';
            guardar.textContent = persona ? 'Vincular y seleccionar' : 'Guardar y seleccionar';
            guardar.disabled = Boolean(persona);
            estado.textContent = '';
            for (const [nombre, campo] of Object.entries(campos)) {
                campo.disabled = nombre === 'tipo_identificacion' && Boolean(persona);
                if (nombre !== 'tipo_identificacion') campo.readOnly = Boolean(persona);
                campo.value = '';
            }
            campos.tipo_identificacion.value = persona?.tipo_identificacion ?? tipo;
            campos.identificacion.value = persona?.identificacion ?? (esDocumento ? termino : '');
            campos.nombres.value = persona?.nombre ?? (esDocumento ? '' : termino);
            if (!persona) {
                (esDocumento ? campos.nombres : campos.identificacion).focus();
                return;
            }

            const actual = new AbortController();
            consulta = actual;
            estado.textContent = 'Cargando datos de la persona…';
            try {
                const respuesta = await enviar(bloque.dataset.personaUrl, {q: persona.identificacion, tipo: persona.tipo_identificacion, exacta: true}, actual.signal);
                if (!respuesta.ok) throw new Error();
                const {data} = await respuesta.json();
                if (actual.signal.aborted) return;
                for (const nombre of ['nombres', 'apellidos', 'email', 'telefono', 'direccion']) campos[nombre].value = data[nombre] ?? '';
                estado.textContent = '';
                guardar.disabled = false;
                guardar.focus();
            } catch {
                if (!actual.signal.aborted) estado.textContent = 'No se pudieron cargar los datos. Selecciona la persona de nuevo.';
            }
        }

        abrirAlta.addEventListener('click', () => abrir());
        cancelar.addEventListener('click', () => {
            cerrar();
            abrirAlta.focus();
        });
        window.jQuery?.(cliente).on('select2:selecting', (evento) => {
            if (guardando) {
                evento.preventDefault();
                return;
            }
            const opcion = evento.params.args.data;
            if (!opcion.origen) return;
            evento.preventDefault();
            window.jQuery(cliente).select2('close');
            abrir(opcion);
        }).on('select2:select', cerrar);

        guardar.addEventListener('click', async () => {
            if (guardando || (!persona && !Object.values(campos).every(campo => campo.reportValidity()))) return;
            const datos = persona
                ? {tipo_identificacion: persona.tipo_identificacion, identificacion: persona.identificacion, nombre: persona.nombre.slice(0, 160)}
                : Object.fromEntries(Object.entries(campos).map(([nombre, campo]) => [nombre, campo.value.trim() || null]));
            guardando = guardar.disabled = cancelar.disabled = true;
            estado.textContent = 'Guardando cliente…';
            try {
                const respuesta = await enviar(bloque.dataset.facturaAltaCliente, datos);
                const resultado = await respuesta.json();
                if (!respuesta.ok) {
                    estado.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? resultado.message ?? 'No se pudo guardar el cliente.';
                    return;
                }
                const {id, identificacion, nombre} = resultado.data;
                const opcion = [...cliente.options].find(item => item.value === String(id))
                    ?? cliente.appendChild(new Option(identificacion + ' · ' + nombre, id));
                opcion.selected = true;
                cerrar();
                cliente.dispatchEvent(new Event('change', {bubbles: true}));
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
        prepararProveedorCompra(formulario);
        actualizarCompra(formulario);
        formulario.addEventListener('input', () => actualizarCompra(formulario));
        formulario.addEventListener('change', () => actualizarCompra(formulario));
    }
    prepararAltaProducto();

    document.addEventListener('DOMContentLoaded', () => {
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
                actualizarCompra(this.form);
            })
            .on('select2:clear', '[data-compra-producto]', function () {
                actualizarCompra(this.form);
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
            contenedor.append(linea);
            if (formulario.matches('[data-factura]')) actualizarProducto(contenedor.lastElementChild);
            if (formulario.matches('[data-formulario-retencion]')) sugerirBaseRetencion(contenedor.lastElementChild);
            contenedor.lastElementChild.querySelector('input')?.focus();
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
