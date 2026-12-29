(() => {
    const formulario = document.querySelector('[data-formulario-visual]');
    if (!formulario) return;

    const vistaOriginal = formulario.querySelector('iframe.fd-vista-original');
    if (vistaOriginal) {
        const original = vistaOriginal.srcdoc;
        const raiz = document.documentElement;
        function aplicarTemaOriginal() {
            const tema = raiz.dataset.bsTheme === 'dark' ? 'dark' : 'light';
            const documento = original.replace('<html lang="es" data-bs-theme="light">', `<html lang="es" data-bs-theme="${tema}">`);
            if (vistaOriginal.srcdoc !== documento) vistaOriginal.srcdoc = documento;
        }
        aplicarTemaOriginal();
        new MutationObserver(aplicarTemaOriginal).observe(raiz, { attributeFilter: ['data-bs-theme'] });
    }

    const serializado = formulario.querySelector('[data-lienzo-estado]');
    const editor = formulario.querySelector('[data-lienzo-editor]');
    const escenario = formulario.querySelector('[data-lienzo-superficie]');
    const visor = formulario.querySelector('[data-lienzo-visor]');
    const cuadricula = formulario.querySelector('[data-lienzo-nodos]');
    const estructura = formulario.querySelector('[data-lienzo-estructura]');
    const inspector = formulario.querySelector('[data-lienzo-propiedades]');
    const vistas = [...formulario.querySelectorAll('[data-lienzo-vista]')];
    const medidas = formulario.querySelector('[data-lienzo-medidas]');
    const guardar = formulario.querySelector('[data-lienzo-guardar]');
    const tituloFormulario = formulario.elements.namedItem('titulo');
    const paginas = formulario.querySelector('[data-lienzo-paginas]');
    const catalogos = formulario.querySelector('[data-lienzo-catalogos]');
    const operaciones = formulario.querySelector('[data-lienzo-operaciones]');
    const vinculos = formulario.querySelector('[data-lienzo-vinculos]');
    const etiquetasVinculo = new Map(opcionesDe(vinculos));
    const destinos = new Map([...operaciones.content.querySelectorAll('option')].map(opcion => [
        opcion.value, {etiqueta: opcion.textContent, tabla: opcion.dataset.tabla, requeridos: (opcion.dataset.requeridos || '').split(' ').filter(Boolean)},
    ]));
    const tiposVinculables = new Set(['texto', 'parrafo', 'opciones', 'check']);
    const herramientas = [...formulario.querySelectorAll('[data-lienzo-agregar]')];
    const cajaHerramientas = editor.querySelector('.fd-herramientas');
    const paleta = new Map(herramientas.map(boton => [
        boton.dataset.lienzoAgregar, boton.textContent.trim(),
    ]));
    const ajusteLienzo = formulario.querySelector('[data-lienzo-ajuste]');
    const herramientasDiseno = crear('div', 'fd-herramientas-diseno');
    const barraObjetos = crear('div', 'fd-barra-objetos');
    const accesoHtml = botonIcono('Agregar bloque HTML', 'acceso-html', 'file-earmark-plus');
    const accesoMenu = botonIcono('Opciones del objeto', 'opciones-objeto', 'three-dots');
    const accesoCodigo = botonIcono('Código del formulario', 'codigo-formulario', 'code-slash');
    const accesoDatos = botonIcono('Objetos de datos', 'objetos-datos', 'database');
    const accesoConsulta = botonIcono('Consulta SQL', 'consulta-sql', 'terminal');
    const resumenDestino = crear('div', 'fd-resumen-destino');
    const destinoActual = boton('', 'objetos-datos', 'fd-destino-actual');
    const estadoDestino = crear('span', 'fd-estado-destino');
    estadoDestino.setAttribute('role', 'status');
    resumenDestino.tabIndex = -1;
    resumenDestino.append(destinoActual, estadoDestino);
    const menu = crear('div', 'fd-menu-objeto');
    menu.hidden = true;
    menu.id = 'fd-menu-objeto';
    menu.setAttribute('role', 'menu');
    accesoMenu.setAttribute('aria-haspopup', 'menu');
    accesoMenu.setAttribute('aria-controls', menu.id);
    accesoMenu.setAttribute('aria-expanded', 'false');
    barraObjetos.append(accesoCodigo, accesoDatos, accesoConsulta, accesoHtml, accesoMenu);
    herramientasDiseno.append(barraObjetos, resumenDestino);
    editor.querySelector('.fd-barra').after(herramientasDiseno);
    document.body.append(menu);
    const decorativos = new Set(['boton', 'panel', 'etiqueta', 'titulo', 'html', 'aviso', 'separador']);
    const abarca = new Set(['opciones', 'radio']);
    const sinAyuda = new Set(['boton', 'panel', 'etiqueta', 'titulo', 'separador']);
    const colores = [
        ['', 'Según la acción'], ['primary', 'Azul'], ['secondary', 'Gris'],
        ['success', 'Verde'], ['danger', 'Rojo'], ['warning', 'Ámbar'], ['info', 'Celeste'],
    ];
    const etiquetasHtml = new Set(['div', 'p', 'span', 'strong', 'b', 'em', 'i', 'u', 'small', 'ul', 'ol', 'li', 'br', 'h2', 'h3', 'h4', 'blockquote']);
    const clasesHtml = new Set(['text-primary', 'text-success', 'text-danger', 'text-muted', 'text-center', 'text-end',
        'small', 'lead', 'fw-semibold', 'mt-2', 'mb-2', 'border', 'rounded', 'px-2', 'py-2', 'bg-body-tertiary']);
    const sintaxis = {
        HTML: /<!--[\s\S]*?-->|<\/?[\w-]+(?:[^"'<>]|"[^"]*"|'[^']*')*>|&(?:#\d+|\w+);/g,
        CSS: /\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|#[a-f0-9]+(?=\s*[;,)}])|\b[\w-]+(?=\s*:)|[{}:;]|\b\d+(?:\.\d+)?(?:px|rem|em|%|fr)?/gi,
        JavaScript: /\/\/[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\b(?:aitrol|acciones|true|false|null)\b|[{}[\]():;]|\b\d+(?:\.\d+)?/g,
    };
    const inicial = JSON.parse(serializado.value);
    const estado = inicial && typeof inicial === 'object' && !Array.isArray(inicial) ? inicial : {};
    if (!Array.isArray(estado.elementos)) estado.elementos = [];
    const predeterminado = !!estado.base;
    const zonas = [...(formulario.querySelector('[data-lienzo-zonas]')?.content.querySelectorAll('option') || [])]
        .map(opcion => [opcion.value, opcion.textContent]);
    const zonaDe = nodo => nodo?.zona || 'adicional';
    let zonaVista = estado.elementos.length ? zonaDe(estado.elementos[0]) : zonas[0]?.[0];
    const elegirZona = crear('select', 'form-select form-select-sm');
    if (zonas.length) {
        elegirZona.append(...zonas.map(([valor, etiqueta]) => new Option(etiqueta, valor)));
        elegirZona.value = zonaVista;
        const rotulo = crear('label', 'fd-zona-edicion', 'Zona del formulario');
        rotulo.append(elegirZona);
        visor.closest('.fd-mesa').before(rotulo);
        elegirZona.addEventListener('change', () => {
            zonaVista = elegirZona.value;
            seleccionar(null);
        });
    }
    if (predeterminado) {
        accesoCodigo.remove();
        accesoDatos.remove();
        resumenDestino.remove();
        const botonNativo = herramientas.findIndex(herramienta => herramienta.dataset.lienzoAgregar === 'boton');
        if (botonNativo >= 0) herramientas.splice(botonNativo, 1)[0].remove();
    }
    let seleccion = null;
    let arrastrado = null;
    let guia = null;
    let anchoVista = window.matchMedia('(max-width: 700px)').matches ? 390 : 0;
    let escala = 1;
    let focoMenu = null;
    let panelVinculos = null;
    let columnaActiva = null;
    let arrastreColumna = false;
    let solicitudTablas;
    const destinosColumna = new Map();

    function limitar(valor, minimo, maximo, respaldo) {
        const numero = Number.parseInt(valor, 10);
        return Number.isFinite(numero) ? Math.max(minimo, Math.min(maximo, numero)) : respaldo;
    }

    function crear(tag, clase, texto) {
        const elemento = document.createElement(tag);
        if (clase) elemento.className = clase;
        if (texto) elemento.textContent = texto;
        return elemento;
    }

    function boton(texto, accion, clase = 'btn btn-sm btn-outline-secondary') {
        const control = crear('button', clase, texto);
        control.type = 'button';
        control.dataset.lienzoAccion = accion;
        return control;
    }

    function icono(nombre) {
        const marca = crear('i', 'bi bi-' + nombre);
        marca.setAttribute('aria-hidden', 'true');
        return marca;
    }

    function botonIcono(etiqueta, accion, nombre) {
        const control = boton('', accion, 'btn btn-sm btn-outline-primary fd-boton-icono');
        control.title = etiqueta;
        control.setAttribute('aria-label', etiqueta);
        control.append(icono(nombre));
        return control;
    }

    function editorFuente(lenguaje, valor = '', limite = 12000) {
        const bloque = crear('div', 'fd-fuente');
        const margen = crear('pre', 'fd-fuente-lineas');
        const codigo = crear('pre', 'fd-fuente-color');
        const entrada = crear('textarea', 'fd-fuente-entrada');
        const estadoCursor = crear('span', 'fd-fuente-cursor');
        margen.setAttribute('aria-hidden', 'true');
        codigo.setAttribute('aria-hidden', 'true');
        entrada.setAttribute('aria-label', 'Código ' + lenguaje);
        entrada.autocapitalize = 'off';
        entrada.autocomplete = 'off';
        entrada.spellcheck = false;
        entrada.wrap = 'off';
        entrada.maxLength = limite;
        entrada.value = valor;
        bloque.append(margen, codigo, entrada);

        function desplazar() {
            codigo.scrollTop = margen.scrollTop = entrada.scrollTop;
            codigo.scrollLeft = entrada.scrollLeft;
        }

        function cursor() {
            const lineas = entrada.value.slice(0, entrada.selectionStart).split('\n');
            estadoCursor.textContent = 'Línea ' + lineas.length + ', columna ' + (lineas.at(-1).length + 1);
        }

        function mostrar() {
            const texto = entrada.value;
            const contenido = document.createDocumentFragment();
            let inicio = 0;
            for (const coincidencia of texto.matchAll(sintaxis[lenguaje])) {
                const marca = coincidencia[0];
                contenido.append(document.createTextNode(texto.slice(inicio, coincidencia.index)));
                const tipo = /^(<!--|\/\/|\/\*)/.test(marca) ? 'comentario' : /^["']/.test(marca) ? 'texto'
                    : /^[\d#]/.test(marca) ? 'valor' : 'estructura';
                contenido.append(crear('span', 'fd-sintaxis-' + tipo, marca));
                inicio = coincidencia.index + marca.length;
            }
            contenido.append(document.createTextNode(texto.slice(inicio) + '\n'));
            codigo.replaceChildren(contenido);
            const total = texto.split('\n').length;
            margen.textContent = Array.from({length: total}, (_, i) => i + 1).join('\n') + '\n';
            desplazar();
            cursor();
        }

        entrada.addEventListener('input', mostrar);
        entrada.addEventListener('scroll', desplazar, {passive: true});
        for (const evento of ['click', 'keyup', 'select', 'focus']) entrada.addEventListener(evento, cursor);
        mostrar();
        return { bloque, entrada, estadoCursor, mostrar };
    }

    function ubicar(nodo) {
        for (const item of estado.elementos) {
            if (item === nodo) return { lista: estado.elementos, panel: null };
            if (item?.tipo === 'panel' && Array.isArray(item.hijos) && item.hijos.includes(nodo)) {
                return { lista: item.hijos, panel: item };
            }
        }
        return null;
    }

    function nodosFormulario() {
        return estado.elementos.flatMap(nodo => nodo.tipo === 'panel' ? nodo.hijos ?? [] : [nodo]);
    }

    function columnasDe(tabla, id) {
        const entradas = tabla.campos.flatMap(campo => campo.vinculos.flatMap(vinculo => {
            const destino = vinculo.operaciones.find(op => op.id === id);
            return destino ? [[vinculo.alias, {
                ...vinculo, origen: destino.origen, detalle: destino.etiqueta || vinculo.etiqueta, relacion: campo.relacion,
            }]] : [];
        }));
        return new Map(entradas);
    }

    function opcionesDeColumna(tabla, campo) {
        const disponibles = new Map();
        for (const operacion of tabla.operaciones) {
            const columnas = columnasDe(tabla, operacion.id);
            for (const vinculo of campo.vinculos) {
                const columna = columnas.get(vinculo.alias);
                if (!columna) continue;
                const clave = operacion.categoria + ':' + columna.alias;
                const previa = disponibles.get(clave);
                if (!previa || operacion.id === estado.operacion || (previa.operacion.id !== estado.operacion && !operacion.modificar)) {
                    disponibles.set(clave, {tabla, operacion, columna, columnas});
                }
            }
        }
        return [...disponibles.values()];
    }

    function agregarRequeridos(operacion, columnas) {
        const existentes = new Set(nodosFormulario().map(nodo => nodo.vinculo));
        for (const alias of operacion.requeridos.filter(alias => !existentes.has(alias))) {
            const columna = columnas.get(alias);
            if (!columna || nodosFormulario().filter(nodo => !decorativos.has(nodo.tipo)).length >= 30) break;
            const nodo = crearNodo(columna.control);
            if (!nodo) break;
            nodo.etiqueta = columna.detalle;
            estado.elementos.push(nodo);
            vincular(nodo, columna, operacion);
        }
        seleccionar(seleccion);
    }

    function cargarTablas() {
        solicitudTablas ??= fetch('/configuraciones/formularios-dinamicos/objetos', {headers: {Accept: 'application/json'}})
            .then(async respuesta => {
                if (!respuesta.ok) throw new Error('Error al consultar tablas');
                return (await respuesta.json()).tablas;
            }).catch(error => {
                solicitudTablas = null;
                throw error;
            });
        return solicitudTablas;
    }

    function buscarComo(texto) {
        return texto.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase().trim();
    }

    function coincideDatos(consulta, ...textos) {
        const conjunto = buscarComo(textos.filter(Boolean).join(' '));
        return consulta.split(/\s+/).every(palabra => conjunto.includes(palabra));
    }

    function identidadTabla(tabla) {
        return [tabla.modulo, tabla.alias || tabla.etiqueta].filter(Boolean).join(' · ');
    }

    function vinculosPendientes() {
        const requeridos = destinos.get(estado.operacion)?.requeridos || [];
        const aplicados = new Set(nodosFormulario().map(nodo => nodo.vinculo));
        return requeridos.filter(alias => !aplicados.has(alias)).map(alias => etiquetasVinculo.get(alias));
    }

    function completarResumen() {
        const destino = destinos.get(estado.operacion);
        destinoActual.replaceChildren(icono('database'), document.createTextNode(destino ? 'Tabla · ' + destino.tabla : 'Guardar respuestas'));
        destinoActual.title = 'Configurar destino de datos';
        const pendientes = vinculosPendientes();
        estadoDestino.classList.toggle('fd-vinculos-pendientes', pendientes.length > 0);
        estadoDestino.textContent = pendientes.length ? 'Completa antes de probar · ' + pendientes.join(', ')
            : destino ? 'Vínculos completos' : '';
    }

    function quitarVinculo(nodo) {
        delete nodo.vinculo;
        const anterior = nodo.vinculo_previo;
        if (anterior) nodo.requerido = anterior.requerido;
        if (anterior?.origen) nodo.origen = anterior.origen;
        else if (anterior || nodo.origen === 'profesional') delete nodo.origen;
        delete nodo.vinculo_previo;
    }

    function vincular(nodo, columna, operacion) {
        if (nodo.tipo !== columna.control || nodo.consulta_sql || estado.operacion !== operacion.id) return false;
        for (const anterior of nodosFormulario()) {
            if (anterior !== nodo && anterior.vinculo === columna.alias) quitarVinculo(anterior);
        }
        if (!nodo.vinculo) nodo.vinculo_previo = {requerido: Boolean(nodo.requerido), origen: nodo.origen || ''};
        nodo.vinculo = columna.alias;
        nodo.requerido = operacion.requeridos.includes(columna.alias);
        if (columna.origen) nodo.origen = columna.origen;
        return true;
    }

    function cambiarDestino(operacion, columnas, conservar = true) {
        const id = operacion?.id || '';
        if ((estado.operacion || '') === id) return;
        estado.operacion = id;
        if (panelVinculos) {
            cancelarColumna();
            panelVinculos.remove();
            panelVinculos = null;
            cajaHerramientas.hidden = false;
        }
        for (const nodo of nodosFormulario().filter(nodo => nodo.vinculo)) {
            const columna = conservar ? columnas?.get(nodo.vinculo) : null;
            if (columna) vincular(nodo, columna, operacion);
            else quitarVinculo(nodo);
        }
    }

    function marcarDestinosColumna() {
        for (const [elemento, nodo] of destinosColumna) {
            elemento.classList.toggle('fd-recibe-columna', !nodo.consulta_sql && nodo.tipo === columnaActiva?.control);
        }
        panelVinculos?.querySelectorAll('[data-lienzo-columna]').forEach(boton => {
            const alias = boton.dataset.lienzoColumna;
            boton.setAttribute('aria-pressed', String(alias === columnaActiva?.alias));
            const nodo = nodosFormulario().find(nodo => nodo.vinculo === alias);
            boton.querySelector('small').textContent = nodo ? 'Vinculada a ' + nodo.etiqueta : boton.dataset.tipoControl;
        });
    }

    function cancelarColumna() {
        columnaActiva = null;
        arrastreColumna = false;
        marcarDestinosColumna();
    }

    function conectarDestinoColumna(elemento, nodo, enCanvas) {
        if (!panelVinculos || !nodo || nodo.consulta_sql || decorativos.has(nodo.tipo)) return;
        destinosColumna.set(elemento, nodo);
        function asignar(evento) {
            if (!columnaActiva || nodo.tipo !== columnaActiva.control) return;
            evento.preventDefault();
            evento.stopImmediatePropagation();
            panelVinculos.asignarColumna(nodo);
        }
        elemento.addEventListener('dragover', evento => {
            if (!arrastreColumna || nodo.tipo !== columnaActiva?.control) return;
            evento.preventDefault();
            evento.stopPropagation();
            evento.dataTransfer.dropEffect = 'link';
        });
        elemento.addEventListener('drop', evento => {
            if (arrastreColumna) asignar(evento);
        });
        elemento.addEventListener('click', evento => {
            if (!arrastreColumna && (!enCanvas || evento.target.closest('.fd-objeto') === elemento)) asignar(evento);
        }, { capture: enCanvas });
    }

    function abrirVinculosEnLienzo(tabla, operacion, columnas) {
        panelVinculos?.remove();
        cancelarColumna();
        const panel = crear('aside', 'fd-herramientas fd-vinculos-lienzo');
        panelVinculos = panel;
        const cabecera = crear('h2', 'fd-cabecera', 'Vincular columnas');
        cabecera.prepend(icono('link-45deg'));
        const cuerpo = crear('div', 'fd-vinculos-cuerpo');
        const lista = crear('div', 'fd-vinculos-lista');
        const mensaje = crear('p', 'fd-vinculos-estado');
        mensaje.setAttribute('role', 'status');
        const cerrar = boton('Cerrar vínculos', 'cerrar-vinculos');
        cerrar.addEventListener('click', () => {
            cancelarColumna();
            panel.remove();
            panelVinculos = null;
            cajaHerramientas.hidden = false;
            seleccionar(seleccion);
            accesoDatos.focus();
        });
        cuerpo.append(crear('p', 'fd-vinculos-operacion', identidadTabla(tabla)),
            crear('p', 'fd-vinculos-estado', 'Arrastra una columna a un control o selecciona ambos.'), lista, mensaje, cerrar);
        panel.append(cabecera, cuerpo);
        panel.setAttribute('aria-label', identidadTabla(tabla) + ' · Vincular columnas');
        cajaHerramientas.before(panel);
        cajaHerramientas.hidden = true;

        function filas() {
            lista.replaceChildren();
            for (const columna of columnas.values()) {
                const botonColumna = boton('', 'columna-lienzo', 'fd-vinculo-columna');
                botonColumna.dataset.lienzoColumna = columna.alias;
                botonColumna.dataset.tipoControl = paleta.get(columna.control);
                botonColumna.draggable = true;
                botonColumna.append(icono('grip-vertical'), crear('span', '', columna.etiqueta), crear('small'));
                botonColumna.addEventListener('click', () => {
                    columnaActiva = columnaActiva === columna ? null : columna;
                    marcarDestinosColumna();
                    mensaje.textContent = columnaActiva ? 'Selecciona un control de tipo ' + paleta.get(columna.control) + '.' : '';
                });
                botonColumna.addEventListener('dragstart', evento => {
                    evento.dataTransfer.setData('text/plain', columna.etiqueta);
                    evento.dataTransfer.effectAllowed = 'link';
                    columnaActiva = columna;
                    arrastreColumna = true;
                    marcarDestinosColumna();
                });
                botonColumna.addEventListener('dragend', cancelarColumna);
                lista.append(botonColumna);
            }
        }
        panel.asignarColumna = nodo => {
            const columna = columnaActiva;
            const porArrastre = arrastreColumna;
            if (!estado.operacion) estado.operacion = operacion.id;
            if (!vincular(nodo, columna, operacion)) return;
            cancelarColumna();
            seleccionar(nodo);
            filas();
            marcarDestinosColumna();
            mensaje.textContent = columna.etiqueta + ' se vinculó a ' + nodo.etiqueta + '.';
            if (!porArrastre) lista.querySelector('[data-lienzo-columna="' + columna.alias + '"]')?.focus({ preventScroll: true });
        };
        filas();
        seleccionar(seleccion);
        requestAnimationFrame(() => lista.querySelector('button')?.focus());
    }

    function valores(nodo) {
        if (Array.isArray(nodo.opciones)) return nodo.opciones.filter(valor => typeof valor === 'string');
        return typeof nodo.opciones === 'string' ? nodo.opciones.split(/\r?\n/).map(valor => valor.trim()).filter(Boolean) : [];
    }

    function opcionesDe(plantilla) {
        return [...plantilla.content.querySelectorAll('option')].map(opcion => [opcion.value, opcion.textContent]);
    }

    function claseBoton(nodo) {
        const guardar = !nodo.accion || nodo.accion === 'enviar';
        const color = colores.some(([clave]) => clave && clave === nodo.color) ? nodo.color : guardar ? 'primary' : 'secondary';
        const contorno = nodo.estilo_boton ? nodo.estilo_boton === 'contorno' : !guardar;
        return 'btn btn-' + (contorno ? 'outline-' : '') + color;
    }

    function vistaHtml(codigo) {
        if (new TextEncoder().encode(codigo).length > 6000) return null;
        const texto = codigo.replaceAll('<br>', '<br/>').replaceAll('&nbsp;', '\u00A0');
        const documento = new DOMParser().parseFromString('<fragmento>' + texto + '</fragmento>', 'application/xml');
        if (documento.documentElement.localName !== 'fragmento') return null;
        function copiar(destino, fuente, nivel) {
            for (const pieza of fuente.childNodes) {
                if (pieza.nodeType === Node.TEXT_NODE || pieza.nodeType === Node.CDATA_SECTION_NODE) {
                    destino.append(document.createTextNode(pieza.textContent));
                    continue;
                }
                if (nivel >= 20 || pieza.nodeType !== Node.ELEMENT_NODE || pieza.namespaceURI
                    || !etiquetasHtml.has(pieza.localName) || (pieza.localName === 'br' && pieza.hasChildNodes())) return false;
                const elemento = document.createElement(pieza.localName);
                for (const atributo of pieza.attributes) {
                    if (atributo.name !== 'class' || atributo.namespaceURI
                        || !atributo.value.split(/[ \t\r\n\f]+/).filter(Boolean).every(clase => clasesHtml.has(clase))) return false;
                    elemento.className = atributo.value;
                }
                if (!copiar(elemento, pieza, nivel + 1)) return false;
                destino.append(elemento);
            }
            return true;
        }
        const fragmento = document.createDocumentFragment();
        return copiar(fragmento, documento.documentElement, 0) ? fragmento : null;
    }

    function vista(nodo) {
        const etiqueta = typeof nodo.etiqueta === 'string' ? nodo.etiqueta : '';
        const contenido = typeof nodo.contenido === 'string' ? nodo.contenido : '';
        const muestra = crear('div', 'fd-muestra');
        muestra.inert = true;
        if (nodo.tipo === 'boton') {
            muestra.append(boton(etiqueta || 'Botón', 'muestra', claseBoton(nodo)));
        } else if (nodo.tipo === 'separador') {
            muestra.append(crear('hr'));
        } else if (nodo.tipo === 'titulo') {
            muestra.append(crear('h2', 'h5 mb-0', etiqueta));
        } else if (nodo.tipo === 'etiqueta') {
            muestra.append(crear('p', 'fw-semibold mb-0', etiqueta));
        } else if (nodo.tipo === 'html' || nodo.tipo === 'aviso') {
            const bloque = crear(nodo.tipo === 'html' ? 'article' : 'aside', nodo.tipo === 'html' ? 'fd-html' : 'alert alert-info fd-texto mb-0');
            bloque.append(crear('h3', 'h6 mb-1', etiqueta));
            if (nodo.tipo === 'html' && nodo.codigo_html) {
                bloque.append(vistaHtml(nodo.codigo_html) ?? crear('p', 'text-danger small mb-0', 'Revisa el HTML y sus clases de estilo.'));
            } else {
                bloque.append(crear('p', 'fd-texto mb-0', contenido));
            }
            muestra.append(bloque);
        } else if (nodo.tipo === 'check' || nodo.tipo === 'radio') {
            if (nodo.tipo === 'radio') muestra.append(crear('span', 'form-label d-block', etiqueta));
            const opciones = nodo.tipo === 'check' ? [etiqueta] : valores(nodo);
            for (const opcion of opciones) {
                const fila = crear('div', 'form-check');
                const input = crear('input', 'form-check-input');
                input.type = nodo.tipo === 'check' ? 'checkbox' : 'radio';
                fila.append(input, crear('span', 'form-check-label', opcion));
                muestra.append(fila);
            }
        } else {
            muestra.append(crear('span', 'form-label d-block', etiqueta + (nodo.requerido ? ' *' : '')));
            if (nodo.tipo === 'opciones') {
                const lista = crear('select', 'form-select');
                lista.setAttribute('data-select2-nativo', '');
                const origen = [...catalogos.content.querySelectorAll('option')].find(opcion => opcion.value === nodo.origen);
                lista.append(new Option(nodo.origen && origen ? origen.textContent : 'Selecciona una opción'));
                if (!nodo.origen) {
                    for (const opcion of valores(nodo)) lista.append(new Option(opcion));
                }
                muestra.append(lista);
            } else {
                const input = crear(nodo.tipo === 'parrafo' ? 'textarea' : 'input', 'form-control');
                if (input.tagName === 'INPUT') {
                    input.type = { numero: 'number', fecha: 'date', hora: 'time', correo: 'email', telefono: 'tel' }[nodo.tipo] || 'text';
                    if (nodo.mascara_captura) input.placeholder = nodo.mascara_captura === 'ruc' ? '13 dígitos' : '10 dígitos';
                } else {
                    input.rows = 3;
                }
                muestra.append(input);
            }
        }
        if (!decorativos.has(nodo.tipo) && contenido) muestra.append(crear('p', 'form-text fd-texto mb-0', contenido));
        return muestra;
    }

    function crearNodo(tipo) {
        const total = estado.elementos.length + estado.elementos.reduce((cantidad, nodo) => cantidad + (nodo?.hijos?.length || 0), 0);
        if (total >= 60) {
            medidas.textContent = 'Máximo 60 componentes';
            return null;
        }
        const nodo = {tipo, etiqueta: paleta.get(tipo), ancho: 12, alto: 0, requerido: false};
        if (tipo === 'panel') nodo.hijos = [];
        if (tipo === 'boton') Object.assign(nodo, { etiqueta: 'Guardar', accion: 'enviar', ancho: 4 });
        if (abarca.has(tipo)) nodo.opciones = ['Opción 1', 'Opción 2'];
        if (predeterminado && !decorativos.has(tipo)) {
            const claves = new Set(nodosFormulario().map(objeto => objeto.clave_dato));
            let indice = 1;
            while (claves.has('campo_' + indice)) indice += 1;
            nodo.clave_dato = 'campo_' + indice;
        }
        if (predeterminado) nodo.zona = zonaVista;
        return nodo;
    }

    function marcarGuia(zona) {
        if (guia === zona) return;
        guia?.classList.remove('fd-guia');
        guia = zona;
        guia?.classList.add('fd-guia');
    }

    function terminarArrastre() {
        arrastrado = null;
        marcarGuia(null);
        editor.classList.remove('fd-arrastrando');
    }

    function iniciarArrastre(evento, origen) {
        arrastrado = origen;
        evento.dataTransfer.setData('text/plain', 'componente');
        evento.dataTransfer.effectAllowed = origen.nodo ? 'move' : 'copy';
        editor.classList.add('fd-arrastrando');
    }

    function manejarSoltar(zona, lista, antes, panel) {
        const aceptado = () => arrastrado
            && (!arrastrado.nodo || (arrastrado.nodo !== antes && arrastrado.nodo !== panel))
            && !(panel && (arrastrado.tipo ?? arrastrado.nodo?.tipo) === 'panel');
        function destinoValido(evento) {
            if (aceptado()) return true;
            if (arrastrado?.nodo && (arrastrado.nodo === antes || arrastrado.nodo === panel)) {
                marcarGuia(null);
                evento.stopPropagation();
            }
            return false;
        }
        zona.addEventListener('dragover', evento => {
            if (!destinoValido(evento)) return;
            evento.preventDefault();
            evento.stopPropagation();
            evento.dataTransfer.dropEffect = arrastrado.nodo ? 'move' : 'copy';
            marcarGuia(zona);
        });
        zona.addEventListener('dragleave', evento => {
            if (guia === zona && !zona.contains(evento.relatedTarget)) marcarGuia(null);
        });
        zona.addEventListener('drop', evento => {
            if (!destinoValido(evento)) return;
            evento.preventDefault();
            evento.stopPropagation();
            const nodo = arrastrado.nodo ?? crearNodo(arrastrado.tipo);
            const origen = arrastrado.nodo && ubicar(nodo)?.lista;
            terminarArrastre();
            if (!nodo) return;
            if (origen) origen.splice(origen.indexOf(nodo), 1);
            if (origen) delete nodo.posicion;
            if (predeterminado) {
                if (panel) delete nodo.zona;
                else nodo.zona = zonaVista;
            }
            lista.splice(antes ? lista.indexOf(antes) : lista.length, 0, nodo);
            seleccionar(nodo);
        });
    }

    function pintarNodos(destino, lista, panel = null) {
        destino.replaceChildren();
        for (const nodo of lista) {
            if (!nodo || !paleta.has(nodo.tipo)) continue;
            if (zonas.length && !panel && zonaDe(nodo) !== zonaVista) continue;
            const caja = crear('div', 'fd-componente fd-objeto');
            caja.classList.toggle('fd-seleccionado', nodo === seleccion);
            caja.style.setProperty('--fd-columnas', limitar(nodo.ancho, 1, 12, 12));
            caja.style.setProperty('--fd-alto-objeto', limitar(nodo.alto, 0, 320, 0) + 'px');
            caja.style.minHeight = limitar(nodo.alto, 0, 320, 0) + 'px';
            posicionar(caja, nodo.posicion);
            const asa = boton('⠿', 'seleccionar-nodo', 'fd-asa');
            const nombre = nodo.etiqueta || paleta.get(nodo.tipo);
            asa.title = 'Seleccionar o reordenar ' + nombre;
            asa.setAttribute('aria-label', asa.title);
            asa.setAttribute('aria-pressed', String(seleccion === nodo));
            asa.draggable = true;
            asa.addEventListener('dragstart', evento => iniciarArrastre(evento, { nodo }));
            asa.addEventListener('dragend', terminarArrastre);
            conectarDestinoColumna(caja, nodo, true);
            caja.addEventListener('click', evento => {
                if (evento.target.closest('.fd-objeto') === caja && seleccion !== nodo) seleccionar(nodo);
            });
            caja.addEventListener('contextmenu', evento => abrirContextual(evento, nodo));
            caja.addEventListener('pointerdown', evento => {
                if (!columnaActiva) moverEnLienzo(evento, caja, destino, nodo);
            });
            if (nodo.tipo === 'html') caja.addEventListener('dblclick', evento => {
                if (evento.target.closest('.fd-objeto') === caja) ampliarHtml(nodo, accesoHtml);
            });
            asa.addEventListener('click', () => {
                seleccionar(nodo);
                cuadricula.querySelector('.fd-seleccionado > .fd-asa')?.focus({ preventScroll: true });
            });
            caja.append(asa);
            if (nodo.tipo === 'panel' && !panel) {
                if (!Array.isArray(nodo.hijos)) nodo.hijos = [];
                const grupo = crear('section', 'fd-panel');
                const interior = crear('div', 'fd-cuadricula');
                grupo.append(crear('h3', 'h6', nodo.etiqueta || 'Panel'), interior);
                pintarNodos(interior, nodo.hijos, nodo);
                caja.append(grupo);
                manejarSoltar(grupo, nodo.hijos, null, nodo);
            } else {
                caja.append(vista(nodo));
                if (!predeterminado && tiposVinculables.has(nodo.tipo)) {
                    const columna = etiquetasVinculo.get(nodo.vinculo);
                    const acceso = columna ? boton(columna, 'vinculo-rapido', 'fd-indicador-vinculo')
                        : botonIcono('Vincular ' + nodo.etiqueta, 'vinculo-rapido', 'link-45deg');
                    if (columna) {
                        acceso.prepend(icono('link-45deg'));
                        acceso.title = 'Cambiar vínculo de ' + nodo.etiqueta;
                    } else {
                        acceso.classList.add('fd-asa', 'fd-vinculo-rapido');
                    }
                    acceso.addEventListener('click', evento => {
                        evento.stopPropagation();
                        mostrarVinculoDirecto(nodo, acceso);
                    });
                    caja.append(acceso);
                }
            }
            if (nodo === seleccion) {
                const mover = botonIcono('Mover ' + nombre, 'mover-libre', 'arrows-move');
                mover.classList.add('fd-mover');
                mover.addEventListener('pointerdown', evento => moverEnLienzo(evento, caja, destino, nodo, true));
                mover.addEventListener('keydown', evento => {
                    const cambio = direccionTecla(evento);
                    if (!cambio) return;
                    const actual = nodo.posicion || coordenadas(caja, destino);
                    nodo.posicion = {
                        x: limitar(actual.x + cambio.x, 0, maximoHorizontal(caja, destino), actual.x),
                        y: limitar(actual.y + cambio.y, 0, 6000, actual.y),
                    };
                    seleccionar(nodo);
                    cuadricula.querySelector('.fd-seleccionado > .fd-mover')?.focus({preventScroll:true});
                });
                caja.append(mover);
                for (const eje of ['ancho', 'alto', 'ambos']) {
                    const ajuste = boton('', 'ajustar-' + eje, 'fd-ajuste fd-ajuste-' + eje);
                    ajuste.title = eje === 'ambos' ? 'Ajustar ancho y alto' : 'Ajustar ' + eje;
                    ajuste.setAttribute('aria-label', ajuste.title);
                    ajuste.addEventListener('keydown', evento => {
                        const cambio = direccionTecla(evento);
                        if (!cambio) return;
                        if (eje !== 'alto' && cambio.x) nodo.ancho = limitar(nodo.ancho + Math.sign(cambio.x), 1, 12, 12);
                        if (eje !== 'ancho' && cambio.y) nodo.alto = limitar((nodo.alto || caja.offsetHeight) + cambio.y, 0, 320, 0);
                        seleccionar(nodo);
                        cuadricula.querySelector('.fd-seleccionado > .fd-ajuste-' + eje)?.focus({preventScroll:true});
                    });
                    ajuste.addEventListener('pointerdown', evento => redimensionar(evento, nodo, destino, eje));
                    caja.append(ajuste);
                }
            }
            manejarSoltar(caja, lista, nodo, panel);
            destino.append(caja);
        }
        if (!destino.childElementCount) {
            const vacio = crear('p', 'fd-vacio', panel ? 'Suelta los controles dentro del panel.' : 'Arrastra un control al lienzo o selecciónalo en la caja de herramientas.');
            destino.append(vacio);
        } else {
            const final = crear('div', 'fd-fin');
            manejarSoltar(final, lista, null, panel);
            destino.append(final);
        }
    }

    function pintarEstructura() {
        const entradas = new Map();
        function rama(nodos) {
            const lista = crear('ul', 'fd-ramas');
            for (const nodo of nodos) {
                if (!nodo || !paleta.has(nodo.tipo)) continue;
                const item = crear('li');
                item.append(entrada(nodo, nodo.etiqueta || paleta.get(nodo.tipo)));
                if (nodo.hijos?.length) item.append(rama(nodo.hijos));
                lista.append(item);
            }
            return lista;
        }
        function entrada(nodo, texto) {
            const control = boton(texto, 'seleccionar-estructura', 'fd-elemento-estructura');
            const icono = crear('i', nodo?.tipo === 'panel' || !nodo ? 'bi bi-folder2-open' : 'bi bi-square');
            icono.setAttribute('aria-hidden', 'true');
            control.prepend(icono);
            control.setAttribute('aria-pressed', String(nodo === seleccion));
            conectarDestinoColumna(control, nodo, false);
            control.addEventListener('click', () => {
                seleccionar(nodo).get(nodo)?.focus({ preventScroll: true });
                if (nodo) cuadricula.querySelector('.fd-seleccionado')?.scrollIntoView({block:'nearest', inline:'nearest'});
            });
            control.addEventListener('contextmenu', evento => abrirContextual(evento, nodo));
            entradas.set(nodo, control);
            return control;
        }
        estructura.replaceChildren(entrada(null, 'Formulario'), rama(estado.elementos));
        return entradas;
    }

    function propiedad(destino, nombre, campo, tipo, valor, opciones = []) {
        const label = crear('label', 'fd-propiedad');
        label.append(crear('span', '', nombre));
        const tag = tipo === 'textarea' || tipo === 'select' ? tipo : 'input';
        const control = crear(tag, tipo === 'select' ? 'form-select form-select-sm' : 'form-control form-control-sm');
        control.dataset.lienzoPropiedad = campo;
        if (tipo === 'select') {
            control.setAttribute('data-select2-notificar', '');
            for (const [clave, nombreOpcion] of opciones) control.append(new Option(nombreOpcion, clave));
        } else if (tipo === 'textarea') {
            control.rows = campo === 'codigo_html' ? 6 : 3;
            control.maxLength = campo === 'codigo_html' ? 6000 : 2000;
            if (campo === 'codigo_html') {
                control.classList.add('fd-codigo');
                control.placeholder = '<p class="text-primary"><strong>Texto destacado</strong></p>';
                control.spellcheck = false;
            }
        } else {
            control.type = tipo;
            if (tipo === 'text') control.maxLength = {clave_dato: 48, mensaje: 240}[campo] ?? 120;
            if (campo === 'clave_dato') control.placeholder = 'ej. identificacion';
            if (tipo === 'number') [control.min, control.max] = opciones;
        }
        if (tipo === 'checkbox') {
            control.className = 'form-check-input';
            control.checked = valor === true;
        } else {
            control.value = valor ?? '';
        }
        label.append(control);
        destino.append(label);
    }

    function pintarInspector() {
        inspector.replaceChildren();
        inspector.append(crear('p', 'fd-tipo-propiedades', seleccion ? paleta.get(seleccion.tipo) : 'Formulario'));
        if (!seleccion) {
            inspector.append(crear('h3', 'fd-categoria', 'Tamaño del lienzo'));
            propiedad(inspector, 'Ancho en píxeles', 'ancho', 'number', estado.ancho, [320, 1440]);
            propiedad(inspector, 'Alto mínimo en píxeles', 'alto', 'number', estado.alto, [240, 1400]);
            if (predeterminado) {
                if (estado.elementos.length) {
                    inspector.append(boton('Quitar todos los componentes', 'quitar-todos', 'btn btn-sm btn-outline-danger mt-2'));
                }
                return;
            }
            inspector.append(crear('h3', 'fd-categoria', 'Publicación'));
            propiedad(inspector, 'Mostrar en el menú lateral', 'menu', 'checkbox', estado.menu);
            propiedad(inspector, 'Acceso directo en una página', 'pagina', 'select', estado.pagina,
                [...paginas.content.querySelectorAll('option')].map(opcion => [opcion.value, opcion.textContent]));
            inspector.append(crear('p', 'small text-body-secondary mb-0', 'Los accesos se activan al publicar la revisión.'));
            inspector.append(crear('h3', 'fd-categoria', 'Destino de datos'));
            const operacion = destinos.get(estado.operacion);
            inspector.append(crear('p', 'fd-ayuda-propiedades', operacion?.tabla || 'Guardar respuestas'));
            inspector.append(boton('Ver objetos de datos', 'objetos-datos'));
            return;
        }
        const nodo = seleccion;
        if (!predeterminado && tiposVinculables.has(nodo.tipo) && !nodo.consulta_sql) {
            const columna = etiquetasVinculo.get(nodo.vinculo);
            const tarjeta = crear('div', 'fd-propiedades-vinculo');
            const titulo = crear('strong', '', 'Columna de datos');
            titulo.prepend(icono('link-45deg'));
            tarjeta.append(titulo, crear('p', '', columna || 'Sin vincular'),
                boton(columna ? 'Cambiar vínculo' : 'Vincular campo', 'vinculo-directo', 'btn btn-sm btn-outline-primary'));
            inspector.append(tarjeta);
        }
        inspector.append(crear('h3', 'fd-categoria', 'General'));
        if (nodo.tipo !== 'separador') propiedad(inspector, 'Etiqueta', 'etiqueta', 'text', nodo.etiqueta);
        if (!sinAyuda.has(nodo.tipo)) {
            propiedad(inspector, decorativos.has(nodo.tipo) ? 'Contenido' : 'Texto de ayuda', 'contenido', 'textarea', nodo.contenido);
        }
        if (nodo.tipo === 'html') {
            inspector.append(crear('h3', 'fd-categoria', 'HTML y estilos'));
            propiedad(inspector, 'Código HTML', 'codigo_html', 'textarea', nodo.codigo_html);
            inspector.append(boton('Editar HTML y estilos', 'ampliar-html', 'btn btn-sm btn-outline-primary'));
        }
        if (!decorativos.has(nodo.tipo)) {
            propiedad(inspector, 'Campo obligatorio', 'requerido', 'checkbox', nodo.requerido);
            if (nodo.vinculo) inspector.querySelector('[data-lienzo-propiedad="requerido"]').disabled = true;
            inspector.append(crear('h3', 'fd-categoria', 'Datos y privacidad'));
            propiedad(inspector, 'Clave para guardar', 'clave_dato', 'text', nodo.clave_dato);
            inspector.append(crear('p', 'fd-ayuda-propiedades', predeterminado
                ? 'La clave identifica este dato dentro del documento guardado.'
                : 'Esta clave identifica el valor en la respuesta cifrada del formulario.'));
            if (nodo.vinculo && nodo.tipo === 'opciones') {
                inspector.append(crear('p', 'fd-ayuda-propiedades', 'El selector carga los registros de la empresa activa.'));
            } else if (nodo.tipo === 'opciones') {
                if (nodo.consulta_sql) {
                    inspector.append(crear('p', 'fd-ayuda-propiedades', 'Consulta SQL · ' + [nodo.consulta_sql.etiqueta].flat().join(' | ')));
                } else if (!predeterminado) {
                    propiedad(inspector, 'Origen de opciones', 'origen', 'select', nodo.origen, opcionesDe(catalogos));
                }
                inspector.append(boton(nodo.consulta_sql ? 'Editar consulta SQL' : 'Cargar desde consulta SQL', 'consulta-sql', 'btn btn-sm btn-outline-primary'));
            }
            if (abarca.has(nodo.tipo) && !nodo.origen && !nodo.consulta_sql) propiedad(inspector, 'Opciones, una por línea', 'opciones', 'textarea', valores(nodo).join('\n'));
            if (nodo.tipo === 'texto') {
                propiedad(inspector, 'Máscara de captura', 'mascara_captura', 'select', nodo.mascara_captura, [
                    ['', 'Libre'], ['identificacion', 'Identificación (10 dígitos)'], ['ruc', 'RUC (13 dígitos)'],
                ]);
            }
            propiedad(inspector, 'Mostrar en historial', 'mascara_historial', 'select', nodo.mascara_historial, [
                ['', 'Valor completo'], ['ultimos4', 'Solo últimos 4'], ['oculto', 'Ocultar valor'],
            ]);
        }
        if (nodo.tipo === 'boton') {
            inspector.append(crear('h3', 'fd-categoria', 'Apariencia'));
            propiedad(inspector, 'Color', 'color', 'select', nodo.color, colores);
            propiedad(inspector, 'Estilo', 'estilo_boton', 'select', nodo.estilo_boton, [
                ['', 'Según la acción'], ['solido', 'Relleno'], ['contorno', 'Contorno'],
            ]);
            inspector.append(crear('h3', 'fd-categoria', 'Acciones JavaScript'));
            propiedad(inspector, 'Acción', 'accion', 'select', nodo.accion ?? 'enviar', [
                ['enviar', 'Guardar respuesta'], ['reiniciar', 'Limpiar campos'], ['volver', 'Volver al catálogo'],
                ['enfocar', 'Ir a un campo'], ['mensaje', 'Mostrar un mensaje'],
            ]);
            if (nodo.accion === 'enfocar') {
                const campos = estado.elementos.flatMap(item => [item, ...(item.hijos ?? [])])
                    .filter(item => item.clave_dato && !decorativos.has(item.tipo));
                propiedad(inspector, 'Campo de destino', 'destino', 'select', nodo.destino, [
                    ['', 'Selecciona un campo'], ...campos.map(item => [item.clave_dato, item.etiqueta + ' · ' + item.clave_dato]),
                ]);
                if (!campos.length) inspector.append(crear('p', 'fd-ayuda-propiedades', 'Asigna una clave al campo que quieras enfocar.'));
            } else if (nodo.accion === 'mensaje') {
                propiedad(inspector, 'Mensaje', 'mensaje', 'text', nodo.mensaje);
            }
        }
        inspector.append(crear('h3', 'fd-categoria', 'Distribución'));
        propiedad(inspector, 'Ancho en columnas', 'ancho', 'number', nodo.ancho ?? 12, [1, 12]);
        propiedad(inspector, 'Alto mínimo en píxeles', 'alto', 'number', nodo.alto ?? 0, [0, 320]);
        if (nodo.posicion) {
            propiedad(inspector, 'Posición X en píxeles', 'posicion-x', 'number', nodo.posicion.x, [0, 1440]);
            propiedad(inspector, 'Posición Y en píxeles', 'posicion-y', 'number', nodo.posicion.y, [0, 6000]);
        }
        const acciones = crear('div', 'fd-acciones');
        const { lista, panel } = ubicar(nodo);
        if (zonas.length && !panel) propiedad(inspector, 'Ubicación', 'zona', 'select', zonaDe(nodo), zonas);
        const orden = zonas.length && !panel ? lista.filter(c => zonaDe(c) === zonaVista) : lista;
        const anterior = boton('Subir', 'subir');
        const siguiente = boton('Bajar', 'bajar');
        anterior.disabled = orden[0] === nodo;
        siguiente.disabled = orden.at(-1) === nodo;
        acciones.append(anterior, siguiente);
        if (panel) acciones.append(boton('Sacar del panel', 'sacar'));
        acciones.append(nodo.posicion
            ? boton('Volver a la cuadrícula', 'cuadricula')
            : boton('Posición libre', 'posicion-libre'));
        if (!decorativos.has(nodo.tipo) && !nodo.vinculo && !nodo.consulta_sql) {
            acciones.append(boton('Duplicar campo', 'duplicar'));
        }
        acciones.append(boton('Eliminar', 'eliminar', 'btn btn-sm btn-outline-danger'));
        inspector.append(acciones);
    }

    function ampliarHtml(nodo, control, { estilos = false, destino } = {}) {
        const dialogo = dialogoEditor(destino ? 'Agregar bloque HTML' : 'Editar bloque HTML', control);
        const etiqueta = crear('label', 'fd-nombre-bloque');
        const nombre = crear('input', 'form-control form-control-sm');
        nombre.type = 'text';
        nombre.maxLength = 120;
        nombre.value = nodo.etiqueta;
        etiqueta.append(crear('span', 'form-label', 'Nombre del bloque'), nombre);
        const fuente = editorFuente('HTML', nodo.codigo_html ?? (destino ? '<p>Contenido del bloque</p>' : ''), 6000);
        const texto = fuente.entrada;
        const vistaPrevia = crear('section', 'fd-vista-bloque');
        vistaPrevia.setAttribute('aria-label', 'Vista previa del bloque');
        const estadoHtml = crear('p', 'text-danger small mt-2 mb-0');
        const acciones = crear('div', 'd-flex justify-content-end gap-2 mt-3');
        const cancelar = boton('Cancelar', 'cancelar-html');
        const aplicar = boton('Aplicar al lienzo', 'aplicar-html', 'btn btn-primary');
        const asistenteCss = crear('details', 'fd-asistente-css');
        const etiquetaCss = crear('label', 'fd-ejemplo-css');
        const claseCss = crear('select', 'form-select form-select-sm');
        claseCss.setAttribute('data-select2-nativo', '');
        claseCss.dataset.lienzoClaseCss = '';
        for (const clase of clasesHtml) claseCss.append(new Option(clase, clase));
        const insertarCss = boton('Insertar párrafo con estilo', 'insertar-css');
        etiquetaCss.append(crear('span', 'form-label', 'Clase CSS'), claseCss);
        asistenteCss.append(crear('summary', '', 'Estilos CSS'), etiquetaCss, insertarCss);
        asistenteCss.open = estilos;
        estadoHtml.setAttribute('role', 'status');
        function actualizarVista() {
            const codigo = texto.value.trim();
            const resultado = codigo && vistaHtml(codigo);
            vistaPrevia.replaceChildren(crear('h3', 'fd-objetos-titulo', 'Vista previa'));
            if (resultado) vistaPrevia.append(resultado);
            else vistaPrevia.append(crear('p', 'small text-body-secondary mb-0',
                codigo ? 'Revisa las etiquetas del bloque.' : 'Escribe el contenido del bloque.'));
        }
        const area = crear('div', 'fd-editor-bloque');
        area.append(fuente.bloque, vistaPrevia);
        acciones.append(cancelar, aplicar);
        dialogo.append(etiqueta, area, fuente.estadoCursor, asistenteCss, estadoHtml, acciones);
        texto.addEventListener('input', actualizarVista);
        actualizarVista();
        insertarCss.addEventListener('click', () => {
            const clase = claseCss.value;
            if (!clasesHtml.has(clase)) return;
            const prefijo = (texto.value ? '\n' : '') + '<p class="' + clase + '">';
            const inicio = texto.value.length + prefijo.length;
            texto.value += prefijo + 'Texto</p>';
            texto.focus();
            texto.setSelectionRange(inicio, inicio + 'Texto'.length);
            fuente.mostrar();
            actualizarVista();
        });
        cancelar.addEventListener('click', () => dialogo.close());
        aplicar.addEventListener('click', () => {
            const codigo = texto.value.trim();
            if (!nombre.value.trim()) {
                estadoHtml.textContent = 'Indica el nombre del bloque.';
                nombre.focus();
                return;
            }
            if (codigo && !vistaHtml(codigo)) {
                estadoHtml.textContent = 'Revisa las etiquetas y las clases de estilo. Cierra cada etiqueta antes de aplicar.';
                texto.focus();
                return;
            }
            nodo.etiqueta = nombre.value.trim();
            nodo.codigo_html = codigo;
            if (destino) destino.push(nodo);
            dialogo.close();
            seleccionar(nodo);
        });
        dialogo.showModal();
        (estilos ? claseCss : texto).focus();
    }

    function destinoPara(tipo) {
        const panel = seleccion?.tipo === 'panel' ? seleccion : ubicar(seleccion)?.panel;
        return panel && tipo !== 'panel' ? panel.hijos : estado.elementos;
    }

    function agregarHtml(control) {
        const nodo = crearNodo('html');
        if (nodo) ampliarHtml(nodo, control, { destino: destinoPara('html') });
    }

    function dialogoEditor(titulo, control) {
        const dialogo = crear('dialog', 'fd-dialogo-html fd-editor-codigo rounded-3 p-3 bg-body text-body');
        dialogo.setAttribute('aria-label', titulo);
        dialogo.append(crear('h2', 'h5 mb-3', titulo));
        document.body.append(dialogo);
        dialogo.addEventListener('close', () => {
            dialogo.remove();
            if (control.isConnected) control.focus();
            else if (dialogo.classList.contains('fd-vinculo-directo')) inspector.querySelector('[data-lienzo-accion="vinculo-directo"]')?.focus();
            else if (dialogo.classList.contains('fd-editor-objetos')) accesoDatos.focus();
            else accesoHtml.focus();
        }, { once: true });
        return dialogo;
    }

    function referenciasFormulario() {
        const usados = new Set(nodosFormulario().map(nodo => nodo.referencia).filter(Boolean));
        const asignados = new Set();
        let siguiente = 1;
        return estado.elementos.map(nodo => {
            let ref = nodo.referencia;
            if (!ref || asignados.has(ref)) {
                while (usados.has('c' + siguiente)) siguiente++;
                ref = 'c' + siguiente++;
                usados.add(ref);
            }
            asignados.add(ref);
            return [nodo, ref];
        });
    }

    function leerPlantilla(html) {
        const marcado = html.replaceAll('<br>', '<br/>').replaceAll('<hr>', '<hr/>').replaceAll('&nbsp;', '\u00A0');
        const doc = new DOMParser().parseFromString('<plantilla>' + marcado + '</plantilla>', 'application/xml');
        return doc.documentElement.localName === 'plantilla' ? doc : null;
    }

    function sincronizarPlantilla() {
        const fuente = estado.codigo;
        if (!fuente?.html || fuente.usar_html === false || !leerPlantilla(fuente.html)) return;
        const referencias = referenciasFormulario();
        const vigentes = new Set(referencias.map(([, ref]) => ref));
        const presentes = new Set();
        const codigo = fuente.html.replace(/<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>|<control\s+ref\s*=\s*(['"])((?:(?!\1)[^<>])+)\1\s*(?:\/>|><\/control\s*>)/g,
            (marca, comilla, referencia) => {
                if (referencia === undefined) return marca;
                const ref = referencia.includes('&') ? leerPlantilla(marca)?.querySelector('control')?.getAttribute('ref') : referencia;
                if (!vigentes.has(ref)) return '';
                presentes.add(ref);
                return marca;
            });
        const faltantes = referencias.filter(([, ref]) => !presentes.has(ref)).map(([, ref]) => '<control ref="' + ref + '"/>');
        for (const [nodo, ref] of referencias) nodo.referencia = ref;
        fuente.html = [codigo, ...faltantes].join('\n');
    }

    async function mostrarVinculoDirecto(nodo, control) {
        if (!nodo || nodo.consulta_sql || !tiposVinculables.has(nodo.tipo)) return;
        const dialogo = dialogoEditor('Vincular campo', control);
        dialogo.classList.add('fd-vinculo-directo');
        const etiqueta = nodo.etiqueta || paleta.get(nodo.tipo);
        const campo = crear('p', 'fd-vinculo-en-edicion', etiqueta);
        campo.prepend(icono('link-45deg'));
        const buscador = crear('input', 'form-control form-control-sm');
        buscador.type = 'search';
        buscador.placeholder = 'Buscar columna, tabla o destino';
        buscador.setAttribute('aria-label', buscador.placeholder);
        buscador.disabled = true;
        const lista = crear('div', 'fd-lista-vinculo-directo');
        const modos = crear('div', 'd-flex gap-2 my-2');
        const verTablas = boton('Todas las tablas', 'todas-las-tablas', 'btn btn-sm btn-outline-primary');
        const verEscritura = boton('Columnas para guardar', 'columnas-para-guardar', 'btn btn-sm btn-outline-primary');
        modos.append(verTablas, verEscritura);
        const estadoLista = crear('p', 'small text-body-secondary mb-0', 'Cargando columnas…');
        estadoLista.setAttribute('role', 'status');
        const aviso = crear('div', 'fd-confirmar-vinculo');
        aviso.hidden = true;
        const pistas = crear('div', 'fd-pistas-vinculo');
        pistas.hidden = true;
        const pie = crear('div', 'fd-objetos-pie');
        const cerrar = boton('Cerrar', 'cerrar-vinculo-directo');
        pie.append(cerrar);
        dialogo.append(campo, modos, buscador, lista, estadoLista, pistas, aviso, pie);
        cerrar.addEventListener('click', () => dialogo.close());
        dialogo.showModal();

        let tablas;
        try {
            tablas = await cargarTablas();
        } catch {
            estadoLista.textContent = 'No se pudieron cargar las columnas. Vuelve a abrir la vinculación.';
            return;
        }
        if (!dialogo.open) return;
        const destinoAnterior = estado.operacion || '';
        const opciones = tablas.flatMap(tabla => tabla.campos.flatMap(campo => opcionesDeColumna(tabla, campo)))
            .filter(({columna}) => columna.control === nodo.tipo);
        let todas = !nodo.vinculo;
        verTablas.addEventListener('click', () => { todas = true; mostrarOpciones(); });
        verEscritura.addEventListener('click', () => { todas = false; mostrarOpciones(); });
        if (nodo.vinculo) {
            const quitar = boton('Quitar vínculo', 'quitar-vinculo-directo');
            quitar.addEventListener('click', () => {
                quitarVinculo(nodo);
                if (!nodosFormulario().some(control => control.vinculo)) cambiarDestino(null);
                seleccionar(nodo);
                dialogo.close();
            });
            pie.prepend(quitar);
        }

        function elegir({tabla, operacion, columna, columnas}) {
            const anterior = tabla.operaciones.find(op => op.id === destinoAnterior);
            const compatible = anterior?.categoria === operacion.categoria;
            const cambia = !!destinoAnterior && !compatible && nodosFormulario().some(control => control.vinculo);
            const otro = !cambia && nodosFormulario().find(control => control !== nodo && control.vinculo === columna.alias);
            const conectar = () => {
                cambiarDestino(operacion, columnas, compatible);
                vincular(nodo, columna, operacion);
                seleccionar(nodo);
                dialogo.close();
            };
            if (!cambia && !otro) {
                conectar();
                return;
            }
            const aplicar = boton(cambia ? 'Cambiar y vincular' : 'Mover vínculo', 'confirmar-vinculo-directo', 'btn btn-sm btn-primary');
            const cancelar = boton('Cancelar', 'cancelar-vinculo-directo');
            const texto = cambia
                ? 'Al vincular esta columna se reemplazarán los vínculos del destino anterior.'
                : 'La columna «' + columna.etiqueta + '» está vinculada a «' + otro.etiqueta + '». Puedes moverla a «' + etiqueta + '».';
            aviso.replaceChildren(crear('p', 'small mb-2', texto), cancelar, aplicar);
            aviso.hidden = false;
            aplicar.addEventListener('click', conectar);
            cancelar.addEventListener('click', () => {
                aviso.hidden = true;
                buscador.focus();
            });
            aplicar.focus();
        }

        function mostrarOpciones() {
            aviso.hidden = true;
            const consulta = buscarComo(buscador.value);
            verTablas.setAttribute('aria-pressed', String(todas));
            verEscritura.setAttribute('aria-pressed', String(!todas));
            if (todas) {
                pistas.hidden = true;
                const admiteConsulta = !nodo.vinculo && !nodo.mascara_captura
                    && ['opciones', 'texto', 'parrafo'].includes(nodo.tipo);
                const verColumna = (tabla, campo) => {
                    dialogo.close();
                    if (admiteConsulta && campo.sql) {
                        editarConsulta(control, nodo.tipo !== 'opciones', {tabla, campo, destino: nodo});
                    } else {
                        mostrarObjetos(control, {tabla, campo});
                    }
                };
                lista.replaceChildren(arbolColumnas(tablas, consulta, null, verColumna));
                estadoLista.textContent = 'Selecciona una columna habilitada para completar el control mediante una consulta.';
                return;
            }
            const visibles = opciones.filter(({tabla, columna}) =>
                coincideDatos(consulta, columna.etiqueta, columna.detalle, tabla.alias, tabla.etiqueta, tabla.modulo, columna.relacion?.etiqueta));
            lista.replaceChildren();
            estadoLista.textContent = visibles.length ? '' : 'No hay columnas vinculables compatibles con este control.';
            pistas.replaceChildren();
            const camposEncontrados = consulta && !visibles.length ? tablas.map(tabla => {
                const porNombre = tabla.campos.find(campo => !campo.interno && coincideDatos(consulta, campo.etiqueta));
                const campo = porNombre || tabla.campos.find(campo => !campo.interno && coincideDatos(consulta, campo.descripcion));
                return {tabla, campo, porNombre: Boolean(porNombre)};
            }).filter(({campo}) => campo).sort((a, b) => Number(b.porNombre) - Number(a.porNombre)).slice(0, 5) : [];
            pistas.hidden = !camposEncontrados.length;
            if (camposEncontrados.length) {
                pistas.append(crear('h3', 'fd-grupo-vinculo-directo', 'Dónde se guarda ese dato'));
                for (const {tabla, campo} of camposEncontrados) {
                    const ver = boton('', 'ver-pista-dato', 'fd-opcion-vinculo-directo');
                    const estadoColumna = campo.vinculos.length ? 'Revisa el destino y el tipo de control'
                        : tabla.disponibilidad === 'permiso' ? 'Requiere permiso para vincular' : 'Solo consulta desde el diseñador';
                    ver.append(icono('table'), crear('strong', '', campo.etiqueta),
                        crear('small', '', identidadTabla(tabla) + ' · ' + estadoColumna));
                    ver.addEventListener('click', () => {
                        dialogo.close();
                        mostrarObjetos(accesoDatos, {tabla, campo});
                    });
                    pistas.append(ver);
                }
            }
            let tablaAnterior;
            for (const opcion of visibles) {
                const {tabla, operacion, columna} = opcion;
                if (tabla !== tablaAnterior) {
                    lista.append(crear('h3', 'fd-grupo-vinculo-directo', identidadTabla(tabla)));
                    tablaAnterior = tabla;
                }
                const vinculado = operacion.id === destinoAnterior && columna.alias === nodo.vinculo;
                const elegirColumna = boton('', 'elegir-columna-directa', 'fd-opcion-vinculo-directo');
                elegirColumna.dataset.destino = operacion.id;
                elegirColumna.dataset.columna = columna.alias;
                if (vinculado) elegirColumna.setAttribute('aria-current', 'true');
                elegirColumna.append(icono(vinculado ? 'check-circle' : 'link-45deg'),
                    crear('strong', '', columna.detalle), crear('small', '', columna.relacion ? 'Vinculada con ' + columna.relacion.etiqueta : 'Columna de ' + tabla.etiqueta));
                elegirColumna.addEventListener('click', () => elegir(opcion));
                lista.append(elegirColumna);
            }
        }

        buscador.disabled = false;
        buscador.addEventListener('input', mostrarOpciones);
        mostrarOpciones();
        buscador.focus();
    }

    async function mostrarObjetos(control, ubicacion) {
        const dialogo = dialogoEditor('Objetos de datos', control);
        dialogo.classList.add('fd-editor-objetos');
        const cerrar = boton('Cerrar', 'cerrar-objetos');
        const enLienzo = boton('Vincular en el lienzo', 'vinculos-en-lienzo', 'btn btn-sm btn-primary');
        enLienzo.disabled = true;
        const contenido = crear('div', 'fd-objetos-contenido');
        const estadoCarga = crear('p', 'small text-body-secondary', 'Cargando tablas…');
        estadoCarga.setAttribute('role', 'status');
        contenido.append(estadoCarga);
        dialogo.append(contenido, crear('div', 'fd-objetos-pie'));
        dialogo.lastElementChild.append(cerrar, enLienzo);
        cerrar.addEventListener('click', () => dialogo.close());
        dialogo.showModal();

        let tablas;
        try {
            tablas = await cargarTablas();
        } catch {
            estadoCarga.textContent = 'No se pudieron cargar las tablas. Cierra la ventana y vuelve a abrirla.';
            return;
        }
        if (!dialogo.open) return;
        if (!tablas?.length) {
            estadoCarga.textContent = 'No hay tablas disponibles en la conexión activa.';
            return;
        }

        const navegacion = crear('aside', 'fd-objetos-navegacion');
        const filtro = crear('input', 'form-control form-control-sm');
        filtro.type = 'search';
        filtro.placeholder = 'Buscar módulo, tabla o campo';
        filtro.setAttribute('aria-label', filtro.placeholder);
        const arbol = crear('div', 'fd-objetos-arbol');
        const ficha = crear('section', 'fd-objetos-ficha');
        navegacion.append(crear('h3', 'fd-objetos-titulo', 'Tablas'), filtro, arbol);
        contenido.replaceChildren(navegacion, ficha);
        const nodos = nodosFormulario();
        let activa = ubicacion?.tabla || tablas.find(tabla => tabla.operaciones.some(op => op.id === estado.operacion)) || tablas[0];
        let campoActivo = ubicacion?.campo || activa.campos.find(campo => campo.vinculos.some(vinculo => vinculo.alias === seleccion?.vinculo));

        function elegirTabla(tabla, campo) {
            activa = tabla;
            campoActivo = campo;
            pintarArbol();
            pintarFicha();
            const destino = campo ? ficha.querySelector('[data-campo-actual]') : arbol.querySelector('summary[aria-current="true"]');
            destino?.focus();
        }

        function pintarArbol() {
            const busqueda = buscarComo(filtro.value);
            const visible = tablas.filter(tabla => {
                const contexto = [tabla.modulo, tabla.alias, tabla.etiqueta, tabla.referencia, tabla.descripcion];
                return coincideDatos(busqueda, ...contexto) || tabla.campos.some(campo =>
                    coincideDatos(busqueda, ...contexto, campo.etiqueta, campo.descripcion, campo.referencia));
            });
            arbol.replaceChildren();
            for (const tabla of visible) {
                const detalle = crear('details', 'fd-objetos-tabla');
                const encabezado = crear('summary');
                encabezado.append(icono('table'), document.createTextNode(tabla.alias || tabla.etiqueta));
                encabezado.title = tabla.etiqueta;
                if (tabla.modulo) encabezado.append(crear('small', 'fd-objetos-modulo', tabla.modulo));
                detalle.open = tabla === activa;
                if (detalle.open) encabezado.setAttribute('aria-current', 'true');
                encabezado.addEventListener('click', evento => {
                    if (tabla === activa) return;
                    evento.preventDefault();
                    elegirTabla(tabla);
                });
                detalle.append(encabezado);
                if (detalle.open) {
                    const campos = crear('ul', 'fd-objetos-campos');
                    for (const campo of tabla.campos) {
                        const fila = crear('li');
                        const enlace = boton(campo.etiqueta, 'ver-columna', 'fd-objetos-columna');
                        enlace.prepend(icono('list-ul'));
                        if (campo === campoActivo) enlace.setAttribute('aria-current', 'true');
                        enlace.addEventListener('click', () => elegirTabla(tabla, campo));
                        fila.append(enlace);
                        campos.append(fila);
                    }
                    detalle.append(campos);
                }
                arbol.append(detalle);
            }
            if (!visible.length) arbol.append(crear('p', 'small text-body-secondary p-2', 'Sin coincidencias.'));
        }

        function pintarFicha() {
            const contexto = crear('div', 'fd-contexto-tabla');
            const modulo = crear('p', '', activa.modulo);
            const alias = activa.alias || activa.etiqueta;
            const titulo = crear('h3', 'fd-objetos-titulo', alias);
            const referencia = crear('span', 'fd-referencia-tabla', activa.referencia);
            referencia.title = 'Referencia enmascarada de la tabla';
            titulo.append(referencia);
            contexto.append(modulo, titulo);
            if (buscarComo(alias) !== buscarComo(activa.etiqueta)) contexto.append(crear('p', '', activa.etiqueta));
            if (activa.descripcion) contexto.append(crear('p', 'fd-descripcion-tabla', activa.descripcion));
            ficha.replaceChildren(contexto);
            const operacion = activa.operaciones.find(op => op.id === estado.operacion);
            enLienzo.disabled = !operacion && activa.operaciones.length !== 1;
            if (!activa.operaciones.length) {
                const ayuda = activa.disponibilidad === 'permiso'
                    ? 'Requiere un permiso de escritura para vincular columnas de esta tabla.'
                    : 'Solo consulta · El diseñador muestra las columnas de esta tabla. Puedes gestionar sus registros desde el módulo de origen.';
                ficha.append(crear('p', 'fd-estado-tabla', ayuda));
            } else {
                ficha.append(crear('p', 'fd-estado-tabla', 'Elige la columna y vincúlala a un control existente o crea uno desde esta tabla.'));
            }
            const faltantes = operacion ? vinculosPendientes() : [];
            if (faltantes.length) {
                const ayuda = crear('div', 'alert alert-info py-2 d-flex flex-wrap align-items-center gap-2');
                const agregar = boton('Agregar campos requeridos', 'agregar-requeridos', 'btn btn-sm btn-outline-primary');
                agregar.addEventListener('click', () => {
                    agregarRequeridos(operacion, columnasDe(activa, operacion.id));
                    pintarFicha();
                });
                ayuda.append(crear('span', '', 'Datos requeridos · ' + faltantes.join(', ')), agregar);
                ficha.append(ayuda);
            }
            const tabla = crear('table', 'table table-sm fd-objetos-mapeo');
            const cabecera = crear('thead');
            const titulos = crear('tr');
            for (const titulo of ['Columna', 'Tipo', 'Control del formulario']) {
                const celda = crear('th', '', titulo);
                celda.scope = 'col';
                titulos.append(celda);
            }
            cabecera.append(titulos);
            const cuerpo = crear('tbody');
            for (const campo of activa.campos) {
                const fila = crear('tr');
                const titular = crear('th', '', campo.etiqueta);
                titular.scope = 'row';
                titular.title = campo.referencia ? 'Referencia enmascarada ' + campo.referencia : '';
                if (campo.descripcion) titular.append(crear('small', 'fd-pista-columna', campo.descripcion));
                const celda = crear('td');
                const opciones = opcionesDeColumna(activa, campo);
                if (campo.relacion) titular.append(crear('small', 'fd-pista-columna',
                    'Referencia a ' + campo.relacion.etiqueta + (campo.relacion.obligatoria ? ' · Requerida' : '')));
                if (campo === campoActivo) {
                    fila.classList.add('fd-columna-activa');
                    titular.tabIndex = -1;
                    titular.dataset.campoActual = '';
                }
                if (opciones.length) {
                    const mostrarControles = ({operacion: elegida, columna, columnas}, destino) => {
                        const selector = crear('select', 'form-select form-select-sm');
                        selector.setAttribute('aria-label', 'Control para ' + columna.detalle);
                        selector.append(new Option('Vincular a un control', ''));
                        const compatibles = nodosFormulario().filter(nodo => nodo.tipo === columna.control && !nodo.consulta_sql);
                        compatibles.forEach((nodo, indice) => selector.append(new Option(nodo.etiqueta || paleta.get(nodo.tipo), String(indice))));
                        const vinculado = compatibles.findIndex(nodo => nodo.vinculo === columna.alias && estado.operacion === elegida.id);
                        selector.value = vinculado < 0 ? '' : String(vinculado);
                        selector.append(new Option('Crear un control vinculado', 'nuevo'));
                        if (vinculado >= 0) selector.append(new Option('Quitar vínculo', 'quitar'));
                        selector.addEventListener('change', () => {
                            const valor = selector.value;
                            if (!valor) return;
                            const aplicar = () => {
                                if (valor === 'quitar') {
                                    quitarVinculo(compatibles[vinculado]);
                                    if (!nodosFormulario().some(nodo => nodo.vinculo)) cambiarDestino(null);
                                } else {
                                    const nodo = valor === 'nuevo' ? crearNodo(columna.control) : compatibles[Number(valor)];
                                    if (!nodo) return;
                                    if (valor === 'nuevo') {
                                        nodo.etiqueta = columna.detalle;
                                        estado.elementos.push(nodo);
                                    }
                                    cambiarDestino(elegida, columnas, operacion?.categoria === elegida.categoria);
                                    vincular(nodo, columna, elegida);
                                }
                                seleccionar(seleccion);
                                campoActivo = campo;
                                pintarArbol();
                                pintarFicha();
                                ficha.querySelector('.fd-columna-activa select')?.focus();
                            };
                            const cambiarTabla = estado.operacion && estado.operacion !== elegida.id
                                && operacion?.categoria !== elegida.categoria && nodosFormulario().some(n => n.vinculo);
                            if (!cambiarTabla) { aplicar(); return; }
                            const aviso = crear('div', 'mt-2');
                            const confirmar = boton('Reemplazar vínculos y continuar', 'cambiar-tabla', 'btn btn-sm btn-outline-primary');
                            confirmar.addEventListener('click', aplicar, {once: true});
                            aviso.append(crear('p', 'small', 'Se reemplazarán los vínculos del destino anterior.'), confirmar);
                            destino.replaceChildren(selector, aviso);
                            confirmar.focus();
                        });
                        destino.replaceChildren(selector);
                    };
                    if (opciones.length === 1) {
                        mostrarControles(opciones[0], celda);
                    } else {
                        const variante = crear('select', 'form-select form-select-sm mb-1');
                        variante.setAttribute('aria-label', 'Columna específica para ' + campo.etiqueta);
                        variante.append(new Option('Elige la columna del catálogo', ''));
                        opciones.forEach(({columna}, i) => variante.append(new Option(columna.detalle, String(i))));
                        const controles = crear('div');
                        variante.addEventListener('change', () => {
                            if (variante.value === '') controles.replaceChildren();
                            else mostrarControles(opciones[Number(variante.value)], controles);
                        });
                        const activa = opciones.findIndex(opcion => opcion.operacion.id === estado.operacion);
                        if (activa >= 0) {
                            variante.value = String(activa);
                            mostrarControles(opciones[activa], controles);
                        }
                        celda.append(variante, controles);
                    }
                } else {
                    const estadoColumna = campo.interno ? 'Dato del sistema' : 'Solo consulta';
                    celda.append(crear('span', 'fd-acceso-columna', estadoColumna));
                }
                fila.append(titular, crear('td', '', campo.tipo), celda);
                cuerpo.append(fila);
            }
            tabla.append(cabecera, cuerpo);
            ficha.append(tabla);
        }

        filtro.addEventListener('input', pintarArbol);
        enLienzo.addEventListener('click', () => {
            const operacion = activa.operaciones.find(op => op.id === estado.operacion)
                || (activa.operaciones.length === 1 ? activa.operaciones[0] : null);
            if (!operacion) return;
            if (estado.operacion && estado.operacion !== operacion.id && nodosFormulario().some(nodo => nodo.vinculo)) {
                ficha.prepend(crear('p', 'alert alert-info', 'Elige una columna primero para confirmar el cambio de tabla.'));
                return;
            }
            const columnas = columnasDe(activa, operacion.id);
            if (estado.operacion && estado.operacion !== operacion.id) cambiarDestino(null);
            dialogo.close();
            abrirVinculosEnLienzo(activa, operacion, columnas);
        });
        pintarArbol();
        pintarFicha();
        if (ubicacion) ficha.querySelector('[data-campo-actual]')?.focus();
    }

    function arbolColumnas(tablas, filtro, elegirTabla, elegirColumna) {
        const arbol = crear('div', 'fd-arbol-sql');
        const ordenadas = [...tablas].sort((a, b) => Number(Boolean(b.sql)) - Number(Boolean(a.sql))
            || a.etiqueta.localeCompare(b.etiqueta, 'es'));
        for (const tabla of ordenadas) {
            const coincideTabla = coincideDatos(filtro, tabla.modulo, tabla.alias, tabla.etiqueta);
            const campos = tabla.campos.filter(campo => !campo.interno && (coincideTabla
                || coincideDatos(filtro, campo.etiqueta, campo.descripcion, campo.sql, campo.referencia)));
            if (!campos.length && !coincideTabla) continue;
            const grupo = crear('details', 'fd-tabla-sql');
            const cabecera = crear('summary', '', tabla.etiqueta + ' · ' + tabla.alias);
            cabecera.title = tabla.modulo + ' · ' + tabla.referencia;
            grupo.append(cabecera);
            grupo.addEventListener('toggle', () => {
                if (!grupo.open || grupo.childElementCount > 1) return;
                const lista = crear('div', 'fd-columnas-sql');
                if (tabla.sql && elegirTabla) {
                    const usar = boton('Usar tabla', 'usar-tabla-sql', 'btn btn-sm btn-outline-primary mb-1');
                    usar.addEventListener('click', () => elegirTabla(tabla));
                    lista.append(usar);
                }
                if (!tabla.sql) lista.append(crear('small', 'd-block text-body-secondary', 'Estructura disponible'));
                if (!campos.length) lista.append(crear('small', 'd-block text-body-secondary', 'Las columnas de esta tabla están protegidas.'));
                for (const campo of campos) {
                    const fila = boton('', 'usar-columna-sql', 'fd-columna-sql');
                    fila.title = [campo.descripcion, campo.relacion?.etiqueta, campo.referencia].filter(Boolean).join(' · ');
                    fila.append(crear('span', '', campo.etiqueta),
                        crear('small', 'text-body-secondary', [campo.sql, campo.tipo].filter(Boolean).join(' · ')));
                    fila.addEventListener('click', () => elegirColumna(tabla, campo));
                    lista.append(fila);
                }
                grupo.append(lista);
            });
            arbol.append(grupo);
        }
        if (!arbol.childElementCount) arbol.append(crear('p', 'small text-body-secondary', 'Sin coincidencias.'));
        return arbol;
    }

    function editarConsulta(control, nuevoBuscador = false, origen = null) {
        const nodo = !nuevoBuscador && seleccion?.tipo === 'opciones' && !seleccion.vinculo ? seleccion : null;
        const anterior = nodo?.consulta_sql;
        const dialogo = dialogoEditor('Consulta SQL', control);
        dialogo.classList.add('fd-editor-objetos', 'fd-editor-sql');
        const ruta = '/configuraciones/formularios-dinamicos/consulta';
        const fuentes = crear('aside', 'fd-fuentes-sql');
        const buscarTabla = crear('input', 'form-control form-control-sm mb-2');
        buscarTabla.type = 'search';
        buscarTabla.placeholder = 'Buscar tabla o columna';
        buscarTabla.setAttribute('aria-label', buscarTabla.placeholder);
        const arbol = crear('div', '', 'Cargando tablas…');
        fuentes.append(crear('h3', 'h6', 'Tablas y columnas'), buscarTabla, arbol);
        const editorSql = crear('section', 'fd-consulta-sql');
        const etiqueta = crear('label', 'form-label', 'Consulta de origen');
        const sql = crear('textarea', 'form-control font-monospace mb-2');
        sql.id = 'fd-sql-entrada';
        sql.rows = 6;
        sql.maxLength = 2400;
        sql.spellcheck = false;
        sql.value = anterior?.sql || (origen ? 'SELECT id, ' + origen.campo.sql + ' FROM ' + origen.tabla.sql + ' LIMIT 50' : '');
        if (origen?.campo.sql === 'id') sql.value = 'SELECT id FROM ' + origen.tabla.sql + ' LIMIT 50';
        sql.placeholder = 'SELECT p.id, p.nombre, c.nombre AS categoria\nFROM productos p LEFT JOIN categorias c ON p.id_categoria = c.id';
        etiqueta.htmlFor = sql.id;
        const ayuda = crear('p', 'small text-body-secondary mb-2', 'Usa JOIN o LEFT JOIN para relacionar una columna con el id de otra tabla. Con AS puedes nombrar cada resultado.');
        const ejemplo = boton('Ejemplo con JOIN', 'ejemplo-join', 'btn btn-sm btn-outline-secondary');
        ejemplo.addEventListener('click', () => {
            const muestra = 'SELECT p.id, p.codigo, p.nombre, c.nombre AS categoria\n'
                + 'FROM productos p\nLEFT JOIN categorias c ON p.id_categoria = c.id\nORDER BY p.nombre LIMIT 50';
            if (sql.value.trim()) {
                sql.setRangeText('\nLEFT JOIN categorias c ON p.id_categoria = c.id\n', sql.selectionStart, sql.selectionEnd, 'end');
            } else {
                sql.value = muestra;
            }
            limpiar();
            sql.focus();
        });
        const estadoConsulta = crear('p', 'small mb-2');
        estadoConsulta.setAttribute('role', 'status');
        const resultados = crear('div', 'table-responsive border rounded');
        resultados.style.maxHeight = '15rem';
        resultados.hidden = true;
        const ejecutar = boton('Consultar', 'ejecutar-sql', 'btn btn-sm btn-outline-primary');
        const guardarConsulta = boton(nodo ? 'Vincular al selector' : 'Crear selector vinculado', 'guardar-sql', 'btn btn-sm btn-primary');
        const crearCampos = boton('Agregar campos al formulario', 'crear-campos-sql', 'btn btn-sm btn-outline-primary');
        const cerrar = boton('Cerrar', 'cerrar-sql');
        const mapeo = crear('div', 'row g-2 my-2');
        const completar = crear('div', 'border-top pt-2 mb-2');
        const valor = crear('select', 'form-select');
        const nombres = crear('div', 'fd-columnas-etiqueta');
        const columnasNuevas = crear('div', 'fd-columnas-etiqueta');
        const modoBusqueda = crear('label', 'form-check my-2');
        const buscarRemoto = crear('input', 'form-check-input');
        buscarRemoto.type = 'checkbox';
        buscarRemoto.checked = anterior?.buscar ?? nuevoBuscador;
        modoBusqueda.append(buscarRemoto, crear('span', 'form-check-label', 'Buscar mientras se escribe'));
        let ejecutada;
        let identificador;
        let asignaciones = new Map();
        buscarRemoto.addEventListener('change', () => {
            if (buscarRemoto.checked && identificador) valor.value = identificador;
        });
        const grupoValor = crear('label', 'col-sm-5 form-label mb-0', 'Columna que se guarda');
        grupoValor.append(valor);
        const grupoNombres = crear('fieldset', 'col-sm-7');
        grupoNombres.append(crear('legend', 'form-label mb-1', 'Columnas que se muestran con |'), nombres);
        const grupoNuevas = crear('fieldset', 'col-12');
        grupoNuevas.append(crear('legend', 'form-label mb-1', 'Columnas para crear campos'), columnasNuevas);
        mapeo.append(grupoValor, grupoNombres, grupoNuevas);
        const pie = crear('div', 'fd-objetos-pie');
        pie.append(cerrar, crearCampos, guardarConsulta);
        if (anterior) {
            const quitar = boton('Quitar consulta', 'quitar-sql');
            quitar.addEventListener('click', () => {
                delete nodo.consulta_sql;
                seleccionar(nodo);
                dialogo.close();
            });
            pie.prepend(quitar);
        }
        const espacio = crear('div', 'fd-espacio-sql');
        const acciones = crear('div', 'd-flex flex-wrap gap-2 mb-2');
        acciones.append(ejecutar, ejemplo);
        editorSql.append(etiqueta, sql, ayuda, acciones, estadoConsulta, resultados, modoBusqueda, mapeo, completar);
        espacio.append(fuentes, editorSql);
        dialogo.append(espacio, pie);
        function limpiar() {
            ejecutada = null;
            guardarConsulta.disabled = true;
            crearCampos.disabled = true;
            resultados.hidden = true;
            mapeo.hidden = true;
            completar.hidden = true;
        }
        limpiar();
        sql.addEventListener('input', limpiar);
        cerrar.addEventListener('click', () => dialogo.close());

        function casillas(elemento, columnas, elegidas) {
            elemento.replaceChildren(...columnas.map(columna => {
                const fila = crear('label', 'form-check');
                const campo = crear('input', 'form-check-input');
                campo.type = 'checkbox';
                campo.value = columna;
                campo.checked = elegidas.includes(columna);
                fila.append(campo, crear('span', 'form-check-label', columna));
                return fila;
            }));
        }
        const marcadas = elemento => [...elemento.querySelectorAll('input:checked')].map(campo => campo.value);

        ejecutar.addEventListener('click', async () => {
            const consulta = sql.value.trim();
            if (!consulta) { sql.focus(); return; }
            const etiquetasGuardadas = marcadas(nombres);
            const camposGuardados = marcadas(columnasNuevas);
            const anteriorAsignado = asignaciones;
            limpiar();
            ejecutar.disabled = true;
            estadoConsulta.textContent = 'Consultando…';
            try {
                const csrf = document.querySelector('[data-formulario-visual] input[name="_token"]')?.value;
                const respuesta = await fetch(ruta, {method: 'POST', headers: {'Content-Type': 'application/json', Accept: 'application/json', ...(csrf ? {'X-CSRF-TOKEN': csrf} : {})},
                    body: JSON.stringify({sql: consulta}), cache: 'no-store'});
                const datos = await respuesta.json();
                if (!respuesta.ok) throw new Error(datos.message || 'No se pudo ejecutar la consulta.');
                if (!dialogo.open || sql.value.trim() !== consulta) return;
                const tabla = crear('table', 'table table-sm table-striped mb-0');
                const filaTitulo = tabla.createTHead().insertRow();
                for (const columna of datos.columnas) {
                    const celda = crear('th', '', columna);
                    celda.scope = 'col';
                    filaTitulo.append(celda);
                }
                const cuerpo = tabla.createTBody();
                for (const fila of datos.filas) {
                    const registro = cuerpo.insertRow();
                    for (const dato of fila) registro.insertCell().textContent = dato ?? '—';
                }
                resultados.replaceChildren(tabla);
                resultados.hidden = false;
                identificador = datos.id;
                const valorPrevio = valor.value || anterior?.valor;
                valor.replaceChildren(...datos.columnas.map(c => new Option(c, c)));
                valor.value = buscarRemoto.checked && identificador ? identificador
                    : datos.columnas.includes(valorPrevio) ? valorPrevio : datos.columnas[0];
                const etiquetasPrevias = etiquetasGuardadas.length ? etiquetasGuardadas
                    : [anterior?.etiqueta || origen?.campo.sql].flat();
                const etiquetasValidas = etiquetasPrevias.filter(c => datos.columnas.includes(c));
                casillas(nombres, datos.columnas, etiquetasValidas.length ? etiquetasValidas : [datos.columnas[1] || datos.columnas[0]]);
                casillas(columnasNuevas, datos.columnas, camposGuardados.length ? camposGuardados
                    : datos.columnas.filter(c => c !== identificador).slice(0, 12));
                mapeo.hidden = false;
                completar.replaceChildren(crear('h3', 'h6', 'Completar otros campos al seleccionar'));
                asignaciones = new Map();
                const otrosSelectores = nodosFormulario().filter(c => c !== nodo && c.consulta_sql);
                const destinos = nodosFormulario().filter(c => ['texto', 'parrafo'].includes(c.tipo) && !c.mascara_captura
                    && !c.vinculo && !otrosSelectores.some(fuente => c.clave_dato && Object.hasOwn(fuente.consulta_sql.completar || {}, c.clave_dato)));
                for (const destino of destinos) {
                    const fila = crear('label', 'd-flex align-items-center gap-2 mb-1');
                    const etiqueta = crear('span', 'w-50', destino.etiqueta || 'Campo de texto');
                    const selector = crear('select', 'form-select form-select-sm');
                    selector.append(new Option('Sin completar', ''), ...datos.columnas.map(c => new Option(c, c)));
                    const anteriorColumna = anteriorAsignado.get(destino)?.value || anterior?.completar?.[destino.clave_dato]
                        || (destino === origen?.destino ? origen.campo.sql : null);
                    if (datos.columnas.includes(anteriorColumna)) selector.value = anteriorColumna;
                    fila.append(etiqueta, selector);
                    completar.append(fila);
                    asignaciones.set(destino, selector);
                }
                completar.hidden = !destinos.length;
                ejecutada = consulta;
                guardarConsulta.disabled = false;
                crearCampos.disabled = false;
                estadoConsulta.textContent = datos.filas.length ? datos.filas.length + ' filas en la vista previa.' : 'Consulta válida sin filas.';
            } catch (error) {
                estadoConsulta.textContent = error.message || 'No se pudo ejecutar la consulta.';
            } finally {
                ejecutar.disabled = false;
            }
        });

        function vincularConsulta(generar) {
            if (!ejecutada || ejecutada !== sql.value.trim()) return;
            if (buscarRemoto.checked && valor.value !== identificador) {
                estadoConsulta.textContent = 'Incluye y guarda el id de la primera tabla para buscar mientras escribes.';
                valor.focus();
                return;
            }
            const etiquetas = marcadas(nombres);
            if (!etiquetas.length || etiquetas.length > 5) {
                estadoConsulta.textContent = 'Selecciona de una a cinco columnas para mostrar.';
                return;
            }
            const relacionadas = [...asignaciones].filter(([, selector]) => selector.value)
                .map(([campo, selector]) => [campo, selector.value]);
            const nuevas = generar ? marcadas(columnasNuevas) : [];
            if (generar && !nuevas.length) {
                estadoConsulta.textContent = 'Selecciona qué columnas se convertirán en campos.';
                return;
            }
            if (relacionadas.length + nuevas.length > 12) {
                estadoConsulta.textContent = 'Vincula hasta 12 campos de texto por consulta.';
                return;
            }
            if (nodosFormulario().length + nuevas.length + Number(!nodo) > 60) {
                estadoConsulta.textContent = 'El formulario admite hasta 60 componentes.';
                return;
            }
            const selector = nodo || crearNodo('opciones');
            if (!selector) return;
            const usados = new Set([selector.clave_dato, ...nodosFormulario().map(c => c.clave_dato)].filter(Boolean));
            const nuevosCampos = nuevas.map(columna => {
                const campo = crearNodo('texto');
                delete campo.clave_dato;
                campo.etiqueta = columna.replaceAll('_', ' ').replace(/^./, letra => letra.toUpperCase());
                return [campo, columna];
            });
            for (const [campo, columna] of [...relacionadas, ...nuevosCampos]) {
                if (campo.clave_dato) continue;
                const base = columna.slice(0, 28);
                let clave = base;
                for (let i = 2; usados.has(clave); i += 1) clave = base + '_' + i;
                campo.clave_dato = clave;
                usados.add(clave);
            }
            if (!nodo) {
                selector.etiqueta = nuevoBuscador ? 'Buscador' : 'Seleccionar registro';
                estado.elementos.push(selector);
            }
            estado.elementos.push(...nuevosCampos.map(([campo]) => campo));
            delete selector.origen;
            selector.consulta_sql = {sql: ejecutada, valor: valor.value, etiqueta: etiquetas, buscar: buscarRemoto.checked,
                completar: Object.fromEntries([...relacionadas, ...nuevosCampos].map(([campo, columna]) => [campo.clave_dato, columna]))};
            seleccionar(selector);
            dialogo.close();
        }
        guardarConsulta.addEventListener('click', () => vincularConsulta(false));
        crearCampos.addEventListener('click', () => vincularConsulta(true));
        dialogo.showModal();
        sql.focus();
        if (origen) ejecutar.click();
        cargarTablas().then(tablas => {
            const render = () => arbol.replaceChildren(arbolColumnas(tablas, buscarComo(buscarTabla.value),
                tabla => {
                    if (sql.value.trim()) {
                        sql.setRangeText(tabla.sql, sql.selectionStart, sql.selectionEnd, 'end');
                    } else {
                        sql.value = 'SELECT ' + tabla.campos.filter(c => c.sql).slice(0, 3).map(c => c.sql).join(', ')
                            + ' FROM ' + tabla.sql + ' LIMIT 50';
                    }
                    limpiar();
                    sql.focus();
                },
                (tabla, campo) => {
                    if (!campo.sql) {
                        estadoConsulta.textContent = [tabla.etiqueta, campo.etiqueta, campo.descripcion,
                            campo.relacion?.etiqueta, 'Estructura disponible'].filter(Boolean).join(' · ');
                        return;
                    }
                    const origen = new RegExp('\\b(?:FROM|JOIN)\\s+' + tabla.sql + '\\b'
                        + '(?:\\s+(?:AS\\s+)?(?!(?:ON|INNER|LEFT|JOIN|ORDER|LIMIT)\\b)([a-z][a-z0-9_]*))?', 'i');
                    const coincidencia = origen.exec(sql.value);
                    const columna = coincidencia ? (coincidencia[1] || tabla.sql) + '.' + campo.sql : campo.sql;
                    sql.setRangeText(columna, sql.selectionStart, sql.selectionEnd, 'end');
                    limpiar();
                    sql.focus();
                }));
            buscarTabla.addEventListener('input', render);
            render();
        }).catch(() => { arbol.textContent = 'No se pudo cargar la estructura de las tablas.'; });
    }

    function editarCodigo(control) {
        const dialogo = dialogoEditor('Código del formulario', control);
        dialogo.classList.add('fd-workspace-codigo');
        const refs = referenciasFormulario();
        const generado = '<section class="f-contenido">\n' + refs.map(([, ref]) => '  <control ref="' + ref + '"/>').join('\n') + '\n</section>';
        const html = {nombre:'formulario.html', lenguaje:'HTML', contenido:estado.codigo?.html || generado};
        const css = {nombre:'formulario.css', lenguaje:'CSS', contenido:estado.codigo?.css || ''};
        const archivos = (estado.codigo?.archivos ?? []).map(archivo => ({nombre:archivo.nombre, lenguaje:'JavaScript', contenido:archivo.contenido}));
        const activar = crear('input', 'form-check-input me-2');
        activar.type = 'checkbox';
        activar.checked = Boolean(estado.codigo?.html) && estado.codigo?.usar_html !== false;
        const error = crear('p', 'text-danger small mb-0');
        error.setAttribute('role', 'status');
        const espacio = crear('div', 'fd-area-codigo');
        const explorador = crear('aside', 'fd-archivos-codigo');
        const lista = crear('div', 'fd-lista-archivos');
        const laterales = crear('div', 'fd-archivos-acciones');
        const vista = crear('section', 'fd-documento-codigo');
        const pestaña = crear('h3', 'fd-archivo-activo');
        const barra = crear('div', 'fd-acciones-fuente');
        const contenido = crear('div', 'fd-panel-fuente');
        const estadoBarra = crear('div', 'fd-estado-fuente');
        const nuevoJs = boton('Nuevo JavaScript', 'nuevo-js');
        const importar = boton('Importar CSS o JavaScript', 'importar-fuente');
        const carga = crear('input');
        carga.type = 'file';
        carga.accept = '.css,.js';
        carga.multiple = true;
        carga.hidden = true;
        laterales.append(nuevoJs, importar, carga);
        explorador.append(crear('h3', 'fd-objetos-titulo', 'Archivos'), lista, laterales);
        vista.append(pestaña, barra, contenido, estadoBarra);
        espacio.append(explorador, vista);
        const acciones = crear('div', 'fd-acciones-editor-codigo');
        const cerrar = boton('Cancelar', 'cerrar-codigo');
        const aplicar = boton('Aplicar al borrador', 'aplicar-codigo', 'btn btn-primary');
        acciones.append(error, cerrar, aplicar);
        dialogo.append(espacio, acciones);
        const nombreValido = /^[A-Za-z0-9._-]{1,61}\.js$/;
        let documento = html;

        function archivosVisibles() {
            lista.replaceChildren();
            for (const archivo of [html, css, ...archivos]) {
                const abrir = boton(archivo.nombre, 'abrir-archivo', 'fd-nombre-archivo');
                abrir.setAttribute('aria-pressed', String(archivo === documento));
                abrir.prepend(icono(archivo.lenguaje === 'HTML' ? 'code-slash' : archivo.lenguaje === 'CSS' ? 'palette' : 'braces'));
                abrir.addEventListener('click', () => abrirDocumento(archivo));
                lista.append(abrir);
            }
            nuevoJs.disabled = archivos.length >= 4;
        }

        function abrirDocumento(archivo, enfocar = true) {
            documento = archivo;
            pestaña.textContent = archivo.nombre;
            archivosVisibles();
            barra.replaceChildren();
            const fuente = editorFuente(archivo.lenguaje, archivo.contenido);
            contenido.replaceChildren(fuente.bloque);
            estadoBarra.replaceChildren(crear('span', '', archivo.lenguaje), fuente.estadoCursor);
            fuente.entrada.addEventListener('input', () => {
                archivo.contenido = fuente.entrada.value;
                if (archivo === html) activar.checked = true;
                error.textContent = '';
            });
            if (archivo === html) {
                const usoHtml = crear('label', 'fd-codigo-activar');
                usoHtml.append(activar, document.createTextNode('Usar plantilla HTML'));
                const restaurar = boton('Generar desde el lienzo', 'regenerar-html');
                restaurar.addEventListener('click', () => {
                    html.contenido = generado;
                    activar.checked = true;
                    abrirDocumento(html);
                });
                const controles = crear('details', 'fd-referencias-codigo');
                controles.append(crear('summary', '', 'Referencias de controles'));
                const listaRefs = crear('ul', 'mb-0');
                for (const [nodo, ref] of refs) listaRefs.append(crear('li', '', ref + ' · ' + (nodo.etiqueta || paleta.get(nodo.tipo))));
                controles.append(listaRefs);
                barra.append(usoHtml, restaurar, controles);
            } else if (archivo === css) {
                barra.append(crear('p', 'fd-ayuda-fuente', 'Usa clases que empiecen con f- para tus elementos HTML.'));
            } else {
                const nombre = crear('input', 'form-control form-control-sm fd-renombrar-fuente');
                nombre.type = 'text';
                nombre.value = archivo.nombre;
                nombre.setAttribute('aria-label', 'Nombre del archivo JavaScript');
                nombre.addEventListener('change', () => {
                    const valor = nombre.value.trim();
                    if (!nombreValido.test(valor) || archivos.some(otro => otro !== archivo && otro.nombre === valor)) {
                        error.textContent = 'Usa un nombre .js válido y distinto.';
                        nombre.value = archivo.nombre;
                        return;
                    }
                    archivo.nombre = valor;
                    pestaña.textContent = valor;
                    error.textContent = '';
                    archivosVisibles();
                });
                const quitar = boton('Quitar archivo', 'quitar-js');
                quitar.addEventListener('click', () => {
                    archivos.splice(archivos.indexOf(archivo), 1);
                    abrirDocumento(archivos[0] ?? html);
                });
                barra.append(nombre, quitar, crear('p', 'fd-ayuda-fuente', 'Usa aitrol.acciones([...]) para eventos de inicio o cambio.'));
            }
            if (enfocar) fuente.entrada.focus();
        }

        nuevoJs.addEventListener('click', () => {
            if (archivos.length >= 4) return;
            let numero = 1;
            let nombre = 'acciones.js';
            while (archivos.some(archivo => archivo.nombre === nombre)) nombre = 'acciones-' + (++numero) + '.js';
            const archivo = {nombre, lenguaje:'JavaScript', contenido:'aitrol.acciones([\n  {"evento":"inicio","accion":"mensaje","valor":"Revisa tus datos"}\n]);'};
            archivos.push(archivo);
            abrirDocumento(archivo);
        });
        importar.addEventListener('click', () => carga.click());
        carga.addEventListener('change', async () => {
            let abierto = null;
            error.textContent = '';
            const seleccionados = [...carga.files];
            carga.value = '';
            for (const archivo of seleccionados) {
                const esCss = archivo.name.toLowerCase().endsWith('.css');
                if (archivo.size > 12000 || (!esCss && (!nombreValido.test(archivo.name)
                    || archivos.length >= 4 || archivos.some(item => item.nombre === archivo.name)))) {
                    error.textContent = 'Importa CSS o hasta cuatro archivos .js distintos, de hasta 12 KB cada uno.';
                    continue;
                }
                try {
                    const texto = await archivo.text();
                    if (esCss) {
                        css.contenido = texto;
                        abierto = css;
                    } else {
                        abierto = {nombre:archivo.name, lenguaje:'JavaScript', contenido:texto};
                        archivos.push(abierto);
                    }
                } catch {
                    error.textContent = 'No se pudo leer ' + archivo.name + '.';
                }
            }
            if (abierto && dialogo.open) abrirDocumento(abierto);
        });

        cerrar.addEventListener('click', () => dialogo.close());
        aplicar.addEventListener('click', () => {
            if (activar.checked) {
                const doc = leerPlantilla(html.contenido);
                const incluidas = doc ? [...doc.querySelectorAll('control')].map(objeto => objeto.getAttribute('ref')) : [];
                if (!doc || incluidas.length !== refs.length || refs.some(([, ref]) => !incluidas.includes(ref))) {
                    abrirDocumento(html);
                    error.textContent = 'Revisa el HTML e incluye una vez cada referencia de la lista.';
                    return;
                }
            }
            for (const archivo of archivos) {
                const contenido = archivo.contenido.trim();
                try {
                    if (!contenido.startsWith('aitrol.acciones(') || !contenido.endsWith(');')
                        || !Array.isArray(JSON.parse(contenido.slice('aitrol.acciones('.length, -2)))) {
                        throw new SyntaxError();
                    }
                } catch {
                    abrirDocumento(archivo);
                    error.textContent = 'Revisa la lista JSON dentro de aitrol.acciones([...]); en ' + archivo.nombre + '.';
                    return;
                }
            }
            for (const [nodo, ref] of refs) nodo.referencia = ref;
            estado.codigo = {html:html.contenido.trim(), usar_html:activar.checked, css:css.contenido.trim(),
                archivos:archivos.map(({nombre, contenido}) => ({nombre, contenido}))};
            pintar();
            dialogo.close();
        });
        dialogo.addEventListener('keydown', evento => {
            if ((evento.ctrlKey || evento.metaKey) && (evento.key.toLowerCase() === 's' || evento.key === 'Enter')) {
                evento.preventDefault();
                aplicar.click();
            }
        });
        abrirDocumento(html, false);
        dialogo.showModal();
        contenido.querySelector('textarea')?.focus();
    }

    function enfocarPropiedad(nombre) {
        const control = inspector.querySelector('[data-lienzo-propiedad="' + nombre + '"]');
        if (!control) return;
        const selector = window.jQuery?.(control);
        if (selector?.data('select2')) {
            control.nextElementSibling?.scrollIntoView({ block: 'nearest' });
            selector.select2('open');
        } else {
            control.focus();
        }
    }

    function opcionesContextuales(nodo) {
        const propiedad = (texto, campo) => [texto, () => enfocarPropiedad(campo)];
        if (!nodo) return [
            ['Código del formulario', () => editarCodigo(accesoCodigo)],
            ['Objetos de datos', () => mostrarObjetos(accesoDatos)],
            ['Agregar bloque HTML', () => agregarHtml(accesoHtml)],
            propiedad('Tamaño del lienzo', 'ancho'),
            propiedad('Opciones de publicación', 'menu'),
        ];
        const opciones = [];
        if (nodo.tipo === 'html') {
            opciones.push(['Editar HTML', () => ampliarHtml(nodo, accesoHtml)], ['Estilos CSS', () => ampliarHtml(nodo, accesoHtml, { estilos: true })]);
        } else if (nodo.tipo === 'boton') {
            opciones.push(propiedad('Color del botón', 'color'), propiedad('Relleno o contorno', 'estilo_boton'), propiedad('Acción JavaScript', 'accion'));
        } else if (nodo.tipo === 'panel') {
            opciones.push(['Agregar bloque HTML al panel', () => agregarHtml(accesoHtml)]);
        } else if (nodo.tipo === 'aviso') {
            opciones.push(propiedad('Editar contenido', 'contenido'));
        }
        if (!decorativos.has(nodo.tipo)) {
            if (!predeterminado && tiposVinculables.has(nodo.tipo)) opciones.push(['Vincular campo', () => mostrarVinculoDirecto(nodo, accesoDatos)]);
            if (!predeterminado && nodo.tipo === 'opciones' && !nodo.vinculo) opciones.push(propiedad('Origen de opciones', 'origen'));
            if (abarca.has(nodo.tipo) && !nodo.origen) opciones.push(propiedad('Editar opciones', 'opciones'));
            if (nodo.tipo === 'texto') opciones.push(propiedad('Máscara de captura', 'mascara_captura'));
            opciones.push(propiedad('Clave de dato', 'clave_dato'), propiedad('Privacidad en historial', 'mascara_historial'));
        }
        if (nodo.tipo !== 'separador') opciones.push(propiedad('Cambiar etiqueta', 'etiqueta'));
        if (zonas.length && !ubicar(nodo)?.panel) opciones.push(propiedad('Cambiar ubicación', 'zona'));
        opciones.push(propiedad('Cambiar tamaño', 'ancho'));
        if (nodo.posicion) opciones.push(propiedad('Editar posición X e Y', 'posicion-x'));
        for (const accion of inspector.querySelectorAll('.fd-acciones button:not(:disabled)')) {
            opciones.push([accion.textContent, () => accion.click()]);
        }
        return opciones;
    }

    function cerrarMenu(restaurarFoco = false) {
        if (menu.hidden) return;
        menu.hidden = true;
        accesoMenu.setAttribute('aria-expanded', 'false');
        if (restaurarFoco) focoMenu?.focus({ preventScroll: true });
        focoMenu = null;
    }

    function abrirMenu(nodo, ancla, x, y) {
        cerrarMenu();
        const entradas = seleccionar(nodo);
        focoMenu = ancla === accesoMenu ? accesoMenu : entradas.get(nodo);
        menu.setAttribute('aria-label', 'Opciones de ' + (nodo?.etiqueta || (nodo ? paleta.get(nodo.tipo) : 'Formulario')));
        menu.replaceChildren();
        for (const [nombre, ejecutar] of opcionesContextuales(nodo)) {
            const opcion = boton(nombre, 'opcion-contextual', 'fd-menu-opcion');
            opcion.setAttribute('role', 'menuitem');
            opcion.tabIndex = -1;
            opcion.addEventListener('click', () => {
                cerrarMenu();
                ejecutar();
            });
            menu.append(opcion);
        }
        menu.hidden = false;
        accesoMenu.setAttribute('aria-expanded', 'true');
        menu.style.left = Math.max(8, Math.min(x, document.documentElement.clientWidth - menu.offsetWidth - 8)) + 'px';
        menu.style.top = Math.max(8, Math.min(y, document.documentElement.clientHeight - menu.offsetHeight - 8)) + 'px';
        menu.firstElementChild?.focus({ preventScroll: true });
    }

    function abrirContextual(evento, nodo) {
        evento.preventDefault();
        evento.stopPropagation();
        const ancla = evento.currentTarget;
        const posicion = ancla.getBoundingClientRect();
        const tienePuntero = evento.clientX !== 0 || evento.clientY !== 0;
        abrirMenu(nodo, ancla, tienePuntero ? evento.clientX : posicion.left, tienePuntero ? evento.clientY : posicion.bottom);
    }

    function medirVista() {
        escala = Math.min(1, visor.clientWidth / (anchoVista || estado.ancho)) || 1;
        visor.style.setProperty('--fd-escala', escala);
        visor.style.setProperty('--fd-vista-alto', Math.ceil(escenario.offsetHeight * escala) + 'px');
    }

    const inicio = formulario.querySelector('[data-fd-inicio]');
    const deshacer = formulario.querySelector('[data-fd-deshacer]');
    const rehacer = formulario.querySelector('[data-fd-rehacer]');
    const resumen = formulario.querySelector('[data-fd-resumen]');
    const probar = formulario.querySelector('[data-fd-probar]');
    const presentacion = formulario.elements.namedItem('presentacion');
    const anteriores = [];
    const siguientes = [];
    let actual;
    let original;
    let ultimoControl;
    let ultimaEdicion = 0;
    let restaurando = false;

    function registrarCambio(control = null) {
        const nuevo = JSON.stringify([tituloFormulario.value, presentacion.value, serializado.value]);
        if (actual === nuevo) return;
        const ahora = Date.now();
        if (actual && !restaurando) {
            if (!control || control !== ultimoControl || ahora - ultimaEdicion > 800) {
                anteriores.push(actual);
                if (anteriores.length > 40) anteriores.shift();
            }
            siguientes.length = 0;
        }
        ultimoControl = control;
        ultimaEdicion = ahora;
        actual = nuevo;
        original ??= actual;
        deshacer.disabled = !anteriores.length;
        rehacer.disabled = !siguientes.length;
        if (inicio) inicio.hidden = estado.elementos.length > 0;
        mostrarResumen();
    }

    function mostrarResumen() {
        const campos = nodosFormulario().filter(nodo => !decorativos.has(nodo.tipo));
        const obligatorios = campos.filter(nodo => nodo.requerido).length;
        resumen.textContent = campos.length + '/30 campos · ' + obligatorios + ' obligatorios'
            + (actual !== original ? ' · Cambios sin guardar' : '');
        resumen.classList.toggle('text-danger', campos.length > 30);
        avisarLienzo();
    }

    function avisarLienzo() {
        if (!formulario.aitrolLienzo) return;
        formulario.dispatchEvent(new Event('aitrol:lienzo'));
    }

    function restaurar(origen, destino) {
        if (!origen.length) return;
        destino.push(actual);
        const [titulo, modo, diseno] = JSON.parse(origen.pop());
        restaurando = true;
        try {
            cancelarColumna();
            cerrarMenu();
            for (const clave of Object.keys(estado)) delete estado[clave];
            Object.assign(estado, JSON.parse(diseno));
            tituloFormulario.value = titulo;
            presentacion.value = modo;
            validarTitulo();
            seleccionar(null);
        } finally {
            restaurando = false;
        }
    }

    deshacer.addEventListener('click', () => restaurar(anteriores, siguientes));
    rehacer.addEventListener('click', () => restaurar(siguientes, anteriores));
    tituloFormulario.addEventListener('input', () => registrarCambio(tituloFormulario));
    presentacion.addEventListener('change', () => registrarCambio());
    inicio?.addEventListener('click', evento => {
        const boton = evento.target.closest('[data-fd-plantilla]');
        if (!boton || estado.elementos.length) return;
        const plantilla = JSON.parse(boton.dataset.fdPlantilla);
        if (!tituloFormulario.value.trim()) tituloFormulario.value = plantilla.titulo;
        validarTitulo();
        estado.elementos = plantilla.elementos;
        seleccionar(estado.elementos[0]);
    });
    if (probar) probar.disabled = false;
    window.addEventListener('beforeunload', evento => {
        if (actual === original) return;
        evento.preventDefault();
        evento.returnValue = true;
    });

    function pintar() {
        estado.ancho = limitar(estado.ancho, 320, 1440, 1080);
        estado.alto = limitar(estado.alto, 240, 1400, 340);
        const ancho = anchoVista || estado.ancho;
        for (const vista of vistas) vista.setAttribute('aria-pressed', String(Number(vista.dataset.lienzoVista) === anchoVista));
        visor.style.setProperty('--fd-ancho', ancho + 'px');
        visor.style.setProperty('--fd-alto', estado.alto + 'px');
        ajusteLienzo.hidden = anchoVista !== 0;
        medidas.textContent = ancho + ' × ' + estado.alto + ' px';
        destinosColumna.clear();
        pintarNodos(cuadricula, estado.elementos);
        sincronizarPlantilla();
        serializado.value = JSON.stringify(estado);
        const control = document.activeElement;
        registrarCambio(inspector.contains(control) && control.matches('input[type=text], textarea, input[type=number]') ? control : null);
        completarResumen();
        const entradas = pintarEstructura();
        marcarDestinosColumna();
        avisarLienzo();
        return entradas;
    }

    function seleccionar(nodo) {
        if (zonas.length && nodo) {
            zonaVista = zonaDe(ubicar(nodo)?.panel || nodo);
            elegirZona.value = zonaVista;
        }
        seleccion = nodo;
        const entradas = pintar();
        pintarInspector();
        return entradas;
    }

    function posicionar(caja, posicion) {
        caja.classList.toggle('fd-posicion-libre', Boolean(posicion));
        if (posicion) {
            caja.style.setProperty('--fd-pos-x', posicion.x + 'px');
            caja.style.setProperty('--fd-pos-y', posicion.y + 'px');
        }
    }

    function maximoHorizontal(caja, destino) {
        const columnas = limitar(caja.style.getPropertyValue('--fd-columnas'), 1, 12, 12);
        const anchoColumna = destino.clientWidth * columnas / 12;
        const boton = caja.querySelector(':scope > .fd-muestra > button');
        let ancho = anchoColumna;
        if (boton) {
            const estilo = getComputedStyle(caja);
            const margenInterno = parseFloat(estilo.paddingLeft) + parseFloat(estilo.paddingRight)
                + parseFloat(estilo.borderLeftWidth) + parseFloat(estilo.borderRightWidth);
            ancho = Math.min(anchoColumna, boton.offsetWidth + margenInterno);
        }
        return Math.max(0, Math.floor(destino.clientWidth - ancho));
    }

    function coordenadas(caja, destino) {
        const posicion = caja.getBoundingClientRect();
        const espacio = destino.getBoundingClientRect();
        return {
            x: limitar(Math.round((posicion.left - espacio.left) / escala), 0, maximoHorizontal(caja, destino), 0),
            y: limitar(Math.round((posicion.top - espacio.top) / escala), 0, 6000, 0),
        };
    }

    function direccionTecla(evento) {
        const direccion = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[evento.key];
        if (!direccion) return null;
        evento.preventDefault();
        evento.stopPropagation();
        const paso = evento.shiftKey ? 10 : 1;
        return {x: direccion[0] * paso, y: direccion[1] * paso};
    }

    function moverEnLienzo(evento, caja, destino, nodo, desdeAsa = false) {
        if (evento.button !== 0 || evento.target.closest('.fd-objeto') !== caja
            || getComputedStyle(destino).getPropertyValue('--fd-pos-activa').trim() === '0'
            || (!desdeAsa && evento.target.closest('.fd-mover, .fd-asa, .fd-ajuste, [data-lienzo-accion="vinculo-rapido"]'))) return;
        if (desdeAsa) { evento.stopPropagation(); evento.preventDefault(); }
        const {clientX, clientY, pointerId} = evento;
        let inicial = null;
        let nueva = null;
        const proporcion = escala;
        const maxX = maximoHorizontal(caja, destino);
        function mover(siguiente) {
            if (siguiente.pointerId !== pointerId) return;
            const dx = siguiente.clientX - clientX;
            const dy = siguiente.clientY - clientY;
            if (!inicial && Math.hypot(dx, dy) < 5) return;
            if (!caja.isConnected) return;
            inicial ??= coordenadas(caja, destino);
            siguiente.preventDefault();
            nueva = {
                x: limitar(Math.round(inicial.x + dx / proporcion), 0, maxX, 0),
                y: limitar(Math.round(inicial.y + dy / proporcion), 0, 6000, 0),
            };
            caja.classList.add('fd-arrastre-libre');
            posicionar(caja, nueva);
        }
        function cerrar(siguiente) {
            if (siguiente.pointerId !== pointerId) return;
            window.removeEventListener('pointermove', mover);
            window.removeEventListener('pointerup', cerrar);
            window.removeEventListener('pointercancel', cerrar);
            if (!nueva || !caja.isConnected) return;
            if (siguiente.type === 'pointerup') nodo.posicion = nueva;
            seleccionar(nodo);
        }
        window.addEventListener('pointermove', mover, { passive: false });
        window.addEventListener('pointerup', cerrar);
        window.addEventListener('pointercancel', cerrar);
    }

    function redimensionar(evento, nodo, contenedor, eje = 'ambos') {
        if (evento.button !== 0) return;
        evento.preventDefault();
        evento.stopPropagation();
        const {clientX:inicioX, clientY:inicioY, pointerId} = evento;
        const objeto = nodo ?? estado;
        const ancho = nodo ? limitar(objeto.ancho, 1, 12, 12) : estado.ancho;
        const altoOriginal = objeto.alto;
        const alto = nodo ? (limitar(objeto.alto, 0, 320, 0) || evento.target.closest('.fd-objeto').offsetHeight) : estado.alto;
        const proporcion = nodo ? 12 / contenedor.getBoundingClientRect().width : 1 / escala;
        const escalaInicial = escala;
        let cuadro = 0;
        function mover(evento) {
            if (evento.pointerId !== pointerId) return;
            if (eje !== 'alto') objeto.ancho = limitar(Math.round(ancho + ((evento.clientX - inicioX) * proporcion)), nodo ? 1 : 320, nodo ? 12 : 1440, ancho);
            if (eje !== 'ancho') objeto.alto = limitar(alto + (evento.clientY - inicioY) / escalaInicial, nodo ? 0 : 240, nodo ? 320 : 1400, alto);
            if (!cuadro) cuadro = requestAnimationFrame(() => { cuadro = 0; pintar(); });
        }
        function cerrar(evento) {
            if (evento.pointerId !== pointerId) return;
            window.removeEventListener('pointermove', mover);
            window.removeEventListener('pointerup', cerrar);
            window.removeEventListener('pointercancel', cerrar);
            cancelAnimationFrame(cuadro);
            if (evento.type === 'pointercancel') { objeto.ancho = ancho; objeto.alto = altoOriginal; }
            seleccionar(nodo);
        }
        window.addEventListener('pointermove', mover);
        window.addEventListener('pointerup', cerrar);
        window.addEventListener('pointercancel', cerrar);
    }

    editor.addEventListener('click', async evento => {
        const control = evento.target.closest('button');
        if (!control) return;
        if (control.dataset.lienzoAccion === 'quitar-todos' && predeterminado && estado.elementos.length) {
            const resultado = await window.aitrolAlertas.presentar({
                titleText: 'Quitar todos los componentes',
                text: 'Los componentes se quitarán del borrador. Publica la revisión para aplicar el cambio.',
                showCancelButton: true,
                confirmButtonText: 'Quitar todos',
                cancelButtonText: 'Cancelar',
                focusCancel: true,
            });
            if (resultado.isConfirmed) {
                estado.elementos = [];
                seleccionar(null);
            }
            return;
        }
        if (control === accesoCodigo) {
            editarCodigo(control);
            return;
        }
        if (control.dataset.lienzoAccion === 'consulta-sql') {
            editarConsulta(control);
            return;
        }
        if (control.dataset.lienzoAccion === 'nuevo-buscador') {
            editarConsulta(control, true);
            return;
        }
        if (control.dataset.lienzoAccion === 'objetos-datos') {
            mostrarObjetos(control);
            return;
        }
        if (control.dataset.lienzoAccion === 'vinculo-directo') {
            mostrarVinculoDirecto(seleccion, control);
            return;
        }
        if (control === accesoMenu) {
            if (!menu.hidden) cerrarMenu(true);
            else {
                const posicion = control.getBoundingClientRect();
                abrirMenu(seleccion, control, posicion.left, posicion.bottom + 4);
            }
            return;
        }
        if (control === accesoHtml) {
            agregarHtml(control);
            return;
        }
        const tipo = control.dataset.lienzoAgregar;
        if (tipo) {
            if (tipo === 'html') {
                agregarHtml(control);
                return;
            }
            const nodo = crearNodo(tipo);
            if (!nodo) return;
            destinoPara(tipo).push(nodo);
            seleccionar(nodo);
            inspector.querySelector('[data-lienzo-propiedad="etiqueta"]')?.focus();
        } else if (control.dataset.lienzoVista) {
            anchoVista = Number(control.dataset.lienzoVista);
            pintar();
        } else if (seleccion && inspector.contains(control)) {
            const { lista, panel } = ubicar(seleccion);
            const indice = lista.indexOf(seleccion);
            switch (control.dataset.lienzoAccion) {
            case 'ampliar-html':
                ampliarHtml(seleccion, control);
                break;
            case 'posicion-libre': {
                const caja = cuadricula.querySelector('.fd-seleccionado');
                if (caja) {
                    seleccion.posicion = coordenadas(caja, caja.parentElement);
                    seleccionar(seleccion);
                    enfocarPropiedad('posicion-x');
                }
                break;
            }
            case 'cuadricula':
                delete seleccion.posicion;
                seleccionar(seleccion);
                break;
            case 'duplicar': {
                const nuevo = crearNodo(seleccion.tipo);
                if (!nuevo) return;
                const copia = JSON.parse(JSON.stringify(seleccion));
                delete copia.referencia;
                delete copia.posicion;
                delete copia.clave_dato;
                delete copia.campo;
                if (nuevo.clave_dato) copia.clave_dato = nuevo.clave_dato;
                copia.etiqueta = [...copia.etiqueta].slice(0, 112).join('') + ' (copia)';
                lista.splice(indice + 1, 0, copia);
                seleccionar(copia);
                inspector.querySelector('[data-lienzo-propiedad="etiqueta"]')?.select();
                break;
            }
            case 'eliminar':
                if (seleccion.hijos?.length) {
                    const resultado = await window.aitrolAlertas.presentar({
                        titleText: 'Eliminar el panel y sus componentes',
                        showCancelButton: true,
                        confirmButtonText: 'Eliminar',
                        cancelButtonText: 'Cancelar',
                        focusCancel: true,
                    });
                    if (!resultado.isConfirmed) return;
                }
                for (const eliminado of [seleccion, ...(seleccion.hijos || [])]) {
                    if (!eliminado.clave_dato) continue;
                    for (const origen of nodosFormulario()) {
                        if (origen.consulta_sql?.completar) delete origen.consulta_sql.completar[eliminado.clave_dato];
                    }
                }
                lista.splice(indice, 1);
                if (!nodosFormulario().some(nodo => nodo.vinculo)) cambiarDestino(null);
                seleccionar(panel);
                break;
            case 'sacar':
                lista.splice(indice, 1);
                delete seleccion.posicion;
                if (zonas.length) seleccion.zona = zonaDe(panel);
                estado.elementos.splice(estado.elementos.indexOf(panel) + 1, 0, seleccion);
                seleccionar(seleccion);
                break;
            case 'subir':
            case 'bajar': {
                const direccion = control.dataset.lienzoAccion === 'subir' ? -1 : 1;
                let otro = indice + direccion;
                while (zonas.length && !panel && lista[otro] && zonaDe(lista[otro]) !== zonaVista) otro += direccion;
                if (otro < 0 || otro >= lista.length) return;
                [lista[indice], lista[otro]] = [lista[otro], lista[indice]];
                seleccionar(seleccion);
                break;
            }
            }
        }
    });

    function aplicarPropiedad(control) {
        const propiedad = propiedadDelControl(control);
        if (!propiedad) return;
        const [objeto, nombre] = propiedad;
        const valor = control.type === 'checkbox' ? control.checked : control.type === 'number'
            ? limitar(control.value, Number(control.min), Number(control.max), objeto[nombre])
            : control.value;
        if (objeto[nombre] === valor) return;
        if (nombre === 'clave_dato' && objeto.clave_dato) {
            for (const origen of nodosFormulario()) {
                const asignaciones = origen.consulta_sql?.completar;
                if (!asignaciones || !Object.hasOwn(asignaciones, objeto.clave_dato)) continue;
                if (valor) asignaciones[valor] = asignaciones[objeto.clave_dato];
                delete asignaciones[objeto.clave_dato];
            }
        }
        objeto[nombre] = valor;
        if (nombre === 'zona') {
            zonaVista = valor;
            elegirZona.value = valor;
        }
        pintar();
    }

    function propiedadDelControl(control) {
        const nombre = control.dataset.lienzoPropiedad;
        if (!nombre) return null;
        return nombre.startsWith('posicion-')
            ? [seleccion.posicion, nombre.slice(-1)]
            : [seleccion ?? estado, nombre];
    }

    inspector.addEventListener('input', evento => {
        if (evento.target.tagName !== 'SELECT') aplicarPropiedad(evento.target);
    });
    inspector.addEventListener('change', evento => {
        const control = evento.target;
        const propiedad = control.dataset.lienzoPropiedad;
        if (!propiedad) return;
        if (control.type === 'number') {
            const [objeto, nombre] = propiedadDelControl(control);
            control.value = objeto[nombre];
        }
        if (control.tagName !== 'SELECT') return;
        aplicarPropiedad(control);
        if (['accion', 'origen', 'zona'].includes(propiedad)) {
            queueMicrotask(() => {
                if (!control.isConnected) return;
                pintarInspector();
                inspector.querySelector('[data-lienzo-propiedad="' + propiedad + '"]')?.focus({ preventScroll: true });
            });
        }
    });
    const buscar = formulario.querySelector('[data-lienzo-buscar]');
    const normalizar = texto => texto.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();
    buscar.addEventListener('input', () => {
        const texto = normalizar(buscar.value.trim());
        const visibles = [...herramientas, formulario.querySelector('[data-lienzo-accion="nuevo-buscador"]')].filter(Boolean);
        for (const herramienta of visibles) herramienta.hidden = !normalizar(herramienta.textContent).includes(texto);
        for (const grupo of buscar.parentElement.querySelectorAll('.fd-grupo')) {
            grupo.hidden = !grupo.querySelector('.fd-herramienta:not([hidden])');
            if (texto && !grupo.hidden) grupo.open = true;
        }
        buscar.parentElement.querySelector('[data-lienzo-sin-resultados]').hidden = visibles.some(herramienta => !herramienta.hidden);
    });
    for (const herramienta of herramientas) {
        herramienta.addEventListener('dragstart', evento => iniciarArrastre(evento, { tipo: herramienta.dataset.lienzoAgregar }));
        herramienta.addEventListener('dragend', terminarArrastre);
    }
    ajusteLienzo.addEventListener('pointerdown', evento => redimensionar(evento, null, escenario));
    escenario.addEventListener('click', evento => {
        if (evento.target === escenario || evento.target === cuadricula) seleccionar(null);
    });
    escenario.addEventListener('contextmenu', evento => abrirContextual(evento, null));
    document.addEventListener('pointerdown', evento => {
        if (!menu.contains(evento.target) && !accesoMenu.contains(evento.target)) cerrarMenu();
    });
    tituloFormulario.addEventListener('invalid', () => {
        tituloFormulario.classList.add('is-invalid');
        tituloFormulario.setAttribute('aria-invalid', 'true');
    });
    function validarTitulo() {
        tituloFormulario.setCustomValidity(tituloFormulario.value.trim() ? '' : 'Escribe el nombre del formulario.');
        if (tituloFormulario.validity.valid) {
            tituloFormulario.classList.remove('is-invalid');
            tituloFormulario.removeAttribute('aria-invalid');
        }
    }
    tituloFormulario.addEventListener('input', validarTitulo);
    function revisarCampos(campos) {
        const claves = new Set();
        for (const nodo of campos) {
            const clave = nodo.clave_dato?.trim();
            if (!nodo.etiqueta?.trim()) return [nodo, 'etiqueta', 'Escribe la etiqueta del campo.'];
            if (clave) {
                if (!/^[a-z][a-z0-9_]{0,47}$/.test(clave)) {
                    return [nodo, 'clave_dato', 'La clave debe empezar con una letra minúscula. Usa letras minúsculas, números y guiones bajos.'];
                }
                if (claves.has(clave)) return [nodo, 'clave_dato', 'Otro campo ya usa la clave «' + clave + '».'];
                claves.add(clave);
            }
            if (abarca.has(nodo.tipo) && !nodo.origen && !nodo.consulta_sql && !nodo.vinculo) {
                const opciones = new Set(valores(nodo).map(valor => valor.trim()).filter(Boolean));
                if (opciones.size < 2 || opciones.size > 30 || [...opciones].some(valor => [...valor].length > 120)) {
                    return [nodo, 'opciones', 'Escribe entre 2 y 30 opciones distintas, una por línea, de hasta 120 caracteres.'];
                }
            }
        }
    }

    formulario.addEventListener('submit', evento => {
        validarTitulo();
        if (!tituloFormulario.reportValidity()) evento.preventDefault();
        else {
            const campos = nodosFormulario().filter(nodo => !decorativos.has(nodo.tipo));
            if ((!predeterminado && !campos.length) || campos.length > 30) {
                evento.preventDefault();
                window.aitrolAlertas.presentar({
                    titleText: campos.length ? 'Máximo 30 campos de respuesta' : 'Agrega al menos un campo de respuesta',
                    text: campos.length ? 'Quita los campos sobrantes antes de guardar.' : 'Elige una plantilla o agrega un campo desde la caja de herramientas.',
                    icon: 'warning',
                });
                return;
            }
            const problema = revisarCampos(campos);
            if (problema) {
                evento.preventDefault();
                const [nodo, propiedad, mensaje] = problema;
                seleccionar(nodo);
                const control = inspector.querySelector('[data-lienzo-propiedad="' + propiedad + '"]');
                if (control) {
                    control.setCustomValidity(mensaje);
                    control.reportValidity();
                    control.setCustomValidity('');
                } else {
                    window.aitrolAlertas.presentar({titleText: mensaje, icon: 'warning'});
                }
                return;
            }
            serializado.value = JSON.stringify(estado);
            if (!evento.defaultPrevented && formulario.aitrolLienzo) {
                registrarCambio();
                const enviado = actual;
                const guardarBorrador = new CustomEvent('aitrol:guardar-borrador', {
                    cancelable: true,
                    detail: {
                        probar: evento.submitter === probar,
                        confirmar() {
                            original = enviado;
                            mostrarResumen();
                            return actual === enviado;
                        },
                    },
                });
                if (!formulario.dispatchEvent(guardarBorrador)) evento.preventDefault();
            }
            queueMicrotask(() => { if (!evento.defaultPrevented) original = actual; });
        }
    });

    editor.addEventListener('keydown', evento => {
        if (evento.key === 'Escape' && columnaActiva) {
            cancelarColumna();
            evento.preventDefault();
        }
    });

    menu.addEventListener('keydown', evento => {
        if (evento.key === 'Escape' || evento.key === 'Tab') {
            cerrarMenu(true);
            if (evento.key === 'Escape') evento.preventDefault();
            return;
        }
        if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(evento.key)) return;
        evento.preventDefault();
        const opciones = [...menu.children];
        const actual = opciones.indexOf(document.activeElement);
        const nuevo = evento.key === 'Home' ? 0 : evento.key === 'End' ? opciones.length - 1
            : (actual + (evento.key === 'ArrowDown' ? 1 : -1) + opciones.length) % opciones.length;
        opciones[nuevo]?.focus();
    });
    manejarSoltar(escenario, estado.elementos, null, null);
    if (!nodosFormulario().some(nodo => nodo.vinculo)) estado.operacion = '';
    editor.hidden = false;
    guardar.disabled = false;
    seleccionar(null);
    let ajustePendiente;
    const observador = new ResizeObserver(() => {
        cancelAnimationFrame(ajustePendiente);
        ajustePendiente = requestAnimationFrame(medirVista);
    });
    observador.observe(visor);
    observador.observe(escenario);
    if (document.getElementById('aitrol-formularios')) {
        const nodos = () => estado.elementos.flatMap(n => [n, ...(n.hijos ?? [])]);
        formulario.aitrolLienzo = {
            leer() {
                const lista = nodos();
                return {
                    campos: lista.map(n => n.etiqueta || paleta.get(n.tipo) || n.tipo),
                    seleccionado: lista.indexOf(seleccion),
                    vista: anchoVista,
                    pendiente: actual !== original,
                };
            },
            enfocar(indice) {
                seleccionar(nodos()[indice] ?? null);
                inspector.querySelector('[data-lienzo-propiedad]')?.focus({ preventScroll: true });
                inspector.scrollIntoView({ block: 'nearest' });
            },
            visualizar(ancho) {
                vistas.find(vista => Number(vista.dataset.lienzoVista) === ancho)?.click();
            },
        };
    }
})();
