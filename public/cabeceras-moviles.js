(() => {
    const selector = '.app-content-header, .factura-cabecera, .clientes-cabecera, .app-content > .container-fluid > :is(.d-flex, header):has(h1)';
    const acciones = [
        [/agenda|calendario|turno/, 'bi-calendar-check'],
        [/seguimiento|monitoreo|avance/, 'bi-bar-chart-line'],
        [/buscar|consultar|ver |detalle/, 'bi-search'],
        [/importar|importaciones|cargar|subir/, 'bi-cloud-arrow-up'],
        [/exportar|descargar|excel|csv|pdf/, 'bi-download'],
        [/imprimir/, 'bi-printer'],
        [/nuevo|nueva|agregar|anadir|crear|registrar|generar/, 'bi-plus-lg'],
        [/guardar|confirmar|aprobar|procesar|aplicar/, 'bi-check2-circle'],
        [/editar|modificar/, 'bi-pencil-square'],
        [/configurar|configuracion|ajustes/, 'bi-gear'],
        [/reporte|informe|estadistica|resumen|balance/, 'bi-file-earmark-bar-graph'],
        [/actualizar|sincronizar|recargar/, 'bi-arrow-clockwise'],
        [/volver|regresar|cancelar/, 'bi-arrow-left'],
        [/solicitudes|ordenes|presupuestos|documentos|acuerdos/, 'bi-clipboard-check'],
        [/cuentas|cartera|saldo|pagos|cobros/, 'bi-wallet2'],
        [/clientes|proveedores|empleados|usuarios/, 'bi-people'],
        [/crm|oportunidades/, 'bi-funnel'],
    ];
    const normalizar = texto => texto.toLowerCase().normalize('NFD').replace(/\p{Diacritic}/gu, '');

    function preparar(cabecera) {
        const titulo = cabecera.querySelector('h1');
        if (!titulo) return;
        const botones = [...cabecera.querySelectorAll('a.btn, button.btn')].filter(boton =>
            !boton.closest('.dropdown-menu, form[role="search"], form[data-ajax-search]') && !boton.matches('.btn-close, [data-ajax-close]'));
        if (!botones.length) return;
        let fila = titulo.parentElement;
        while (fila !== cabecera && !botones.every(boton => fila.contains(boton))) fila = fila.parentElement;
        fila.classList.add('cabecera-acciones-fila');
        fila.classList.toggle('cabecera-acciones-muchas', botones.length > 3);
        for (const hijo of fila.children) {
            if (hijo.contains(titulo)) hijo.classList.add('cabecera-titulo-movil');
            else if (!hijo.matches('a.btn, button.btn') && botones.some(boton => hijo.contains(boton))) {
                hijo.classList.add('cabecera-acciones-grupo');
            }
        }
        for (const boton of botones) {
            if (boton.classList.contains('cabecera-accion-movil')) continue;
            const etiqueta = boton.getAttribute('aria-label') || boton.getAttribute('title') || boton.textContent.trim();
            if (!etiqueta) continue;
            boton.classList.add('cabecera-accion-movil');
            if (!boton.hasAttribute('aria-label')) boton.setAttribute('aria-label', etiqueta);
            if (!boton.hasAttribute('title')) boton.title = etiqueta;
            if (!boton.querySelector('.bi, svg, [data-icon]')) {
                const icono = document.createElement('i');
                const clase = acciones.find(([patron]) => patron.test(normalizar(etiqueta)))?.[1] || 'bi-arrow-up-right-square';
                icono.className = 'bi ' + clase + ' cabecera-icono-movil';
                icono.setAttribute('aria-hidden', 'true');
                boton.prepend(icono);
            }
        }
    }

    function revisar(raiz) {
        if (raiz.matches?.(selector)) preparar(raiz);
        raiz.querySelectorAll?.(selector).forEach(preparar);
    }
    revisar(document);
    new MutationObserver(cambios => {
        for (const cambio of cambios) {
            for (const nodo of cambio.addedNodes) {
                if (nodo.nodeType !== Node.ELEMENT_NODE) continue;
                const cabecera = nodo.closest(selector);
                if (cabecera) preparar(cabecera);
                revisar(nodo);
            }
        }
    }).observe(document.body, { childList: true, subtree: true });
})();
