(() => {
    if (document.documentElement.hasAttribute('data-fd-inicializado')) return;
    document.documentElement.setAttribute('data-fd-inicializado', '');
    document.querySelectorAll('[data-formulario-diseno]').forEach((formulario) => {
        if (formulario.dataset.editorInicializado) return;
        formulario.dataset.editorInicializado = 'true';

        const campos = formulario.querySelector('[data-formulario-campos]');
        const agregar = formulario.querySelector('[data-formulario-agregar]');
        const plantilla = formulario.querySelector('[data-formulario-plantilla]');
        const total = formulario.querySelector('[data-formulario-total]');
        const maximo = Number(formulario.dataset.maxCampos || 30);
        let indice = campos.childElementCount;

        function actualizarBotones() {
            const cantidad = campos.childElementCount;
            agregar.disabled = cantidad >= maximo;
            if (total) total.textContent = `${cantidad} de ${maximo} campos`;
            campos.querySelectorAll('[data-formulario-quitar]').forEach((boton) => {
                boton.disabled = cantidad <= 1;
            });
        }

        agregar.addEventListener('click', () => {
            if (agregar.disabled) return;
            const campo = plantilla.content.cloneNode(true);
            campo.querySelectorAll('[id], [for], [name]').forEach((elemento) => {
                for (const atributo of ['id', 'for', 'name']) {
                    const valor = elemento.getAttribute(atributo);
                    if (valor) elemento.setAttribute(atributo, valor.replace('__IDX__', String(indice)));
                }
            });
            campos.append(campo);
            indice++;
            actualizarBotones();
            campos.lastElementChild.querySelector('input').focus();
        });

        campos.addEventListener('click', (evento) => {
            const boton = evento.target.closest('[data-formulario-quitar]');
            if (!boton || boton.disabled) return;
            boton.closest('[data-formulario-campo]').remove();
            actualizarBotones();
            agregar.focus();
        });

        campos.addEventListener('change', (evento) => {
            if (!evento.target.matches('[data-formulario-tipo]')) return;
            const campo = evento.target.closest('[data-formulario-campo]');
            campo.querySelector('[data-formulario-opciones]').hidden = evento.target.value !== 'opciones';
        });

        actualizarBotones();
    });

    function abrirModal(formulario, origen) {
        const ventana = document.createElement('dialog');
        if (typeof ventana.showModal !== 'function') return;
        ventana.className = 'border-0 rounded-3 p-0 shadow bg-body text-body';
        const prefijo = origen ? 'fd-modal-' + origen.dataset.fdAbrir.split('/').pop() + '-' : '';
        ventana.setAttribute('aria-labelledby', prefijo + 'formulario-modal-titulo');

        const cabecera = document.createElement('div');
        cabecera.className = 'd-flex align-items-center justify-content-between gap-3 p-3';
        const titulo = document.createElement('h2');
        titulo.className = 'h5 mb-0';
        titulo.id = prefijo + 'formulario-modal-titulo';
        titulo.textContent = formulario.dataset.formularioModal;
        const cerrar = document.createElement('button');
        cerrar.type = 'button';
        cerrar.className = 'btn-close';
        cerrar.setAttribute('aria-label', 'Cerrar formulario');
        cerrar.addEventListener('click', () => ventana.close());
        cabecera.append(titulo, cerrar);

        if (origen) {
            ventana.style.width = 'min(1140px, 96vw)';
            ventana.style.maxHeight = '94dvh';
            formulario.querySelector('[data-fd-configurar]')?.remove();
            for (const elemento of formulario.querySelectorAll('[id]')) elemento.id = prefijo + elemento.id;
            for (const etiqueta of formulario.querySelectorAll('label[for]')) etiqueta.htmlFor = prefijo + etiqueta.htmlFor;
            for (const estilo of formulario.querySelectorAll('style')) {
                estilo.textContent = estilo.textContent.replaceAll('#fd-formulario-personalizado', '#' + prefijo + 'fd-formulario-personalizado');
            }
            ventana.append(cabecera, formulario);
            document.body.append(ventana);
            ventana.addEventListener('close', () => {
                ventana.remove();
                origen.focus({preventScroll: true});
            }, {once: true});
            formulario.addEventListener('click', evento => {
                const enlace = evento.target.closest('a[href="/formularios-dinamicos"]');
                if (!enlace) return;
                evento.preventDefault();
                evento.stopPropagation();
                if (!cerrar.disabled) ventana.close();
            });
            ventana.addEventListener('cancel', evento => {
                if (cerrar.disabled) evento.preventDefault();
            });
            formulario.addEventListener('submit', async evento => {
                evento.preventDefault();
                evento.stopPropagation();
                if (cerrar.disabled) return;
                const aviso = formulario.querySelector('[data-formulario-aviso]');
                const cuerpo = new URLSearchParams(new FormData(formulario));
                cerrar.disabled = true;
                formulario.setAttribute('aria-busy', 'true');
                const campos = formulario.querySelector('fieldset');
                campos.disabled = true;
                aviso.hidden = false;
                aviso.className = 'alert alert-info mt-3 mb-0';
                aviso.textContent = 'Guardando respuesta…';
                try {
                    const respuesta = await fetch(formulario.action, {
                        method: 'POST', body: cuerpo, headers: {Accept: 'application/json'},
                        redirect: 'error', signal: AbortSignal.timeout(30000),
                    });
                    const datos = await respuesta.json();
                    if (!respuesta.ok || !datos.message) {
                        throw new Error(datos.message || 'Revisa los campos del formulario.');
                    }
                    ventana.close();
                    const confirmacion = crearAviso(origen, datos.message, 'success');
                    setTimeout(() => confirmacion.remove(), 5000);
                } catch (error) {
                    aviso.className = 'alert alert-danger mt-3 mb-0';
                    aviso.textContent = error.constructor === Error ? error.message : 'No se pudo confirmar el guardado. Revisa la conexión y vuelve a intentarlo.';
                    aviso.scrollIntoView({block: 'nearest'});
                } finally {
                    cerrar.disabled = false;
                    campos.disabled = false;
                    formulario.removeAttribute('aria-busy');
                }
            });
            ventana.showModal();
            iniciarFormulario(formulario);
            formulario.querySelectorAll('.fd-publicado').forEach(medirSuperficie);
            return;
        }
        const abrir = document.createElement('button');
        abrir.type = 'button';
        abrir.className = 'btn btn-primary';
        abrir.textContent = 'Abrir formulario';
        abrir.addEventListener('click', () => ventana.showModal());
        ventana.addEventListener('close', () => abrir.focus());
        formulario.before(abrir, ventana);
        ventana.append(cabecera, formulario);
        for (const barra of document.querySelectorAll('nav:has(> [data-fd-abrir])')) {
            ventana.insertBefore(barra, formulario);
        }
        ventana.showModal();
    }

    function crearAviso(origen, mensaje, tipo) {
        const aviso = document.createElement('span');
        aviso.className = 'alert alert-' + tipo + ' mb-0 py-1';
        aviso.setAttribute('role', 'status');
        aviso.dataset.fdResultado = '';
        aviso.textContent = mensaje;
        origen.after(aviso);
        return aviso;
    }

    for (const origen of document.querySelectorAll('[data-fd-abrir]')) {
        origen.addEventListener('click', async () => {
            if (origen.disabled) return;
            origen.disabled = true;
            origen.setAttribute('aria-busy', 'true');
            if (origen.nextElementSibling?.matches('[data-fd-resultado]')) origen.nextElementSibling.remove();
            try {
                const ruta = origen.dataset.fdAbrir;
                const respuesta = await fetch(ruta, {
                    headers: {Accept: 'text/html'}, redirect: 'error', cache: 'no-store',
                    signal: AbortSignal.timeout(15000),
                });
                if (!respuesta.ok) throw new Error();
                const pagina = new DOMParser().parseFromString(await respuesta.text(), 'text/html');
                const formulario = pagina.querySelector('form[data-formulario-modal][data-formulario-ejecucion]');
                if (!formulario || formulario.getAttribute('action') !== ruta) throw new Error();
                abrirModal(document.importNode(formulario, true), origen);
            } catch {
                crearAviso(origen, 'No se pudo abrir el modal. Actualiza la ventana y revisa tus permisos.', 'danger');
            } finally {
                origen.disabled = false;
                origen.removeAttribute('aria-busy');
            }
        });
    }

    document.querySelectorAll('[data-formulario-modal]').forEach(formulario => abrirModal(formulario));
    document.querySelectorAll('[data-formulario-ejecucion], [data-formulario-extension]').forEach(iniciarFormulario);
    function iniciarFormulario(formulario) {
        const aviso = formulario.querySelector('[data-formulario-aviso]');
        const reglas = JSON.parse(formulario.querySelector('[data-formulario-reglas]')?.value || '[]');
        const campoPorClave = (clave) => [...formulario.querySelectorAll('[data-formulario-clave]')]
            .find(elemento => elemento.dataset.formularioClave === clave);
        const camposDerivados = [...formulario.querySelectorAll('[data-formulario-origen-sql]')];
        const filasPorSelector = new Map();
        for (const destino of camposDerivados) {
            const origen = destino.dataset.formularioOrigenSql;
            const selector = formulario.querySelector('[data-formulario-indice-sql="' + origen + '"]');
            if (selector && !filasPorSelector.has(selector)) {
                filasPorSelector.set(selector, JSON.parse(selector.dataset.formularioFilasSql || '{}'));
            }
        }
        function completarCampos(selector) {
            const filas = filasPorSelector.get(selector);
            if (!filas) return;
            const remoto = selector.aitrolFilaSql;
            const fila = remoto?.id === selector.value ? remoto.fila : Object.hasOwn(filas, selector.value) ? filas[selector.value] : null;
            for (const destino of camposDerivados) {
                if (selector.dataset.formularioIndiceSql !== destino.dataset.formularioOrigenSql) continue;
                const columna = destino.dataset.formularioColumnaSql;
                destino.value = fila && Object.hasOwn(fila, columna) ? fila[columna] : '';
            }
        }
        function ejecutar(accion, valor) {
            if (accion === 'enfocar') {
                campoPorClave(valor)?.querySelector('input, select, textarea')?.focus();
            } else if (accion === 'mensaje') {
                aviso.hidden = false;
                aviso.textContent = valor;
            }
        }
        formulario.addEventListener('click', (evento) => {
            const boton = evento.target.closest('button');
            if (!boton) return;
            if (boton.dataset.formularioEnfocar) {
                ejecutar('enfocar', boton.dataset.formularioEnfocar);
            } else if (boton.dataset.formularioMensaje) {
                ejecutar('mensaje', boton.dataset.formularioMensaje);
            }
        });
        function alCambiar(evento) {
            completarCampos(evento.target);
            const campo = evento.target.closest('[data-formulario-clave]')?.dataset.formularioClave;
            for (const regla of reglas) {
                if (regla.evento === 'cambio' && regla.campo === campo) ejecutar(regla.accion, regla.valor);
            }
        }
        formulario.addEventListener('change', alCambiar);
        filasPorSelector.forEach((_, selector) => completarCampos(selector));
        for (const regla of reglas) {
            if (regla.evento === 'inicio') ejecutar(regla.accion, regla.valor);
        }
        formulario.addEventListener('reset', () => {
            if (aviso) { aviso.hidden = true; aviso.textContent = ''; }
            requestAnimationFrame(() => filasPorSelector.forEach((_, selector) => completarCampos(selector)));
        });
        formulario.querySelectorAll('[data-formulario-digitos]').forEach((campo) => {
            campo.addEventListener('input', () => {
                const valor = campo.value.replace(/[^0-9]/g, '');
                if (valor !== campo.value) campo.value = valor;
            });
            campo.addEventListener('paste', (evento) => {
                const texto = evento.clipboardData?.getData('text');
                if (!texto) return;
                const inicio = campo.selectionStart ?? 0;
                const fin = campo.selectionEnd ?? inicio;
                const disponible = Math.max(0, campo.maxLength - (campo.value.length - (fin - inicio)));
                evento.preventDefault();
                campo.setRangeText(texto.replace(/[^0-9]/g, '').slice(0, disponible), inicio, fin, 'end');
                campo.dispatchEvent(new Event('input', { bubbles: true }));
            });
        });
    }

    document.querySelectorAll('.fd-lienzo, .fd-publicado').forEach(medirSuperficie);
    function medirSuperficie(superficie) {
        let solicitud = 0;
        let observados = new Set();
        const tamanio = new ResizeObserver(programarMedicion);

        function programarMedicion() {
            if (!solicitud) solicitud = requestAnimationFrame(medir);
        }

        function medir() {
            solicitud = 0;
            const grupos = [...superficie.querySelectorAll('.fd-cuadricula')].reverse();
            const actuales = new Set(grupos);
            for (const grupo of grupos) {
                const libre = getComputedStyle(grupo).getPropertyValue('--fd-pos-activa').trim() === '1';
                let alto = 0;
                for (const objeto of grupo.children) {
                    if (!objeto.classList.contains('fd-posicion-libre')) continue;
                    actuales.add(objeto);
                    if (!libre) continue;
                    alto = Math.max(alto, objeto.offsetTop + objeto.offsetHeight);
                    if (getComputedStyle(objeto).getPropertyValue('--fd-pos-ajustar').trim() === '1') {
                        const ancho = objeto.offsetWidth + 'px';
                        if (objeto.style.getPropertyValue('--fd-pos-medido') !== ancho) objeto.style.setProperty('--fd-pos-medido', ancho);
                    }
                }
                const medida = alto ? alto + 'px' : '';
                if (grupo.style.getPropertyValue('--fd-pos-alto') !== medida) {
                    if (medida) grupo.style.setProperty('--fd-pos-alto', medida);
                    else grupo.style.removeProperty('--fd-pos-alto');
                }
            }
            for (const elemento of actuales) if (!observados.has(elemento)) tamanio.observe(elemento);
            for (const elemento of observados) if (!actuales.has(elemento)) tamanio.unobserve(elemento);
            observados = actuales;
        }

        const cambios = new MutationObserver(programarMedicion);
        cambios.observe(superficie, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'style'] });
        tamanio.observe(superficie);
        superficie.closest('dialog')?.addEventListener('close', () => {
            if (superficie.isConnected) return;
            cambios.disconnect();
            tamanio.disconnect();
            cancelAnimationFrame(solicitud);
        }, {once: true});
        programarMedicion();
    }
})();
