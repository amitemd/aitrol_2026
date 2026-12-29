(() => {
    'use strict';

    const preparados = new WeakSet();
    const propietarioDialogo = Symbol.for('aitrol.dialogo.propietario');

    function preparar(contenedor) {
        if (preparados.has(contenedor)) return;
        preparados.add(contenedor);
        const campo = contenedor.querySelector('[data-identificacion-persona]');
        const lista = contenedor.querySelector('[data-persona-resultados]');
        const estado = contenedor.querySelector('[data-persona-estado]');
        const formulario = campo.form;
        if (!formulario) return;
        const tipo = formulario.elements.namedItem('tipo_identificacion');
        const tipoInicial = tipo?.value;
        const ubicacion = formulario.querySelector('[data-ubicacion]');
        const registroActual = Number(contenedor.dataset.personaRegistro || formulario.dataset.personaRegistro || 0);
        const permiteExistente = contenedor.hasAttribute('data-persona-permitir-existente');
        const usoDocumento = contenedor.hasAttribute('data-persona-uso-documento');
        let solicitud;
        let espera;
        let consultada;
        let duplicado = false;
        let ciudadAplicada = false;
        const aplicados = new Map();

        function informar(mensaje = '', error = false) {
            estado.textContent = mensaje;
            estado.hidden = !mensaje;
            estado.classList.toggle('text-danger', error);
            campo.classList.toggle('is-invalid', error);
            campo.setAttribute('aria-invalid', String(error));
        }

        function cerrar() {
            lista.replaceChildren();
            lista.hidden = true;
            campo.setAttribute('aria-expanded', 'false');
        }

        function limpiarConsulta() {
            clearTimeout(espera);
            solicitud?.abort();
            solicitud = undefined;
            consultada = undefined;
            duplicado = false;
            cerrar();
            informar();
            for (const [entrada, valor] of aplicados) {
                if (entrada.value === valor) entrada.value = '';
            }
            aplicados.clear();
            if (ciudadAplicada) ubicacion?.dispatchEvent(new CustomEvent('aitrol:persona-ciudad', { detail: null }));
            ciudadAplicada = false;
        }

        function identificacion() {
            const numero = campo.value.trim().toUpperCase();
            const seleccionado = tipo?.value || (/^\d{10}$/.test(numero) ? 'cedula' : /^\d{13}$/.test(numero) ? 'ruc' : 'pasaporte');
            const valido = seleccionado === 'cedula' ? /^\d{10}$/.test(numero)
                : seleccionado === 'ruc' ? /^\d{13}$/.test(numero)
                    : /^[A-Z0-9][A-Z0-9-]{2,29}$/.test(numero);
            return { numero, seleccionado, valido, clave: `${seleccionado}:${numero}` };
        }

        function cargarDatos(persona) {
            const { identificacion, id_ciudad, tipo_identificacion, origen, registro, ...datos } = persona;
            if (formulario.matches('[data-usuario-form]')) {
                for (const [agregado, primero, segundo] of [
                    ['nombres', 'primer_nombre', 'segundo_nombre'],
                    ['apellidos', 'primer_apellido', 'segundo_apellido'],
                ]) {
                    if (datos[primero] || datos[segundo] || !datos[agregado]?.trim()) continue;
                    const [inicio, ...resto] = datos[agregado].trim().split(/\s+/);
                    datos[primero] = inicio;
                    datos[segundo] = resto.join(' ');
                }
            }
            if (formulario.elements.namedItem('email_contacto')) {
                datos.email_contacto = datos.email;
                delete datos.email;
            } else if (formulario.elements.namedItem('correo_personal')) {
                datos.correo_personal = datos.email;
                delete datos.email;
            }
            for (const [nombre, valor] of Object.entries(datos)) {
                const entrada = formulario.elements.namedItem(nombre);
                if (!entrada || entrada.type === 'hidden' || valor == null) continue;
                entrada.value = valor;
                aplicados.set(entrada, entrada.value);
            }
            const nombreAnterior = formulario.elements.namedItem('nombres')?.closest('details');
            if (nombreAnterior) nombreAnterior.open = !persona.primer_nombre && Boolean(persona.nombres);
            const nombreAnteriorEmpleado = formulario.querySelector('[data-nombre-anterior-empleado]');
            if (nombreAnteriorEmpleado) nombreAnteriorEmpleado.open = !persona.primer_nombre && Boolean(persona.nombre);
            if (id_ciudad != null) {
                ubicacion?.dispatchEvent(new CustomEvent('aitrol:persona-ciudad', { detail: id_ciudad }));
                ciudadAplicada = true;
            }
        }

        function mostrarRegistro(persona) {
            const registro = persona.registro;
            if (registro.id && registro.id === registroActual) {
                informar('Esta identificación corresponde al registro que estás editando.');
                return;
            }
            if (permiteExistente && registro.activo && !registro.eliminado) {
                cargarDatos(persona);
                informar('Registro encontrado. Puedes utilizar sus datos.');
                return;
            }
            if (!registro.otra_sucursal) cargarDatos(persona);
            duplicado = true;
            let mensaje = registro.otra_sucursal ? 'La persona ya está registrada en otra sucursal de esta empresa.'
                : registro.eliminado || registro.activo === false ? 'Ya existe un registro inactivo o eliminado con esta identificación. Revisa su ficha.'
                    : 'Esta identificación ya está registrada en este módulo.';
            if (registro.nombre) mensaje += ` ${registro.nombre}.`;
            informar(mensaje, true);
            if (registro.url) {
                const enlace = campo.ownerDocument.createElement('a');
                enlace.className = 'btn btn-sm btn-outline-primary mt-1';
                enlace.href = registro.url;
                enlace.textContent = 'Abrir ficha existente';
                lista.append(enlace);
                lista.hidden = false;
            }
        }

        async function buscarExacta() {
            clearTimeout(espera);
            const { numero, seleccionado, valido, clave } = identificacion();
            if (!numero) return;
            if (!valido) {
                solicitud?.abort();
                solicitud = undefined;
                informar(seleccionado === 'cedula' ? 'Ingresa los 10 dígitos de la cédula.'
                    : seleccionado === 'ruc' ? 'Ingresa los 13 dígitos del RUC.'
                        : 'Ingresa un pasaporte válido.', true);
                return;
            }
            if (consultada === clave || solicitud) return;
            // Al editar, los datos propios ya están cargados en la ficha.
            if ((registroActual || !contenedor.hasAttribute('data-persona-registro')) && numero === campo.defaultValue.trim().toUpperCase() && tipoInicial === tipo?.value) return;
            campo.value = numero;
            if (tipo && !tipo.value) {
                tipo.value = seleccionado;
                window.jQuery?.(tipo).trigger('change.select2');
            }
            const controlador = new AbortController();
            solicitud = controlador;
            informar('Buscando identificación…');
            const headers = { Accept: 'application/json', 'Content-Type': 'application/json' };
            const token = formulario.elements.namedItem('_token')?.value;
            if (token) headers['X-CSRF-TOKEN'] = token;
            const datos = { q: numero, tipo: seleccionado, exacta: true };
            const ejercicio = formulario.elements.namedItem('ejercicio')?.value || formulario.elements.namedItem('anio')?.value;
            if (ejercicio) datos.ejercicio = ejercicio;
            try {
                const respuesta = await fetch(contenedor.dataset.selectorPersona, {
                    method: 'POST', headers, body: JSON.stringify(datos), signal: controlador.signal, cache: 'no-store',
                });
                if (controlador.signal.aborted || !contenedor.isConnected || identificacion().clave !== clave) return;
                if (respuesta.status === 404) {
                    consultada = clave;
                    informar(usoDocumento ? 'Identificación nueva. Completa los datos del destinatario.' : 'Identificación nueva. Completa los datos para registrarla.');
                    return;
                }
                if (!respuesta.ok) throw new Error();
                const { data: persona } = await respuesta.json();
                if (controlador.signal.aborted || !contenedor.isConnected || identificacion().clave !== clave) return;
                consultada = clave;
                if (!persona) {
                    informar(usoDocumento ? 'Identificación nueva. Completa los datos del destinatario.' : 'Identificación nueva. Completa los datos para registrarla.');
                    return;
                }
                if (persona.registro) {
                    mostrarRegistro(persona);
                } else {
                    cargarDatos(persona);
                    informar(usoDocumento ? 'Persona encontrada. Revisa los datos del destinatario.' : 'Persona encontrada. Revisa y completa los datos para crear su registro.');
                }
            } catch {
                if (!controlador.signal.aborted && contenedor.isConnected) informar('No se pudo consultar la identificación. Vuelve a intentarlo o completa los datos.', true);
            } finally {
                if (solicitud === controlador) solicitud = undefined;
            }
        }

        campo.addEventListener('input', () => {
            limpiarConsulta();
            const { seleccionado, valido } = identificacion();
            if (valido && seleccionado !== 'pasaporte') espera = setTimeout(buscarExacta, 250);
        });
        campo.addEventListener('blur', buscarExacta);
        campo.addEventListener('keydown', (evento) => {
            if (evento.key === 'Enter') {
                evento.preventDefault();
                void buscarExacta();
            }
        });
        const cambiarTipo = () => { limpiarConsulta(); void buscarExacta(); };
        tipo?.addEventListener('change', cambiarTipo);
        if (tipo && window.jQuery) window.jQuery(tipo).on('select2:select.persona', cambiarTipo);
        formulario.addEventListener('submit', (evento) => {
            if (!solicitud && !duplicado) return;
            evento.preventDefault();
            evento.stopImmediatePropagation();
            if (solicitud) informar('Espera a que finalice la consulta de identificación.');
            if (duplicado) campo.focus();
        }, true);
    }

    function prepararFormularios(raiz) {
        raiz.querySelectorAll('[data-selector-persona]').forEach(preparar);
    }

    prepararFormularios(document);
    function prepararFormulario({ target }) {
        const propietario = target.closest('[data-ajax-dialog]')?.[propietarioDialogo];
        if (!propietario || propietario === window) prepararFormularios(target);
    }
    document.addEventListener('aitrol:form-ready', prepararFormulario);
    document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-ready', prepararFormulario);
})();
