const hospitalJQuery = window.jQuery;

function alCambiarHospital(select, actualizar) {
    if (hospitalJQuery?.fn.select2) {
        hospitalJQuery(select).on('change.hospital', actualizar);
    } else {
        select.addEventListener('change', actualizar);
    }
}

function opcionesHospital(select) {
    return [...select.options].map((opcion) => opcion.cloneNode(true));
}

function mostrarOpcionesHospital(select, opciones) {
    const anterior = select.value;
    select.replaceChildren(...opciones.map((opcion) => opcion.cloneNode(true)));
    select.value = opciones.some((opcion) => opcion.value === anterior) ? anterior : '';
    if (hospitalJQuery?.fn.select2) {
        hospitalJQuery(select).trigger('change.select2');
    }
}

for (const cama of document.querySelectorAll('[data-hosp-bed]')) {
    const form = cama.form;
    const unidad = form.elements.namedItem('unidad');
    const espacio = form.querySelector('[data-hosp-location]');
    const aviso = form.querySelector('[data-hosp-bed-notice]');
    const opcionesCamas = opcionesHospital(cama);
    const opcionesEspacios = opcionesHospital(espacio);

    const actualizarCamas = () => {
        opcionesCamas[0].textContent = espacio.value ? 'Selecciona una cama' : 'Selecciona primero una sala o habitación';
        mostrarOpcionesHospital(cama, opcionesCamas.filter((opcion) =>
            !opcion.value || (opcion.dataset.hospLocation === espacio.value && (!unidad || unidad.value === opcion.dataset.hospUnit))));
        if (unidad) {
            cama.required = Boolean(unidad.value && unidad.value !== 'emergencia');
        }
    };
    const actualizarEspacios = () => {
        opcionesEspacios[0].textContent = unidad && !unidad.value ? 'Selecciona primero una unidad' : 'Selecciona una sala o habitación';
        const visibles = opcionesEspacios.filter((opcion) => !opcion.value || !unidad || opcion.dataset.hospUnit === unidad.value);
        mostrarOpcionesHospital(espacio, visibles);
        aviso.hidden = visibles.length > 1 || (unidad && !unidad.value && opcionesCamas.length > 1);
        aviso.textContent = unidad?.value === 'emergencia'
            ? 'Emergencia no tiene camas disponibles ahora. Puedes registrar el ingreso sin cama.'
            : 'No hay camas disponibles para la selección.';
        actualizarCamas();
    };
    if (unidad) {
        alCambiarHospital(unidad, actualizarEspacios);
    }
    alCambiarHospital(espacio, actualizarCamas);
    actualizarEspacios();
}

for (const form of document.querySelectorAll('[data-hosp-config-bed]')) {
    const { unidad, id_habitacion: espacio } = form.elements;
    const opciones = opcionesHospital(espacio);
    const aviso = form.querySelector('[data-hosp-empty-room]');
    const actualizar = () => {
        opciones[0].textContent = unidad.value ? 'Selecciona un espacio' : 'Selecciona primero una unidad';
        const visibles = opciones.filter((opcion) => !opcion.value || opcion.dataset.hospUnit === unidad.value);
        mostrarOpcionesHospital(espacio, visibles);
        aviso.hidden = !unidad.value || visibles.length > 1;
    };
    alCambiarHospital(unidad, actualizar);
    actualizar();
}

if (hospitalJQuery?.fn.select2) {
    for (const select of document.querySelectorAll('.hosp-main select')) {
        const selector = hospitalJQuery(select).select2({
            width: '100%',
            language: { noResults: () => 'No se encontraron opciones' },
        });
        for (const etiqueta of select.labels ?? []) {
            etiqueta.addEventListener('click', (evento) => {
                if (!evento.target.closest('.select2') && !select.disabled) {
                    evento.preventDefault();
                    selector.select2('open');
                }
            });
        }
    }
}

for (const boton of document.querySelectorAll('[data-hosp-set-time]')) {
    const fecha = boton.form.elements.namedItem('hosp_campos[toma]');
    const reloj = new Intl.DateTimeFormat('en-CA', {
        timeZone: boton.dataset.hospSetTime,
        year: 'numeric', month: '2-digit', day: '2-digit',
        hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
    });
    boton.hidden = false;
    boton.addEventListener('click', () => {
        const partes = Object.fromEntries(reloj.formatToParts(new Date()).map(({ type, value }) => [type, value]));
        fecha.value = partes.year + '-' + partes.month + '-' + partes.day + 'T' + partes.hour + ':' + partes.minute;
        fecha.dispatchEvent(new Event('input', { bubbles: true }));
    });
}

for (const campo of document.querySelectorAll('[data-hosp-uppercase]')) {
    campo.addEventListener('input', (evento) => {
        if (evento.isComposing) return;
        const valor = campo.value.toLocaleUpperCase('es');
        if (valor === campo.value || valor.length > campo.maxLength) return;
        const antes = campo.value;
        const inicio = campo.selectionStart;
        const fin = campo.selectionEnd;
        campo.value = valor;
        campo.setSelectionRange(antes.slice(0, inicio).toLocaleUpperCase('es').length, antes.slice(0, fin).toLocaleUpperCase('es').length);
    });
}

for (const escala of document.querySelectorAll('[data-hosp-glasgow]')) {
    const opciones = [...escala.querySelectorAll('[data-hosp-gcs]')];
    const total = escala.querySelector('[data-hosp-gcs-total]');
    const detalle = escala.querySelector('[data-hosp-gcs-detail]');
    const colores = [...escala.form.querySelectorAll('input[name="nivel"]')];
    const revision = escala.form.querySelector('[data-hosp-gcs-review]');
    const respuestas = () => opciones.map((select) => select.value);
    let valoresAnteriores = respuestas();

    function mostrarGlasgow(valores) {
        if (valores.includes('NV')) {
            total.textContent = '—';
            detalle.textContent = 'Hay un componente no valorable. Se registran las respuestas disponibles.';
        } else if (valores.includes('')) {
            total.textContent = '—';
            detalle.textContent = 'Completa los tres componentes para ver el total.';
        } else {
            total.textContent = valores.reduce((suma, valor) => suma + Number(valor), 0) + ' / 15';
            detalle.textContent = opciones.map((select) => select.dataset.hospGcs + select.value).join(' · ');
        }
    }
    for (const select of opciones) {
        alCambiarHospital(select, () => {
            const valores = respuestas();
            if (valores.every((valor, indice) => valor === valoresAnteriores[indice])) return;

            valoresAnteriores = valores;
            mostrarGlasgow(valores);
            const elegido = colores.find((color) => color.checked);
            if (elegido) elegido.checked = false;
            revision.textContent = valores.every((valor) => valor === '1')
                ? 'Rojo sugerido por ausencia de respuesta ocular, verbal y motora. Confirma o elige otro color según tu valoración.'
                : 'Glasgow cambió. Confirma el mismo color o elige otro según tu valoración.';
        });
    }
    for (const color of colores) {
        color.addEventListener('change', () => { revision.textContent = ''; });
    }
    mostrarGlasgow(valoresAnteriores);
}

for (const form of document.querySelectorAll('[data-hosp-autosave]')) {
    const aviso = form.querySelector('[data-hosp-save-state]');
    const reintentar = form.querySelector('[data-hosp-save-retry]');
    const inicio = document.querySelector('[data-hosp-start]');
    const nuevaToma = form.querySelector('[data-hosp-new-reading]');
    const paneles = document.querySelectorAll('[data-hosp-clinical-panel]');
    const fase = document.querySelector('[data-hosp-current-phase]');
    const prioridad = document.querySelector('[data-hosp-current-priority]');
    const huella = () => JSON.stringify([...new FormData(form)].filter(([campo]) =>
        campo === 'nivel' || campo === 'hosp_detalle' || campo.startsWith('hosp_campos[') || campo.startsWith('hosp_glasgow[')));
    let confirmada = huella();
    let temporizador;
    let enCurso;

    function estado(texto, tipo = '') {
        aviso.textContent = texto;
        aviso.dataset.estado = tipo;
        reintentar.hidden = tipo !== 'error';
    }

    function valido() {
        if (form.elements.accion.value === 'valoracion' && ![...new FormData(form)].some(([campo, valor]) =>
            (campo === 'hosp_detalle' || campo.startsWith('hosp_campos[')) && valor.trim() !== '')) {
            return false;
        }
        return form.checkValidity();
    }

    function programar() {
        clearTimeout(temporizador);
        if (huella() === confirmada && !enCurso) {
            if (aviso.dataset.estado === 'pendiente') estado('Guardado');
            return;
        }
        estado('Cambios pendientes', 'pendiente');
        temporizador = setTimeout(guardar, 850);
    }

    async function guardar() {
        clearTimeout(temporizador);
        if (enCurso) return enCurso;
        const enviada = huella();
        if (enviada === confirmada) return true;
        if (!valido()) {
            estado(form.elements.accion.value === 'triaje' && !form.elements.nivel.value
                ? 'Selecciona la prioridad para guardar el triaje.'
                : 'Completa o revisa los campos para guardar.', 'pendiente');
            return false;
        }
        const datos = new FormData(form);
        datos.set('autoguardado', '1');
        estado('Guardando…', 'pendiente');
        enCurso = (async () => {
            try {
                const respuesta = await fetch(form.action, { method: 'POST', headers: { Accept: 'application/json' }, body: datos });
                const resultado = await respuesta.json();
                if (!respuesta.ok) {
                    const detalle = Object.values(resultado.errors ?? {}).flat()[0];
                    estado(detalle ?? 'No se pudo guardar. Revisa la conexión o la sesión.', 'error');
                    return false;
                }
                form.elements.anterior.value = resultado.registro;
                if (inicio) {
                    inicio.elements.anterior.value = resultado.registro;
                    if (form.elements.accion.value === 'valoracion') inicio.hidden = true;
                }
                fase.textContent = resultado.fase;
                if (resultado.nivel !== null) {
                    prioridad.className = 'hosp-ed-priority hosp-ed-level-' + resultado.nivel;
                    prioridad.textContent = resultado.nivel + ' · ' + resultado.prioridad;
                }
                if (nuevaToma) nuevaToma.hidden = false;
                for (const panel of paneles) {
                    panel.hidden = !resultado.acciones.includes(panel.dataset.hospClinicalPanel);
                }
                confirmada = enviada;
                estado('Guardado');
                return true;
            } catch {
                estado('Sin confirmación de guardado. Revisa la conexión y reintenta.', 'error');
                return false;
            }
        })();
        const exito = await enCurso;
        enCurso = undefined;
        if (exito && huella() !== confirmada) programar();
        return exito;
    }

    async function guardarPendiente() {
        if (enCurso && !await enCurso) return false;
        return guardar();
    }

    form.addEventListener('input', programar);
    form.addEventListener('change', programar);
    if (hospitalJQuery?.fn.select2) {
        hospitalJQuery(form.querySelectorAll('[data-hosp-gcs]')).on('change.hospitalAutosave', programar);
    }
    form.addEventListener('submit', (evento) => {
        evento.preventDefault();
        guardarPendiente();
    });
    reintentar.addEventListener('click', guardarPendiente);
    inicio?.addEventListener('submit', async (evento) => {
        if (huella() === confirmada && !enCurso) return;
        if (!enCurso && !valido()) return;
        evento.preventDefault();
        if (await guardarPendiente() && !inicio.hidden && huella() === confirmada) inicio.requestSubmit();
    });
    document.addEventListener('click', async (evento) => {
        const enlace = evento.target.closest('a[href]');
        if (!enlace || enlace.origin !== location.origin || enlace.target || evento.defaultPrevented
            || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey
            || (huella() === confirmada && !enCurso)) return;
        if (!enCurso && !valido()) return;
        evento.preventDefault();
        if (await guardarPendiente() && huella() === confirmada) location.assign(enlace.href);
    });
    window.addEventListener('beforeunload', (evento) => {
        if (enCurso || huella() !== confirmada) evento.preventDefault();
    });
}

document.querySelectorAll('[data-hosp-open]').forEach((enlace) => {
    enlace.addEventListener('click', (evento) => {
        if (evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) {
            return;
        }
        const formulario = document.getElementById(enlace.dataset.hospOpen);
        if (formulario instanceof HTMLDetailsElement) {
            evento.preventDefault();
            formulario.open = true;
            formulario.querySelector('summary')?.focus({ preventScroll: true });
            window.scrollTo(0, 0);
        }
    });
});

const ingreso = document.querySelector('[data-hosp-admit]');
if (ingreso) {
    const documento = ingreso.elements.hosp_documento;
    const tipo = ingreso.elements.tipo_documento;
    const mensaje = ingreso.querySelector('[data-hosp-message]');
    const identidad = {
        nombre: ingreso.elements.hosp_nombre,
        apellido: ingreso.elements.hosp_apellido,
        nacimiento: ingreso.elements.hosp_nacimiento,
    };
    let peticion;
    let ultimaIdentidad;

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

    documento.addEventListener('input', limpiarIdentidad);
    documento.addEventListener('change', buscarPersona);
    alCambiarHospital(tipo, () => {
        limpiarIdentidad();
        buscarPersona();
    });
    ingreso.querySelector('[data-hosp-lookup]').addEventListener('click', buscarPersona);
}
