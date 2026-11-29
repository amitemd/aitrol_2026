document.querySelectorAll('[data-hosp-open]').forEach((enlace) => {
    enlace.addEventListener('click', () => {
        const formulario = document.querySelector(enlace.hash);
        if (formulario instanceof HTMLDetailsElement) {
            formulario.open = true;
            formulario.querySelector('summary')?.focus({ preventScroll: true });
        }
    });
});

const ingreso = document.querySelector('[data-hosp-admit]');
if (ingreso) {
    const documento = ingreso.elements.hosp_documento;
    const tipo = ingreso.elements.tipo_documento;
    const unidad = ingreso.elements.unidad;
    const cama = ingreso.elements.id_cama;
    const mensaje = ingreso.querySelector('[data-hosp-message]');
    const identidad = {
        nombre: ingreso.elements.hosp_nombre,
        apellido: ingreso.elements.hosp_apellido,
        nacimiento: ingreso.elements.hosp_nacimiento,
    };
    let peticion;
    let ultimaIdentidad;

    function filtrarCamas() {
        for (const grupo of cama.querySelectorAll('[data-hosp-unit]')) {
            grupo.disabled = Boolean(unidad.value && grupo.dataset.hospUnit !== unidad.value);
            grupo.hidden = grupo.disabled;
        }
        if (cama.selectedOptions[0]?.parentElement.disabled) {
            cama.value = '';
        }
        cama.required = Boolean(unidad.value && unidad.value !== 'emergencia');
    }

    function limpiarIdentidad() {
        peticion?.abort();
        if (ultimaIdentidad) {
            for (const campo of Object.values(identidad)) {
                campo.readOnly = false;
                campo.value = '';
            }
        }
        ultimaIdentidad = undefined;
        mensaje.textContent = '';
    }

    async function buscarPersona() {
        const valor = documento.value.trim();
        if (!valor || ultimaIdentidad === tipo.value + ':' + valor) return;
        if (tipo.value === '1' && !/^\d{10}$/.test(valor)) {
            mensaje.textContent = 'La cédula debe tener 10 dígitos.';
            return;
        }
        peticion?.abort();
        const consulta = new AbortController();
        peticion = consulta;
        mensaje.textContent = 'Buscando en Personas…';
        try {
            const respuesta = await fetch(ingreso.dataset.hospAdmit, {
                method: 'POST',
                headers: {
                    'Accept': 'application/json',
                    'Content-Type': 'application/json',
                    'X-CSRF-TOKEN': ingreso.elements._token.value,
                },
                body: JSON.stringify({ tipo_documento: tipo.value, hosp_documento: valor }),
                signal: consulta.signal,
            });
            if (!respuesta.ok) {
                mensaje.textContent = respuesta.status === 422
                    ? 'Revisa el tipo y número de identificación.'
                    : 'No se pudo consultar Personas. Puedes reintentar la búsqueda.';
                return;
            }
            const { persona } = await respuesta.json();
            if (consulta.signal.aborted) return;
            ultimaIdentidad = tipo.value + ':' + valor;
            mensaje.textContent = persona ? 'Persona encontrada. Se vinculará su ficha al ingreso.' : 'Persona nueva. Completa los datos para registrarla.';
            if (persona) {
                for (const [dato, campo] of Object.entries(identidad)) {
                    campo.value = persona[dato] ?? '';
                    campo.readOnly = true;
                }
            }
        } catch (error) {
            if (error.name !== 'AbortError') {
                mensaje.textContent = 'No se pudo consultar Personas. Puedes reintentar la búsqueda.';
            }
        }
    }

    unidad.addEventListener('change', filtrarCamas);
    documento.addEventListener('input', limpiarIdentidad);
    documento.addEventListener('change', buscarPersona);
    tipo.addEventListener('change', () => {
        limpiarIdentidad();
        buscarPersona();
    });
    ingreso.querySelector('[data-hosp-lookup]').addEventListener('click', buscarPersona);
    filtrarCamas();
}
