const empresaForm = document.querySelector('[data-empresa-inicial][data-ruc-url]');

if (empresaForm) {
    const rucInput = empresaForm.elements.namedItem('ruc');
    const estado = empresaForm.querySelector('#ruc-consulta-estado');
    const detalle = empresaForm.querySelector('[data-ruc-detalle]');
    const opcionales = empresaForm.querySelector('[data-ruc-opcionales]');
    const errorServidor = empresaForm.querySelector('#ruc-error');
    const filas = [...detalle.querySelectorAll('[data-ruc-fila]')];
    const camposCatastro = ['razon_social', 'nombre_comercial', 'direccion'];
    const normalizar = valor => /^\d{10}$/.test(valor) ? valor + '001' : valor;
    let ultimoValor = rucInput.defaultValue.trim();
    let titular = normalizar(ultimoValor);
    let solicitud;
    let consultado = '';

    function mensaje(texto, tipo = '') {
        estado.textContent = texto;
        estado.hidden = !texto;
        estado.classList.toggle('is-error', tipo === 'error');
        estado.classList.toggle('is-success', tipo === 'success');
        rucInput.setAttribute('aria-invalid', String(tipo === 'error'));
        rucInput.setAttribute('aria-describedby', 'ruc-ayuda ruc-consulta-estado');
    }

    function revisarCambio() {
        const valor = rucInput.value.trim();
        if (valor === ultimoValor) return;
        ultimoValor = valor;
        solicitud?.abort();
        solicitud = undefined;
        consultado = '';
        rucInput.setCustomValidity('');
        detalle.hidden = true;
        detalle.open = false;
        mensaje('');
        if (errorServidor) errorServidor.hidden = true;
    }

    function cambiarTitular(ruc) {
        // Tras un rechazo, los valores recibidos del servidor también pertenecen al RUC anterior.
        if (titular && titular !== ruc) {
            for (const campo of [...camposCatastro, 'email', 'telefono']) {
                const input = empresaForm.elements.namedItem(campo);
                input.value = '';
                const error = empresaForm.querySelector('#' + campo + '-error');
                if (error) {
                    error.hidden = true;
                    input.removeAttribute('aria-invalid');
                    input.removeAttribute('aria-describedby');
                }
            }
        }
        titular = ruc;
    }

    async function consultar() {
        revisarCambio();
        const identificacion = rucInput.value.trim();
        if (errorServidor && !errorServidor.hidden) return;
        if (!identificacion) {
            rucInput.setCustomValidity('');
            mensaje('');
            return;
        }
        if (!/^\d{10}(?:\d{3})?$/.test(identificacion)) {
            rucInput.setCustomValidity(empresaForm.dataset.rucInvalido);
            mensaje(empresaForm.dataset.rucInvalido, 'error');
            return;
        }
        rucInput.setCustomValidity('');
        if (identificacion === consultado || solicitud) return;
        const ruc = normalizar(identificacion);
        cambiarTitular(ruc);
        const controller = new AbortController();
        solicitud = controller;
        const valoresPrevios = new Map(camposCatastro.map(campo => [campo, empresaForm.elements.namedItem(campo).value]));
        mensaje(empresaForm.dataset.rucBuscando);
        try {
            const cuerpo = new URLSearchParams({ruc: identificacion});
            const token = empresaForm.elements.namedItem('_token');
            if (token) cuerpo.set('_token', token.value);
            const respuesta = await fetch(empresaForm.dataset.rucUrl, {
                method: 'POST',
                headers: {Accept: 'application/json'},
                body: cuerpo,
                signal: controller.signal,
            });
            if (controller.signal.aborted || rucInput.value.trim() !== identificacion) return;
            if (respuesta.redirected || [401, 403, 419].includes(respuesta.status)) {
                mensaje(empresaForm.dataset.rucSesion, 'error');
                return;
            }
            if (!respuesta.ok) {
                if (respuesta.status === 503) {
                    const fallo = await respuesta.json().catch(() => null);
                    if (controller.signal.aborted || rucInput.value.trim() !== identificacion) return;
                    if (fallo?.estado === 'motor_desactualizado') {
                        mensaje(empresaForm.dataset.rucMotorDesactualizado || empresaForm.dataset.rucServicio, 'error');
                        return;
                    }
                }
                mensaje([404, 405, 500, 502, 503, 504].includes(respuesta.status)
                    ? empresaForm.dataset.rucServicio : empresaForm.dataset.rucErrorConsulta, 'error');
                return;
            }
            const resultado = await respuesta.json();
            if (controller.signal.aborted || rucInput.value.trim() !== identificacion) return;
            const provinciasConError = (resultado.provincias_con_error ?? []).map(provincia => provincia.replaceAll('_', ' '));
            const avisoIncompleto = provinciasConError.length
                ? `${empresaForm.dataset.rucIncompleto} (${provinciasConError.join(', ')})` : '';
            if (resultado.estado === 'encontrado') {
                const ficha = resultado.datos;
                if (ficha.ruc !== ruc || !ficha.campos) {
                    mensaje(empresaForm.dataset.rucErrorConsulta, 'error');
                    return;
                }
                rucInput.value = ficha.ruc;
                ultimoValor = ficha.ruc;
                consultado = ficha.ruc;
                let mostrarOpcionales = false;
                for (const [campo, anterior] of valoresPrevios) {
                    const input = empresaForm.elements.namedItem(campo);
                    const valor = ficha.campos[campo];
                    if (valor && !anterior.trim() && input.value === anterior) {
                        input.value = valor;
                        if (campo !== 'razon_social') mostrarOpcionales = true;
                    }
                }
                for (const fila of filas) {
                    const valor = ficha[fila.dataset.rucFila];
                    fila.hidden = valor === null || valor === undefined || valor === '';
                    fila.querySelector('[data-ruc-valor]').textContent = fila.hidden ? '' : valor;
                }
                detalle.hidden = false;
                if (!empresaForm.hasAttribute('data-ruc-compacto')) {
                    detalle.open = true;
                    if (opcionales && mostrarOpcionales) {
                        opcionales.open = true;
                    }
                }
                const texto = ficha.estado ? `${empresaForm.dataset.rucEncontrado} (${ficha.estado})` : empresaForm.dataset.rucEncontrado;
                mensaje([texto, avisoIncompleto].filter(Boolean).join(' '), 'success');
            } else {
                if (resultado.estado === 'sin_catastro') {
                    const texto = identificacion.length === 10 ? `${empresaForm.dataset.rucSinCatastro} ${empresaForm.dataset.rucRequiereCompleto}` : empresaForm.dataset.rucSinCatastro;
                    mensaje(texto);
                } else if (resultado.estado === 'catastro_incompleto') {
                    mensaje(avisoIncompleto || empresaForm.dataset.rucIncompleto, 'error');
                } else {
                    consultado = identificacion;
                    mensaje(identificacion.length === 10 ? empresaForm.dataset.rucNoAsociado : empresaForm.dataset.rucNoEncontrado);
                }
            }
        } catch (error) {
            if (!controller.signal.aborted) mensaje(empresaForm.dataset.rucErrorConsulta, 'error');
        } finally {
            if (solicitud === controller) solicitud = undefined;
        }
    }

    rucInput.addEventListener('input', revisarCambio);
    rucInput.addEventListener('change', consultar);
    rucInput.addEventListener('blur', consultar);
    empresaForm.addEventListener('submit', event => {
        revisarCambio();
        const valor = rucInput.value.trim();
        if (solicitud || (errorServidor && !errorServidor.hidden)) {
            event.preventDefault();
        } else if (normalizar(valor) !== titular && /^\d{10}(?:\d{3})?$/.test(valor)) {
            // Enter puede enviar el formulario antes de que el RUC pierda el foco.
            event.preventDefault();
            consultar();
        } else if (/^\d{10}$/.test(valor)) {
            event.preventDefault();
            mensaje(empresaForm.dataset.rucRequiereCompleto, 'error');
            rucInput.focus();
        }
    });
}
