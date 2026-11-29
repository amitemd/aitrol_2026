const token = document.querySelector('meta[name="csrf-token"]').content;
const headers = { Accept: 'application/json', 'X-CSRF-TOKEN': token };

document.addEventListener('click', (event) => {
    const button = event.target.closest('[data-confirm]');
    if (button && !window.confirm(button.dataset.confirm)) {
        event.preventDefault();
    }
    if (event.target.closest('[data-imprimir]')) {
        window.print();
    }

    if (event.target.closest('[data-abrir-turno]')) {
        const turno = document.getElementById('nuevo-turno');
        turno.open = true;
        turno.querySelector('[name="amb_documento"]').focus({ preventScroll: true });
    }
});

const admission = document.querySelector('[data-identificar]');
if (admission) {
    const type = admission.elements.tipo_documento;
    const documentInput = admission.elements.amb_documento;
    const fields = admission.querySelectorAll('[data-persona]');
    const city = admission.querySelector('[data-persona-ciudad]');
    const status = admission.querySelector('[data-estado-busqueda]');
    const editControl = admission.querySelector('[data-editar-persona-control]');
    const edit = admission.elements.editar_persona;
    const editHelp = admission.querySelector('#amb-editar-persona-ayuda');
    let activeRequest;
    let loadedPerson = null;

    function syncEditing() {
        for (const field of fields) {
            field.disabled = loadedPerson !== null && !edit.checked;
        }
        editHelp.hidden = !edit.checked;
    }

    function fillPerson(person) {
        loadedPerson = person;
        edit.checked = false;
        edit.disabled = person === null;
        editControl.hidden = person === null;
        for (const field of fields) {
            field.value = person?.[field.dataset.persona] ?? '';
        }
        city.hidden = !person?.ciudad;
        syncEditing();
    }

    function clearLookup() {
        activeRequest?.abort();
        status.textContent = '';
        if (loadedPerson !== null) {
            fillPerson(null);
        }
    }

    async function identify() {
        const value = documentInput.value.trim();
        const valid = type.value === '1' ? /^\d{10}$/.test(value) : /^[A-Za-z0-9-]{3,30}$/.test(value);
        if (!valid) {
            status.textContent = type.value === '1' ? 'Ingresa los 10 dígitos de la cédula.' : 'Ingresa un pasaporte válido.';
            return;
        }

        activeRequest?.abort();
        const request = new AbortController();
        activeRequest = request;
        status.textContent = 'Buscando en Personas…';
        try {
            const response = await fetch(admission.dataset.identificar, {
                method: 'POST',
                headers: { ...headers, 'Content-Type': 'application/json' },
                body: JSON.stringify({ tipo_documento: type.value, amb_documento: value }),
                signal: request.signal,
            });
            if (!response.ok) {
                status.textContent = 'La búsqueda no pudo completarse. Inténtalo de nuevo.';
                return;
            }
            const { paciente } = await response.json();
            if (request.signal.aborted) {
                return;
            }
            if (paciente) {
                fillPerson(paciente);
                status.textContent = '';
            } else {
                status.textContent = 'Completa los nombres y apellidos para registrar al paciente.';
            }
        } catch (error) {
            if (error.name !== 'AbortError') {
                status.textContent = 'La búsqueda no pudo completarse. Inténtalo de nuevo.';
            }
        }
    }

    documentInput.addEventListener('input', () => {
        clearLookup();
        if (type.value === '1' && /^\d{10}$/.test(documentInput.value.trim())) {
            identify();
        }
    });
    type.addEventListener('change', clearLookup);
    admission.querySelector('[data-buscar-persona]').addEventListener('click', identify);

    edit.addEventListener('change', () => {
        if (!edit.checked) {
            fillPerson(loadedPerson);
        } else {
            syncEditing();
        }
    });

    admission.addEventListener('formdata', ({ formData }) => {
        if (!edit.checked || loadedPerson === null) {
            return;
        }
        for (const field of fields) {
            if (field.name && field.value === (loadedPerson[field.dataset.persona] ?? '')) {
                formData.delete(field.name);
            }
        }
    });
}

const catalogEndpoint = document.querySelector('meta[name="ambulatorio-catalogos"]');
if (catalogEndpoint) {
    const catalogSelects = document.querySelectorAll('[data-amb-catalogo]');
    const adminLinks = document.querySelectorAll('[data-catalogo-crear]');
    const $ = window.jQuery;
    let refreshCatalogs = false;
    let refreshingCatalogs = false;

    if ($?.fn.select2) {
        for (const select of catalogSelects) {
            $(select).select2({ width: '100%', placeholder: select.dataset.placeholder, allowClear: true });
        }
    }

    for (const link of adminLinks) {
        link.addEventListener('click', () => { refreshCatalogs = true; });
    }

    async function reloadCatalogs() {
        if (!refreshCatalogs || refreshingCatalogs || document.hidden) {
            return;
        }
        refreshingCatalogs = true;
        try {
            const response = await fetch(catalogEndpoint.content, { headers: { Accept: 'application/json' }, cache: 'no-store' });
            if (!response.ok) {
                return;
            }
            const catalogs = await response.json();
            for (const select of catalogSelects) {
                const previous = select.value;
                const key = select.dataset.ambCatalogo;
                select.replaceChildren(new Option(select.dataset.placeholder, ''));
                const groups = new Map();
                for (const item of catalogs[key] ?? []) {
                    let parent = select;
                    if (key === 'consultorio') {
                        const label = Number(item.es_quirofano) ? 'Quirófanos' : 'Consultorios';
                        if (!groups.has(label)) {
                            const group = document.createElement('optgroup');
                            group.label = label;
                            groups.set(label, group);
                            select.append(group);
                        }
                        parent = groups.get(label);
                    }
                    parent.append(new Option(item.nombre, item.nombre));
                }
                select.value = Array.from(select.options).some((option) => option.value === previous) ? previous : '';
                if ($?.fn.select2) {
                    $(select).trigger('change.select2');
                }
            }
            for (const link of adminLinks) {
                const kind = link.dataset.catalogoCrear;
                const spaces = catalogs.consultorio ?? [];
                link.hidden = kind === 'quirofano' ? spaces.some((item) => Number(item.es_quirofano))
                    : kind === 'consultorio' ? spaces.some((item) => !Number(item.es_quirofano)) : Boolean(catalogs[kind]?.length);
            }
            refreshCatalogs = false;
        } catch {
            // Se conservan las opciones cargadas si la actualización falla.
        } finally {
            refreshingCatalogs = false;
        }
    }

    document.addEventListener('visibilitychange', reloadCatalogs);
    window.addEventListener('focus', reloadCatalogs);
}

for (const picker of document.querySelectorAll('[data-catalogo]')) {
    const form = picker.closest('form');
    const input = picker.querySelector('[data-catalogo-busqueda]');
    const results = picker.querySelector('[data-catalogo-resultados]');
    let request;

    picker.querySelector('[data-catalogo-consultar]').addEventListener('click', async () => {
        request?.abort();
        const pending = new AbortController();
        request = pending;
        const url = new URL(picker.dataset.catalogo);
        url.searchParams.set('q', input.value.trim());
        results.textContent = 'Buscando…';

        try {
            const response = await fetch(url, { headers: { Accept: 'application/json' }, signal: pending.signal });
            if (!response.ok) {
                throw new Error('Consulta fallida');
            }
            const entries = await response.json();
            if (pending.signal.aborted) {
                return;
            }
            results.textContent = entries.length ? '' : 'Sin coincidencias.';
            for (const entry of entries) {
                const button = document.createElement('button');
                button.type = 'button';
                button.className = 'amb-btn amb-small';
                button.textContent = entry.nombre;
                button.addEventListener('click', () => {
                    if ((form.elements.amb_titulo.value || form.elements.amb_detalle.value)
                        && !window.confirm('¿Reemplazar el título y el detalle del formulario?')) {
                        return;
                    }
                    form.elements.amb_titulo.value = entry.nombre;
                    form.elements.amb_detalle.value = entry.detalle;
                    form.elements.amb_detalle.focus();
                });
                results.append(button);
            }
        } catch (error) {
            if (error.name !== 'AbortError') {
                results.textContent = 'No se pudo consultar el catálogo.';
            }
        }
    });
}

for (const form of document.querySelectorAll('[data-preserve]')) {
    form.addEventListener('submit', async (event) => {
        event.preventDefault();
        const errorBox = form.querySelector('[data-form-error]');
        const button = form.querySelector('button[type="submit"], button:not([type])');
        if (button.disabled) {
            return;
        }
        errorBox.hidden = true;
        button.disabled = true;
        try {
            const response = await fetch(form.action, { method: 'POST', headers, body: new FormData(form) });
            if (response.ok && !response.redirected) {
                const { destino } = await response.json();
                window.location.assign(destino);
                return;
            }
            const validation = response.status === 422 ? await response.json() : null;
            errorBox.textContent = validation
                ? Object.values(validation.errors).flat().join(' ')
                : 'El registro sigue en el formulario. Revisa tu sesión e inténtalo de nuevo.';
        } catch {
            errorBox.textContent = 'No se pudo confirmar el guardado. Inténtalo de nuevo.';
        } finally {
            button.disabled = false;
        }
        errorBox.hidden = false;
    });
}
