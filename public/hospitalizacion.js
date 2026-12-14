const hospitalJQuery = window.jQuery;

const serviciosHospitalarios = document.querySelector('[data-hosp-service-order]');
if (serviciosHospitalarios) {
    const estado = document.querySelector('[data-hosp-service-status]');
    const tarjetasOrdenables = () => [...serviciosHospitalarios.querySelectorAll(':scope > [data-hosp-service]')];
    const tarjetas = new Map(tarjetasOrdenables().map(tarjeta => [tarjeta.dataset.hospService, tarjeta]));
    let confirmado = [...tarjetas.keys()];
    let pendiente;
    let guardando = false;
    let arrastrada;
    let destino;

    async function guardarOrden() {
        if (guardando) return;
        guardando = true;
        estado.textContent = '';
        try {
            while (pendiente) {
                const orden = pendiente;
                pendiente = undefined;
                const respuesta = await fetch(serviciosHospitalarios.dataset.hospServiceOrder, {
                    method: 'PUT', keepalive: true,
                    headers: {
                        Accept: 'application/json', 'Content-Type': 'application/json',
                        'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]').content,
                    },
                    body: JSON.stringify({ orden }),
                });
                if (!respuesta.ok || respuesta.redirected) throw new Error('Orden no guardado');
                confirmado = orden;
            }
        } catch {
            pendiente = undefined;
            terminarArrastre();
            serviciosHospitalarios.append(...confirmado.map(id => tarjetas.get(id)));
            estado.textContent = 'No se pudo guardar el orden. Vuelve a arrastrar la tarjeta para reintentar.';
        } finally {
            guardando = false;
        }
    }

    function marcarDestino(tarjeta) {
        if (tarjeta === destino) return;
        destino?.removeAttribute('data-hosp-service-target');
        destino = tarjeta;
        destino?.setAttribute('data-hosp-service-target', '');
    }

    function terminarArrastre() {
        arrastrada?.removeAttribute('data-hosp-service-dragging');
        arrastrada = undefined;
        marcarDestino();
    }

    for (const tirador of serviciosHospitalarios.querySelectorAll('[data-hosp-service-grip]')) {
        tirador.hidden = false;
        tirador.addEventListener('dragstart', evento => {
            arrastrada = tirador.closest('[data-hosp-service]');
            evento.dataTransfer.setData('text/plain', arrastrada.dataset.hospService);
            evento.dataTransfer.effectAllowed = 'move';
            evento.dataTransfer.setDragImage(arrastrada, 22, 18);
            arrastrada.setAttribute('data-hosp-service-dragging', '');
        });
    }
    serviciosHospitalarios.addEventListener('dragover', evento => {
        if (!arrastrada) return;
        const tarjeta = evento.target.closest('[data-hosp-service]');
        marcarDestino(tarjeta && tarjeta !== arrastrada ? tarjeta : undefined);
        if (!destino) return;
        evento.preventDefault();
        evento.dataTransfer.dropEffect = 'move';
    });
    serviciosHospitalarios.addEventListener('dragleave', evento => {
        if (!serviciosHospitalarios.contains(evento.relatedTarget)) marcarDestino();
    });
    serviciosHospitalarios.addEventListener('drop', evento => {
        const tarjeta = evento.target.closest('[data-hosp-service]');
        if (!arrastrada || !tarjeta || tarjeta === arrastrada) return;
        evento.preventDefault();
        const haciaAdelante = arrastrada.compareDocumentPosition(tarjeta) & Node.DOCUMENT_POSITION_FOLLOWING;
        if (haciaAdelante) tarjeta.after(arrastrada);
        else tarjeta.before(arrastrada);
        terminarArrastre();
        pendiente = tarjetasOrdenables().map(tarjeta => tarjeta.dataset.hospService);
        void guardarOrden();
    });
    serviciosHospitalarios.addEventListener('dragend', terminarArrastre);
}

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

const agendaModal = document.querySelector('[data-hosp-surgery-dialog]');
if (agendaModal && typeof agendaModal.showModal === 'function') {
    const ficha = document.getElementById('programar-cirugia');
    const cerrar = ficha.querySelector('[data-hosp-surgery-close]');
    agendaModal.append(ficha);
    cerrar.hidden = false;
    cerrar.addEventListener('click', () => agendaModal.close());
    document.querySelector('[data-hosp-surgery-open]').addEventListener('click', (evento) => {
        evento.preventDefault();
        agendaModal.showModal();
    });
    if (ficha.hasAttribute('data-hosp-surgery-auto')) agendaModal.showModal();
}

if (hospitalJQuery?.fn.select2) {
    for (const select of document.querySelectorAll('.hosp-main select')) {
        const rutaPacientes = select.dataset.hospSurgerySearch;
        const dialogo = select.closest('[data-hosp-surgery-dialog]');
        const selector = hospitalJQuery(select).select2({
            width: '100%',
            ...(dialogo ? { dropdownParent: hospitalJQuery(dialogo) } : {}),
            language: { noResults: () => 'No se encontraron opciones', inputTooShort: () => 'Escribe al menos dos caracteres' },
            ...(rutaPacientes ? {
                placeholder: 'Busca por identificación, nombre o estancia',
                minimumInputLength: 2,
                ajax: {
                    url: rutaPacientes,
                    type: 'POST',
                    delay: 300,
                    headers: { 'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]').content },
                    data: (consulta) => ({ q: consulta.term }),
                },
            } : {}),
        });
        if (rutaPacientes) {
            const manual = select.form.querySelector('[data-hosp-surgery-manual]');
            manual.hidden = true;
            manual.querySelector('input').disabled = true;
        }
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

for (const aviso of document.querySelectorAll('[data-hosp-surgery-block]')) {
    const { inicio, preparacion, duracion, limpieza } = aviso.closest('form').elements;
    const formato = new Intl.DateTimeFormat('es-EC', {
        dateStyle: 'short', timeStyle: 'short', timeZone: 'UTC', hourCycle: 'h23',
    });
    const mostrar = () => {
        if (![inicio, preparacion, duracion, limpieza].every((campo) => campo.value && campo.validity.valid)) {
            aviso.textContent = 'Completa la hora y los tiempos para calcular el bloque de quirófano.';
            return;
        }
        const hora = Date.parse(inicio.value + 'Z');
        const desde = new Date(hora - Number(preparacion.value) * 60000);
        const hasta = new Date(hora + (Number(duracion.value) + Number(limpieza.value)) * 60000);
        aviso.textContent = 'Bloque de quirófano · ' + formato.format(desde) + ' a ' + formato.format(hasta);
    };
    for (const campo of [inicio, preparacion, duracion, limpieza]) campo.addEventListener('input', mostrar);
    mostrar();
}

const disponibilidadCirugia = document.querySelector('[data-hosp-surgery-availability]');
if (disponibilidadCirugia) {
    const form = disponibilidadCirugia.closest('form');
    const boton = disponibilidadCirugia.querySelector('[data-hosp-surgery-check]');
    const estado = disponibilidadCirugia.querySelector('[data-hosp-surgery-status]');
    const opciones = disponibilidadCirugia.querySelector('[data-hosp-surgery-slots]');
    const campos = ['estancia', 'quirofano', 'cirujano', 'anestesia', 'inicio', 'preparacion', 'duracion', 'limpieza'];
    let consulta;
    disponibilidadCirugia.hidden = false;

    function limpiarDisponibilidad() {
        consulta?.abort();
        opciones.replaceChildren();
        estado.textContent = '';
        boton.disabled = false;
    }
    for (const campo of campos) {
        const control = form.elements.namedItem(campo);
        if (control.tagName === 'SELECT') alCambiarHospital(control, limpiarDisponibilidad);
        else control.addEventListener('input', limpiarDisponibilidad);
    }
    form.elements.estancia_manual.addEventListener('input', limpiarDisponibilidad);
    boton.addEventListener('click', async () => {
        limpiarDisponibilidad();
        const datos = new FormData();
        for (const campo of campos) {
            const control = form.elements.namedItem(campo);
            const valor = control.value || (campo === 'estancia' ? form.elements.estancia_manual.value : '');
            if (!valor || !control.validity.valid) {
                estado.textContent = 'Selecciona paciente, quirófano, equipo, fecha y duración del bloque.';
                return;
            }
            datos.set(campo, valor);
        }
        const solicitud = new AbortController();
        consulta = solicitud;
        boton.disabled = true;
        estado.textContent = 'Consultando disponibilidad.';
        try {
            const respuesta = await fetch(disponibilidadCirugia.dataset.hospSurgeryAvailability, {
                method: 'POST', body: datos, signal: solicitud.signal,
                headers: { 'X-CSRF-TOKEN': form.elements._token.value, Accept: 'application/json' },
            });
            const resultado = await respuesta.json();
            if (solicitud.signal.aborted) return;
            if (!respuesta.ok) {
                estado.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? 'No se pudo consultar la disponibilidad.';
                return;
            }
            estado.textContent = resultado.bloques.length ? 'Horarios sin cruces registrados. Elige una hora de cirugía.'
                : 'No hay bloques libres en las próximas horas. Cambia la fecha, el equipo o el quirófano.';
            for (const opcion of resultado.bloques) {
                const sugerencia = document.createElement('button');
                sugerencia.type = 'button';
                sugerencia.className = 'amb-btn amb-small';
                sugerencia.textContent = opcion.etiqueta;
                sugerencia.addEventListener('click', () => {
                    form.elements.inicio.value = opcion.hora;
                    form.elements.inicio.dispatchEvent(new Event('input', { bubbles: true }));
                    form.elements.inicio.focus();
                });
                opciones.append(sugerencia);
            }
        } catch {
            if (!solicitud.signal.aborted) estado.textContent = 'No se pudo consultar la disponibilidad.';
        } finally {
            if (!solicitud.signal.aborted) boton.disabled = false;
        }
    });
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
    const form = escala.form;
    const opciones = [...escala.querySelectorAll('[data-hosp-gcs]')];
    const total = escala.querySelector('[data-hosp-gcs-total]');
    const detalle = escala.querySelector('[data-hosp-gcs-detail]');
    const criterio = form.querySelector('[data-hosp-triage]');
    const umbral = Number(criterio.dataset.glasgowUmbral);
    const campos = Object.fromEntries([...criterio.querySelectorAll('[data-hosp-triage-field]')]
        .map((campo) => [campo.dataset.hospTriageField, campo]));
    const bloqueRecursos = criterio.querySelector('[data-hosp-triage-resources]');
    const vitales = [...form.querySelectorAll('[data-hosp-triage-vital]')];
    const colores = [...form.querySelectorAll('input[name="nivel"]')];
    const revision = form.querySelector('[data-hosp-gcs-review]');
    const confirmar = form.querySelector('[data-hosp-confirm-priority]');
    const bloqueJustificacion = form.querySelector('[data-hosp-triage-override]');
    const justificacion = bloqueJustificacion.querySelector('textarea');
    const respuestas = () => opciones.map((select) => select.value).join('|');
    let valoresAnteriores = respuestas();
    let motivoAnterior = campos.motivo.value;
    let vitalesRevisados;
    let sugerencia;

    function mostrarGlasgow(valores) {
        if (valores.includes('NV')) {
            total.textContent = '—';
            detalle.textContent = 'Hay un componente no valorable. Se registran las respuestas disponibles.';
        } else if (valores.includes('')) {
            total.textContent = '—';
            detalle.textContent = 'Completa los tres componentes para ver el total.';
        } else {
            const puntos = valores.reduce((suma, valor) => suma + Number(valor), 0);
            total.textContent = puntos + ' / 15';
            detalle.textContent = opciones.map((select) => select.dataset.hospGcs + select.value).join(' · ');
            return puntos;
        }
        return null;
    }

    function evaluar(puntos) {
        const { motivo, hallazgo, recursos } = campos;
        if (puntos !== null && puntos < umbral) return ['1', 'Glasgow menor de ' + umbral];
        if (['1', '2', '3'].includes(hallazgo.value)) return [hallazgo.value, hallazgo.selectedOptions[0].textContent];
        if (!motivo.value) return ['', 'Selecciona el motivo principal'];
        if (!hallazgo.value) return ['', 'Registra el hallazgo de mayor urgencia'];
        if (puntos === null) return ['', 'Completa Glasgow o clasifica según tu valoración'];
        if (puntos !== 15) return ['', 'Revisa Glasgow y asigna la prioridad clínica'];
        const vitalPendiente = vitales.find((campo) => !campo.value.trim() || !campo.validity.valid);
        if (vitalPendiente) return ['', 'Revisa ' + vitalPendiente.getAttribute('aria-label')];
        if (!recursos.value) return ['', 'Indica los recursos previstos'];
        return [recursos.value, recursos.selectedOptions[0].textContent];
    }

    function mostrarEleccion() {
        const elegido = colores.find((color) => color.checked);
        const requiereMotivo = Boolean(sugerencia && elegido && elegido !== sugerencia);
        bloqueJustificacion.hidden = !requiereMotivo;
        justificacion.disabled = !requiereMotivo;
        justificacion.required = requiereMotivo;
    }

    function actualizar(inicial = false, cambioVital = false) {
        const valores = respuestas();
        const cambioGlasgow = valores !== valoresAnteriores;
        const cambioMotivo = campos.motivo.value !== motivoAnterior;
        valoresAnteriores = valores;
        motivoAnterior = campos.motivo.value;
        const lectura = vitales.map((campo) => campo.value.trim()).join('|');
        if (cambioVital && vitalesRevisados !== undefined && lectura !== vitalesRevisados) {
            campos.hallazgo.value = '';
            if (hospitalJQuery?.fn.select2) hospitalJQuery(campos.hallazgo).trigger('change.select2');
        }
        vitalesRevisados = campos.hallazgo.value === '0' && vitales.every((campo) => campo.value.trim() && campo.validity.valid)
            ? lectura : undefined;
        if (!inicial && campos.hallazgo.value !== '0' && !bloqueRecursos.hidden) {
            campos.recursos.value = '';
            if (hospitalJQuery?.fn.select2) hospitalJQuery(campos.recursos).trigger('change.select2');
        }
        bloqueRecursos.hidden = campos.hallazgo.value !== '0';
        campos.recursos.disabled = bloqueRecursos.hidden;
        const [nivel, razon] = evaluar(mostrarGlasgow(valores.split('|')));
        const nueva = colores.find((color) => color.value === nivel);
        const cambioSugerencia = nueva !== sugerencia || cambioGlasgow || (cambioMotivo && Number(nivel) >= 4);
        if (inicial ? nueva && !colores.some((color) => color.checked) : cambioSugerencia) {
            for (const color of colores) color.checked = color === nueva;
            confirmar.hidden = !nueva;
            justificacion.value = '';
        }
        sugerencia = nueva;
        revision.textContent = sugerencia
            ? 'Sugerencia · ' + nivel + ' ' + sugerencia.dataset.color + ' · ' + razon
            : 'Sugerencia pendiente · ' + razon;
        mostrarEleccion();
    }

    for (const select of [...opciones, ...Object.values(campos)]) {
        alCambiarHospital(select, () => actualizar());
    }
    for (const vital of vitales) {
        vital.addEventListener('input', () => actualizar(false, true));
        vital.addEventListener('change', () => actualizar(false, true));
    }
    for (const color of colores) {
        color.addEventListener('change', () => {
            confirmar.hidden = true;
            mostrarEleccion();
        });
    }
    confirmar.addEventListener('click', () => {
        sugerencia.focus();
        sugerencia.dispatchEvent(new Event('change', { bubbles: true }));
    });
    actualizar(true);
}

for (const form of document.querySelectorAll('[data-hosp-autosave]')) {
    const aviso = form.querySelector('[data-hosp-save-state]');
    const reintentar = form.querySelector('[data-hosp-save-retry]');
    const confirmarPrioridad = form.querySelector('[data-hosp-confirm-priority]');
    const justificacion = form.querySelector('[name="hosp_clasificacion[justificacion]"]');
    const inicio = document.querySelector('[data-hosp-start]');
    const nuevaToma = form.querySelector('[data-hosp-new-reading]');
    const paneles = document.querySelectorAll('[data-hosp-clinical-panel]');
    const fase = document.querySelector('[data-hosp-current-phase]');
    const prioridad = document.querySelector('[data-hosp-current-priority]');
    const huella = () => JSON.stringify([...new FormData(form)].filter(([campo]) =>
        campo === 'nivel' || campo === 'hosp_detalle' || campo.startsWith('hosp_campos[')
        || campo.startsWith('hosp_glasgow[') || campo.startsWith('hosp_clasificacion[')));
    let confirmada = huella();
    let temporizador;
    let enCurso;

    function estado(texto, tipo = '') {
        aviso.textContent = texto;
        aviso.dataset.estado = tipo;
        reintentar.hidden = tipo !== 'error';
    }

    function valido() {
        if (confirmarPrioridad && !confirmarPrioridad.hidden) return false;
        if (justificacion?.required && !justificacion.value.trim()) return false;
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
            estado(confirmarPrioridad && !confirmarPrioridad.hidden
                ? 'Confirma el nivel sugerido o selecciona otro para guardar el triaje.'
                : justificacion?.required && !justificacion.value.trim()
                ? 'Explica el motivo del cambio de prioridad.'
                : form.elements.accion.value === 'triaje' && !form.elements.nivel.value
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
        hospitalJQuery(form.querySelectorAll('[data-hosp-gcs], [data-hosp-triage-field]')).on('change.hospitalAutosave', programar);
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

const panelOrdenes = document.querySelector('[data-hosp-order-panel]');
if (panelOrdenes) {
    const registroClinico = document.querySelector('[data-hosp-clinical-content]');
    const contenido = panelOrdenes.querySelector('[data-hosp-order-content]');
    const volver = panelOrdenes.querySelector('[data-hosp-order-back]');
    let seleccion;
    let peticion;

    function cerrarOrdenes() {
        peticion?.abort();
        panelOrdenes.hidden = true;
        registroClinico.hidden = false;
        seleccion.removeAttribute('aria-current');
        seleccion.closest('.amb-clinical-card')?.classList.remove('amb-card-open');
        seleccion.focus();
        seleccion = undefined;
    }

    volver.addEventListener('click', cerrarOrdenes);
    for (const enlace of document.querySelectorAll('[data-hosp-order-preview]')) {
        enlace.addEventListener('click', async (evento) => {
            if (evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
            evento.preventDefault();
            if (seleccion === enlace) {
                cerrarOrdenes();
                return;
            }

            peticion?.abort();
            seleccion?.removeAttribute('aria-current');
            seleccion?.closest('.amb-clinical-card')?.classList.remove('amb-card-open');
            seleccion = enlace;
            enlace.setAttribute('aria-current', 'true');
            enlace.closest('.amb-clinical-card')?.classList.add('amb-card-open');
            const consulta = new AbortController();
            peticion = consulta;
            const aviso = document.createElement('p');
            aviso.className = 'amb-muted';
            aviso.setAttribute('role', 'status');
            aviso.textContent = 'Cargando registros.';
            contenido.replaceChildren(aviso);
            registroClinico.hidden = true;
            panelOrdenes.hidden = false;
            volver.focus();
            try {
                const respuesta = await fetch(enlace.dataset.hospOrderPreview, { signal: consulta.signal, cache: 'no-store' });
                if (!respuesta.ok || respuesta.redirected) throw new Error('Vista de órdenes no disponible');
                const html = await respuesta.text();
                if (!consulta.signal.aborted) contenido.innerHTML = html;
            } catch {
                if (consulta.signal.aborted) return;
                aviso.textContent = 'No se pudo cargar la sección. Puedes entrar directamente al servicio.';
                const acceso = document.createElement('a');
                acceso.href = enlace.href;
                acceso.textContent = 'Abrir opción';
                aviso.append(' ', acceso);
            }
        });
    }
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
