const token = document.querySelector('meta[name="csrf-token"]').content;
const headers = { Accept: 'application/json', 'X-CSRF-TOKEN': token };

document.addEventListener('click', (event) => {
    const button = event.target.closest('[data-confirm]');
    if (button && !window.confirm(button.dataset.confirm)) {
        event.preventDefault();
    }

    const link = event.target.closest('a[href="#nuevo-turno"]');
    if (link) {
        const details = document.getElementById('nuevo-turno');
        details.open = true;
        details.querySelector('[name="amb_documento"]').focus({ preventScroll: true });
    }
});

const admission = document.querySelector('[data-identificar]');
if (admission) {
    const type = admission.elements.tipo_documento;
    const documentInput = admission.elements.amb_documento;
    const name = admission.elements.amb_nombre;
    const surname = admission.elements.amb_apellido;
    const status = admission.querySelector('[data-estado-busqueda]');
    let activeRequest;
    let populated = false;

    function clearLookup() {
        activeRequest?.abort();
        status.textContent = '';
        if (populated) {
            name.value = '';
            surname.value = '';
            name.readOnly = false;
            surname.readOnly = false;
            populated = false;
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
                name.value = paciente.nombre;
                surname.value = paciente.apellido ?? '';
                name.readOnly = true;
                surname.readOnly = true;
                populated = true;
                status.textContent = 'Persona encontrada.';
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
