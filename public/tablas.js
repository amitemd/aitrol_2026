(() => {
    'use strict';

    const plantilla = document.querySelector('template[data-tabla-carga]');
    if (!plantilla) return;

    const marco = window.frameElement;
    if (marco?.hasAttribute('data-workspace-frame')) {
        marco.dispatchEvent(new Event('aitrol:contenido-listo'));
    }

    function mostrar(tabla, demora = 120) {
        const contenedor = tabla.closest('.table-responsive, .amb-table-wrap') ?? tabla;
        const esqueleto = plantilla.content.firstElementChild.cloneNode(true);
        const pendiente = setTimeout(() => {
            if (!contenedor.isConnected) return;
            contenedor.before(esqueleto);
            contenedor.classList.add('tabla-cuerpo-pendiente');
        }, demora);

        return () => {
            clearTimeout(pendiente);
            esqueleto.remove();
            contenedor.classList.remove('tabla-cuerpo-pendiente');
        };
    }

    window.aitrolCargaTabla = mostrar;

    let finalizarNavegacion;

    function navegar(evento, tablas) {
        if (!tablas.length) return;
        setTimeout(() => {
            if (evento.defaultPrevented) return;
            finalizarNavegacion?.();
            const completar = tablas.map((tabla) => mostrar(tabla, 0));
            finalizarNavegacion = () => completar.forEach((terminar) => terminar());
        }, 0);
    }

    document.addEventListener('click', (evento) => {
        if (evento.defaultPrevented || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;

        const enlace = evento.target.closest('[data-tabla-paginacion] a[href]');
        if (!enlace || enlace.target || enlace.origin !== location.origin) return;

        const pie = enlace.closest('[data-tabla-paginacion]');
        const anterior = pie.previousElementSibling ?? pie.parentElement.previousElementSibling;
        const tabla = anterior?.querySelector('table') ?? pie.closest('.card, .amb-panel')?.querySelector('table');
        if (tabla) navegar(evento, [tabla]);
    });

    document.addEventListener('submit', (evento) => {
        const formulario = evento.target;
        if (!(formulario instanceof HTMLFormElement) || formulario.target) return;

        const idResultados = formulario.dataset.tablaFiltro;
        if (idResultados) {
            const tabla = document.getElementById(idResultados)?.querySelector('table');
            if (tabla) navegar(evento, [tabla]);
            return;
        }
        if (formulario.method !== 'get') return;

        const destino = new URL(formulario.action);
        if (destino.origin !== location.origin || destino.pathname !== location.pathname) return;

        const tarjeta = formulario.closest('.card');
        const ambito = tarjeta?.querySelector('table') ? tarjeta : formulario.closest('main');
        const tablas = [...(ambito?.querySelectorAll('table.table') ?? [])].filter((tabla) => !tabla.closest('form'));
        navegar(evento, tablas);
    });

    window.addEventListener('pageshow', () => finalizarNavegacion?.());
})();
