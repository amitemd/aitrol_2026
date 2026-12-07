(() => {
    'use strict';

    const formato = new Intl.NumberFormat('es-EC', { maximumFractionDigits: 1 });
    const preparadas = new WeakSet();
    const propietarioDialogo = Symbol.for('aitrol.dialogo.propietario');

    function preparar(contenedor) {
        for (const tarjeta of contenedor.querySelectorAll('[data-ficha-adjunto]')) {
            const propietario = tarjeta.closest('[data-ajax-dialog]')?.[propietarioDialogo];
            if (propietario && propietario !== window) continue;
            if (preparadas.has(tarjeta)) continue;
            preparadas.add(tarjeta);
            const campo = tarjeta.querySelector('input[type="file"]');
            const seleccion = tarjeta.querySelector('[data-adjunto-seleccion]');
            const lista = tarjeta.querySelector('[data-adjunto-lista]');
            const vista = tarjeta.querySelector('[data-adjunto-vista]');
            const original = vista?.getAttribute('src');
            let temporal;

            function revocar() {
                if (temporal) URL.revokeObjectURL(temporal);
                temporal = null;
            }

            campo.addEventListener('change', () => {
                lista.replaceChildren();
                for (const archivo of campo.files) {
                    const fila = document.createElement('li');
                    const icono = document.createElement('i');
                    const iconoArchivo = /\.pdf$/i.test(archivo.name) ? 'bi-file-earmark-pdf'
                        : archivo.type.startsWith('image/') ? 'bi-image' : 'bi-file-earmark';
                    icono.className = 'bi ' + iconoArchivo;
                    icono.setAttribute('aria-hidden', 'true');
                    const nombre = document.createElement('span');
                    nombre.textContent = archivo.name;
                    const tamano = document.createElement('small');
                    const enMegabytes = archivo.size >= 1024 * 1024;
                    tamano.textContent = formato.format(archivo.size / (enMegabytes ? 1024 * 1024 : 1024))
                        + (enMegabytes ? ' MB' : ' KB');
                    fila.append(icono, nombre, tamano);
                    lista.append(fila);
                }

                seleccion.hidden = campo.files.length === 0;
                if (!vista) return;
                revocar();
                const archivo = campo.files[0];
                if (archivo?.type.startsWith('image/') && campo.closest('[data-ajax-archivos-json]')) {
                    if (archivo.size <= Number(campo.dataset.adjuntoMax)) {
                        const lector = new FileReader();
                        lector.onload = () => {
                            if (campo.files[0] !== archivo) return;
                            vista.src = lector.result;
                            vista.hidden = false;
                        };
                        lector.readAsDataURL(archivo);
                    }
                } else if (archivo?.type.startsWith('image/')) {
                    temporal = URL.createObjectURL(archivo);
                }
                const fuente = temporal ?? original;
                if (fuente) vista.src = fuente;
                else vista.removeAttribute('src');
                vista.hidden = !fuente;
            });

            tarjeta.querySelector('[data-adjunto-limpiar]').addEventListener('click', () => {
                campo.value = '';
                campo.dispatchEvent(new Event('change', { bubbles: true }));
                campo.focus();
            });
            tarjeta.closest('dialog')?.addEventListener('close', revocar, { once: true });
        }
    }

    preparar(document);
    document.addEventListener('aitrol:form-ready', (evento) => preparar(evento.target));
    document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-ready', (evento) => preparar(evento.target));
})();
