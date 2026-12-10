const token = document.querySelector('meta[name="csrf-token"]').content;
const headers = { Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest', 'X-CSRF-TOKEN': token };

document.addEventListener('click', (event) => {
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
            const selector = $(select).select2({ width: '100%', placeholder: select.dataset.placeholder, allowClear: true });
            select.labels?.[0]?.addEventListener('click', (event) => {
                event.preventDefault();
                if (!select.disabled) {
                    selector.select2('open');
                }
            });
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
            const response = await fetch(catalogEndpoint.content, { headers, cache: 'no-store' });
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

const notasPendientes = new Map();

document.addEventListener('click', async (event) => {
    const enlace = event.target.closest('[data-imprimir-receta]');
    if (!enlace || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || notasPendientes.size === 0) return;

    event.preventDefault();
    const vista = window.open('', '_blank');
    if (vista) vista.opener = null;
    if ((await Promise.all([...notasPendientes.values()].map((guardar) => guardar()))).every(Boolean)) {
        (vista ?? window).location.assign(enlace.href);
    } else {
        vista?.close();
    }
});

window.addEventListener('beforeunload', (event) => {
    if (notasPendientes.size > 0) {
        event.preventDefault();
        event.returnValue = '';
    }
});

function opcionesCie10(campo) {
    return {
        width: '100%',
        placeholder: 'Busca por código o enfermedad',
        minimumInputLength: 2,
        maximumInputLength: 100,
        language: {
            inputTooShort: () => 'Escribe al menos dos caracteres.',
            searching: () => 'Buscando…',
            noResults: () => 'Sin coincidencias.',
            errorLoading: () => 'No se pudo consultar CIE-10.',
        },
        ajax: {
            url: campo.dataset.cie10,
            dataType: 'json',
            delay: 250,
            data: (params) => ({ q: (params.term ?? '').trim(), page: params.page ?? 1 }),
        },
    };
}

function prepararNota(form) {
    const estado = form.querySelector('[data-nota-estado]');
    const reintentar = form.querySelector('[data-nota-reintentar]');
    const nueva = form.querySelector('[data-nota-nueva]');
    const diagnosticos = form.querySelector('[data-cie10]');
    const tipoDiagnostico = form.elements.amb_tipo_diagnostico;
    const medicamento = form.querySelector('[data-medicamentos]');
    const pauta = form.querySelector('[data-pauta-receta]');
    const cantidadLetras = form.querySelector('[data-cantidad-letras]');
    const textos = form.querySelectorAll('[data-nota-texto]');
    const $ = window.jQuery;
    let temporizador;
    let envio;
    let paquete;
    let cambios = 0;
    let guardados = 0;

    async function guardar() {
        clearTimeout(temporizador);
        if (envio) {
            await envio;
        } else if (cambios !== guardados) {
            envio = enviar();
            await envio;
            envio = null;
        }
        return cambios === guardados;
    }

    async function enviar() {
        while (guardados !== cambios) {
            paquete ??= { cambios, datos: new FormData(form) };
            estado.textContent = 'Guardando…';
            reintentar.hidden = true;
            try {
                const respuesta = await fetch(form.action, { method: 'POST', headers, body: paquete.datos });
                if (respuesta.status === 422) {
                    const error = await respuesta.json();
                    const anterior = paquete.cambios;
                    paquete = null;
                    if (!error.errors.revision_nota && anterior !== cambios) {
                        continue;
                    }
                    estado.textContent = Object.values(error.errors).flat().join(' ');
                    return;
                }
                if (!respuesta.ok || respuesta.redirected) {
                    throw new Error('Autoguardado no confirmado');
                }
                const nota = await respuesta.json();
                form.elements.revision.value = nota.revision;
                form.dataset.siguiente = nota.siguiente;
                guardados = paquete.cambios;
                paquete = null;
                actualizarTarjetasFicha();
                if (guardados === cambios) {
                    notasPendientes.delete(form);
                    estado.textContent = nota.incompleto ? 'Borrador guardado · completa los campos de la nota' : 'Guardado';
                    if (nueva) {
                        nueva.hidden = nota.incompleto;
                    }
                    if (cantidadLetras) {
                        cantidadLetras.textContent = nota.cantidad_letras || '—';
                    }
                    if (medicamento || form.elements.tipo_registro.value === 'consulta') {
                        actualizarHistorialNotas(form.closest('.amb-records'));
                    }
                    if (medicamento || form.elements.tipo_registro.value === 'consulta') {
                        actualizarVisita();
                    }
                }
            } catch {
                estado.textContent = 'Cambios pendientes. Revisa la conexión o la sesión.';
                reintentar.hidden = false;
                return;
            }
        }
    }

    function programar() {
        cambios++;
        notasPendientes.set(form, guardar);
        if (nueva) {
            nueva.hidden = true;
        }
        estado.textContent = 'Cambios pendientes…';
        clearTimeout(temporizador);
        temporizador = setTimeout(guardar, 700);
    }

    function calcularCantidad() {
        const campos = form.elements;
        const personalizada = campos.amb_frecuencia_tipo.value === 'personalizada';
        for (const [selector, campo, oculto] of [
            ['[data-frecuencia-horas]', campos.amb_intervalo_horas, personalizada],
            ['[data-frecuencia-texto]', campos.amb_frecuencia, !personalizada],
            ['[data-frecuencia-tomas]', campos.amb_total_tomas, !personalizada],
        ]) {
            pauta.querySelector(selector).hidden = oculto;
            campo.disabled = oculto;
        }
        const bloque = pauta.querySelector('[data-pauta-calculo]');
        const frecuencia = personalizada ? campos.amb_total_tomas : campos.amb_intervalo_horas;
        const tomas = personalizada ? frecuencia.valueAsNumber : campos.amb_duracion_dias.valueAsNumber * 24 / frecuencia.valueAsNumber;
        const total = Math.round(campos.amb_dosis.valueAsNumber * 1000) * tomas / 1000;
        const completa = campos.amb_unidad_dosis.value && [campos.amb_dosis, campos.amb_duracion_dias, frecuencia]
            .every((campo) => campo.value && campo.validity.valid);
        const cantidad = pauta.querySelector('[data-cantidad-receta]');
        const nuevaCantidad = completa && Number.isInteger(tomas) && total > 0 && total <= 999999 ? String(total) : '';
        if (cantidad.value !== nuevaCantidad) {
            cantidadLetras.textContent = '—';
        }
        cantidad.value = nuevaCantidad;
        pauta.querySelector('[data-unidad-cantidad]').value = campos.amb_unidad_dosis.value
            ? campos.amb_unidad_dosis.selectedOptions[0].textContent : '';
        bloque.hidden = !completa || Boolean(nuevaCantidad);
        bloque.textContent = !Number.isInteger(tomas)
            ? 'El intervalo y la duración no dan un número entero de tomas. Usa la pauta personalizada para indicar el total de tomas.'
            : 'La cantidad calculada está fuera del rango permitido.';
    }

    if (pauta) {
        pauta.addEventListener('input', (event) => {
            if (event.target.matches('[type="number"]')) {
                calcularCantidad();
                programar();
            }
        });
        pauta.addEventListener('change', (event) => {
            if (event.target.matches('select')) {
                calcularCantidad();
                programar();
            }
        });
        calcularCantidad();
    }

    for (const campo of textos) {
        function editar(event) {
            if (event.isComposing) {
                return;
            }
            const { value, selectionStart, selectionEnd, selectionDirection } = campo;
            const mayusculas = value.toLocaleUpperCase('es');
            if (mayusculas !== value) {
                campo.value = mayusculas;
                campo.setSelectionRange(value.slice(0, selectionStart).toLocaleUpperCase('es').length,
                    value.slice(0, selectionEnd).toLocaleUpperCase('es').length, selectionDirection);
            }
            programar();
        }
        campo.addEventListener('input', editar);
        campo.addEventListener('compositionend', editar);
    }
    tipoDiagnostico?.addEventListener('change', programar);
    if (diagnosticos && $?.fn.select2) {
        const opciones = opcionesCie10(diagnosticos);
        $(diagnosticos).select2({
            ...opciones,
            maximumSelectionLength: 20,
            language: {
                ...opciones.language,
                maximumSelected: () => 'Puedes seleccionar hasta 20 diagnósticos.',
                removeAllItems: () => 'Quitar todos',
            },
        }).on('change', programar);
    } else if (diagnosticos) {
        diagnosticos.addEventListener('change', programar);
        estado.textContent = 'El buscador CIE-10 no está disponible. La nota se puede seguir editando.';
    }
    if (medicamento && $?.fn.select2) {
        $(medicamento).select2({
            width: '100%',
            placeholder: 'Busca por genérico, marca o código',
            minimumInputLength: 2,
            maximumInputLength: 80,
            allowClear: true,
            language: {
                inputTooShort: () => 'Escribe al menos dos caracteres.',
                searching: () => 'Buscando…',
                noResults: () => 'Sin coincidencias.',
                errorLoading: () => 'No se pudo consultar el vademécum.',
            },
            ajax: {
                url: medicamento.dataset.medicamentos,
                dataType: 'json',
                delay: 300,
                data: (params) => ({ q: (params.term ?? '').trim(), page: params.page ?? 1 }),
            },
        }).on('change', programar);
    } else if (medicamento) {
        estado.textContent = 'El buscador de medicamentos no está disponible.';
    }
    nueva?.addEventListener('click', () => {
        if (!medicamento) {
            actualizarHistorialNotas(form.closest('.amb-records'));
        }
        form.elements.clave.value = form.dataset.siguiente;
        form.elements.revision.value = '0';
        for (const campo of textos) {
            campo.value = '';
        }
        if (medicamento) {
            medicamento.value = '';
            $?.(medicamento).trigger('change.select2');
            for (const campo of pauta.querySelectorAll('select, input[type="number"]')) {
                campo.value = campo.name === 'amb_frecuencia_tipo' ? 'horas' : '';
            }
            if (cantidadLetras) {
                cantidadLetras.textContent = '—';
            }
            calcularCantidad();
        }
        nueva.hidden = true;
        estado.textContent = medicamento ? 'Nuevo medicamento · autoguardado activo' : 'Nueva evolución · autoguardado activo';
        if (medicamento && $?.fn.select2) {
            $(medicamento).select2('open');
        } else {
            textos[0].focus();
        }
    });
    reintentar.addEventListener('click', guardar);
    form.addEventListener('submit', (event) => {
        event.preventDefault();
        guardar();
    });
}

const consultasHistorialNotas = new WeakMap();

async function actualizarHistorialNotas(panel) {
    const historial = panel?.querySelector('[data-historial-notas]');
    if (!historial) {
        return;
    }
    consultasHistorialNotas.get(panel)?.abort();
    const solicitud = new AbortController();
    consultasHistorialNotas.set(panel, solicitud);
    try {
        const respuesta = await fetch(historial.dataset.historialNotas, { headers, cache: 'no-store', signal: solicitud.signal });
        if (respuesta.ok && !respuesta.redirected) {
            const { panel: contenido } = await respuesta.json();
            const fragmento = document.createElement('template');
            fragmento.innerHTML = contenido;
            const lista = fragmento.content.querySelector('[data-historial-notas]');
            if (lista && !solicitud.signal.aborted) {
                historial.replaceWith(lista);
            }
        }
    } catch {
        // El autoguardado ya se confirmó. La lista se actualizará al recargar la ficha.
    }
}

document.addEventListener('submit', async (event) => {
    const form = event.target;
    if (event.defaultPrevented || (event.submitter?.value !== 'atendido' && !form.matches('[data-eliminar-receta]')) || notasPendientes.size === 0) {
        return;
    }
    event.preventDefault();
    if ((await Promise.all([...notasPendientes.values()].map((guardar) => guardar()))).every(Boolean)) {
        form.requestSubmit(event.submitter);
    }
});

function prepararControlesClinicos(root) {
    for (const form of root.querySelectorAll('[data-autoguardar]')) {
        prepararNota(form);
    }
    for (const picker of root.querySelectorAll('[data-catalogo]')) {
        const form = picker.closest('form');
        const input = picker.querySelector('[data-catalogo-busqueda]');
        const results = picker.querySelector('[data-catalogo-resultados]');
        const optionButton = picker.querySelector('[data-catalogo-opcion]').content.firstElementChild;
        let request;
        picker.querySelector('[data-catalogo-consultar]').addEventListener('click', async () => {
            request?.abort();
            const pending = new AbortController();
            request = pending;
            const url = new URL(picker.dataset.catalogo);
            url.searchParams.set('q', input.value.trim());
            results.textContent = 'Buscando…';
            try {
                const response = await fetch(url, { headers, signal: pending.signal });
                if (!response.ok) {
                    throw new Error('Consulta fallida');
                }
                const entries = await response.json();
                if (pending.signal.aborted) {
                    return;
                }
                results.textContent = entries.length ? '' : 'Sin coincidencias.';
                for (const entry of entries) {
                    const button = optionButton.cloneNode(true);
                    button.querySelector('span').textContent = entry.nombre;
                    button.addEventListener('click', async () => {
                        if (form.elements.tipo_registro.value === 'orden_lab') {
                            const detalle = form.elements.amb_detalle;
                            const examenes = new Set([detalle.value, entry.detalle || entry.nombre]
                                .flatMap((texto) => texto.split(/\r?\n/).map((linea) => linea.trim()).filter(Boolean)));
                            const agrupados = [...examenes].join('\n');
                            if (agrupados.length > detalle.maxLength) {
                                results.textContent = 'La orden alcanzó el límite de texto. Revisa los exámenes antes de agregar más.';
                                return;
                            }
                            form.elements.amb_titulo.value ||= entry.nombre;
                            detalle.value = agrupados;
                            detalle.focus();
                            return;
                        }
                        if (form.elements.amb_titulo.value || form.elements.amb_detalle.value) {
                            const confirmacion = await window.aitrolAlertas.presentar({
                                icon: 'warning', titleText: 'Reemplazar el contenido',
                                text: '¿Reemplazar el título y el detalle del formulario?',
                                showCancelButton: true, confirmButtonText: 'Reemplazar', cancelButtonText: 'Cancelar',
                                focusCancel: true,
                            });
                            if (!confirmacion.isConfirmed) return;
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
    for (const form of root.querySelectorAll('[data-preserve]')) {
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
}

prepararControlesClinicos(document);

const editorAntecedentes = document.querySelector('[data-antecedente-modal]');
if (editorAntecedentes) {
    const destino = document.querySelector('[data-ficha-antecedentes]');
    const cargando = document.querySelector('[data-antecedente-cargando]');
    let apertura;
    let selectorCie10;

    function prepararCie10Antecedentes(form) {
        const campo = form.querySelector('[data-cie10]');
        if (!campo) {
            return null;
        }
        const $ = window.jQuery;
        const estado = form.querySelector('[data-antecedente-cie10-estado]');
        if (!$?.fn.select2) {
            campo.disabled = true;
            estado.textContent = 'El buscador CIE-10 no está disponible.';
            estado.hidden = false;
            return null;
        }
        const lista = form.querySelector('[data-antecedentes-cie10]');
        const plantilla = form.querySelector('[data-antecedente-cie10-plantilla]');
        selectorCie10 = $(campo).select2({ ...opcionesCie10(campo), dropdownParent: $(editorAntecedentes) });
        selectorCie10.on('select2:select.antecedentes', ({ params }) => {
            const { id, text } = params.data;
            selectorCie10.val(null).trigger('change');
            let opcion = [...lista.querySelectorAll('[data-antecedente-codigo]')]
                .find((actual) => actual.value === id)?.closest('[data-antecedente-opcion]');
            if (!opcion) {
                opcion = plantilla.content.firstElementChild.cloneNode(true);
                opcion.querySelector('[data-antecedente-codigo]').value = id;
                opcion.querySelector('[data-antecedente-etiqueta]').textContent = text;
                lista.append(opcion);
            }
            (opcion.querySelector('[data-antecedente-paciente], [data-parentesco]') ?? opcion.querySelector('[data-antecedente-nota]')).focus();
        });
        return campo.nextElementSibling.querySelector('.select2-selection');
    }

    destino.addEventListener('click', async (event) => {
        const boton = event.target.closest('[data-editar-antecedente]');
        if (!boton) {
            return;
        }
        apertura?.abort();
        apertura = new AbortController();
        const { signal } = apertura;
        editorAntecedentes.replaceChildren(cargando.content.cloneNode(true));
        editorAntecedentes.showModal();
        try {
            const respuesta = await fetch(boton.dataset.editarAntecedente, { headers, signal, cache: 'no-store' });
            if (!respuesta.ok || respuesta.redirected) {
                throw new Error('Formulario de antecedentes no disponible');
            }
            const { formulario } = await respuesta.json();
            if (!signal.aborted) {
                editorAntecedentes.innerHTML = formulario;
                const selector = prepararCie10Antecedentes(editorAntecedentes.querySelector('[data-antecedente-form]'));
                (selector ?? editorAntecedentes.querySelector('[data-buscar-antecedente], textarea'))?.focus();
            }
        } catch {
            if (!signal.aborted) {
                editorAntecedentes.querySelector('[role="status"]').textContent = 'No se pudo abrir el formulario. Cierra la ventana e inténtalo de nuevo.';
            }
        }
    });

    editorAntecedentes.addEventListener('cancel', (event) => {
        if (editorAntecedentes.querySelector('[aria-busy="true"]')) {
            event.preventDefault();
        }
    });
    editorAntecedentes.addEventListener('close', () => {
        if (!editorAntecedentes.open) {
            apertura?.abort();
            selectorCie10?.off('.antecedentes').select2('destroy');
            selectorCie10 = null;
        }
    });
    editorAntecedentes.addEventListener('click', (event) => {
        if (event.target.closest('[data-cerrar-antecedente]')) {
            editorAntecedentes.close();
        }
        if (event.target.closest('[data-limpiar-antecedente]')) {
            editorAntecedentes.querySelector('[data-antecedentes-cie10]')?.replaceChildren();
            for (const campo of editorAntecedentes.querySelectorAll('input[type="checkbox"]')) {
                campo.checked = campo.hasAttribute('data-antecedente-paciente');
            }
            for (const detalle of editorAntecedentes.querySelectorAll('[data-antecedente-detalle]')) {
                detalle.hidden = true;
                detalle.querySelector('[data-antecedente-nota]').value = '';
                detalle.querySelector('[data-detalles-familiares]')?.replaceChildren();
            }
        }
        const quitar = event.target.closest('[data-quitar-antecedente]');
        if (quitar) {
            quitar.closest('[data-antecedente-opcion]').remove();
            editorAntecedentes.querySelector('.select2-selection')?.focus();
        }
    });
    editorAntecedentes.addEventListener('change', (event) => {
        const campo = event.target;
        if (campo.matches('[data-antecedente-check]')) {
            const detalle = campo.closest('[data-antecedente-opcion]').querySelector('[data-antecedente-detalle]');
            detalle.hidden = !campo.checked;
            for (const familiar of detalle.querySelectorAll('[data-detalle-familiar]')) {
                familiar.disabled = detalle.hidden || familiar.hidden;
            }
        }
        if (campo.matches('[data-antecedente-paciente]:checked')) {
            const detalle = campo.closest('[data-antecedente-detalle]');
            for (const familiar of detalle.querySelectorAll('[data-parentesco]:checked')) {
                familiar.checked = false;
                familiar.dispatchEvent(new Event('change', { bubbles: true }));
            }
        }
        if (campo.matches('[data-parentesco]')) {
            const detalle = campo.closest('[data-antecedente-detalle]');
            const paciente = detalle.querySelector('[data-antecedente-paciente]');
            if (paciente && campo.checked) {
                paciente.checked = false;
            }
            const lista = detalle.querySelector('[data-detalles-familiares]');
            let familiar = [...lista.children].find((registro) => registro.dataset.detalleFamiliar === campo.value);
            if (campo.checked && !familiar) {
                familiar = detalle.querySelector('[data-detalle-familiar-plantilla]').content.firstElementChild.cloneNode(true);
                familiar.dataset.detalleFamiliar = campo.value;
                familiar.querySelector('[data-detalle-familiar-titulo]').textContent = campo.value;
                lista.append(familiar);
            }
            if (familiar) {
                familiar.hidden = !campo.checked;
                familiar.disabled = familiar.hidden;
            }
        }
    });
    editorAntecedentes.addEventListener('input', (event) => {
        if (!event.target.matches('[data-buscar-antecedente]')) {
            return;
        }
        const normalizar = (texto) => texto.toLowerCase().normalize('NFD').replace(/\p{M}+/gu, '');
        const filtro = normalizar(event.target.value.trim());
        for (const grupo of editorAntecedentes.querySelectorAll('[data-antecedente-grupo]')) {
            for (const opcion of grupo.querySelectorAll('[data-antecedente-opcion]')) {
                opcion.hidden = !normalizar(opcion.querySelector('[data-antecedente-check]').value).includes(filtro);
            }
            grupo.hidden = !grupo.querySelector('[data-antecedente-opcion]:not([hidden])');
        }
        editorAntecedentes.querySelector('[data-antecedente-sin-resultados]').hidden = Boolean(
            editorAntecedentes.querySelector('[data-antecedente-grupo]:not([hidden])'),
        );
    });
    editorAntecedentes.addEventListener('submit', async (event) => {
        event.preventDefault();
        const form = event.target;
        if (form.getAttribute('aria-busy') === 'true') {
            return;
        }
        const error = form.querySelector('[data-antecedente-error]');
        const botones = form.querySelectorAll('button');
        const cuerpo = form.querySelector('.amb-antecedente-contenido');
        const seleccion = [...form.querySelectorAll('[data-antecedente-check]:checked')].map((campo) => {
            const opcion = campo.closest('[data-antecedente-opcion]');
            const paciente = opcion.querySelector('[data-antecedente-paciente]');
            const parentescos = [...opcion.querySelectorAll('[data-parentesco]:checked')].map((familiar) => familiar.value);
            const familiares = [...opcion.querySelectorAll('[data-detalle-familiar]:not([hidden])')].map((familiar) => ({
                parentesco: familiar.dataset.detalleFamiliar,
                referencia: familiar.querySelector('[data-familiar-referencia]').value,
                situacion: familiar.querySelector('[data-familiar-situacion]').value,
                edad_diagnostico: familiar.querySelector('[data-familiar-edad]').value,
                nota: familiar.querySelector('[data-familiar-nota]').value,
            }));
            return {
                ...(campo.hasAttribute('data-antecedente-codigo') ? { codigo: campo.value } : { nombre: campo.value }),
                detalle: opcion.querySelector('[data-antecedente-nota]').value,
                ...(paciente ? { paciente: paciente.checked } : {}),
                ...(opcion.querySelector('[data-parentesco]') ? { parentescos, familiares } : {}),
            };
        });
        error.hidden = true;
        form.setAttribute('aria-busy', 'true');
        cuerpo.inert = true;
        botones.forEach((boton) => { boton.disabled = true; });
        try {
            const respuesta = await fetch(form.action, {
                method: 'POST',
                headers: { ...headers, 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    clave: form.elements.clave.value,
                    revision: form.elements.revision.value,
                    amb_observacion: form.elements.amb_observacion.value,
                    amb_seleccion: seleccion,
                }),
            });
            if (respuesta.status === 422) {
                const datos = await respuesta.json();
                error.textContent = Object.values(datos.errors).flat().join(' ');
                error.hidden = false;
                return;
            }
            if (!respuesta.ok || respuesta.redirected) {
                throw new Error('No se confirmó el guardado');
            }
            const { antecedentes } = await respuesta.json();
            editorAntecedentes.close();
            destino.innerHTML = antecedentes;
            actualizarTarjetasFicha();
            [...destino.querySelectorAll('[data-editar-antecedente]')].find((boton) => boton.dataset.editarAntecedente === form.action)?.focus();
        } catch {
            error.textContent = 'No se confirmó el guardado. Inténtalo de nuevo.';
            error.hidden = false;
        } finally {
            form.removeAttribute('aria-busy');
            cuerpo.inert = false;
            botones.forEach((boton) => { boton.disabled = false; });
        }
    });
}

const ficha = document.querySelector('[data-panel-activo]');
const panelTrabajo = ficha?.querySelector('#panel-clinico');
const panelConsulta = ficha?.querySelector('#panel-consulta');
const selectoresFicha = ficha?.querySelectorAll('[data-selector-ficha]') ?? [];
const avisoNavegacion = document.querySelector('[data-ficha-navegacion-aviso]');
const navegacionesClinicas = new WeakMap();
let urlTrabajo = ficha && new URL(ficha.dataset.urlTrabajo);
for (const selector of selectoresFicha) {
    selector.addEventListener('toggle', () => {
        if (!selector.open || !ficha.dataset.panelConsulta) return;
        for (const otro of selectoresFicha) {
            if (otro !== selector) otro.open = false;
        }
    });
    selector.addEventListener('pointerenter', (event) => {
        if (event.pointerType === 'mouse' && ficha.dataset.panelConsulta) selector.open = true;
    });
    selector.addEventListener('pointerleave', (event) => {
        if (event.pointerType === 'mouse' && ficha.dataset.panelConsulta && !selector.contains(document.activeElement)) {
            selector.open = false;
        }
    });
    selector.addEventListener('keydown', (event) => {
        if (event.key === 'Escape' && selector.open && ficha.dataset.panelConsulta) {
            event.preventDefault();
            selector.open = false;
            selector.querySelector('summary').focus();
        }
    });
}
let consultaTarjetas;
let tarjetasActualizadas = false;

function mostrarTarjetasFicha({ conteos, resumenes = {} }) {
    for (const tarjeta of ficha.querySelectorAll('[data-ficha-tarjeta]')) {
        const seccion = tarjeta.dataset.fichaTarjeta;
        const resumen = resumenes[seccion];
        const ultimo = tarjeta.querySelector('[data-ficha-ultimo]');
        const contador = tarjeta.querySelector('[data-ficha-conteo]');
        ultimo.hidden = !resumen;
        ultimo.querySelector('[data-ficha-detalle]').textContent = resumen?.detalle ?? '';
        ultimo.querySelector('[data-ficha-meta]').textContent = resumen ? [resumen.fecha, resumen.autor].filter(Boolean).join(' · ') : '';
        if (seccion === 'proximos') {
            contador.textContent = resumen ? 'Próximo turno' : 'Sin turnos próximos';
        } else {
            const total = conteos[seccion] ?? 0;
            contador.textContent = total === 0 ? 'Sin registros' : total + (total === 1 ? ' registro' : ' registros');
        }
    }
}

async function actualizarTarjetasFicha() {
    if (!ficha?.dataset.conteosUrl) {
        return;
    }
    consultaTarjetas?.abort();
    const solicitud = new AbortController();
    consultaTarjetas = solicitud;
    try {
        const respuesta = await fetch(ficha.dataset.conteosUrl, { headers, cache: 'no-store', signal: solicitud.signal });
        if (!respuesta.ok || respuesta.redirected) {
            return;
        }
        const datos = await respuesta.json();
        if (!solicitud.signal.aborted) {
            mostrarTarjetasFicha(datos);
            tarjetasActualizadas = true;
        }
    } catch {
        // El valor anterior sigue disponible hasta la próxima actualización.
    }
}

for (const destino of document.querySelectorAll('[data-ficha-fragmento]')) {
    cargarFicha(destino);
}

function actualizarNavFicha() {
    const activo = ficha.dataset.panelActivo;
    const consulta = ficha.dataset.panelConsulta;
    ficha.dataset.fichaVista = consulta ? 'dividida' : 'habitual';
    panelConsulta.hidden = !consulta;
    for (const selector of selectoresFicha) selector.open = !consulta;
    for (const tarjeta of ficha.querySelectorAll('.amb-clinical-card')) {
        const principal = tarjeta.querySelector('.amb-card-principal');
        const ver = tarjeta.querySelector('.amb-card-ver');
        const id = principal.dataset.panelNavegacion;
        const abierta = id === activo;
        const consultada = id === consulta;
        const destino = new URL(principal.href);
        if (abierta) {
            destino.searchParams.delete('panel');
            destino.hash = '';
            principal.setAttribute('aria-current', 'page');
            principal.setAttribute('aria-label', 'Cerrar ' + principal.dataset.panelTitulo);
        } else {
            destino.searchParams.set('panel', id);
            destino.hash = 'panel-clinico';
            principal.removeAttribute('aria-current');
            principal.removeAttribute('aria-label');
        }
        principal.href = destino;
        const destinoConsulta = new URL(ver.href);
        destinoConsulta.searchParams.set('principal', activo);
        ver.href = destinoConsulta;
        tarjeta.classList.toggle('amb-card-open', abierta || consultada);
        if (consultada) ver.setAttribute('aria-current', 'page');
        else ver.removeAttribute('aria-current');
    }
    for (const campo of document.querySelectorAll('.amb-patient-actions [name="panel"]')) campo.value = activo;
    const cerrar = panelConsulta.querySelector('[data-cerrar-consulta]');
    if (cerrar) cerrar.href = urlTrabajo;
}

ficha?.addEventListener('click', async (event) => {
    const enlace = event.target.closest('a[data-panel-navegacion], a[data-cerrar-consulta], #panel-consulta [data-tabla-paginacion] a');
    if (!enlace || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) {
        return;
    }
    event.preventDefault();
    avisoNavegacion.hidden = true;
    if (enlace.hasAttribute('data-cerrar-consulta')) {
        navegacionesClinicas.get(panelConsulta)?.abort();
        ficha.dataset.panelConsulta = '';
        panelConsulta.replaceChildren();
        panelConsulta.removeAttribute('aria-busy');
        actualizarNavFicha();
        window.history.replaceState(null, '', urlTrabajo);
        enfocarPanelFicha(panelTrabajo);
        return;
    }

    const url = new URL(enlace.href);
    const actual = url.searchParams.get('panel') || 'resumen';
    const consultar = actual !== 'resumen' && url.searchParams.get('vista') === 'dividida';
    const panel = consultar ? panelConsulta : panelTrabajo;
    if (consultar) url.searchParams.set('principal', ficha.dataset.panelActivo);
    if (actual === 'resumen') {
        url.hash = '';
        url.searchParams.delete('panel');
    }
    const fragmento = new URL(url);
    fragmento.searchParams.set('fragmento', 'panel');
    fragmento.hash = '';
    navegacionesClinicas.get(panel)?.abort();
    const solicitud = new AbortController();
    navegacionesClinicas.set(panel, solicitud);

    if (!consultar && (!(await Promise.all([...notasPendientes.values()].map((guardar) => guardar()))).every(Boolean) || solicitud.signal.aborted)) {
        return;
    }
    panel.setAttribute('aria-busy', 'true');
    try {
        const respuesta = await fetch(fragmento, { headers, cache: 'no-store', signal: solicitud.signal });
        if (!respuesta.ok || respuesta.redirected) {
            throw new Error('Sección no disponible');
        }
        const { panel: contenido } = await respuesta.json();
        if (solicitud.signal.aborted) {
            return;
        }
        if (!consultar && notasPendientes.size > 0) {
            return;
        }
        const $ = window.jQuery;
        if ($?.fn.select2) {
            $(panel.querySelectorAll('.select2-hidden-accessible')).select2('destroy');
        }
        panel.innerHTML = contenido;
        if (consultar) {
            ficha.dataset.panelConsulta = actual;
        } else {
            ficha.dataset.panelActivo = actual;
            urlTrabajo = url;
        }
        actualizarNavFicha();
        prepararControlesClinicos(panel);
        const ubicacion = !consultar && ficha.dataset.panelConsulta ? new URL(window.location.href) : url;
        if (ficha.dataset.panelConsulta) ubicacion.searchParams.set('principal', ficha.dataset.panelActivo);
        window.history.replaceState(null, '', ubicacion);
        if (actual === 'resumen' && !ficha.dataset.panelConsulta) {
            document.getElementById('amb-titulo-ficha')?.focus({ preventScroll: true });
            window.scrollTo({ top: 0, left: 0, behavior: 'instant' });
            return;
        }
        enfocarPanelFicha(panel);
    } catch {
        if (solicitud.signal.aborted) return;
        avisoNavegacion.textContent = 'No se pudo abrir la sección. Vuelve a intentarlo.';
        avisoNavegacion.hidden = false;
    } finally {
        if (navegacionesClinicas.get(panel) === solicitud) {
            panel.setAttribute('aria-busy', 'false');
        }
    }
});

function enfocarPanelFicha(panel) {
    const titulo = panel.querySelector('h2');
    if (!titulo) return;
    titulo.tabIndex = -1;
    titulo.focus({ preventScroll: true });
    const limites = titulo.getBoundingClientRect();
    if (limites.top < parseFloat(getComputedStyle(panel).scrollMarginTop) || limites.bottom > window.innerHeight) {
        panel.scrollIntoView({ block: 'start' });
    }
}

let consultaVisita;

async function actualizarVisita() {
    const destino = document.querySelector('[data-ficha-visita]');
    if (!destino) return;

    consultaVisita?.abort();
    const solicitud = new AbortController();
    consultaVisita = solicitud;
    try {
        const respuesta = await fetch(destino.dataset.fichaVisita, { headers, cache: 'no-store', signal: solicitud.signal });
        if (respuesta.ok && !respuesta.redirected) {
            const { visita } = await respuesta.json();
            if (!solicitud.signal.aborted) {
                const respaldoAbierto = destino.querySelector('.amb-visita-respaldo')?.open;
                destino.innerHTML = visita;
                if (respaldoAbierto) destino.querySelector('.amb-visita-respaldo').open = true;
            }
        }
    } catch {
        // La nota ya fue guardada. El resumen se volverá a consultar al recargar la ficha.
    }
}

async function cargarFicha(destino) {
    const esPanel = destino === panelTrabajo || destino === panelConsulta;
    try {
        const respuesta = await fetch(destino.dataset.fichaFragmento, { headers, cache: 'no-store' });
        if (!respuesta.ok || respuesta.redirected) {
            throw new Error('Respuesta de ficha no disponible');
        }
        const contenido = await respuesta.json();
        if (esPanel) {
            if (navegacionesClinicas.has(destino) || (destino === panelConsulta && destino.hidden)) {
                return;
            }
            destino.innerHTML = contenido.panel;
            prepararControlesClinicos(destino);
        } else {
            destino.innerHTML = contenido.alergias;
            document.querySelector('[data-ficha-triaje]').innerHTML = contenido.triaje;
            document.querySelector('[data-ficha-antecedentes]').innerHTML = contenido.antecedentes;
            if (!consultaVisita) document.querySelector('[data-ficha-visita]').innerHTML = contenido.visita;

            if (!tarjetasActualizadas) {
                mostrarTarjetasFicha(contenido);
            }
        }
    } catch {
        if (esPanel && (navegacionesClinicas.has(destino) || destino.hidden)) {
            return;
        }
        destino.querySelector('[data-ficha-aviso]').textContent = 'No se pudo cargar esta información.';
        destino.querySelector('[data-ficha-alternativa]').hidden = false;
        if (!esPanel) {
            const antecedentes = document.querySelector('[data-ficha-antecedentes]');
            antecedentes.querySelector('[data-ficha-aviso]').textContent = 'No se pudieron cargar los antecedentes.';
            antecedentes.querySelector('[data-ficha-alternativa]').hidden = false;
            const visita = document.querySelector('[data-ficha-visita]');
            const avisoVisita = visita.querySelector('[data-ficha-aviso]');
            if (avisoVisita) {
                avisoVisita.textContent = 'No se pudo cargar la visita.';
                visita.querySelector('[data-ficha-alternativa]').hidden = false;
            }
            if (!tarjetasActualizadas) {
                for (const contador of document.querySelectorAll('[data-ficha-conteo]')) {
                    contador.textContent = 'Resumen no disponible';
                }
            }
        }
    } finally {
        if (!esPanel || !navegacionesClinicas.has(destino)) {
            destino.setAttribute('aria-busy', 'false');
        }
    }
}
