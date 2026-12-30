(() => {
    'use strict';

    const list = document.querySelector('[data-ajax-list]');
    const dialog = document.querySelector('[data-ajax-dialog]');
    if (!dialog || typeof dialog.showModal !== 'function') return;

    const listadoProductos = list?.hasAttribute('data-ajax-listado-productos');
    const selectorResultados = listadoProductos ? '[data-ajax-resultados]' : '[data-ajax-list]';
    const cabecerasListado = listadoProductos ? { 'X-Aitrol-Fragmento': 'listado-productos' } : {};

    const status = document.querySelector('[data-ajax-status]');
    const title = dialog.querySelector('[data-ajax-title]');
    const icono = dialog.querySelector('.cliente-dialog-cabecera .clientes-icono i');
    const iconoInicial = icono?.className;
    const body = dialog.querySelector('[data-ajax-body]');
    const errors = dialog.querySelector('[data-ajax-errors]');
    const dialogHome = dialog.parentElement;
    const frame = window.frameElement;
    const host = frame?.hasAttribute('data-workspace-frame') ? frame.ownerDocument.body : null;
    if (host && frame.parentElement.id) {
        title.id += '-' + frame.parentElement.id;
        dialog.setAttribute('aria-labelledby', title.id);
    }
    let listUrl = new URL(location.href);
    list?.addEventListener('aitrol:refrescar-listado', () => {
        if (!dialog.open && !list.hasAttribute('aria-busy') && !busquedaPendiente) {
            void loadList(listUrl);
        }
    });
    let listRequest;
    let terminarCarga;
    let busquedaPendiente;
    let formRequest;
    let saving = false;
    function estadoFicha(form, estado) {
        if (!document.getElementById('aitrol-directorio') || !form?.matches('form[data-ajax-form]')) return;
        window.dispatchEvent(new CustomEvent('aitrol:ficha', { detail: { form, estado } }));
    }
    let opener;

    function notify(message, failure = false) {
        status.classList.toggle('alert-danger', failure);
        status.classList.toggle('alert-success', !failure);
        status.hidden = false;
        status.textContent = message;
    }

    function clearErrors(form) {
        errors.hidden = true;
        errors.replaceChildren();
        form?.querySelectorAll('[aria-invalid="true"]').forEach((input) => {
            input.removeAttribute('aria-invalid');
            input.classList.remove('is-invalid');
        });
    }

    async function showErrors(messages, form, fields) {
        const empleado = form.matches('.ficha-empleado');
        const fieldName = (name) => name.split('.').map((part, index) => index ? '[' + part + ']' : part).join('');
        const campo = (name) => form.elements.namedItem(fieldName(name)) ?? form.elements.namedItem(name.split('.')[0] + '[]');
        if (empleado && Object.keys(fields).length) {
            messages = Object.entries(fields).flatMap(([name, mensajes]) => {
                const input = campo(name);
                const titulo = input?.getAttribute?.('aria-labelledby')?.split(' ')[0];
                const etiqueta = (titulo && form.ownerDocument.getElementById(titulo)?.textContent?.trim())
                    || input?.labels?.[0]?.textContent?.trim();
                return [mensajes].flat().map(mensaje => etiqueta && !mensaje.toLocaleLowerCase().includes(etiqueta.toLocaleLowerCase())
                    ? `${etiqueta} · ${mensaje}` : mensaje);
            });
        }
        for (const name of Object.keys(fields)) {
            const input = campo(name);
            if (input instanceof form.ownerDocument.defaultView.HTMLElement) {
                input.classList.add('is-invalid');
                input.setAttribute('aria-invalid', 'true');
            }
        }
        const first = form.querySelector('[aria-invalid="true"]');
        function enfocar() {
            first?.closest('[data-ficha-panel], [data-usuario-panel]')?.dispatchEvent(new CustomEvent('aitrol:ficha-error', { bubbles: true }));
            const detalle = first?.closest('details');
            if (detalle) detalle.open = true;
            first?.focus();
        }
        if (empleado) {
            const alertas = form.ownerDocument.defaultView.aitrolAlertas;
            if (alertas) {
                try {
                    await alertas.presentar({
                        icon: 'warning', titleText: 'Revisa los datos del empleado',
                        text: messages.join('\n'), confirmButtonText: 'Entendido', allowOutsideClick: false,
                    });
                    enfocar();
                    return;
                } catch {
                    // Si no se puede abrir la alerta, conserva el aviso accesible del formulario.
                }
            }
        }
        if (!dialog.open) {
            notify(messages.join(' '), true);
            return;
        }
        const details = document.createElement('ul');
        details.className = 'mb-0';
        for (const message of messages) {
            const item = document.createElement('li');
            item.textContent = message;
            details.append(item);
        }
        errors.replaceChildren(details);
        errors.hidden = false;
        enfocar();
    }

    async function loadHtml(url, signal, headers = {}, precarga) {
        const response = await (precarga ?? fetch(url, { headers: { Accept: 'text/html', 'X-Aitrol-Fragmento': 'contenido', ...headers }, signal, cache: 'no-store' }));
        if (!response?.ok) {
            const resultado = headers['X-Requested-With'] ? await response?.json().catch(() => null) : null;
            const mensaje = resultado?.message || Object.values(resultado?.errors ?? {}).flat().join(' ');
            throw new Error(mensaje || 'No se pudo cargar la información.');
        }
        const page = new DOMParser().parseFromString(await response.text(), 'text/html');
        if (page.querySelector('[data-login-form]')) throw new Error('Tu sesión venció. Vuelve a iniciar sesión.');
        return page;
    }

    async function loadList(url, afterSave = false, precarga, soloResultados = false) {
        clearTimeout(busquedaPendiente);
        busquedaPendiente = undefined;
        listRequest?.abort();
        const controller = precarga?.controller ?? new AbortController();
        listRequest = controller;
        terminarCarga?.();
        const visitar = list.aitrolDirectorio?.visitar;
        const tabla = visitar ? null : list.querySelector('table');
        terminarCarga = tabla ? window.aitrolCargaTabla?.(tabla) : undefined;
        list.setAttribute('aria-busy', 'true');
        try {
            const page = visitar
                ? await visitar(url, controller.signal)
                : await loadHtml(url, controller.signal, cabecerasListado, precarga?.response);
            const objetivo = soloResultados && !listadoProductos ? '[data-workspace-resultados]' : selectorResultados;
            const updated = page.querySelector(objetivo);
            if (!updated) throw new Error('No se pudo cargar el listado.');
            if (controller.signal.aborted) return;
            const destino = listadoProductos || soloResultados ? list.querySelector(objetivo) : list;
            if (visitar && destino === list) {
                const filtro = list.querySelector(':scope > form[data-ajax-search]');
                const nuevo = updated.querySelector(':scope > form[data-ajax-search]');
                if (!filtro || !nuevo) throw new Error('No se pudo recuperar el filtro de documentos.');
                const exportar = filtro.querySelector('a[href*="/exportar?"]');
                const exportarActualizado = nuevo.querySelector('a[href*="/exportar?"]');
                if (exportar && exportarActualizado) exportar.href = exportarActualizado.href;
                nuevo.remove();
                for (const nodo of [...list.childNodes]) {
                    if (nodo !== filtro) nodo.remove();
                }
                list.append(...updated.childNodes);
            } else if (list.aitrolDirectorio?.activo && destino === list) {
                const cabecera = list.querySelector(':scope > .card-header');
                const nueva = updated.querySelector(':scope > .card-header');
                if (!cabecera || !nueva || !page.querySelector('#aitrol-directorio')) {
                    throw new Error('La configuración cambió. Recarga la página.');
                }
                nueva.remove();
                for (const nodo of [...list.childNodes]) {
                    if (nodo !== cabecera) nodo.remove();
                }
                list.append(...updated.childNodes);
            } else {
                destino.replaceChildren(...updated.childNodes);
            }
            if ((visitar || listadoProductos || list.aitrolDirectorio?.activo) && status.classList.contains('alert-danger')) status.hidden = true;
            listUrl = url;
            if (!visitar) history.replaceState(history.state, '', url);
            list.dispatchEvent(new Event('aitrol:listado-actualizado', { bubbles: true }));
            return true;
        } catch (error) {
            if (controller.signal.aborted) return;
            const reintento = list.querySelector('[data-ajax-reintentar]');
            if (reintento) {
                const carga = list.querySelector('[data-ajax-carga-mensaje]');
                carga.textContent = 'Los productos siguen pendientes de cargar.';
                list.querySelector('[data-ajax-esqueleto]').hidden = true;
                reintento.href = url.href;
                reintento.hidden = false;
            }
            notify(afterSave ? 'El cambio se guardó. Recarga el listado para ver el cambio.' : error.message, true);
            return false;
        } finally {
            if (listRequest === controller) {
                terminarCarga?.();
                terminarCarga = undefined;
                list.removeAttribute('aria-busy');
            }
        }
    }

    if (list && (listadoProductos || list.querySelector('[data-workspace-resultados]'))) {
        window.aitrolActualizarListado = () => loadList(listUrl, false, undefined, true);
    }

    if (list && document.getElementById('aitrol-directorio')) {
        list.aitrolDirectorio = {
            activo: false,
            buscar(url) {
                if (this.visitar && !list.hasAttribute('aria-busy') &&
                    (status.hidden || !status.classList.contains('alert-danger')) &&
                    claveConsulta(url) === claveConsulta(listUrl)) return Promise.resolve(true);
                return loadList(url);
            },
            actualizar: () => loadList(listUrl),
            cancelar() {
                listRequest?.abort();
            },
        };
    }

    function claveConsulta(url) {
        const clave = new URL(url);
        clave.hash = '';
        if (clave.searchParams.get('page') === '1') clave.searchParams.delete('page');
        clave.searchParams.sort();
        return clave.href;
    }

    async function openForm(link, continuar = false) {
        formRequest?.abort();
        const controller = new AbortController();
        formRequest = controller;
        if (!continuar) {
            opener = link;
            title.textContent = link.dataset.ajaxOpen;
            const dibujo = link.dataset.ajaxIcono;
            if (icono) icono.className = /^bi-[a-z0-9-]+$/.test(dibujo ?? '') ? 'bi ' + dibujo : iconoInicial;
        }
        clearErrors();
        body.textContent = 'Cargando formulario…';
        if (!dialog.open) {
            host?.prepend(dialog);
            dialog.showModal();
        }

        try {
            const page = await loadHtml(link.href, controller.signal, { 'X-Requested-With': 'XMLHttpRequest' });
            const fetchedForm = page.querySelector('[data-ajax-form]');
            if (!fetchedForm) throw new Error('No se pudo abrir el formulario.');
            if (controller.signal.aborted) return;
            const form = dialog.ownerDocument.importNode(fetchedForm, true);
            form.querySelector(':scope > .card-header:not([data-ajax-conservar-cabecera])')?.remove();
            body.replaceChildren(form);
            estadoFicha(form, 'abierta');
            window.aitrolPrepararGalerias?.(form);
            form.dispatchEvent(new Event('aitrol:form-ready', { bubbles: true }));
            (form.querySelector('[autofocus]') || form.querySelector('input:not([type="hidden"]), select'))?.focus();
        } catch (error) {
            if (!controller.signal.aborted) body.textContent = error.message;
        }
    }

    async function save(form) {
        if (saving) return;
        saving = true;
        estadoFicha(form, 'guardando');
        clearErrors(form);
        const buttons = [...form.querySelectorAll('button'), dialog.querySelector('.cliente-dialog-cerrar')];
        buttons.forEach((button) => { button.disabled = true; });
        try {
            const data = new FormData(form);
            if (form.matches('.ficha-empleado') && !String(data.get('primer_nombre') ?? '').trim() && !String(data.get('nombre') ?? '').trim()) {
                const mensaje = 'Ingresa el primer nombre del empleado.';
                await showErrors([mensaje], form, { primer_nombre: [mensaje] });
                return;
            }
            const headers = { Accept: 'application/json' };
            let payload = form.hasAttribute('data-ajax-urlencoded') ? new URLSearchParams(data) : data;
            if (form.hasAttribute('data-ajax-archivos-json')) {
                const campos = {};
                for (const [campo, valor] of data) {
                    if (typeof valor === 'string') {
                        campos[campo] = valor;
                    } else if (valor.name) {
                        const limite = Number(form.elements.namedItem(campo)?.dataset.adjuntoMax);
                        if (!valor.size || valor.size > limite) {
                            const mensaje = 'El archivo está vacío o supera el tamaño permitido.';
                            await showErrors([mensaje], form, { [campo]: [mensaje] });
                            return;
                        }
                        const url = await new Promise((resolver, rechazar) => {
                            const lector = new FileReader();
                            lector.onload = () => resolver(lector.result);
                            lector.onerror = () => rechazar(lector.error);
                            lector.readAsDataURL(valor);
                        });
                        const archivo = { nombre: valor.name, base64: url.split(',')[1] };
                        if (campo.endsWith('[]')) {
                            const clave = campo.slice(0, -2);
                            (campos[clave] ??= []).push(archivo);
                        } else {
                            campos[campo] = archivo;
                        }
                    }
                }
                headers['Content-Type'] = 'application/json';
                payload = JSON.stringify(campos);
            }
            const response = await fetch(form.action, {
                method: 'POST',
                headers,
                body: payload,
            });

            if ([401, 419].includes(response.status)) {
                await showErrors(['Tu sesión venció. Vuelve a iniciar sesión.'], form, {});
                return;
            }
            if (response.status === 403) {
                await showErrors(['Tu cuenta no tiene permiso para realizar esta acción.'], form, {});
                return;
            }
            const result = await response.json().catch(() => null);
            if ([409, 422].includes(response.status)) {
                const fields = result?.errors ?? {};
                const messages = Object.values(fields).flat();
                await showErrors(messages.length ? messages : [result?.message || 'Revisa la información ingresada. El servidor rechazó el formulario.'], form, fields);
                return;
            }
            if (form.matches('.ficha-empleado') && (!response.ok || !result)) {
                const explicaciones = {
                    404: 'El empleado ya no está disponible en esta empresa o sucursal. Actualiza el listado.',
                    413: 'Los archivos seleccionados superan el tamaño permitido. Reduce su tamaño o guarda menos archivos a la vez.',
                    429: 'Se realizaron demasiadas solicitudes. Espera un momento antes de volver a guardar.',
                    500: 'Ocurrió un error interno al guardar la ficha. Tus datos siguen en el formulario. Revisa el listado antes de reintentar.',
                    503: 'El servidor no pudo completar el guardado en la base de datos de empleados. Tus datos siguen en la ficha. Revisa el listado antes de reintentar.',
                };
                await showErrors([explicaciones[response.status] || (response.redirected && new URL(response.url).pathname === '/login'
                    ? 'Tu sesión venció. Vuelve a iniciar sesión.'
                    : 'El servidor respondió sin confirmar el guardado. Revisa el listado antes de volver a intentarlo.')], form, {});
                return;
            }
            if (!response.ok || !result) throw new Error();
            if (!dialog.open && form.dataset.ajaxDestino) {
                location.assign(form.dataset.ajaxDestino);
                return;
            }

            if (dialog.open && result.modalUrl) {
                const url = new URL(result.modalUrl, location.href);
                if (url.origin === location.origin) {
                    await openForm({ href: url.href }, true);
                    notify(result.message);
                    if (list && result.actualizarListado) await loadList(listUrl, true);
                    return;
                }
            }

            if (dialog.open) dialog.close();
            notify(result.message);
            if (result.menuChanged) window.dispatchEvent(new Event('aitrol:menu-changed'));
            if (result.avatarActualizado) {
                window.dispatchEvent(new CustomEvent('aitrol:avatar-actualizado', { detail: result.avatarActualizado }));
            }
            dialog.dispatchEvent(new CustomEvent('aitrol:form-saved', { detail: result }));
            if (list) await loadList(listUrl, true);
        } catch {
            await showErrors([form.matches('.ficha-empleado')
                ? 'No se recibió confirmación del servidor. Tus datos siguen en la ficha. Revisa la conexión y el listado antes de volver a guardar.'
                : 'No se pudo confirmar el cambio. Revisa el listado antes de volver a intentar.'], form, {});
        } finally {
            buttons.forEach((button) => { button.disabled = false; });
            saving = false;
            estadoFicha(form, 'fin');
        }
    }

    dialog.addEventListener('click', (event) => {
        const pagina = event.target.closest('[data-ajax-modal-page] a[href], a[href][data-ajax-modal-page]');
        if (pagina && pagina.origin === location.origin && !saving) {
            event.preventDefault();
            openForm(pagina, true);
            return;
        }
        if (event.target.closest('a[data-workspace-link]') && event.button === 0
            && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey && !saving) {
            dialog.close();
            return;
        }
        const close = event.target.closest('[data-ajax-close]');
        if (close && dialog.contains(close)) {
            event.preventDefault();
            if (!saving) dialog.close();
        }
    });

    dialog.addEventListener('submit', (event) => {
        if (!event.target.matches('[data-ajax-form]')) return;
        event.preventDefault();
        save(event.target);
    });

    document.addEventListener('click', (event) => {
        if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;

        const link = event.target.closest('a[data-ajax-open], a[data-ajax-list-link], .pagination a[href]');
        if (!link || link.origin !== location.origin) return;
        if (link.hasAttribute('data-ajax-open')) {
            event.preventDefault();
            if (!dialog.open && !saving) openForm(link);
        } else if (list?.contains(link)) {
            event.preventDefault();
            const url = new URL(link.href);
            if (list.aitrolDirectorio?.visitar && link.closest('.pagination')) {
                const form = list.querySelector('[data-ajax-search]');
                const parametros = urlBusqueda(form).searchParams;
                if ([...form.elements].some(campo => campo.name && campo.name !== 'page' &&
                    (parametros.get(campo.name) ?? '') !== (url.searchParams.get(campo.name) ?? ''))) {
                    form.requestSubmit();
                    return;
                }
            }
            if (list.aitrolDirectorio?.activo) {
                const seleccion = urlBusqueda(list.querySelector('[data-ajax-search]'));
                const filtros = listadoProductos ? ['q', 'activo', 'vencimiento_hasta'] : ['q'];
                if (filtros.some(clave => (seleccion.searchParams.get(clave) ?? '') !== (url.searchParams.get(clave) ?? ''))) {
                    list.querySelector('[data-ajax-search]').requestSubmit();
                    return;
                }
            }
            if (listadoProductos && link.hasAttribute('data-ajax-list-link') && !link.hasAttribute('data-ajax-reintentar')) {
                list.querySelectorAll('[data-ajax-search] input[name], [data-ajax-search] select[name]').forEach((campo) => {
                    campo.value = url.searchParams.get(campo.name) ?? '';
                });
            }
            loadList(url);
        }
    });

    function urlBusqueda(form) {
        const url = new URL(form.action);
        for (const [key, value] of new FormData(form)) {
            if (typeof value === 'string' && value.trim()) url.searchParams.append(key, value.trim());
        }
        return url;
    }

    document.addEventListener('submit', (event) => {
        // El diálogo de una pestaña puede estar montado en el documento principal.
        // Su propio manejador ya se encargó de guardar el formulario.
        if (event.defaultPrevented) return;
        const form = event.target;
        if (list && form.matches('[data-ajax-search]')) {
            event.preventDefault();
            loadList(urlBusqueda(form));
        } else if (form.matches('[data-ajax-action]')) {
            event.preventDefault();
            save(form);
        }
    });

    if (listadoProductos) {
        list.addEventListener('input', (event) => {
            if (list.aitrolDirectorio?.activo || event.isComposing || !event.target.matches('[data-ajax-busqueda-en-vivo]')) return;
            clearTimeout(busquedaPendiente);
            listRequest?.abort();
            const form = event.target.form;
            busquedaPendiente = setTimeout(() => loadList(urlBusqueda(form)), 300);
        });

        if (list.hasAttribute('data-ajax-carga-inicial')) {
            const precarga = window.aitrolCargaInicialProductos;
            delete window.aitrolCargaInicialProductos;
            listUrl.searchParams.delete('carga');
            history.replaceState(history.state, '', listUrl);
            loadList(listUrl, false, precarga);
        }
    }

    dialog.addEventListener('cancel', (event) => {
        if (saving) event.preventDefault();
    });
    dialog.addEventListener('close', () => {
        if (dialog.open) return;
        formRequest?.abort();
        estadoFicha(body.querySelector('form[data-ajax-form]'), 'cerrada');
        body.replaceChildren();
        if (host) dialogHome.append(dialog);
        if (opener?.isConnected) opener.focus({ preventScroll: true });
        opener = undefined;
    });

    const altaPendiente = document.querySelector('[data-ajax-open][data-ajax-open-on-load]');
    if (altaPendiente) {
        listUrl.searchParams.delete(altaPendiente.dataset.ajaxOpenOnLoad);
        history.replaceState(history.state, '', listUrl);
        openForm(altaPendiente);
    }
})();
