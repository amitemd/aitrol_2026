(() => {
    'use strict';

    const list = document.querySelector('[data-ajax-list]');
    const dialog = document.querySelector('[data-ajax-dialog]');
    if (!list || !dialog || typeof dialog.showModal !== 'function') return;

    const listadoProductos = list.hasAttribute('data-ajax-listado-productos');
    const selectorResultados = listadoProductos ? '[data-ajax-resultados]' : '[data-ajax-list]';
    const cabecerasListado = listadoProductos ? { 'X-Aitrol-Fragmento': 'listado-productos' } : {};

    const status = document.querySelector('[data-ajax-status]');
    const title = dialog.querySelector('[data-ajax-title]');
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
    let listRequest;
    let busquedaPendiente;
    let formRequest;
    let saving = false;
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

    function showErrors(messages, form, fields) {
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
        const fieldName = (name) => name.split('.').map((part, index) => index ? '[' + part + ']' : part).join('');
        for (const name of Object.keys(fields)) {
            const input = form.elements.namedItem(fieldName(name)) ?? form.elements.namedItem(name.split('.')[0] + '[]');
            if (input instanceof form.ownerDocument.defaultView.HTMLElement) {
                input.classList.add('is-invalid');
                input.setAttribute('aria-invalid', 'true');
            }
        }
        const first = form.querySelector('[aria-invalid="true"]');
        first?.closest('[data-ficha-panel], [data-usuario-panel]')?.dispatchEvent(new CustomEvent('aitrol:ficha-error', { bubbles: true }));
        first?.focus();
    }

    async function loadHtml(url, signal, headers = {}, precarga) {
        const response = await (precarga ?? fetch(url, { headers: { Accept: 'text/html', 'X-Aitrol-Fragmento': 'contenido', ...headers }, signal }));
        if (!response?.ok) throw new Error('No se pudo cargar la información.');
        const page = new DOMParser().parseFromString(await response.text(), 'text/html');
        if (page.querySelector('[data-login-form]')) throw new Error('Tu sesión venció. Vuelve a iniciar sesión.');
        return page;
    }

    async function loadList(url, afterSave = false, precarga) {
        clearTimeout(busquedaPendiente);
        busquedaPendiente = undefined;
        listRequest?.abort();
        const controller = precarga?.controller ?? new AbortController();
        listRequest = controller;
        list.setAttribute('aria-busy', 'true');
        try {
            const page = await loadHtml(url, controller.signal, cabecerasListado, precarga?.response);
            const updated = page.querySelector(selectorResultados);
            if (!updated) throw new Error('No se pudo cargar el listado.');
            if (controller.signal.aborted) return;
            const destino = listadoProductos ? list.querySelector(selectorResultados) : list;
            destino.replaceChildren(...updated.childNodes);
            if (listadoProductos && status.classList.contains('alert-danger')) status.hidden = true;
            listUrl = url;
            history.replaceState(history.state, '', url);
            list.dispatchEvent(new Event('aitrol:listado-actualizado', { bubbles: true }));
        } catch (error) {
            if (controller.signal.aborted) return;
            const carga = list.querySelector('[data-ajax-carga-mensaje]');
            if (carga) {
                carga.textContent = 'Los productos siguen pendientes de cargar.';
                list.querySelector('[data-ajax-esqueleto]').hidden = true;
                const reintento = list.querySelector('[data-ajax-reintentar]');
                reintento.href = url.href;
                reintento.hidden = false;
            }
            notify(afterSave ? 'El cambio se guardó. Recarga el listado para ver el cambio.' : error.message, true);
        } finally {
            if (listRequest === controller) list.removeAttribute('aria-busy');
        }
    }

    async function loadMore(link) {
        if (busquedaPendiente || list.getAttribute('aria-busy') === 'true') return;

        const controller = new AbortController();
        listRequest = controller;
        list.setAttribute('aria-busy', 'true');
        link.setAttribute('aria-disabled', 'true');
        try {
            const page = await loadHtml(link.href, controller.signal, cabecerasListado);
            const rows = page.querySelector('[data-ajax-filas]');
            if (!rows) throw new Error('No se pudieron cargar más registros.');
            if (controller.signal.aborted) return;

            const tbody = list.querySelector('[data-ajax-filas]');
            if (listadoProductos) {
                const ids = new Set([...tbody.rows].map((fila) => fila.dataset.ajaxProducto));
                const nuevos = [...rows.rows].filter((fila) => fila.dataset.ajaxProducto && !ids.has(fila.dataset.ajaxProducto));
                tbody.append(...nuevos);
                const cantidad = tbody.rows.length;
                list.querySelector('[data-ajax-conteo]').textContent = cantidad + (cantidad === 1 ? ' registro cargado' : ' registros cargados');
            } else {
                tbody.append(...rows.children);
            }
            const next = page.querySelector('[data-ajax-mas]');
            if (next) {
                link.href = new URL(next.getAttribute('href'), link.href).href;
            } else {
                link.removeAttribute('href');
                link.removeAttribute('data-ajax-mas');
                link.classList.remove('btn', 'btn-outline-secondary');
                link.textContent = 'Todos los registros están cargados.';
            }
        } catch (error) {
            if (!controller.signal.aborted) notify(error.message, true);
        } finally {
            link.removeAttribute('aria-disabled');
            if (listRequest === controller) list.removeAttribute('aria-busy');
        }
    }

    async function openForm(link, continuar = false) {
        formRequest?.abort();
        const controller = new AbortController();
        formRequest = controller;
        if (!continuar) {
            opener = link;
            title.textContent = link.dataset.ajaxOpen;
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
            form.querySelector(':scope > .card-header')?.remove();
            body.replaceChildren(form);
            form.dispatchEvent(new Event('aitrol:form-ready', { bubbles: true }));
            (form.querySelector('[autofocus]') || form.querySelector('input:not([type="hidden"]), select'))?.focus();
        } catch (error) {
            if (!controller.signal.aborted) body.textContent = error.message;
        }
    }

    async function save(form) {
        if (saving) return;
        saving = true;
        clearErrors(form);
        const buttons = [...form.querySelectorAll('button'), dialog.querySelector('.cliente-dialog-cerrar')];
        buttons.forEach((button) => { button.disabled = true; });
        try {
            const response = await fetch(form.action, {
                method: 'POST',
                headers: { Accept: 'application/json' },
                body: new FormData(form),
            });

            if ([401, 419].includes(response.status)) {
                showErrors(['Tu sesión venció. Vuelve a iniciar sesión.'], form, {});
                return;
            }

            const result = await response.json();
            if ([409, 422].includes(response.status)) {
                const fields = result.errors ?? {};
                const messages = Object.values(fields).flat();
                showErrors(messages.length ? messages : [result.message], form, fields);
                return;
            }
            if (response.status === 403) {
                showErrors(['Tu cuenta no tiene permiso para realizar esta acción.'], form, {});
                return;
            }
            if (!response.ok) throw new Error();

            if (dialog.open) dialog.close();
            notify(result.message);
            if (result.menuChanged) window.dispatchEvent(new Event('aitrol:menu-changed'));
            if (result.avatarActualizado) {
                window.dispatchEvent(new CustomEvent('aitrol:avatar-actualizado', { detail: result.avatarActualizado }));
            }
            await loadList(listUrl, true);
        } catch {
            showErrors(['No se pudo confirmar el cambio. Revisa el listado antes de volver a intentar.'], form, {});
        } finally {
            buttons.forEach((button) => { button.disabled = false; });
            saving = false;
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

        const link = event.target.closest('a[data-ajax-open], a[data-ajax-list-link], a[data-ajax-mas], .pagination a[href]');
        if (!link || link.origin !== location.origin) return;
        if (link.hasAttribute('data-ajax-open')) {
            event.preventDefault();
            if (!dialog.open && !saving) openForm(link);
        } else if (list.contains(link)) {
            event.preventDefault();
            if (link.hasAttribute('data-ajax-mas')) {
                loadMore(link);
            } else {
                const url = new URL(link.href);
                if (listadoProductos && link.hasAttribute('data-ajax-list-link') && !link.hasAttribute('data-ajax-reintentar')) {
                    list.querySelectorAll('[data-ajax-search] input[name], [data-ajax-search] select[name]').forEach((campo) => {
                        campo.value = url.searchParams.get(campo.name) ?? '';
                    });
                }
                loadList(url);
            }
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
        const form = event.target;
        if (form.matches('[data-ajax-search]')) {
            event.preventDefault();
            loadList(urlBusqueda(form));
        } else if (form.matches('[data-ajax-action]')) {
            event.preventDefault();
            save(form);
        }
    });

    if (listadoProductos) {
        list.addEventListener('input', (event) => {
            if (event.isComposing || !event.target.matches('[data-ajax-busqueda-en-vivo]')) return;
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
        formRequest?.abort();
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
