(() => {
    const carga = document.querySelector('[data-importacion-carga]');
    if (carga) {
        const boton = carga.querySelector('button[type="submit"]');
        const estadoCarga = carga.querySelector('[data-importacion-carga-estado]');

        carga.addEventListener('submit', async (evento) => {
            if (carga.hasAttribute('data-importacion-rust')) {
                evento.preventDefault();
                const campo = carga.elements.archivo;
                const archivo = campo.files[0];
                const error = carga.querySelector('[data-importacion-error]');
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
                    if (!respuesta.ok) throw new Error(datos.message || 'No se pudo cargar el archivo.');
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
