(() => {
    'use strict';

    if (document.documentElement.hasAttribute('data-workspace-embedded')) return;

    const menu = document.querySelector('#navigation[data-menu-orden-url]');
    if (!menu) return;

    const lateral = menu.closest('.app-sidebar');
    const buscador = lateral.querySelector('[data-lte-toggle="sidebar-search"]');
    const alerta = lateral.querySelector('[data-menu-orden-error]');
    const estado = lateral.querySelector('[data-menu-orden-estado]');
    const reducirMovimiento = window.matchMedia('(prefers-reduced-motion: reduce)');
    let arrastre = null;
    let guardando = false;
    let ignorarClic = false;

    function puedeMover() {
        return !guardando && !buscador?.value.trim();
    }

    async function mover(opcion, referencia) {
        const anteriorReferencia = opcion.nextElementSibling;
        if (opcion === referencia || anteriorReferencia === referencia) return;

        const filas = [...menu.querySelectorAll(':scope > [data-menu-principal]')];
        const posiciones = reducirMovimiento.matches ? [] : filas.map(fila => [fila, fila.getBoundingClientRect().top]);
        menu.insertBefore(opcion, referencia);
        const orden = [...menu.children].map(fila => Number(fila.dataset.menuPrincipal)).filter(Number.isFinite);
        const desplazamientos = posiciones.map(([fila, top]) => [fila, top - fila.getBoundingClientRect().top]);
        for (const [fila, distancia] of desplazamientos) {
            if (distancia) fila.animate([{ translate: `0 ${distancia}px` }, { translate: '0 0' }], {
                duration: 190,
                easing: 'ease-out',
            });
        }
        guardando = true;
        alerta.hidden = true;
        estado.textContent = '';

        try {
            const respuesta = await fetch(menu.dataset.menuOrdenUrl, {
                method: 'PUT',
                redirect: 'error',
                signal: AbortSignal.timeout(10000),
                headers: {
                    Accept: 'application/json',
                    'Content-Type': 'application/json',
                    'X-CSRF-TOKEN': menu.dataset.menuOrdenCsrf,
                },
                body: JSON.stringify({ orden }),
            });
            if (!respuesta.ok) throw new Error(String(respuesta.status));
            estado.textContent = 'Orden del menú guardado.';
        } catch (error) {
            if (opcion.parentElement === menu) {
                menu.insertBefore(opcion, anteriorReferencia?.parentElement === menu ? anteriorReferencia : null);
            }
            alerta.textContent = error.message === '422'
                ? 'El menú cambió. Recarga la página antes de volver a mover un módulo.'
                : 'No se pudo guardar el orden. Vuelve a arrastrar el módulo.';
            alerta.hidden = false;
        } finally {
            guardando = false;
        }
    }

    function limpiarArrastre() {
        arrastre?.opcion.removeAttribute('data-menu-orden-arrastrando');
        arrastre?.destino?.removeAttribute('data-menu-orden-destino');
        arrastre?.vista?.tarjeta.remove();
        arrastre = null;
    }

    function crearVistaArrastre(enlace) {
        const tarjeta = document.createElement('div');
        tarjeta.className = 'menu-orden-vista';
        tarjeta.setAttribute('aria-hidden', 'true');
        const icono = enlace.querySelector('.nav-icon');
        if (icono) tarjeta.append(icono.cloneNode(true));
        const nombre = enlace.querySelector('p')?.textContent.trim() ?? enlace.textContent.trim();
        tarjeta.append(nombre);

        const { left, top, width, height } = enlace.getBoundingClientRect();
        tarjeta.style.width = `${width}px`;
        tarjeta.style.minHeight = `${height}px`;
        document.body.append(tarjeta);
        return { tarjeta, left, top };
    }

    menu.addEventListener('pointerdown', evento => {
        if (!puedeMover() || !evento.isPrimary || evento.button !== 0) return;
        const enlace = evento.target.closest('[data-menu-movible]');
        if (enlace?.parentElement.parentElement !== menu) return;
        if (evento.pointerType !== 'mouse' && !evento.target.closest('.menu-orden-agarre')) return;

        arrastre = {
            id: evento.pointerId,
            x: evento.clientX,
            y: evento.clientY,
            enlace,
            opcion: enlace.parentElement,
            vista: null,
            destino: null,
        };
    });

    document.addEventListener('pointermove', evento => {
        if (arrastre?.id !== evento.pointerId) return;
        if (!arrastre.enlace.isConnected) {
            limpiarArrastre();
            return;
        }
        if (!arrastre.vista) {
            if (Math.hypot(evento.clientX - arrastre.x, evento.clientY - arrastre.y) < 6) return;
            arrastre.enlace.setPointerCapture(evento.pointerId);
            arrastre.vista = crearVistaArrastre(arrastre.enlace);
            arrastre.opcion.setAttribute('data-menu-orden-arrastrando', '');
        }

        evento.preventDefault();
        const { tarjeta, left, top } = arrastre.vista;
        const x = left + Math.max(-4, Math.min(evento.clientX - arrastre.x, 16)) + 6;
        const y = top + evento.clientY - arrastre.y;
        tarjeta.style.transform = `translate3d(${x}px, ${y}px, 0)`;

        arrastre.destino?.removeAttribute('data-menu-orden-destino');
        let destino = document.elementFromPoint(evento.clientX, evento.clientY)?.closest('[data-menu-principal]');
        if (destino?.parentElement !== menu || destino === arrastre.opcion) destino = null;
        arrastre.destino = destino;
        const cabecera = destino?.querySelector(':scope > [data-menu-movible]');
        if (cabecera) {
            const { top, height } = cabecera.getBoundingClientRect();
            destino.dataset.menuOrdenDestino = evento.clientY < top + height / 2 ? 'antes' : 'despues';
        }
    });

    document.addEventListener('pointerup', evento => {
        if (arrastre?.id !== evento.pointerId) return;
        const { vista, destino, opcion } = arrastre;
        const ubicacion = destino?.dataset.menuOrdenDestino;
        limpiarArrastre();
        if (!vista) return;

        ignorarClic = true;
        setTimeout(() => { ignorarClic = false; }, 0);
        if (ubicacion && opcion.parentElement === menu && destino.parentElement === menu) {
            mover(opcion, ubicacion === 'antes' ? destino : destino.nextElementSibling);
        }
    });

    document.addEventListener('pointercancel', evento => {
        if (arrastre?.id === evento.pointerId) limpiarArrastre();
    });
    window.addEventListener('blur', limpiarArrastre);

    menu.addEventListener('click', evento => {
        if (!ignorarClic && !evento.target.closest('.menu-orden-agarre')) return;
        evento.preventDefault();
        evento.stopImmediatePropagation();
    }, true);

    menu.addEventListener('keydown', evento => {
        if (!puedeMover() || !evento.altKey || !['ArrowUp', 'ArrowDown'].includes(evento.key)) return;
        const enlace = evento.target.closest('[data-menu-movible]');
        if (enlace?.parentElement.parentElement !== menu) return;
        const opcion = enlace.parentElement;
        const subir = evento.key === 'ArrowUp';
        const destino = subir ? opcion.previousElementSibling : opcion.nextElementSibling;
        if (!destino) return;
        evento.preventDefault();
        mover(opcion, subir ? destino : destino.nextElementSibling);
        enlace.focus();
    });
})();
