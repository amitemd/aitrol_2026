(() => {
    'use strict';

    const selectorTabla = 'table.table, table.amb-table';
    const selectorTarjeta = '.card, .amb-panel';
    const selectorContenedor = '.table-responsive, .table-responsive-sm, .table-responsive-md, .table-responsive-lg, .table-responsive-xl, .table-responsive-xxl, .amb-table-wrap, .tabla-listado-scroll';
    const idioma = document.documentElement.lang.toLowerCase().split('-')[0];
    const etiquetas = {
        es: ['0 registros', '1 registro visible', 'registros visibles', 'Sin registros'],
        en: ['0 records', '1 visible record', 'visible records', 'No records'],
        pt: ['0 registros', '1 registro visível', 'registros visíveis', 'Sem registros'],
        it: ['0 record', '1 record visibile', 'record visibili', 'Nessun record'],
        fr: ['0 enregistrement', '1 enregistrement visible', 'enregistrements visibles', 'Aucun enregistrement'],
        zh: ['0 条记录', '1 条可见记录', '条可见记录', '暂无记录'],
    }[idioma] || ['0 registros', '1 registro visible', 'registros visibles', 'Sin registros'];

    function resumenVisible(cantidad) {
        if (cantidad === 0) return etiquetas[0];
        if (cantidad === 1) return etiquetas[1];
        return `${cantidad} ${etiquetas[2]}`;
    }

    function columnas(tabla) {
        return Math.max(1, ...[...(tabla.tHead?.rows || [])].map(fila =>
            [...fila.cells].reduce((cantidad, celda) => cantidad + celda.colSpan, 0)));
    }

    function estadoVacio(fila, totalColumnas) {
        if (fila.cells.length !== 1) return null;
        const celda = fila.cells[0];
        if (celda.colSpan < totalColumnas || celda.querySelector('input, select, textarea, form, button')) return null;
        const texto = celda.textContent.trim();
        if (celda.matches('.clientes-vacio, .amb-empty, .tabla-listado-vacio') || celda.querySelector('.clientes-vacio, .amb-empty')) return celda;
        if (/^(todav[íi]a no|a[úu]n no|no (?:hay|existen|se (?:encontraron|registraron|encontró|han encontrado))|sin\s|ning[úu]n|no records|no results|aucun|nessun|暂无)/i.test(texto)) return celda;
        return null;
    }

    function iconoVacio(tarjeta) {
        const icono = document.createElement('span');
        icono.className = 'tabla-vacio-icono';
        icono.setAttribute('aria-hidden', 'true');
        if (tarjeta.matches('.amb-panel, .amb-table') || tarjeta.closest('.amb-panel')) {
            icono.textContent = '▤';
        } else {
            const i = document.createElement('i');
            const pagina = tarjeta.closest('.aitrol-module') || document;
            const clase = pagina.querySelector('.app-content-header .clientes-icono i.bi')?.classList;
            i.className = ['bi', [...(clase || [])].find(c => c.startsWith('bi-')) || 'bi-inbox'].join(' ');
            icono.append(i);
        }
        return icono;
    }

    function prepararVacio(celda, tarjeta) {
        if (celda.classList.contains('tabla-listado-vacio')) return;
        celda.classList.add('tabla-listado-vacio');
        const contenido = celda.querySelector('.clientes-vacio, .amb-empty') || document.createElement('div');
        if (!contenido.parentElement) {
            if (celda.children.length === 0) {
                const mensaje = document.createElement('p');
                mensaje.textContent = celda.textContent.trim() || etiquetas[3];
                celda.replaceChildren();
                contenido.append(mensaje);
            } else {
                contenido.append(...celda.childNodes);
            }
            celda.append(contenido);
        }
        contenido.classList.add('tabla-vacio-contenido');
        if (!contenido.querySelector('.clientes-icono, .tabla-vacio-icono, .amb-icon, svg, i.bi')) {
            contenido.prepend(iconoVacio(tarjeta));
        }
    }

    function esConteo(elemento) {
        if (!elemento || elemento.querySelector('table, form, input, select, button')) return false;
        if (elemento.matches('.tabla-resumen, [data-tabla-listado-resumen]')) return true;
        if (!elemento.matches('.small, small, .text-body-secondary, .text-muted, .amb-panel-head')) return false;
        return /^(?:mostrando\s+)?\d[\d.,\s]*(?:[-–]\d+\s*)?(?:de\s+\d+\s*)?\p{L}/iu.test(elemento.textContent.trim());
    }

    function actualizarResumen(elemento, cantidad) {
        if (!elemento?.hasAttribute('data-tabla-listado-resumen')) return;
        const texto = resumenVisible(cantidad);
        if (elemento.textContent !== texto) elemento.textContent = texto;
    }

    function nuevoResumen(clase, cantidad) {
        const resumen = document.createElement('div');
        resumen.className = clase;
        resumen.setAttribute('data-tabla-listado-resumen', '');
        resumen.textContent = resumenVisible(cantidad);
        return resumen;
    }

    function prepararBuscador(formulario) {
        if (formulario.hasAttribute('data-tabla-buscador-preparado')) return;
        formulario.setAttribute('data-tabla-buscador-preparado', '');
        if (formulario.closest('.amb-panel')) return;
        const campos = [...formulario.querySelectorAll('input:not([type="hidden"]):not([type="submit"]), select, textarea')];
        const enviar = [...formulario.querySelectorAll('button:not([type]), button[type="submit"]')];
        if (campos.length !== 1 || enviar.length !== 1) return;
        const campo = campos[0];
        const boton = enviar[0];
        if (!campo.matches('input[type="search"], input[name="q"], input[name="buscar"], input[name="busqueda"]') || campo.closest('.input-group, label') || !campo.classList.contains('form-control')) return;
        const etiqueta = [...formulario.querySelectorAll('label[for]')].find(label => label.htmlFor === campo.id);
        if (etiqueta) {
            if (!campo.placeholder) campo.placeholder = etiqueta.textContent.trim();
            etiqueta.classList.add('visually-hidden');
        }
        const grupo = document.createElement('div');
        grupo.className = 'input-group clientes-busqueda';
        const prefijo = document.createElement('span');
        prefijo.className = 'input-group-text bg-body-tertiary';
        const icono = document.createElement('i');
        icono.className = 'bi bi-search';
        icono.setAttribute('aria-hidden', 'true');
        prefijo.append(icono);
        const contenedorBoton = boton.parentElement;
        campo.before(grupo);
        grupo.append(prefijo, campo, boton);
        if (contenedorBoton !== formulario && contenedorBoton.matches('.col-auto, .col-sm-auto, .col-md-auto') && !contenedorBoton.children.length && !contenedorBoton.textContent.trim()) contenedorBoton.remove();
    }

    function prepararTabla(tabla) {
        if (!tabla.isConnected || !tabla.tHead || !tabla.tBodies.length || tabla.closest('.dataTables_wrapper, .dt-container')) return;
        const totalColumnas = columnas(tabla);
        const tarjeta = tabla.closest(selectorTarjeta);
        const formularioTabla = tabla.closest('form');
        let contenedor = tabla.parentElement;
        if (!contenedor.matches(selectorContenedor) &&
            !contenedor.closest('table') && (contenedor.matches('.card, .card-body, form, .factura-seccion, .amb-panel, [data-ajax-resultados], [data-workspace-resultados]') || tabla.closest('form'))) {
            const marco = document.createElement('div');
            marco.className = `${tabla.matches('.amb-table') ? 'amb-table-wrap' : 'table-responsive'} tabla-scroll-contenido`;
            tabla.before(marco);
            marco.append(tabla);
            contenedor = marco;
        }
        if ((!formularioTabla || formularioTabla.method === 'get') && !tabla.closest('.balance-reporte, .dataTables_wrapper, .dt-container')) {
            for (const cuerpo of tabla.tBodies) {
                for (const fila of cuerpo.rows) {
                    const vacio = estadoVacio(fila, totalColumnas);
                    if (vacio) prepararVacio(vacio, tarjeta || tabla);
                }
            }
        }
        if (tabla.closest('dialog, [data-ajax-form], .factura-seccion, .balance-reporte, .dataTables_wrapper, .dt-container')) return;
        if (formularioTabla && formularioTabla.method !== 'get') return;
        if (!tarjeta) return;
        const tablas = [...tarjeta.querySelectorAll(selectorTabla)].filter(t => t.closest(selectorTarjeta) === tarjeta);
        if (tablas.length !== 1 && !tarjeta.hasAttribute('data-listado-tabla')) return;
        if (!contenedor.matches(selectorContenedor)) {
            if (contenedor !== tarjeta && !contenedor.matches('.card-body, [data-ajax-resultados], [data-workspace-resultados]')) return;
            const marco = document.createElement('div');
            marco.className = tarjeta.matches('.amb-panel') ? 'amb-table-wrap' : 'table-responsive';
            tabla.before(marco);
            marco.append(tabla);
            contenedor = marco;
        }
        tarjeta.classList.add('tabla-listado');
        contenedor.classList.add('tabla-listado-scroll');
        tabla.classList.toggle('tabla-listado-amplia', totalColumnas >= 5);
        if (!contenedor.hasAttribute('tabindex')) contenedor.tabIndex = 0;
        if (!contenedor.hasAttribute('role')) contenedor.setAttribute('role', 'region');
        if (!contenedor.hasAttribute('aria-label') && !contenedor.hasAttribute('aria-labelledby')) {
            const titulo = tabla.caption?.textContent.trim() || tarjeta.querySelector('h2,h3')?.textContent.trim() || document.querySelector('h1')?.textContent.trim();
            if (titulo) contenedor.setAttribute('aria-label', titulo);
        }
        const originales = [...tabla.tBodies].flatMap(cuerpo => [...cuerpo.rows]);
        if (originales.some(fila => !fila.hasAttribute('data-tabla-vacio-generado'))) {
            originales.filter(fila => fila.hasAttribute('data-tabla-vacio-generado')).forEach(fila => fila.remove());
        } else if (!originales.length && !tabla.closest('[aria-busy="true"]')) {
            const fila = tabla.tBodies[0].insertRow();
            fila.setAttribute('data-tabla-vacio-generado', '');
            const celda = fila.insertCell();
            celda.colSpan = totalColumnas;
            celda.classList.add('clientes-vacio');
            celda.textContent = etiquetas[3];
        }
        const filas = [...tabla.tBodies].flatMap(cuerpo => [...cuerpo.rows]).filter(fila => !fila.hidden && !fila.classList.contains('d-none'));
        const vacias = filas.map(fila => estadoVacio(fila, totalColumnas)).filter(Boolean);
        vacias.forEach(celda => prepararVacio(celda, tarjeta));
        const cantidad = filas.length - vacias.length;
        const anterior = contenedor.previousElementSibling;
        if (esConteo(anterior)) actualizarResumen(anterior, cantidad);
        else contenedor.before(nuevoResumen('tabla-listado-conteo', cantidad));

        const pie = contenedor.nextElementSibling;
        if (pie?.hasAttribute('data-tabla-listado-resumen')) actualizarResumen(pie, cantidad);
        else if (!pie?.matches('.card-footer, [data-tabla-paginacion], .amb-pages, nav[aria-label*="Páginas"]') &&
                 !tarjeta.querySelector('.card-footer, [data-tabla-paginacion], .pagination, .amb-pages')) {
            contenedor.after(nuevoResumen('tabla-listado-pie', cantidad));
        }
        const filtros = [...tarjeta.querySelectorAll('form')].filter(formulario => formulario.method === 'get' && formulario.closest(selectorTarjeta) === tarjeta && !formulario.contains(tabla) && !formulario.closest('table'));
        for (const formulario of filtros) {
            if (formulario.closest('.card-footer')) continue;
            formulario.classList.add('tabla-listado-filtros');
            prepararBuscador(formulario);
        }
    }

    document.querySelectorAll(selectorTabla).forEach(prepararTabla);
    const pendientes = new Set();
    let programado = false;
    const agregarTabla = nodo => {
        if (nodo.nodeType !== Node.ELEMENT_NODE) return;
        const tabla = nodo.closest(selectorTabla);
        if (tabla) pendientes.add(tabla);
        nodo.querySelectorAll(selectorTabla).forEach(t => pendientes.add(t));
    };
    new MutationObserver(cambios => {
        for (const cambio of cambios) {
            if (cambio.type === 'attributes') {
                if (!cambio.target.matches('tr')) continue;
                const ocultaba = (cambio.oldValue ?? '').split(/\s+/).includes('d-none');
                if (cambio.attributeName === 'hidden' || ocultaba !== cambio.target.classList.contains('d-none')) {
                    agregarTabla(cambio.target);
                }
                continue;
            }
            const tabla = cambio.target.closest?.(selectorTabla);
            if (tabla) pendientes.add(tabla);
            cambio.addedNodes.forEach(agregarTabla);
        }
        if (!programado && pendientes.size) {
            programado = true;
            requestAnimationFrame(() => {
                programado = false;
                const tablas = [...pendientes];
                pendientes.clear();
                tablas.forEach(prepararTabla);
            });
        }
    }).observe(document.body, {childList: true, subtree: true, attributes: true, attributeOldValue: true, attributeFilter: ['hidden', 'class']});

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
