const recursos = "/pdfjs/";
const zoomMinimo = 1;
const zoomMaximo = 3;
const zoomPaso = 0.25;

for (const visor of document.querySelectorAll("[data-hosp-visor-pdf]")) {
    const documentos = visor.closest("[data-hosp-documentos]");
    const buscar = documentos?.querySelector("[data-hosp-doc-buscar]");
    const grupos = documentos?.querySelectorAll("[data-hosp-doc-grupo]");
    const contador = documentos?.querySelector("[data-hosp-doc-resultados]");
    const inicial = visor.parentElement.querySelector("[data-hosp-doc-inicial]");
    const titulo = visor.querySelector("[data-hosp-doc-titulo-visor]");
    const controles = visor.querySelector("[data-hosp-doc-controles]");
    const descargar = visor.querySelector("[data-hosp-doc-descargar]");
    const mensaje = visor.querySelector("[data-hosp-doc-mensaje]");
    const barra = visor.querySelector("[data-hosp-doc-barra]");
    const pantalla = visor.querySelector("[data-hosp-doc-pantalla]");
    let canvas = pantalla.querySelector("[data-hosp-doc-canvas]");
    const numero = barra.querySelector("[data-hosp-doc-numero]");
    const anterior = barra.querySelector("[data-hosp-doc-anterior]");
    const siguiente = barra.querySelector("[data-hosp-doc-siguiente]");
    const reducir = barra.querySelector("[data-hosp-doc-reducir]");
    const ajustar = barra.querySelector("[data-hosp-doc-ajustar]");
    const ampliar = barra.querySelector("[data-hosp-doc-ampliar]");

    let abierto;
    let dibujo;
    let revision = 0;
    let paginaActual = 1;
    let zoom = 1;
    let anchoDisponible = 0;

    function filtrarDocumentos() {
        const palabras = buscar.value.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").trim().split(/\s+/);
        let total = 0;
        for (const grupo of grupos) {
            let visibles = 0;
            for (const fila of grupo.querySelectorAll("[data-hosp-doc-fila]")) {
                fila.hidden = !palabras.every(palabra => fila.dataset.hospDocFila.includes(palabra));
                if (!fila.hidden) visibles++;
            }
            grupo.hidden = visibles === 0;
            total += visibles;
        }
        contador.textContent = total ? `${total} ${total === 1 ? "documento" : "documentos"}` : "Sin coincidencias";
    }

    function mostrarMensaje(texto) {
        mensaje.textContent = texto;
        mensaje.hidden = !texto;
    }

    function soltarDocumento() {
        revision++;
        dibujo?.cancel();
        dibujo = undefined;
        abierto?.peticion.abort();
        abierto?.carga?.destroy().catch(() => {});
        abierto?.enlace.removeAttribute("aria-current");
        abierto = undefined;
        barra.hidden = pantalla.hidden = true;
        pantalla.removeAttribute("aria-busy");
        canvas.width = canvas.height = 0;
    }

    async function dibujarPagina() {
        const pdf = abierto?.pdf;
        if (!pdf || pantalla.hidden || pantalla.clientWidth <= 16) return;

        const trabajo = ++revision;
        const hoja = paginaActual;
        dibujo?.cancel();
        anchoDisponible = pantalla.clientWidth;
        pantalla.setAttribute("aria-busy", "true");
        anterior.disabled = hoja === 1;
        siguiente.disabled = hoja === pdf.numPages;
        reducir.disabled = ajustar.disabled = zoom === zoomMinimo;
        ampliar.disabled = zoom === zoomMaximo;
        numero.textContent = `${hoja} / ${pdf.numPages}`;
        ajustar.textContent = zoom === zoomMinimo ? "Ajustar" : `${Math.round(zoom * 100)} %`;
        mostrarMensaje("Dibujando página…");

        try {
            const pagina = await pdf.getPage(hoja);
            if (trabajo !== revision) return;
            const natural = pagina.getViewport({scale: 1});
            const escala = (anchoDisponible - 16) / natural.width * zoom;
            const medidas = pagina.getViewport({scale: escala});
            const densidad = Math.min(window.devicePixelRatio || 1, 2,
                Math.sqrt(8_000_000 / (medidas.width * medidas.height)),
                4096 / medidas.width, 4096 / medidas.height);
            const nuevo = document.createElement("canvas");
            nuevo.dataset.hospDocCanvas = "";
            nuevo.setAttribute("role", "img");
            nuevo.setAttribute("aria-label", `Página ${hoja} de ${pdf.numPages}`);
            nuevo.width = Math.max(1, Math.floor(medidas.width * densidad));
            nuevo.height = Math.max(1, Math.floor(medidas.height * densidad));
            nuevo.style.width = `${medidas.width}px`;
            nuevo.style.height = `${medidas.height}px`;
            dibujo = pagina.render({canvas: nuevo, viewport: medidas,
                transform: [densidad, 0, 0, densidad, 0, 0]});
            await dibujo.promise;
            if (trabajo !== revision) return;
            canvas.replaceWith(nuevo);
            canvas.width = canvas.height = 0;
            canvas = nuevo;
            mostrarMensaje("");
        } catch {
            if (trabajo !== revision) return;
            canvas.width = canvas.height = 0;
            mostrarMensaje("No se pudo mostrar esta página. Puedes descargar el PDF.");
        } finally {
            if (trabajo === revision) {
                dibujo = undefined;
                pantalla.removeAttribute("aria-busy");
            }
        }
    }

    async function abrir(enlace, url) {
        soltarDocumento();
        const documento = {enlace, peticion: new AbortController()};
        abierto = documento;
        paginaActual = 1;
        zoom = 1;
        enlace.setAttribute("aria-current", "true");
        titulo.textContent = enlace.dataset.hospDocTitulo;
        descargar.href = url.href;
        controles.hidden = false;
        mostrarMensaje("Cargando PDF…");
        titulo.focus({preventScroll: true});
        if (documentos && matchMedia("(max-width: 900px)").matches) visor.scrollIntoView({block: "start"});

        try {
            const [motor, respuesta] = await Promise.all([
                import(`${recursos}pdf.min.mjs`),
                fetch(url, {signal: documento.peticion.signal, credentials: "same-origin",
                    cache: "no-store", redirect: "error"}),
            ]);
            if (!respuesta.ok || !respuesta.headers.get("content-type")?.startsWith("application/pdf")) {
                throw new Error("PDF no disponible");
            }
            const datos = await respuesta.arrayBuffer();
            if (abierto !== documento) return;
            motor.GlobalWorkerOptions.workerSrc = `${recursos}pdf.worker.min.mjs`;
            documento.carga = motor.getDocument({
                data: new Uint8Array(datos),
                cMapUrl: `${recursos}cmaps/`,
                standardFontDataUrl: `${recursos}standard_fonts/`,
                wasmUrl: `${recursos}wasm/`,
                iccUrl: `${recursos}iccs/`,
                isEvalSupported: false,
            });
            documento.pdf = await documento.carga.promise;
            if (abierto !== documento) return;
            barra.hidden = pantalla.hidden = false;
            pantalla.scrollTo(0, 0);
            dibujarPagina();
        } catch {
            if (abierto !== documento) return;
            documento.peticion.abort();
            documento.carga?.destroy().catch(() => {});
            documento.carga = undefined;
            mostrarMensaje("No se pudo cargar el PDF. Puedes intentar descargarlo.");
        }
    }

    function cambiarPagina(paso) {
        if (!abierto?.pdf) return;
        const destino = paginaActual + paso;
        if (destino < 1 || destino > abierto.pdf.numPages) return;
        paginaActual = destino;
        pantalla.scrollTo(0, 0);
        dibujarPagina();
    }

    function cambiarZoom(destino) {
        zoom = Math.min(zoomMaximo, Math.max(zoomMinimo, destino));
        if (zoom === zoomMinimo) pantalla.scrollTo(0, 0);
        dibujarPagina();
    }

    if (buscar) {
        buscar.addEventListener("input", filtrarDocumentos);
        filtrarDocumentos();
    }
    documentos?.addEventListener("click", evento => {
        const enlace = evento.target.closest("[data-hosp-doc-ver]");
        if (!enlace || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        const url = new URL(enlace.href);
        if (url.origin !== location.origin) return;
        evento.preventDefault();
        abrir(enlace, url);
    });
    const cerrar = visor.querySelector("[data-hosp-doc-cerrar]");
    cerrar.addEventListener("click", () => {
        const enlace = abierto?.enlace;
        soltarDocumento();
        controles.hidden = true;
        descargar.removeAttribute("href");
        titulo.textContent = "Vista previa";
        mostrarMensaje("Selecciona un PDF para abrirlo aquí.");
        (enlace && !enlace.closest("[hidden]") ? enlace : buscar).focus();
    });

    anterior.addEventListener("click", () => cambiarPagina(-1));
    siguiente.addEventListener("click", () => cambiarPagina(1));
    reducir.addEventListener("click", () => cambiarZoom(zoom - zoomPaso));
    ajustar.addEventListener("click", () => cambiarZoom(1));
    ampliar.addEventListener("click", () => cambiarZoom(zoom + zoomPaso));
    new ResizeObserver(() => {
        if (pantalla.clientWidth !== anchoDisponible) dibujarPagina();
    }).observe(pantalla);
    if (inicial) {
        cerrar.hidden = inicial.hidden = true;
        abrir(inicial, new URL(inicial.href));
    }
}
