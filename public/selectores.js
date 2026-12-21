(() => {
    'use strict';

    const selectMejorado = 'select.select2-hidden-accessible';
    document.addEventListener('mousedown', (evento) => {
        if (evento.target.matches?.(selectMejorado)) evento.preventDefault();
    }, true);

    document.addEventListener('click', (evento) => {
        const objetivo = evento.target;
        if (objetivo.matches?.(selectMejorado)) {
            evento.preventDefault();
            return;
        }

        const select = objetivo.closest?.('label')?.control;
        if (!select?.matches(selectMejorado) || objetivo.closest('a[href], button, input, select, textarea')) return;

        // Select2 coloca su control visible dentro de la etiqueta en los formularios que envuelven el select.
        // El clic en ese control activaría también el desplegable nativo por defecto.
        evento.preventDefault();
        const visible = select.nextElementSibling;
        if (!select.disabled && visible?.matches('.select2-container') && !visible.contains(objetivo)) {
            const buscador = select.multiple && visible.querySelector('.select2-search__field');
            (buscador || visible.querySelector('.select2-selection'))?.focus();
        }
    }, true);

    const $ = window.jQuery;
    const selectorProfesional = '[data-especialidad-profesional]';
    function sincronizarEspecialidad(profesional) {
        const especialidad = profesional.form?.elements.namedItem('especialidad');
        if (!especialidad) return;
        const asignada = profesional.selectedOptions[0]?.dataset.especialidad;
        if (asignada || especialidad.disabled) especialidad.value = asignada || '';
        especialidad.disabled = Boolean(asignada);
        $?.(especialidad).trigger('change.select2');
    }
    if ($) {
        $(document).on('change', selectorProfesional, function () { sincronizarEspecialidad(this); });
    } else {
        document.addEventListener('change', (evento) => {
            if (evento.target.matches?.(selectorProfesional)) sincronizarEspecialidad(evento.target);
        });
    }
    document.querySelectorAll(selectorProfesional).forEach(sincronizarEspecialidad);

    if (document.currentScript?.hasAttribute('data-select2-solo-etiquetas')) return;

    const propietarioDialogo = Symbol.for('aitrol.dialogo.propietario');
    const dialogoListado = document.querySelector('[data-ajax-dialog]');
    if (dialogoListado) dialogoListado[propietarioDialogo] = window;

    if (!$?.fn.select2) return;

    const geografico = '[data-ubicacion-pais], [data-ubicacion-provincia], [data-ubicacion-ciudad]';

    function pertenece(campo) {
        const propietario = campo.closest('[data-ajax-dialog]')?.[propietarioDialogo];
        return propietario ? propietario === window : campo.ownerDocument === document;
    }

    function anclarDesplegable(instancia, retencion) {
        const adaptador = instancia.dropdown;
        const campo = instancia.$container[0];
        const menu = adaptador.$dropdown[0];
        const capa = adaptador.$dropdownContainer[0];
        const resultados = instancia.$results[0];
        const ventana = campo.ownerDocument.defaultView;
        const raiz = campo.ownerDocument.documentElement;
        const viewport = ventana.visualViewport;
        const dialogo = campo.closest('dialog');
        const modal = campo.closest('.modal');
        const margen = 8;
        let cuadro = 0;
        let eventos;
        let presencia;
        let tamanio;

        Object.assign(capa.style, { position: 'fixed', zIndex: '1060' });
        Object.assign(menu.style, { position: 'relative', width: '100%' });
        if (retencion) menu.classList.add('retencion-catalogo-desplegable');

        function posicionar() {
            if (!capa.isConnected) return;

            const campoRect = campo.getBoundingClientRect();
            const visibleIzquierda = viewport?.offsetLeft ?? 0;
            const visibleArriba = viewport?.offsetTop ?? 0;
            const visibleDerecha = visibleIzquierda + (viewport?.width ?? raiz.clientWidth);
            const visibleAbajo = visibleArriba + (viewport?.height ?? raiz.clientHeight);
            const ancho = Math.min(retencion ? Math.max(480, campoRect.width) : campoRect.width,
                Math.max(0, visibleDerecha - visibleIzquierda - 2 * margen));
            const inicio = campo.dir === 'rtl' ? campoRect.right - ancho : campoRect.left;
            const izquierda = Math.max(visibleIzquierda + margen, Math.min(inicio, visibleDerecha - margen - ancho));

            // A transformed parent (such as the context menu) can shift the origin of a fixed element.
            Object.assign(capa.style, { left: '0px', top: '0px', width: `${ancho}px` });
            const origen = capa.getBoundingClientRect();
            const avanceResultados = resultados.scrollTop;
            resultados.style.removeProperty('max-height');
            const altura = menu.getBoundingClientRect().height;
            const espacioArriba = campoRect.top - visibleArriba - margen;
            const espacioAbajo = visibleAbajo - campoRect.bottom - margen;
            const arriba = altura > espacioAbajo && espacioArriba > espacioAbajo;
            const espacio = arriba ? espacioArriba : espacioAbajo;

            menu.classList.toggle('select2-dropdown--above', arriba);
            menu.classList.toggle('select2-dropdown--below', !arriba);
            campo.classList.toggle('select2-container--above', arriba);
            campo.classList.toggle('select2-container--below', !arriba);
            if (altura > espacio) {
                const alturaFija = Math.ceil(altura - resultados.getBoundingClientRect().height);
                resultados.style.maxHeight = `${Math.max(0, Math.floor(espacio) - alturaFija)}px`;
                resultados.scrollTop = avanceResultados;
            }

            capa.style.left = `${izquierda - origen.left}px`;
            capa.style.top = `${(arriba ? campoRect.top - menu.getBoundingClientRect().height : campoRect.bottom) - origen.top}px`;
        }

        function programarPosicion(evento) {
            if (cuadro || (evento?.target instanceof ventana.Node && menu.contains(evento.target))) return;
            cuadro = ventana.requestAnimationFrame(() => {
                cuadro = 0;
                posicionar();
            });
        }

        function dejarDeObservar() {
            eventos?.abort();
            presencia?.disconnect();
            tamanio?.disconnect();
            ventana.cancelAnimationFrame(cuadro);
            cuadro = 0;
        }

        // Select2 4.0.13 calls these hooks on open, close and changes to its results.
        adaptador._positionDropdown = posicionar;
        // Width and height must be set together before measuring the placement.
        adaptador._resizeDropdown = () => {};
        adaptador._attachPositioningHandler = () => {
            eventos = new AbortController();
            const { signal } = eventos;
            ventana.addEventListener('scroll', programarPosicion, { capture: true, passive: true, signal });
            ventana.addEventListener('resize', programarPosicion, { passive: true, signal });
            viewport?.addEventListener('scroll', programarPosicion, { passive: true, signal });
            viewport?.addEventListener('resize', programarPosicion, { passive: true, signal });
            dialogo?.addEventListener('close', () => {
                if (!dialogo.open) instancia.close();
            }, { signal });
            modal?.addEventListener('hide.bs.modal', () => instancia.close(), { signal });
            if (ventana !== window) {
                campo.ownerDocument.addEventListener('pointerdown', (evento) => {
                    if (!campo.contains(evento.target) && !capa.contains(evento.target)) instancia.close();
                }, { capture: true, signal });
            }
            capa.style.visibility = '';
            presencia = new IntersectionObserver(([entrada]) => {
                capa.style.visibility = entrada.isIntersecting ? '' : 'hidden';
            });
            tamanio = new ResizeObserver(() => programarPosicion());
            presencia.observe(campo);
            tamanio.observe(campo);
        };
        adaptador._detachPositioningHandler = dejarDeObservar;
        const destruir = adaptador.destroy.bind(adaptador);
        adaptador.destroy = () => {
            dejarDeObservar();
            destruir();
        };
    }

    function inicializar(select, configuracion = {}) {
        if (!pertenece(select)) return null;
        const campo = $(select);
        if (campo.data('select2')) return campo;
        const contenedor = select.closest('dialog, .modal, [data-select2-contenedor]');
        const teniaFoco = select === select.ownerDocument.activeElement;
        const { language, ...opciones } = configuracion;
        campo.select2({
            width: select.dataset.select2Width || '100%',
            language: {
                noResults: () => 'No se encontraron resultados',
                searching: () => 'Buscando…',
                loadingMore: () => 'Cargando más resultados…',
                errorLoading: () => 'No se pudieron cargar los resultados',
                inputTooShort: ({ minimum, input }) => 'Escribe ' + (minimum - input.length) + ' caracteres más',
                ...language,
            },
            ...(contenedor ? { dropdownParent: $(contenedor) } : {}),
            ...opciones,
        });
        const instancia = campo.data('select2');
        anclarDesplegable(instancia, select.hasAttribute('data-retencion-catalogo'));
        campo.on('focus.aitrolNativo', () => instancia.selection.$selection[0].focus());
        if (teniaFoco) instancia.selection.$selection[0].focus();
        if (select.hasAttribute('data-select2-notificar') || select.hasAttribute('data-select2-nativo')) {
            campo.on('select2:select.aitrolNativo select2:clear.aitrolNativo', (evento) => {
                if (select.hasAttribute('data-formulario-sql-remoto')) {
                    const eleccion = evento.type === 'select2:select' ? evento.params?.data : null;
                    select.aitrolFilaSql = eleccion ? { id: String(eleccion.id), fila: eleccion.fila } : null;
                }
                select.dispatchEvent(new Event('change', { bubbles: true }));
            });
        }

        return campo;
    }

    function fichaMedicamento(medicamento) {
        const presentacion = medicamento.presentacion?.trim();
        const forma = medicamento.forma?.trim();
        const concentracion = medicamento.concentracion?.trim();
        return [
            presentacion ? `Presentación: ${presentacion}` : (forma ? `Forma: ${forma}` : 'Presentación sin registrar'),
            concentracion && `Concentración: ${concentracion}`,
        ].filter(Boolean).join(' · ');
    }

    function resultadoMedicamento(medicamento) {
        if (!medicamento.id) return medicamento.text;
        return $('<div class="hosp-medicamento-opcion">').append(
            $('<strong>').text(medicamento.text),
            $('<small>').text(fichaMedicamento(medicamento)),
            $('<small>').text(`Posología: indicar en la receta${medicamento.codigo ? ` · Código ${medicamento.codigo}` : ''}`),
        );
    }

    function prepararTercero(select, campo, url) {
        const rol = select.dataset.terceroVincular;
        const porIdentificacion = select.dataset.terceroValor === 'identificacion';
        if (!rol || !campo || campo.data('aitrolTercero')) return;
        campo.data('aitrolTercero', true);
        const aviso = document.createElement('p');
        aviso.className = 'form-text text-danger mb-0';
        aviso.setAttribute('role', 'alert');
        aviso.hidden = true;
        (select.nextElementSibling || select).after(aviso);
        const informar = mensaje => {
            aviso.textContent = mensaje;
            aviso.hidden = !mensaje;
        };
        const seleccionar = (id, texto) => {
            const valor = String(id ?? '');
            const valido = porIdentificacion ? valor.trim().length > 0 && valor.length <= 30 : /^[1-9]\d*$/.test(valor);
            if (!valido) throw new Error('El registro no devolvió una identificación válida.');
            const opcion = [...select.options].find(item => item.value === valor);
            if (opcion) opcion.text = texto;
            else select.add(new Option(texto, valor));
            select.value = valor;
            campo.trigger('change.select2');
            select.dispatchEvent(new Event('change', { bubbles: true }));
        };
        const abrirRegistro = termino => {
            const dialogo = document.querySelector('[data-ajax-dialog]');
            if (!dialogo || dialogo.open) {
                informar('Abre el directorio y registra la persona para seleccionarla aquí.');
                return;
            }
            const enlace = document.createElement('a');
            enlace.href = rol === 'proveedor' ? '/proveedores/create' : '/clientes/create';
            enlace.dataset.ajaxOpen = rol === 'proveedor' ? 'Nuevo proveedor' : 'Nuevo cliente';
            enlace.dataset.ajaxIcono = rol === 'proveedor' ? 'bi-truck' : 'bi-people';
            enlace.hidden = true;
            const eventos = new AbortController();
            const opciones = { signal: eventos.signal };
            dialogo.addEventListener('aitrol:form-ready', ({ target }) => {
                if (!/^\d{10}$|^\d{13}$/.test(termino)) return;
                const tipo = target.elements.namedItem('tipo_identificacion');
                const identificacion = target.elements.namedItem('identificacion');
                if (tipo && identificacion && !identificacion.value) {
                    tipo.value = termino.length === 13 ? 'ruc' : 'cedula';
                    tipo.dispatchEvent(new Event('change', { bubbles: true }));
                    identificacion.value = termino;
                    identificacion.dispatchEvent(new Event('input', { bubbles: true }));
                }
            }, opciones);
            dialogo.addEventListener('aitrol:form-saved', async () => {
                const identificacion = dialogo.querySelector('[name="identificacion"]')?.value.trim();
                if (!identificacion) return;
                try {
                    const consulta = await fetch(url + '?' + new URLSearchParams({ q: identificacion }), { headers: { Accept: 'application/json' } });
                    if (!consulta.ok) throw new Error();
                    const { results } = await consulta.json();
                    const registrado = results.find(item => !item.origen && !item.disabled && item.text.toUpperCase().startsWith(identificacion.toUpperCase() + ' · '));
                    if (!registrado) throw new Error();
                    seleccionar(registrado.id, registrado.text);
                } catch {
                    informar('El registro se guardó. Búscalo nuevamente para seleccionarlo.');
                }
            }, opciones);
            dialogo.addEventListener('close', () => eventos.abort(), { once: true });
            document.body.append(enlace);
            enlace.click();
            enlace.remove();
        };
        campo.on('select2:selecting.aitrolTercero', async evento => {
            const opcion = evento.params.args.data;
            if (!opcion.origen && opcion.activo !== false) {
                informar('');
                return;
            }
            evento.preventDefault();
            campo.select2('close');
            if (opcion.origen === 'nuevo') {
                abrirRegistro(opcion.termino || '');
                return;
            }
            if (opcion.activo === false) {
                informar('El registro está inactivo. Actívalo en su directorio antes de utilizarlo.');
                return;
            }
            if (opcion.origen !== 'persona' || select.disabled) return;
            select.disabled = true;
            const botones = [...(select.form?.querySelectorAll('button[type="submit"]') || [])].filter(boton => !boton.disabled);
            botones.forEach(boton => { boton.disabled = true; });
            informar('');
            try {
                const respuesta = await fetch(url, {
                    method: 'POST',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                    body: JSON.stringify({ persona: opcion.id.slice('persona:'.length) }),
                });
                const resultado = await respuesta.json();
                if (!respuesta.ok) throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo vincular la persona.');
                seleccionar(porIdentificacion ? resultado.data.identificacion : resultado.data.id, `${resultado.data.identificacion} · ${resultado.data.nombre}`);
            } catch (error) {
                informar(error instanceof SyntaxError ? 'No se pudo confirmar el registro. Vuelve a seleccionar la persona.' : error.message);
            } finally {
                select.disabled = false;
                botones.forEach(boton => { boton.disabled = false; });
            }
        });
    }

    function preparar(select) {
        // Ubicación y alergias tienen configuración Select2 especializada.
        if (!pertenece(select) || select.matches(geografico + ', [data-ed-alergias]') || select.closest('.swal2-container')) return;
        const catalogoOrden = select.dataset.ordenCatalogo;
        const urlOrden = ['proveedores', 'productos'].includes(catalogoOrden)
            ? `/compras/ordenes-compra/opciones/${catalogoOrden}` : null;
        const url = select.dataset.select2Url || urlOrden;
        const primeraOpcionVacia = select.options[0]?.value === '';
        const marcadorOrden = catalogoOrden === 'proveedores'
            ? 'Buscar por nombre o identificación' : 'Buscar por código o nombre';
        const marcador = select.dataset.select2Placeholder || (urlOrden && marcadorOrden)
            || (primeraOpcionVacia && !select.options[0].text.trim() ? (url ? 'Buscar o seleccionar' : 'Seleccionar') : null);
        const seleccion = marcador ? { placeholder: marcador, allowClear: Boolean(url || select.dataset.select2Placeholder) } : {};
        const retencion = select.hasAttribute('data-retencion-catalogo');
        const medicamento = select.hasAttribute('data-select2-medicamento');
        let requiereBusqueda = false;
        const datosRetencion = () => ({
            tipo: select.closest('[data-comercial-linea]').querySelector('[data-retencion-tipo]').value,
            fecha: select.form.elements.fecha.value,
        });
        const campo = inicializar(select, url ? {
            ...seleccion,
            ...(medicamento ? { templateResult: resultadoMedicamento } : {}),
            minimumInputLength: Number(select.dataset.select2Min || (urlOrden ? 0 : 1)),
            language: { noResults: () => requiereBusqueda ? 'Escribe para buscar' : 'No se encontraron resultados' },
            ajax: {
                url,
                dataType: 'json',
                delay: 250,
                data: (params) => {
                    const filtro = select.dataset.select2Filtro;
                    const valor = filtro ? select.form?.elements.namedItem(filtro)?.value : null;
                    return { q: params.term ?? '', page: params.page ?? 1, ...(valor ? { [filtro]: valor } : {}), ...(retencion ? datosRetencion() : {}) };
                },
                processResults: (datos) => {
                    requiereBusqueda = datos.searchRequired === true;
                    return datos;
                },
            },
            ...(retencion ? {
                tags: true,
                createTag: ({ term }) => {
                    const recibida = select.hasAttribute('data-retencion-recibida');
                    const codigo = recibida ? term.trim() : term.trim().toUpperCase();
                    const valido = recibida
                        ? codigo.length > 0 && codigo.length <= 32
                        : /^[0-9][0-9A-Z]{0,4}$/.test(codigo);
                    return valido
                        ? { id: codigo, text: codigo + ' · Ingresar código manualmente' } : null;
                },
                insertTag: (resultados, opcion) => {
                    const codigo = opcion.id.toUpperCase();
                    if (!resultados.some((resultado) => String(resultado.id).toUpperCase() === codigo)) resultados.push(opcion);
                },
            } : {}),
        } : seleccion);
        prepararTercero(select, campo, url);
        if (medicamento && campo) {
            const detalle = select.parentElement.querySelector('[data-medicamento-presentacion]');
            campo.off('change.aitrolMedicamento').on('change.aitrolMedicamento', () => {
                const [opcion] = campo.select2('data');
                detalle.textContent = opcion?.id ? fichaMedicamento(opcion) : '';
                detalle.hidden = !opcion?.id;
            });
        }
    }

    function tasaDe(select) {
        return select.closest('[data-comercial-linea]').querySelector('input[name$="[porcentaje_retencion]"]');
    }

    function completarRetencion(select, opcion) {
        const tasa = tasaDe(select);
        tasa.value = opcion?.porcentaje ?? '';
        tasa.dispatchEvent(new Event('input', { bubbles: true }));
        const concepto = select.closest('[data-comercial-linea]').querySelector('input[name$="[descripcion]"]');
        if (concepto && (!concepto.value || concepto.value === concepto.dataset.descripcionCatalogo)) {
            concepto.value = concepto.dataset.descripcionCatalogo = opcion?.descripcion ?? '';
        }
    }

    function limpiarCodigo(select) {
        $(select).val('').trigger('change');
        completarRetencion(select);
    }

    function eventosRetencion(raiz, dialogo) {
        const corresponde = (campo) => campo.closest('[data-ajax-dialog]') === dialogo;
        $(raiz).on('select2:select select2:clear', '[data-retencion-catalogo]', function (evento) {
            if (corresponde(this)) completarRetencion(this, evento.params?.data);
        });
        $(raiz).on('change', '[data-retencion-tipo]', function () {
            if (corresponde(this)) limpiarCodigo(this.closest('[data-comercial-linea]').querySelector('[data-retencion-catalogo]'));
        });
        $(raiz).on('change', 'form [name="fecha"]', function () {
            if (corresponde(this)) this.form.querySelectorAll('[data-retencion-catalogo]').forEach(limpiarCodigo);
        });
    }
    eventosRetencion(document, null);
    if (dialogoListado) eventosRetencion(dialogoListado, dialogoListado);

    const sincronizarRestablecimiento = ({ target }) => {
        if (!target.matches('form')) return;
        setTimeout(() => $(target).find(selectMejorado).trigger('change.select2'), 0);
    };
    document.addEventListener('reset', sincronizarRestablecimiento);
    dialogoListado?.addEventListener('reset', sincronizarRestablecimiento);

    window.aitrolSelect2 = inicializar;
    document.querySelectorAll('select').forEach(preparar);
    function recorrer(node, accion) {
        if (node.nodeType !== Node.ELEMENT_NODE) return;
        if (node.matches('select')) accion(node);
        else node.querySelectorAll('select').forEach(accion);
    }

    const observador = new MutationObserver((changes) => {
        for (const change of changes) {
            for (const node of change.addedNodes) {
                if (node.isConnected) recorrer(node, preparar);
            }
            for (const node of change.removedNodes) {
                if (!node.isConnected) recorrer(node, (select) => {
                    if ($(select).data('select2')) $(select).off('.aitrolNativo .aitrolMedicamento').select2('destroy');
                });
            }
        }
    });
    const opciones = { childList: true, subtree: true };
    observador.observe(document.body, opciones);
    if (dialogoListado) observador.observe(dialogoListado, opciones);
})();
