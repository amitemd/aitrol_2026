(() => {
    'use strict';
    const panel = document.querySelector('[data-mantenimiento]');
    if (!panel) return;

    const aviso = panel.querySelector('[data-mantenimiento-error]');
    let conexion = panel.querySelector('[data-mantenimiento-conexion]');
    if (!conexion) {
        conexion = document.createElement('p');
        conexion.className = 'alert alert-warning';
        conexion.setAttribute('role', 'status');
        conexion.hidden = true;
        aviso.before(conexion);
    }
    const tarjetas = [...panel.querySelectorAll('[data-mantenimiento-accion]')];
    const opciones = {
        pendiente: ['Pendiente', 'secondary'],
        ejecutando: ['En ejecución', 'primary'],
        correcto: ['Completado', 'success'],
        fallido: ['Fallido', 'danger'],
    };
    let enviando = false;
    let ocupado = false;
    let consultando = false;
    let estadoDisponible = true;
    let revision = 0;
    let temporizador;

    function actualizarBotones() {
        for (const tarjeta of tarjetas) {
            tarjeta.querySelector('button').disabled = enviando || ocupado || !estadoDisponible || tarjeta.dataset.disponible !== '1';
        }
    }

    function mostrar(datos) {
        ocupado = datos.ocupado;
        for (const tarjeta of tarjetas) {
            const registro = datos.estados[tarjeta.dataset.mantenimientoAccion];
            const [estado, color] = opciones[registro?.estado] ?? ['Sin ejecutar', 'secondary'];
            const distintivo = tarjeta.querySelector('[data-mantenimiento-estado]');
            distintivo.className = 'badge text-bg-' + color;
            distintivo.textContent = estado;
            tarjeta.querySelector('[data-mantenimiento-detalle]').textContent = registro?.detalle ?? '';
            tarjeta.querySelector('[data-mantenimiento-fecha]').textContent = registro?.finalizado_at ?? registro?.iniciado_at ?? '';
        }
        actualizarBotones();
    }

    async function consultar() {
        if (consultando) return;
        consultando = true;
        const anterior = revision;
        try {
            const respuesta = await fetch(panel.dataset.estadoUrl, {
                headers: {Accept: 'application/json'}, cache: 'no-store', signal: AbortSignal.timeout(4500),
            });
            if (!respuesta.ok) throw new Error('Estado no disponible.');
            const datos = await respuesta.json();
            if (anterior === revision) {
                estadoDisponible = true;
                conexion.hidden = true;
                mostrar(datos);
            }
        } catch {
            if (anterior === revision) {
                estadoDisponible = false;
                conexion.textContent = 'El estado de mantenimiento no está disponible por el momento. El panel volverá a consultarlo automáticamente.';
                conexion.hidden = false;
                actualizarBotones();
            }
        } finally {
            consultando = false;
            clearTimeout(temporizador);
            temporizador = setTimeout(consultar, !estadoDisponible ? 5000 : ocupado ? 1500 : 12000);
        }
    }

    panel.addEventListener('submit', async (evento) => {
        const formulario = evento.target;
        if (!formulario.matches('[data-mantenimiento-form]')) return;
        evento.preventDefault();
        if (enviando || ocupado || !estadoDisponible) return;

        enviando = true;
        revision++;
        aviso.hidden = true;
        actualizarBotones();
        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: {Accept: 'application/json'},
                body: new FormData(formulario),
                signal: AbortSignal.timeout(8000),
            });
            const datos = await respuesta.json();
            if (!respuesta.ok) throw new Error(datos.message || 'No se pudo iniciar la acción.');
            mostrar(datos);
        } catch (error) {
            aviso.textContent = error.name === 'TimeoutError'
                ? 'El servidor tardó en confirmar la solicitud. El panel comprobará si quedó registrada.'
                : error instanceof SyntaxError ? 'No se pudo iniciar la acción. Revisa el estado del servidor.' : error.message;
            aviso.hidden = false;
        } finally {
            revision++;
            enviando = false;
            actualizarBotones();
            clearTimeout(temporizador);
            consultar();
        }
    });

    consultar();
})();
