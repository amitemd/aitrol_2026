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
    const serie = formulario.querySelector('[data-compra-serie]');
    const retencion = formulario.hasAttribute('data-retencion-nativa');
    const aviso = formulario.querySelector('[data-compra-error]');
    const guardar = formulario.querySelector('button[type="submit"]');

    function prepararCampos() {
        for (const [selector, visible] of serie ? [['[data-campos-serie]', serie.checked], ['[data-campo-numero]', !serie.checked]] : []) {
            const grupo = formulario.querySelector(selector);
            grupo.hidden = !visible;
            grupo.classList.toggle('d-none', !visible);
            grupo.querySelectorAll('input').forEach(campo => { campo.disabled = !visible; });
        }
        const filas = [...lineas.children];
        for (const [indice, fila] of filas.entries()) {
            fila.querySelector('[data-compra-quitar]').disabled = filas.length < 2;
            if (retencion) {
                fila.querySelectorAll('[data-retencion-campo]').forEach(campo => {
                    campo.name = `lineas[${indice}][${campo.dataset.retencionCampo}]`;
                });
                continue;
            }
            const tasa = fila.querySelector('[data-compra-tasa]');
            const producto = fila.querySelector('[name="id_producto"]');
            if (serie) {
                tasa.hidden = serie.checked;
                tasa.classList.toggle('d-none', serie.checked);
                tasa.querySelector('input').disabled = serie.checked;
                producto.required = serie.checked;
            } else {
                const iva = fila.querySelector('[data-venta-iva]');
                const bodega = fila.querySelector('[data-venta-bodega]');
                iva.classList.toggle('d-none', !!producto.value);
                iva.querySelector('select').disabled = !!producto.value;
                const inventariable = !!producto.value && producto.dataset.inventariable !== 'no';
                bodega.classList.toggle('d-none', !inventariable);
                const selector = bodega.querySelector('select');
                selector.disabled = !inventariable;
                selector.required = inventariable;
                if (!inventariable) selector.value = '';
            }
        }
        formulario.querySelector('[data-compra-agregar]').disabled = filas.length >= 100;
    }

    function agregarLinea() {
        const linea = plantilla.content.cloneNode(true);
        if (formulario.matches('[data-venta-nativa]')) lineas.prepend(linea);
        else lineas.append(linea);
        prepararCampos();
    }

    formulario.querySelector('[data-compra-agregar]').addEventListener('click', agregarLinea);
    serie?.addEventListener('change', prepararCampos);
    lineas.addEventListener('change', prepararCampos);
    if (!serie && !retencion && window.jQuery) {
        window.jQuery(lineas).on('select2:select select2:clear', '[name="id_producto"]', evento => {
            const inventariable = evento.params?.data?.inventariable;
            evento.target.dataset.inventariable = inventariable === false ? 'no' : 'si';
            prepararCampos();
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

    const panel = document.querySelector('[data-compra-xml]');
    if (!panel) return;
    const carga = panel.querySelector('[data-xml-carga]');
    const confirmar = panel.querySelector('[data-xml-confirmar]');
    const archivo = carga.querySelector('input[type=file]');
    const revisar = carga.querySelector('button');
    const registrar = confirmar.querySelector('button');
    const error = panel.querySelector('[data-xml-error]');
    const filas = panel.querySelector('[data-xml-lineas]');
    const plantilla = panel.querySelector('[data-xml-fila]');
    let contenido = null;
    let factura = null;
    let seguimiento = null;
    let consulta = 0;
    const activarCotejo = confirmar.querySelector('[data-cotejo-activar]');
    const cotejo = confirmar.querySelector('[data-cotejo]');
    const orden = cotejo?.querySelector('[data-cotejo-orden]');
    const recepciones = cotejo?.querySelector('[data-cotejo-recepciones]');
    const buscarOrden = cotejo?.querySelector('[data-cotejo-buscar]');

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

    function limpiarRevision() {
        contenido = null;
        factura = null;
        ++consulta;
        if (activarCotejo) activarCotejo.checked = false;
        limpiarSeguimiento();
        cambiarModo();
        error.hidden = true;
        confirmar.classList.add('d-none');
        filas.replaceChildren();
    }

    archivo.addEventListener('change', limpiarRevision);
    carga.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (revisar.disabled) return;
        limpiarRevision();
        revisar.disabled = true;
        archivo.disabled = true;
        try {
            const fichero = archivo.files[0];
            if (!fichero || fichero.size === 0 || fichero.size > 1024 * 1024) {
                throw new Error('Selecciona un archivo XML de hasta 1 MB.');
            }
            let xml;
            try {
                xml = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(await fichero.arrayBuffer());
            } catch {
                throw new Error('Selecciona un XML con codificación UTF-8.');
            }
            const datos = await enviar(carga.action, { xml_compra: xml });
            panel.querySelector('[data-xml-factura]').textContent =
                `${datos.numero} · ${datos.fecha} · ${datos.proveedor} (${datos.ruc}) · USD ${datos.total}`;
            for (const [indice, linea] of datos.lineas.entries()) {
                const fila = plantilla.content.cloneNode(true);
                const [concepto, cantidad, precio, base, iva] = fila.querySelectorAll('td');
                concepto.textContent = linea.codigo ? `${linea.codigo} · ${linea.descripcion}` : linea.descripcion;
                cantidad.textContent = linea.cantidad;
                precio.textContent = linea.precio;
                base.textContent = linea.subtotal;
                iva.textContent = linea.iva;
                const selector = fila.querySelector('[data-xml-producto] select');
                selector.setAttribute('aria-label', `Producto de la línea ${indice + 1}`);
                if (linea.producto) {
                    selector.append(new Option(linea.producto.nombre, String(linea.producto.id), true, true));
                }
                filas.append(fila);
            }
            confirmar.querySelector('[data-xml-pago]').classList.toggle('d-none', !datos.requiere_pago);
            confirmar.elements.forma_pago.disabled = !datos.requiere_pago;
            confirmar.elements.forma_pago.required = datos.requiere_pago;
            confirmar.classList.remove('d-none');
            contenido = xml;
            factura = datos;
            cambiarModo();
        } catch (fallo) {
            mostrarError(fallo);
        } finally {
            revisar.disabled = false;
            archivo.disabled = false;
        }
    });

    confirmar.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (registrar.disabled || contenido === null) return;
        error.hidden = true;
        revisar.disabled = true;
        registrar.disabled = true;
        archivo.disabled = true;
        try {
            const parametros = {
                xml_compra: contenido,
                forma_pago: confirmar.elements.forma_pago.disabled ? null : confirmar.elements.forma_pago.value,
                plazo_dias: confirmar.elements.plazo_dias.value,
                observacion: confirmar.elements.observacion.value,
            };
            for (const [nombre, valor] of new FormData(confirmar)) {
                if (nombre === 'revision_campos' || nombre.startsWith('campos_personalizados[')) parametros[nombre] = valor;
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
            revisar.disabled = false;
            archivo.disabled = false;
        }
    });
})();
