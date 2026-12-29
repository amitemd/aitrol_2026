const empresaForm = document.querySelector('[data-empresa-inicial][data-ruc-url]');

if (empresaForm) {
    const rucInput = empresaForm.elements.namedItem('ruc');
    const estado = empresaForm.querySelector('#ruc-consulta-estado');
    const detalle = empresaForm.querySelector('[data-ruc-detalle]');
    const opcionales = empresaForm.querySelector('[data-ruc-opcionales]');
    const errorServidor = empresaForm.querySelector('#ruc-error');
    const filas = [...detalle.querySelectorAll('[data-ruc-fila]')];
    const sugeridos = new Map();
    let solicitud;
    let consultado = '';

    function mensaje(texto, tipo = '') {
        estado.textContent = texto;
        estado.hidden = !texto;
        estado.classList.toggle('is-error', tipo === 'error');
        estado.classList.toggle('is-success', tipo === 'success');
        rucInput.setAttribute('aria-invalid', String(tipo === 'error'));
        rucInput.setAttribute('aria-describedby', 'ruc-ayuda ruc-consulta-estado');
        if (errorServidor) errorServidor.hidden = true;
    }

    function limpiarSugerencias() {
        for (const [campo, valor] of sugeridos) {
            const input = empresaForm.elements.namedItem(campo);
            if (input.value === valor) input.value = '';
        }
        sugeridos.clear();
        detalle.hidden = true;
        detalle.open = false;
    }

    rucInput.addEventListener('input', () => {
        solicitud?.abort();
        solicitud = undefined;
        consultado = '';
        rucInput.setCustomValidity('');
        limpiarSugerencias();
        mensaje('');
    });

    async function consultar() {
        const identificacion = rucInput.value.trim();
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
        const controller = new AbortController();
        solicitud = controller;
        const valoresPrevios = new Map(['razon_social', 'nombre_comercial', 'direccion'].map(campo => [campo, empresaForm.elements.namedItem(campo).value]));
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
                rucInput.value = ficha.ruc;
                consultado = ficha.ruc;
                for (const [campo, anterior] of valoresPrevios) {
                    const input = empresaForm.elements.namedItem(campo);
                    const valor = ficha.campos[campo];
                    if (valor && !anterior.trim() && input.value === anterior) {
                        input.value = valor;
                        sugeridos.set(campo, valor);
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
                    if (opcionales && (sugeridos.has('nombre_comercial') || sugeridos.has('direccion'))) {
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

    rucInput.addEventListener('blur', consultar);
    empresaForm.addEventListener('submit', event => {
        if (!/^\d{13}$/.test(rucInput.value.trim()) && /^\d{10}$/.test(rucInput.value.trim())) {
            event.preventDefault();
            mensaje(empresaForm.dataset.rucRequiereCompleto, 'error');
            rucInput.focus();
        }
    });
}
