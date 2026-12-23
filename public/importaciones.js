(() => {
    const formato = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });

    function preparar(formulario) {
        if (formulario.dataset.importacionPreparada) return;
        formulario.dataset.importacionPreparada = 'true';
        const orden = formulario.elements.id_orden;
        const proveedor = formulario.querySelector('[data-importacion-proveedor]');
        const importes = formulario.querySelectorAll('[data-importacion-importe]');
        const error = formulario.querySelector('[data-importacion-compra-error]');
        const boton = formulario.querySelector('button[type="submit"]');
        let proveedorOrden = null;

        function actualizar(eleccion) {
            proveedorOrden = eleccion?.id_proveedor ?? null;
            if (proveedorOrden && proveedor.value !== proveedorOrden) {
                if (![...proveedor.options].some(opcion => opcion.value === proveedorOrden)) {
                    proveedor.add(new Option(eleccion.proveedor, proveedorOrden));
                }
                window.jQuery(proveedor).val(proveedorOrden).trigger('change.select2');
            }
            for (const importe of importes) {
                const valor = eleccion?.[importe.dataset.importacionImporte];
                importe.textContent = valor == null ? '—' : formato.format(Number(valor));
            }
        }

        if (window.jQuery) {
            const control = window.jQuery(orden);
            control.on('select2:select', evento => actualizar(evento.params.data));
            control.on('select2:clear', () => actualizar(null));
            control.on('change', () => {
                if (!orden.value) actualizar(null);
            });
            window.jQuery(proveedor).on('change', () => {
                if (orden.value && proveedor.value !== proveedorOrden) {
                    control.val(null).trigger('change');
                }
            });
            if (orden.value && control.data('select2')) actualizar(control.select2('data')[0]);
        }

        formulario.addEventListener('submit', async evento => {
            evento.preventDefault();
            if (boton.disabled) return;
            boton.disabled = true;
            error.hidden = true;
            try {
                const respuesta = await fetch(formulario.action, {
                    method: 'POST',
                    headers: { Accept: 'application/json' },
                    body: new URLSearchParams(new FormData(formulario)),
                });
                const resultado = await respuesta.json().catch(() => ({}));
                if (!respuesta.ok || !resultado.data?.id) {
                    error.textContent = Object.values(resultado.errors ?? {}).flat()[0] ?? resultado.message ?? 'No se pudo crear el expediente.';
                    error.hidden = false;
                    return;
                }
                location.assign(formulario.action.replace(/\/$/, '') + '/' + resultado.data.id);
            } catch {
                error.textContent = 'No se pudo confirmar la apertura. Consulta la lista de importaciones antes de reintentar.';
                error.hidden = false;
            } finally {
                boton.disabled = false;
            }
        });
    }

    document.querySelectorAll('[data-importacion-compra]').forEach(preparar);
    document.addEventListener('aitrol:form-ready', ({ target }) => {
        if (target.matches('[data-importacion-compra]')) preparar(target);
    });
})();

(() => {
    const carga = document.querySelector('[data-importacion-carga]');
    if (carga) {
        const boton = carga.querySelector('button[type="submit"]');
        const estadoCarga = carga.querySelector('[data-importacion-carga-estado]');
        const campo = carga.elements.archivo;
        const error = carga.querySelector('[data-importacion-error]');
        const limite = Number(carga.dataset.importacionMax || 0);
        const formatoMb = new Intl.NumberFormat('es', { maximumFractionDigits: 2 });

        function validarTamano() {
            if (!limite || !error) return true;
            const archivo = campo.files[0];
            campo.classList.remove('is-invalid');
            error.hidden = true;
            if (!archivo || archivo.size <= limite) return true;
            error.textContent = `El archivo pesa ${formatoMb.format(archivo.size / 1048576)} MB. El máximo disponible es ${formatoMb.format(limite / 1048576)} MB.`;
            error.hidden = false;
            campo.classList.add('is-invalid');
            return false;
        }

        campo.addEventListener('change', validarTamano);

        carga.addEventListener('submit', async (evento) => {
            if (!validarTamano()) {
                evento.preventDefault();
                return;
            }
            if (carga.hasAttribute('data-importacion-rust')) {
                evento.preventDefault();
                const archivo = campo.files[0];
                if (!archivo || boton.disabled) return;
                error.hidden = true;
                campo.classList.remove('is-invalid');
                boton.disabled = true;
                estadoCarga.hidden = false;
                try {
                    const respuesta = await fetch(carga.action, {
                        method: 'POST',
                        body: archivo,
                        headers: { Accept: 'application/json', 'X-Aitrol-Archivo': encodeURIComponent(archivo.name) },
                        cache: 'no-store',
                        redirect: 'error',
                    });
                    const datos = await respuesta.json().catch(() => ({}));
                    if (!respuesta.ok) {
                        const mensaje = respuesta.status === 413
                            ? 'El servidor rechazó la carga por tamaño. Comprueba el límite de carga del servidor.'
                            : 'No se pudo cargar el archivo.';
                        throw new Error(datos.message || mensaje);
                    }
                    location.replace(carga.action);
                } catch (fallo) {
                    error.textContent = fallo.message || 'No se pudo cargar el archivo.';
                    error.hidden = false;
                    campo.classList.add('is-invalid');
                    estadoCarga.hidden = true;
                    boton.disabled = false;
                }
                return;
            }
            boton.disabled = true;
            estadoCarga.hidden = false;
        });
        window.addEventListener('pageshow', () => {
            boton.disabled = false;
            estadoCarga.hidden = true;
        });
    }

    const formulario = document.querySelector('[data-personas-token]');
    formulario?.addEventListener('submit', async (evento) => {
        evento.preventDefault();
        const boton = formulario.querySelector('button[type="submit"]');
        const error = formulario.querySelector('[data-personas-token-error]');
        const resultado = formulario.querySelector('[data-personas-token-resultado]');
        const campo = resultado.querySelector('input');
        boton.disabled = true;
        error.hidden = true;

        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                body: formulario.hasAttribute('data-importacion-rust')
                    ? new URLSearchParams(new FormData(formulario))
                    : new FormData(formulario),
                headers: { Accept: 'application/json' },
                cache: 'no-store',
                redirect: 'error',
            });
            const datos = await respuesta.json();
            if (!respuesta.ok) {
                throw new Error(datos.errors?.nombre?.[0] ?? datos.message);
            }

            campo.value = datos.token;
            resultado.hidden = false;
            campo.focus();
            campo.select();
        } catch (fallo) {
            error.textContent = fallo.message || 'No se pudo generar el token. Vuelve a intentarlo.';
            error.hidden = false;
        } finally {
            boton.disabled = false;
        }
    });

    const estado = document.querySelector('[data-importacion-estado]');
    if (!estado) {
        return;
    }
    const aviso = document.createElement('p');
    aviso.className = 'alert alert-warning mb-3';
    aviso.setAttribute('role', 'status');
    aviso.hidden = true;
    estado.before(aviso);
    let ultimoEstado = estado.innerHTML.trim();

    async function actualizar() {
        if (!estado.isConnected || !estado.querySelector('[data-importaciones-activas]')) {
            return;
        }

        if (!document.hidden) {
            try {
                const response = await fetch(estado.dataset.importacionEstado, {
                    headers: { 'X-Requested-With': 'XMLHttpRequest' },
                    cache: 'no-store',
                    redirect: 'error',
                    signal: AbortSignal.timeout(10000),
                });
                if (!response.ok) throw new Error();

                const contenido = (await response.text()).trim();
                if (contenido !== ultimoEstado) {
                    const fragmento = document.createElement('template');
                    fragmento.innerHTML = contenido;
                    if (!fragmento.content.querySelector('[data-importaciones-historial]')) throw new Error();
                    estado.replaceChildren(fragmento.content);
                    ultimoEstado = contenido;
                }
                aviso.hidden = true;
                aviso.textContent = '';
            } catch {
                if (aviso.hidden) {
                    aviso.hidden = false;
                    aviso.textContent = 'No se pudo actualizar el historial. Se muestra el último estado recibido. Volveremos a consultar automáticamente.';
                }
            }
        }

        setTimeout(actualizar, 2000);
    }

    setTimeout(actualizar, 2000);
})();
