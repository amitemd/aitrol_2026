(() => {
    'use strict';

    if (document.documentElement.hasAttribute('data-workspace-embedded')) return;

    const menu = document.querySelector('#navigation');
    const dialogo = document.querySelector('#menu-orden-dialogo');
    const abrir = document.querySelector('[data-menu-orden-abrir]');
    if (!menu || !dialogo || !abrir) return;

    const lista = dialogo.querySelector('[data-menu-orden-lista]');
    const alerta = dialogo.querySelector('[data-menu-orden-error]');
    const movimiento = dialogo.querySelector('[data-menu-orden-movimiento]');
    const estado = document.querySelector('[data-menu-orden-estado]');
    const guardar = dialogo.querySelector('[data-menu-orden-guardar]');
    const restablecer = dialogo.querySelector('[data-menu-orden-restablecer]');
    const cerrar = dialogo.querySelector('[data-menu-orden-cancelar]');
    let arrastrada = null;
    let destinoActual = null;
    let guardando = false;

    function opcionesPrincipales() {
        return [...menu.querySelectorAll(':scope > [data-menu-principal]')];
    }

    function botonMover(nombre, direccion) {
        const boton = document.createElement('button');
        boton.type = 'button';
        boton.className = 'btn btn-sm btn-outline-secondary';
        boton.dataset.mover = direccion;
        const accion = direccion === 'arriba' ? 'Subir' : 'Bajar';
        boton.setAttribute('aria-label', `${accion} ${nombre}`);
        boton.title = accion;

        const icono = document.createElement('i');
        icono.className = `bi bi-chevron-${direccion === 'arriba' ? 'up' : 'down'}`;
        icono.setAttribute('aria-hidden', 'true');
        boton.append(icono);
        return boton;
    }

    function ajustarFlechas() {
        for (const opcion of lista.children) {
            opcion.querySelector('[data-mover="arriba"]').disabled = guardando || !opcion.previousElementSibling;
            opcion.querySelector('[data-mover="abajo"]').disabled = guardando || !opcion.nextElementSibling;
            opcion.draggable = !guardando;
        }
    }

    function mover(opcion, destino, antes) {
        if (opcion === destino || !destino) return;
        if (antes) destino.before(opcion);
        else destino.after(opcion);
        ajustarFlechas();
        const nombre = opcion.querySelector('[data-menu-orden-nombre]').textContent;
        movimiento.textContent = `${nombre}, posición ${[...lista.children].indexOf(opcion) + 1} de ${lista.children.length}.`;
    }

    abrir.addEventListener('click', () => {
        const filas = opcionesPrincipales().map(opcion => {
            const nombre = opcion.querySelector(':scope > .nav-link > p').textContent.trim();
            const fila = document.createElement('li');
            fila.dataset.opcion = opcion.dataset.menuPrincipal;
            fila.className = 'menu-orden-opcion';

            const agarre = document.createElement('i');
            agarre.className = 'bi bi-grip-vertical text-body-secondary';
            agarre.dataset.menuOrdenAgarre = '';
            agarre.setAttribute('aria-hidden', 'true');
            const etiqueta = document.createElement('span');
            etiqueta.className = 'flex-grow-1 text-break';
            etiqueta.dataset.menuOrdenNombre = '';
            etiqueta.textContent = nombre;
            fila.append(agarre, etiqueta, botonMover(nombre, 'arriba'), botonMover(nombre, 'abajo'));
            return fila;
        });
        lista.replaceChildren(...filas);
        alerta.hidden = true;
        movimiento.textContent = '';
        estado.textContent = '';
        ajustarFlechas();
        dialogo.showModal();
    });

    cerrar.addEventListener('click', () => dialogo.close());
    dialogo.addEventListener('cancel', evento => {
        if (guardando) evento.preventDefault();
    });

    lista.addEventListener('click', evento => {
        const boton = evento.target.closest('[data-mover]');
        if (!boton) return;
        const fila = boton.closest('[data-opcion]');
        const subir = boton.dataset.mover === 'arriba';
        mover(fila, subir ? fila.previousElementSibling : fila.nextElementSibling, subir);
        const foco = boton.disabled ? fila.querySelector('button:not(:disabled)') : boton;
        foco?.focus();
    });

    function limpiarArrastre() {
        arrastrada?.removeAttribute('data-menu-orden-arrastrando');
        destinoActual?.removeAttribute('data-menu-orden-destino');
        arrastrada = null;
        destinoActual = null;
    }

    function marcarDestino(destino, altura) {
        destinoActual?.removeAttribute('data-menu-orden-destino');
        destinoActual = destino === arrastrada ? null : destino;
        if (!destinoActual) return;
        const rectangulo = destinoActual.getBoundingClientRect();
        destinoActual.dataset.menuOrdenDestino = altura < rectangulo.top + rectangulo.height / 2 ? 'antes' : 'despues';
    }

    function soltar() {
        if (arrastrada && destinoActual) {
            mover(arrastrada, destinoActual, destinoActual.dataset.menuOrdenDestino === 'antes');
        }
        limpiarArrastre();
    }

    lista.addEventListener('dragstart', evento => {
        if (guardando || !evento.target.matches('[data-opcion]')) return;
        arrastrada = evento.target;
        evento.dataTransfer.effectAllowed = 'move';
        evento.dataTransfer.setData('text/plain', arrastrada.dataset.opcion);
        arrastrada.setAttribute('data-menu-orden-arrastrando', '');
    });
    lista.addEventListener('dragover', evento => {
        if (!arrastrada) return;
        marcarDestino(evento.target.closest('[data-opcion]'), evento.clientY);
        if (!destinoActual) return;
        evento.preventDefault();
        evento.dataTransfer.dropEffect = 'move';
    });
    lista.addEventListener('drop', evento => {
        if (!arrastrada) return;
        evento.preventDefault();
        marcarDestino(evento.target.closest('[data-opcion]'), evento.clientY);
        soltar();
    });
    lista.addEventListener('dragend', limpiarArrastre);

    lista.addEventListener('pointerdown', evento => {
        const agarre = evento.target.closest('[data-menu-orden-agarre]');
        if (!agarre || evento.pointerType === 'mouse' || !evento.isPrimary || guardando) return;
        evento.preventDefault();
        arrastrada = agarre.closest('[data-opcion]');
        arrastrada.setAttribute('data-menu-orden-arrastrando', '');
        agarre.setPointerCapture(evento.pointerId);
    });
    lista.addEventListener('pointermove', evento => {
        if (!arrastrada || !evento.target.hasPointerCapture(evento.pointerId)) return;
        marcarDestino(document.elementFromPoint(evento.clientX, evento.clientY)?.closest('[data-opcion]') ?? null, evento.clientY);
    });
    lista.addEventListener('pointerup', evento => {
        if (evento.target.hasPointerCapture(evento.pointerId)) soltar();
    });
    lista.addEventListener('pointercancel', limpiarArrastre);

    async function guardarOrden(orden) {
        if (guardando) return;
        guardando = true;
        guardar.disabled = restablecer.disabled = cerrar.disabled = true;
        ajustarFlechas();
        alerta.hidden = true;

        try {
            const respuesta = await fetch(dialogo.dataset.menuOrdenUrl, {
                method: 'PUT',
                headers: {
                    Accept: 'application/json',
                    'Content-Type': 'application/json',
                    'X-CSRF-TOKEN': dialogo.dataset.menuOrdenCsrf,
                },
                body: JSON.stringify({ orden }),
            });
            if (!respuesta.ok) throw new Error(String(respuesta.status));

            const datos = await respuesta.json();
            const porId = new Map(opcionesPrincipales().map(opcion => [Number(opcion.dataset.menuPrincipal), opcion]));
            for (const id of datos.orden) {
                const opcion = porId.get(id);
                if (opcion) menu.append(opcion);
            }
            dialogo.close();
            abrir.focus();
            estado.textContent = orden.length ? 'Orden del menú guardado.' : 'Orden original del menú restablecido.';
        } catch (error) {
            alerta.textContent = error.message === '422'
                ? 'El menú cambió. Actualiza la página y vuelve a ordenar las opciones.'
                : 'No se pudo guardar el orden. Inténtalo de nuevo.';
            alerta.hidden = false;
        } finally {
            guardando = false;
            guardar.disabled = restablecer.disabled = cerrar.disabled = false;
            ajustarFlechas();
        }
    }

    guardar.addEventListener('click', () => guardarOrden([...lista.children].map(opcion => Number(opcion.dataset.opcion))));
    restablecer.addEventListener('click', () => guardarOrden([]));
})();
