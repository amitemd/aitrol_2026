function avisoClinico(icon, titleText, text, opciones = {}) {
    return window.aitrolAlertas.presentar({
        icon, titleText, text,
        customClass: {
            popup: "amb-alerta-clinica",
            confirmButton: "amb-btn amb-primary",
            cancelButton: "amb-btn",
        },
        ...opciones,
    });
}

const textoHospitalario = [
    '.hosp-main :is(textarea, input:not([type]), input[type="text"], input[type="search"])[name]',
    '.hosp-main [data-ed-detalle] input',
    'form[action^="/administracion/cuentas-hospitalarias/"] input[name="motivo"]',
].join(", ");

function escribirMayusculasHospital(evento) {
    const campo = evento.target;
    if (evento.isComposing || !campo.matches?.(textoHospitalario) ||
        campo.readOnly || campo.disabled || campo.hasAttribute("data-hosp-conservar-texto") ||
        campo.inputMode === "numeric" || campo.inputMode === "decimal") return;

    const anterior = campo.value;
    const mayusculas = anterior.toLocaleUpperCase("es");
    if (anterior === mayusculas || (campo.maxLength >= 0 && mayusculas.length > campo.maxLength)) return;
    const {selectionStart, selectionEnd, selectionDirection} = campo;
    campo.value = mayusculas;
    if (selectionStart !== null && selectionEnd !== null) {
        campo.setSelectionRange(anterior.slice(0, selectionStart).toLocaleUpperCase("es").length,
            anterior.slice(0, selectionEnd).toLocaleUpperCase("es").length, selectionDirection);
    }
}

document.addEventListener("input", escribirMayusculasHospital, true);
document.addEventListener("compositionend", escribirMayusculasHospital, true);

const panelesCreacion = ["nuevo-turno", "nuevo-piso", "nueva-habitacion"]
    .map((id) => document.getElementById(id))
    .filter((panel) => panel instanceof HTMLDetailsElement);
if (panelesCreacion.length) {
    const abrir = () => {
        const panel = panelesCreacion.find(({ id }) => location.hash === "#" + id);
        if (panel) panel.open = true;
    };
    abrir();
    window.addEventListener("hashchange", abrir);
}

const tableroCamas = document.querySelector("[data-hosp-bed-board]");
async function consultarCama(boton, signal) {
    const respuesta = await fetch("/hospital/recepcion/camas/" + boton.dataset.hospBedDetail + "/detalle", {
        headers: {Accept: "application/json"}, cache: "no-store",
        signal: AbortSignal.any([signal, AbortSignal.timeout(10000)]),
    });
    if (!respuesta.ok) throw new Error("Detalle no disponible");
    return respuesta.json();
}

function mostrarFiliacionCama(contenedor, faltantes) {
    const aviso = contenedor.querySelector("[data-cama-filiacion]");
    if (!aviso) return;
    if (!Array.isArray(faltantes)) {
        aviso.hidden = true;
        aviso.textContent = "";
        return;
    }
    const completa = faltantes.length === 0;
    aviso.hidden = false;
    aviso.classList.toggle("amb-filiacion-estado--completa", completa);
    aviso.textContent = completa ? "Datos personales completos" : "Datos pendientes: " + faltantes.join(", ") + ".";
}

const fichaCama = tableroCamas?.querySelector("[data-hosp-bed-info]");
if (fichaCama) {
    const titulo = fichaCama.querySelector("h3");
    const estadoCarga = fichaCama.querySelector("[data-hosp-bed-detail-status]");
    const contenido = fichaCama.querySelector("[data-hosp-bed-detail-content]");
    const estancia = fichaCama.querySelector("[data-hosp-bed-estancia]");
    const enlace = estancia.querySelector("a");
    const paciente = estancia.querySelector("[data-hosp-bed-paciente]");
    const ingreso = estancia.querySelector("[data-hosp-bed-ingreso]");
    const acciones = fichaCama.querySelector("[data-hosp-bed-detail-actions]");
    const cambiar = fichaCama.querySelector("[data-hosp-bed-detail-state]");
    const reubicar = fichaCama.querySelector("[data-hosp-bed-detail-move]");
    let tarjeta;
    let solicitud;

    tableroCamas.addEventListener("click", async (evento) => {
        const boton = evento.target.closest("[data-hosp-bed-detail]");
        if (!boton || fichaCama.open) return;
        tarjeta = boton;
        titulo.textContent = "Cama " + boton.dataset.codigo;
        fichaCama.removeAttribute("data-estado");
        contenido.hidden = true;
        estadoCarga.textContent = "Cargando información…";
        estadoCarga.hidden = false;
        fichaCama.showModal();

        const actual = new AbortController();
        solicitud = actual;
        try {
            const datos = await consultarCama(boton, actual.signal);
            if (!fichaCama.open || solicitud !== actual) return;

            titulo.textContent = "Cama " + datos.codigo;
            fichaCama.dataset.estado = datos.estado;
            fichaCama.querySelector("[data-hosp-bed-estado]").textContent = datos.estado_texto;
            fichaCama.querySelector("[data-hosp-bed-piso]").textContent = datos.piso || "Sin piso asignado";
            fichaCama.querySelector("[data-hosp-bed-habitacion]").textContent = datos.habitacion;
            fichaCama.querySelector("[data-hosp-bed-unidad]").textContent = datos.unidad;
            fichaCama.querySelector("[data-hosp-bed-actualizado-group]").hidden = !datos.actualizado;
            fichaCama.querySelector("[data-hosp-bed-actualizado]").textContent = datos.actualizado || "";
            estancia.hidden = !datos.estancia;
            if (datos.estancia) {
                paciente.textContent = datos.estancia.paciente || "Paciente registrado";
                ingreso.textContent = datos.estancia.ingreso ? "Ingreso · " + datos.estancia.ingreso : "";
                enlace.href = datos.estancia.url;
            }
            mostrarFiliacionCama(estancia, datos.estancia?.datos_faltantes);
            const cama = boton.closest(".hosp-bed");
            cambiar.hidden = datos.estado === "ocupada" || !cama.querySelector("[data-hosp-bed-state]");
            reubicar.hidden = datos.estado === "ocupada" || !cama.querySelector("[data-hosp-move]");
            acciones.hidden = cambiar.hidden && reubicar.hidden;
            estadoCarga.hidden = true;
            contenido.hidden = false;
        } catch {
            if (fichaCama.open && solicitud === actual) {
                estadoCarga.textContent = "No se pudo cargar la ficha de esta cama. Cierra e intenta de nuevo.";
            }
        }
    });

    function cerrarFicha(continuar) {
        solicitud?.abort();
        solicitud = undefined;
        paciente.textContent = ingreso.textContent = "";
        enlace.removeAttribute("href");
        fichaCama.close();
        if (continuar) {
            continuar();
        } else {
            tarjeta?.focus();
        }
    }
    fichaCama.querySelector("form").addEventListener("submit", (evento) => {
        evento.preventDefault();
        cerrarFicha();
    });
    fichaCama.addEventListener("cancel", (evento) => {
        evento.preventDefault();
        cerrarFicha();
    });
    cambiar.addEventListener("click", () => {
        const control = tarjeta.closest(".hosp-bed").querySelector("[data-hosp-bed-state]");
        cerrarFicha(() => {
            control.open = true;
            control.querySelector("summary").focus();
        });
    });
    reubicar.addEventListener("click", () => {
        const boton = tarjeta.closest(".hosp-bed").querySelector("[data-hosp-move]");
        cerrarFicha(() => boton.click());
    });
}

const vistaRapidaCama = tableroCamas?.querySelector("[data-hosp-bed-preview]");
if (typeof vistaRapidaCama?.showPopover === "function") {
    let botonActivo;
    let apertura;
    let cierre;
    let solicitud;
    const ocupada = '.hosp-bed[data-estado="ocupada"]';

    const ocultar = () => {
        clearTimeout(apertura);
        clearTimeout(cierre);
        solicitud?.abort();
        botonActivo?.removeAttribute("aria-describedby");
        if (vistaRapidaCama.matches(":popover-open")) vistaRapidaCama.hidePopover();
        for (const campo of vistaRapidaCama.querySelectorAll("dd, strong")) campo.textContent = "";
        mostrarFiliacionCama(vistaRapidaCama, null);
        botonActivo = undefined;
    };

    const mostrar = (boton) => {
        clearTimeout(cierre);
        if (boton === botonActivo) return;
        ocultar();
        botonActivo = boton;
        apertura = setTimeout(async () => {
            const actual = new AbortController();
            solicitud = actual;
            try {
                const datos = await consultarCama(boton, actual.signal);
                if (actual.signal.aborted || botonActivo !== boton || !datos.estancia?.paciente) return;
                vistaRapidaCama.querySelector("[data-cama-paciente]").textContent = datos.estancia.paciente;
                vistaRapidaCama.querySelector("[data-cama-ubicacion]").textContent = [datos.piso, datos.habitacion, datos.unidad].filter(Boolean).join(" · ");
                vistaRapidaCama.querySelector("[data-cama-ingreso]").textContent = datos.estancia.ingreso || "Sin registrar";
                vistaRapidaCama.querySelector("[data-cama-procedencia]").textContent = datos.estancia.procedencia || "Sin registrar";
                mostrarFiliacionCama(vistaRapidaCama, datos.estancia.datos_faltantes);
                vistaRapidaCama.showPopover();
                const tarjeta = boton.closest(ocupada).getBoundingClientRect();
                const {width, height} = vistaRapidaCama.getBoundingClientRect();
                vistaRapidaCama.style.left = Math.max(8, Math.min(tarjeta.left, innerWidth - width - 8)) + "px";
                const arriba = tarjeta.bottom + height + 8 > innerHeight;
                vistaRapidaCama.style.top = Math.max(8, arriba ? tarjeta.top - height - 6 : tarjeta.bottom + 6) + "px";
                boton.setAttribute("aria-describedby", vistaRapidaCama.id);
            } catch {
                if (botonActivo === boton) ocultar();
            }
        }, 180);
    };

    tableroCamas.addEventListener("pointerover", (evento) => {
        const tarjeta = evento.target.closest(ocupada);
        if (evento.pointerType === "mouse" && tarjeta && !tarjeta.contains(evento.relatedTarget)) {
            mostrar(tarjeta.querySelector("[data-hosp-bed-detail]"));
        }
    });
    tableroCamas.addEventListener("pointerout", (evento) => {
        const tarjeta = evento.target.closest(ocupada);
        if (tarjeta && !tarjeta.contains(evento.relatedTarget)) cierre = setTimeout(ocultar, 150);
    });
    vistaRapidaCama.addEventListener("pointerenter", () => clearTimeout(cierre));
    vistaRapidaCama.addEventListener("pointerleave", () => { cierre = setTimeout(ocultar, 150); });
    tableroCamas.addEventListener("focusin", (evento) => {
        if (evento.target.matches("[data-hosp-bed-detail]:focus-visible") && evento.target.closest(ocupada)) mostrar(evento.target);
    });
    tableroCamas.addEventListener("focusout", (evento) => { if (evento.target === botonActivo) ocultar(); });
    tableroCamas.addEventListener("click", (evento) => { if (evento.target.closest("[data-hosp-bed-detail]")) ocultar(); });
    document.addEventListener("keydown", (evento) => { if (evento.key === "Escape" && botonActivo) ocultar(); });
    window.addEventListener("scroll", ocultar, {capture: true, passive: true});
    window.addEventListener("resize", ocultar);
    window.addEventListener("pagehide", ocultar);
}

const dialogoCamas = tableroCamas?.querySelector("[data-hosp-bed-dialog]");
if (dialogoCamas) {
    const formulario = dialogoCamas.querySelector("form");
    const destino = formulario.elements.id_habitacion;
    const gruposDestino = [...destino.querySelectorAll("optgroup")];
    const textoDestino = destino.options[0].text;
    const contexto = formulario.querySelector("[data-hosp-bed-move-context]");
    const error = formulario.querySelector("[data-hosp-bed-move-error]");
    const cancelar = formulario.querySelector("[data-hosp-bed-cancel]");
    const confirmar = formulario.querySelector('button[type="submit"]');
    const habitaciones = [...tableroCamas.querySelectorAll("[data-hosp-bed-room]")];
    let arrastrada;
    let accion;

    function abrirMovimiento(boton, idDestino = "") {
        if (dialogoCamas.open) return;
        accion = boton;
        const { hospMove: cama, codigo, unidad, habitacion } = boton.dataset;
        formulario.action = "/hospital/recepcion/camas/" + cama + "/mover";
        formulario.elements.unidad_origen.value = unidad;
        formulario.elements.habitacion_origen.value = habitacion;
        const origen = boton.closest("[data-hosp-bed-room]")?.dataset.hospBedRoom;
        const grupos = gruposDestino.map(grupo => grupo.cloneNode(true));
        for (const grupo of grupos) {
            for (const opcion of grupo.children) opcion.disabled = opcion.value === origen;
        }
        destino.replaceChildren(new Option(textoDestino, ""), ...grupos);
        destino.value = idDestino;
        window.jQuery?.(destino).trigger("change.select2");
        contexto.textContent = "Cama " + codigo + " · " + habitacion;
        error.hidden = true;
        dialogoCamas.showModal();
        (idDestino ? confirmar : destino).focus();
    }

    function limpiarArrastre() {
        arrastrada = undefined;
        for (const sala of habitaciones) {
            sala.removeAttribute("data-hosp-bed-ready");
            sala.removeAttribute("data-hosp-bed-over");
        }
    }

    tableroCamas.addEventListener("click", (evento) => {
        const boton = evento.target.closest("[data-hosp-move]");
        if (boton) abrirMovimiento(boton);
    });
    tableroCamas.addEventListener("dragstart", (evento) => {
        const boton = evento.target.closest(".hosp-bed-tile[draggable]")?.querySelector("[data-hosp-move]");
        if (!boton || !evento.dataTransfer) return;
        arrastrada = boton;
        evento.dataTransfer.setData("text/plain", boton.dataset.hospMove);
        evento.dataTransfer.effectAllowed = "move";
        const origen = boton.closest("[data-hosp-bed-room]");
        for (const sala of habitaciones) sala.toggleAttribute("data-hosp-bed-ready", sala !== origen);
    });
    tableroCamas.addEventListener("dragend", limpiarArrastre);
    tableroCamas.addEventListener("dragover", (evento) => {
        if (!arrastrada) return;
        evento.preventDefault();
        const sala = evento.target.closest("[data-hosp-bed-ready]");
        for (const opcion of habitaciones) opcion.toggleAttribute("data-hosp-bed-over", opcion === sala);
        if (evento.dataTransfer) evento.dataTransfer.dropEffect = sala ? "move" : "none";
    });
    tableroCamas.addEventListener("dragleave", (evento) => {
        const sala = evento.target.closest("[data-hosp-bed-over]");
        if (sala && !sala.contains(evento.relatedTarget)) sala.removeAttribute("data-hosp-bed-over");
    });
    tableroCamas.addEventListener("drop", (evento) => {
        if (!arrastrada) return;
        evento.preventDefault();
        const sala = evento.target.closest("[data-hosp-bed-ready]");
        const boton = arrastrada;
        limpiarArrastre();
        if (sala) abrirMovimiento(boton, sala.dataset.hospBedRoom);
    });

    cancelar.addEventListener("click", () => dialogoCamas.close());
    dialogoCamas.addEventListener("cancel", (evento) => {
        if (confirmar.disabled) evento.preventDefault();
    });
    dialogoCamas.addEventListener("close", () => accion?.focus());
    formulario.addEventListener("submit", async (evento) => {
        evento.preventDefault();
        if (confirmar.disabled) return;
        const datos = new URLSearchParams(new FormData(formulario));
        error.hidden = true;
        confirmar.disabled = cancelar.disabled = destino.disabled = true;
        formulario.setAttribute("aria-busy", "true");
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: { Accept: "application/json" },
                body: datos,
                signal: AbortSignal.timeout(15000),
            });
            if (respuesta.ok) {
                await avisoClinico("success", "Cama movida", "La nueva ubicación quedó registrada.");
                const url = "/hospital/recepcion#cama-" + accion.dataset.hospMove;
                if (window.location.search) {
                    window.location.assign(url);
                } else {
                    history.replaceState(null, "", url);
                    window.location.reload();
                }
                return;
            }
            const detalle = await respuesta.json().catch(() => null);
            error.textContent = detalle?.message || "No se pudo mover la cama. Actualiza el mapa e intenta de nuevo.";
        } catch {
            error.textContent = "No se recibió confirmación. Actualiza el mapa para verificar la ubicación de la cama.";
        } finally {
            confirmar.disabled = cancelar.disabled = destino.disabled = false;
            formulario.removeAttribute("aria-busy");
        }
        error.hidden = false;
        await avisoClinico("error", "No se pudo mover la cama", error.textContent);
    });
}

const formulariosOcupados = new WeakSet();
function formularioClinico(formulario) {
    if (!(formulario instanceof HTMLFormElement) || formulario.method !== "post"
        || formulario.hasAttribute("data-filiacion-guardar")) return false;
    const destino = new URL(formulario.action);
    return destino.origin === location.origin && destino.pathname !== "/ambulatorio/buscar";
}

let validacionVisible = false;
document.addEventListener("invalid", async (evento) => {
    const campo = evento.target;
    if (!formularioClinico(campo.form)) return;
    evento.preventDefault();
    if (validacionVisible) return;
    validacionVisible = true;
    const titulo = campo.labels?.[0]?.textContent.trim();
    const detalle = campo.validity.patternMismatch ? campo.title : campo.validationMessage;
    try {
        await avisoClinico("error", "Revisa la información", [titulo, detalle].filter(Boolean).join("\n"));
        campo.focus();
    } finally {
        validacionVisible = false;
    }
}, true);

document.addEventListener("submit", async (evento) => {
    const formulario = evento.target;
    if (evento.defaultPrevented || !formularioClinico(formulario)) return;
    evento.preventDefault();
    const catalogo = formulario.querySelector("[data-orden-catalogo]");
    if (catalogo && !catalogo.querySelector('.hosp-orden-items input:checked')) {
        await avisoClinico("warning", "Revisa la solicitud", "Selecciona al menos una opción del catálogo.");
        catalogo.querySelector("[data-orden-buscar]").focus();
        return;
    }
    if (formulariosOcupados.has(formulario)) return;
    formulariosOcupados.add(formulario);
    const boton = evento.submitter;
    const deshabilitado = boton?.disabled;
    try {
        if (boton?.hasAttribute("data-confirmar-turno")) {
            const resultado = await avisoClinico("warning", "Confirmar acción", `¿${boton.textContent.trim()}?`, {
                showCancelButton: true, confirmButtonText: "Confirmar", cancelButtonText: "Cancelar", focusCancel: true,
            });
            if (!resultado.isConfirmed) return;
        }
        const datos = new FormData(formulario, boton || undefined);
        if (boton) boton.disabled = true;
        formulario.setAttribute("aria-busy", "true");
        const respuesta = await fetch(formulario.action, {
            method: "POST",
            headers: {"X-Aitrol-Formulario": "clinico"},
            body: formulario.enctype === "multipart/form-data" ? datos : new URLSearchParams(datos),
        });
        if (!respuesta.ok) {
            const esJson = respuesta.headers.get("content-type")?.includes("json");
            const error = esJson ? await respuesta.json().catch(() => ({})) : {};
            const html = esJson ? "" : await respuesta.text();
            const detalle = html && new DOMParser().parseFromString(html, "text/html").querySelector('[role="alert"]')?.textContent.trim();
            const avisos = {
                401: "La sesión terminó. Vuelve a iniciar sesión antes de guardar.",
                403: "La sesión o los permisos requieren revisión. Actualiza la página antes de volver a guardar.",
                404: "El registro ya no está disponible.",
                503: "El servicio está temporalmente indisponible. Conserva los datos y verifica antes de reintentar.",
            };
            const campo = formulario.elements.namedItem(Object.keys(error.errors || {})[0] || "");
            await avisoClinico("error", "Revisa la información", error.message || detalle || avisos[respuesta.status] || "No se pudo completar la operación.");
            if (campo instanceof HTMLElement) campo.focus();
            return;
        }
        const resultado = respuesta.headers.get("content-type")?.includes("json") ? await respuesta.json().catch(() => ({})) : {};
        const destino = new URL(resultado.destino || (respuesta.redirected ? respuesta.url : location.href), location.href);
        if (destino.origin !== location.origin) return;
        if (!["/", "/login", "/configuraciones/contexto-operativo"].includes(destino.pathname)) {
            await avisoClinico("success", "Operación completada", resultado.message || "Los cambios se guardaron.");
        }
        if (destino.pathname === location.pathname && destino.search === location.search) {
            history.replaceState(null, "", destino);
            location.reload();
        } else {
            location.assign(destino);
        }
    } catch {
        await avisoClinico("error", "No se pudo confirmar el guardado", "Verifica la conexión y el estado del registro antes de volver a enviarlo.");
    } finally {
        if (boton) boton.disabled = deshabilitado;
        formulario.removeAttribute("aria-busy");
        formulariosOcupados.delete(formulario);
    }
});

const barrasClinicas = document.querySelectorAll("[data-ficha-nativa] [data-selector-ficha]");
for (const barra of barrasClinicas) {
    const ficha = barra.closest("[data-ficha-nativa]");
    const vistaDividida = () => ficha.dataset.fichaVista === "dividida";
    barra.addEventListener("toggle", () => {
        if (!vistaDividida() || !barra.open) return;
        for (const otra of ficha.querySelectorAll("[data-selector-ficha]")) {
            if (otra !== barra) otra.open = false;
        }
    });
    if (!ficha.classList.contains("hosp-espacio-estancia")) {
        barra.addEventListener("pointerenter", (evento) => {
            if (vistaDividida() && evento.pointerType === "mouse") barra.open = true;
        });
        barra.addEventListener("pointerleave", (evento) => {
            if (vistaDividida() && evento.pointerType === "mouse" && !barra.contains(document.activeElement)) barra.open = false;
        });
    }
    barra.addEventListener("keydown", (evento) => {
        if (vistaDividida() && evento.key === "Escape" && barra.open) {
            evento.preventDefault();
            barra.open = false;
            barra.querySelector("summary").focus();
        }
    });
}

const estanciaClinica = document.querySelector(".hosp-espacio-estancia");
const fichaClinicaMovil = document.querySelector(".amb-ficha-movil");
const selectorClinica = fichaClinicaMovil?.querySelector("[data-clinica-selector]");
const pantallaClinicaMovil = window.matchMedia("(max-width: 740px)");
if (selectorClinica) {
    const indice = selectorClinica.closest(".amb-indice-clinico");
    const buscador = selectorClinica.querySelector("[data-clinica-buscar]");
    const sinSecciones = selectorClinica.querySelector("[data-clinica-sin-secciones]");
    const normalizar = texto => texto.toLowerCase().normalize("NFD").replace(/\p{Diacritic}/gu, "").trim();
    const accesos = document.querySelector(".amb-ficha-shortcuts");
    if (accesos) {
        const secciones = selectorClinica.querySelector(".amb-card-grid");
        for (const enlace of accesos.querySelectorAll("a[href]")) {
            const atajo = enlace.cloneNode(true);
            atajo.className = "amb-movil-atajo";
            atajo.setAttribute("data-clinica-atajo", "");
            secciones.append(atajo);
        }
        accesos.classList.add("amb-accesos-integrados");
    }

    function filtrarSecciones() {
        const termino = pantallaClinicaMovil.matches ? normalizar(buscador.value) : "";
        let visibles = 0;
        for (const tarjeta of selectorClinica.querySelectorAll("[data-seccion-hospitalaria], [data-tarjeta-clinica], [data-clinica-atajo]")) {
            tarjeta.hidden = !normalizar(tarjeta.querySelector("strong").textContent).includes(termino);
            if (!tarjeta.hidden) visibles++;
        }
        sinSecciones.hidden = visibles !== 0;
    }

    function ajustarNavegacion() {
        selectorClinica.open = !pantallaClinicaMovil.matches && fichaClinicaMovil.dataset.fichaVista !== "dividida";
        buscador.value = "";
        filtrarSecciones();
    }

    ajustarNavegacion();
    pantallaClinicaMovil.addEventListener("change", ajustarNavegacion);
    buscador.addEventListener("input", filtrarSecciones);
    selectorClinica.addEventListener("toggle", () => {
        if (!selectorClinica.open) {
            buscador.value = "";
            filtrarSecciones();
        }
    });
    new MutationObserver(filtrarSecciones).observe(selectorClinica, { childList: true, subtree: true });
    indice.addEventListener("click", evento => {
        if (!pantallaClinicaMovil.matches) return;
        const enlace = evento.target.closest("a");
        if (!enlace) return;
        selectorClinica.open = false;
        if (enlace.matches(".amb-movil-acceso")) {
            const panel = document.getElementById(enlace.hash.slice(1));
            if (!panel) return;
            evento.preventDefault();
            indice.querySelectorAll(".amb-movil-acceso[aria-current]").forEach(acceso => acceso.removeAttribute("aria-current"));
            enlace.setAttribute("aria-current", "location");
            panel.scrollIntoView({ block: "start" });
            const titulo = panel.querySelector("h2");
            if (titulo) {
                titulo.tabIndex = -1;
                titulo.focus({ preventScroll: true });
            }
        }
    });
    document.addEventListener("pointerdown", evento => {
        if (pantallaClinicaMovil.matches && selectorClinica.open && !indice.contains(evento.target)) {
            selectorClinica.open = false;
        }
    });
    indice.addEventListener("keydown", evento => {
        if (pantallaClinicaMovil.matches && selectorClinica.open && evento.key === "Escape") {
            evento.preventDefault();
            selectorClinica.open = false;
            selectorClinica.querySelector("summary").focus();
        }
    });
}
if (!selectorClinica) {
    const principal = document.querySelector(".hosp-main, .amb-shell > main");
    const inicio = document.querySelector(".hosp-brand, .amb-brand");
    if (principal && inicio) {
        const enlaces = [
            ...principal.querySelectorAll(".hosp-home-service-grid a, .hosp-home-grid .amb-shortcut, .amb-agenda-shortcuts a, .hosp-service-grid a, .hosp-module-actions a, .amb-ficha-shortcuts a, nav.amb-actions a"),
            ...document.querySelectorAll(".hosp-top .hosp-actions a, .amb-top .amb-account a"),
        ];
        const destinos = new Set();
        const menu = document.createElement("aside");
        menu.className = "amb-movil-general";
        menu.innerHTML = '<details><summary class="amb-movil-acceso"><svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9h16M9 9v11"/></svg><span>Opciones</span></summary><div class="amb-movil-menu"><div class="amb-movil-filtro"><label for="clinica-buscar-opcion">Opciones del módulo</label><div><input id="clinica-buscar-opcion" type="search" placeholder="Buscar opción" autocomplete="off"></div></div><nav class="amb-movil-enlaces" aria-label="Opciones disponibles"></nav><p class="amb-muted" hidden>Sin opciones que coincidan.</p></div></details><a class="amb-movil-acceso" data-clinica-inicio><svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="m3 10 9-7 9 7v10H3zM9 20v-7h6v7"/></svg><span>Inicio</span></a><button class="amb-movil-acceso" type="button" data-clinica-arriba><svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M12 20V4m-6 6 6-6 6 6"/></svg><span>Arriba</span></button>';
        const opciones = menu.querySelector(".amb-movil-enlaces");
        for (const enlace of enlaces) {
            const url = new URL(enlace.href, location.href);
            const etiqueta = enlace.querySelector("strong")?.textContent.trim() || enlace.textContent.trim();
            if (!etiqueta || url.origin !== location.origin || destinos.has(url.href)) continue;
            destinos.add(url.href);
            const opcion = document.createElement("a");
            opcion.href = enlace.href;
            opcion.textContent = etiqueta;
            if (enlace.hasAttribute("aria-current")) opcion.setAttribute("aria-current", "page");
            const icono = enlace.querySelector("svg");
            if (icono) opcion.prepend(icono.cloneNode(true));
            opciones.append(opcion);
        }
        if (opciones.children.length) {
            const detalle = menu.querySelector("details");
            const buscar = menu.querySelector("input");
            const sinOpciones = menu.querySelector("p");
            menu.querySelector("[data-clinica-inicio]").href = inicio.href;
            menu.querySelector("[data-clinica-arriba]").addEventListener("click", () => {
                detalle.open = false;
                window.scrollTo({ top: 0 });
            });
            buscar.addEventListener("input", () => {
                const normalizar = texto => texto.toLowerCase().normalize("NFD").replace(/\p{Diacritic}/gu, "");
                const termino = normalizar(buscar.value.trim());
                for (const opcion of opciones.children) opcion.hidden = !normalizar(opcion.textContent).includes(termino);
                sinOpciones.hidden = [...opciones.children].some(opcion => !opcion.hidden);
            });
            document.addEventListener("pointerdown", evento => {
                if (detalle.open && !menu.contains(evento.target)) detalle.open = false;
            });
            document.body.append(menu);
        }
    }
}
if (estanciaClinica) {
    let consultaEnCurso;
    estanciaClinica.addEventListener("click", async (evento) => {
        const enlace = evento.target.closest(".amb-card-ver, [data-hosp-consulta], #panel-consulta .amb-panel-head a");
        if (!enlace || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        const formulario = estanciaClinica.querySelector("#panel-clinico form");
        if (!formulario || typeof DOMParser !== "function") return;
        const destino = new URL(enlace.href);
        if (destino.origin !== location.origin || destino.pathname !== location.pathname) return;
        const seccionAnterior = estanciaClinica.querySelector('.amb-card-ver[aria-expanded="true"]')
            ?.closest("[data-seccion-hospitalaria]")?.dataset.seccionHospitalaria;
        evento.preventDefault();
        consultaEnCurso?.abort();
        const peticion = new AbortController();
        consultaEnCurso = peticion;
        try {
            const respuesta = await fetch(destino, { signal: peticion.signal, headers: { Accept: "text/html" } });
            if (!respuesta.ok || respuesta.redirected) throw new Error("Consulta no disponible");
            const nueva = new DOMParser().parseFromString(await respuesta.text(), "text/html").querySelector(".hosp-espacio-estancia");
            if (!nueva?.querySelector("#panel-clinico form")) throw new Error("La estancia cambió");
            for (const selector of ["#panel-consulta", ".amb-card-grid", "#panel-clinico .amb-panel-head"]) {
                estanciaClinica.querySelector(selector).replaceWith(nueva.querySelector(selector));
            }
            const accesos = nueva.querySelector(".hosp-accesos-medicos");
            if (accesos) estanciaClinica.querySelector(".hosp-accesos-medicos")?.replaceWith(accesos);
            estanciaClinica.dataset.fichaVista = nueva.dataset.fichaVista;
            for (const selector of [".amb-selector-resumen", ".amb-selector-secciones"]) {
                const detalle = estanciaClinica.querySelector(selector);
                detalle.open = detalle === selectorClinica && pantallaClinicaMovil.matches
                    ? false : nueva.querySelector(selector).open;
            }
            const consulta = formulario.elements.namedItem("consulta_estancia");
            if (consulta) consulta.value = destino.searchParams.get("consulta") || "";
            history.pushState(null, "", destino);
            const titulo = estanciaClinica.querySelector("#panel-consulta h2");
            if (titulo) {
                titulo.tabIndex = -1;
                titulo.focus({ preventScroll: true });
                titulo.closest("#panel-consulta").scrollIntoView({ block: "nearest" });
            } else if (seccionAnterior) {
                estanciaClinica.querySelector(`[data-seccion-hospitalaria="${CSS.escape(seccionAnterior)}"] .amb-card-ver`)
                    ?.focus({ preventScroll: true });
            }
        } catch (error) {
            if (error.name !== "AbortError") location.assign(destino);
        }
    });
    window.addEventListener("popstate", () => location.reload());
}

for (const examen of document.querySelectorAll("[data-ed-examen]")) {
    const texto = examen.querySelector("[data-ed-hallazgos]");
    const contador = examen.querySelector("[data-ed-examen-total]");
    const aviso = examen.querySelector("[data-ed-examen-aviso]");
    const areas = [...examen.querySelectorAll("[data-ed-area]")];
    function contar() {
        contador.textContent = areas.filter(area => area.checked).length + " / " + areas.length;
    }
    contar();
    for (const area of areas) {
        area.addEventListener("change", () => {
            contar();
            aviso.textContent = "";
            const rotulo = area.dataset.edArea;
            const lineas = texto.value.split("\n");
            const normalizar = linea => linea.trim().toLocaleUpperCase("es");
            const tieneRotulo = linea => normalizar(linea).startsWith(rotulo);
            if (area.checked) {
                if (lineas.some(tieneRotulo)) return;
                const salto = texto.value && !texto.value.endsWith("\n") ? "\n" : "";
                const nuevo = texto.value + salto + rotulo + " ";
                if (nuevo.length > texto.maxLength) {
                    aviso.textContent = "Área seleccionada. Falta espacio para añadir el renglón de hallazgos.";
                    return;
                }
                texto.value = nuevo;
                texto.scrollTop = texto.scrollHeight;
            } else {
                // Quitar únicamente el rótulo vacío. El texto clínico pertenece al profesional.
                texto.value = lineas.filter(linea => normalizar(linea) !== rotulo).join("\n");
                if (lineas.some(linea => tieneRotulo(linea) && normalizar(linea) !== rotulo)) {
                    aviso.textContent = "Se desmarcó el área. Revisa el hallazgo escrito, que se conserva en el texto.";
                }
            }
        });
    }
}

for (const formulario of document.querySelectorAll("[data-emergencia-autoguardado]")) {
    const estado = formulario.querySelector("[data-emergencia-estado]");
    const estadoExamen = formulario.querySelector("[data-ed-examen-estado]");
    function mostrarEstado(mensaje) {
        estado.textContent = mensaje;
        if (estadoExamen) estadoExamen.textContent = mensaje;
    }
    const alergias = formulario.querySelector("[data-ed-alergias]");
    const alerta = formulario.querySelector("[data-ed-alergias-alerta]");
    let cambio = 0;
    let guardado = 0;
    let guardando = false;
    let pendiente;
    let temporizador;
    let reintentos = 0;
    const presion = [...formulario.querySelectorAll("[data-emergencia-presion]")];
    function requerirParDePresion() {
        const iniciada = presion.some(campo => campo.value.trim());
        for (const campo of presion) campo.required = iniciada;
    }
    requerirParDePresion();

    if (alergias) {
        const mostrarAlergias = () => {
            const nombres = [...alergias.selectedOptions].map(opcion => opcion.text);
            alerta.textContent = nombres.length ? "Alergias registradas · " + nombres.join(" · ") : "Sin alergias registradas en el perfil hospitalario.";
            alerta.classList.toggle("amb-allergy-note", nombres.length > 0);
        };
        mostrarAlergias();
        if (window.jQuery?.fn.select2) {
            window.jQuery(alergias).select2({
                width: "100%", tags: true, maximumSelectionLength: 20,
                createTag: ({term}) => {
                    const valor = term.trim().toLocaleUpperCase("es");
                    return valor && valor.length <= 100 ? {id: valor, text: valor} : null;
                },
            }).on("change.hospAlergias", mostrarAlergias);
        }
        alergias.addEventListener("change", mostrarAlergias);
    }

    async function refrescarEstancia() {
        const actual = location.href;
        try {
            const respuesta = await fetch(actual, {cache: "no-store"});
            if (!respuesta.ok || respuesta.redirected || actual !== location.href) return;
            const nueva = new DOMParser().parseFromString(await respuesta.text(), "text/html");
            for (const selector of [".hosp-episode", ".hosp-espacio-estancia .amb-card-grid", "#panel-consulta", "[data-emergencia-nuevo]", "[data-ed-resumen-alergias]"]) {
                const contenido = nueva.querySelector(selector);
                if (contenido) document.querySelector(selector)?.replaceWith(contenido);
            }
        } catch {
            // El registro ya se guardó. La próxima consulta recuperará el resumen.
        }
    }

    async function guardar() {
        if (guardando || cambio === guardado) return;
        if (!pendiente) {
            const invalido = [...formulario.elements].some(campo => campo.willValidate && !campo.validity.valid);
            if (invalido) {
                mostrarEstado("Cambios pendientes. Completa los campos para guardar.");
                return;
            }
            const datos = new FormData(formulario);
            for (const [control, campo] of [
                ["hosp_alergia", "hosp_lista_alergias"],
                ["hosp_cie_presuntivo", "hosp_cie_presuntivo_lista"],
                ["hosp_cie_definitivo", "hosp_cie_definitivo_lista"],
            ]) {
                if (!formulario.elements.namedItem(control)) continue;
                datos.set(campo, JSON.stringify(datos.getAll(control)));
                datos.delete(control);
            }
            datos.set("autoguardado", "1");
            pendiente = {datos: new URLSearchParams(datos), revision: cambio};
        }
        guardando = true;
        mostrarEstado("Guardando…");
        const revisionEnviada = pendiente.revision;
        let transitorio = false;
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: {Accept: "application/json"},
                body: pendiente.datos,
                redirect: "error",
                signal: AbortSignal.timeout(15000),
            });
            const resultado = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok || !resultado.registro) {
                transitorio = respuesta.status >= 500;
                if (!transitorio) pendiente = undefined;
                mostrarEstado(resultado.message || "Guardado pendiente. Revisa la conexión o la sesión.");
                return;
            }
            formulario.elements.namedItem("anterior").value = resultado.registro;
            if (resultado.revision_alergias != null) {
                formulario.elements.namedItem("revision_alergias").value = resultado.revision_alergias;
            }
            guardado = pendiente.revision;
            pendiente = undefined;
            reintentos = 0;
            mostrarEstado("Guardado automáticamente.");
            const url = new URL(location.href);
            if (url.searchParams.has("nuevo_registro")) {
                url.searchParams.delete("nuevo_registro");
                history.replaceState(null, "", url);
            }
            void refrescarEstancia();
        } catch {
            transitorio = true;
            mostrarEstado("Guardado pendiente. Revisa la conexión.");
        } finally {
            guardando = false;
            if (transitorio && reintentos < 3) {
                clearTimeout(temporizador);
                temporizador = setTimeout(guardar, 1500 * 2 ** reintentos++);
            } else if (!transitorio && cambio !== revisionEnviada) void guardar();
        }
    }

    function programar() {
        requerirParDePresion();
        cambio += 1;
        reintentos = 0;
        mostrarEstado("Cambios pendientes.");
        clearTimeout(temporizador);
        temporizador = setTimeout(guardar, 850);
    }
    for (const evento of ["input", "change"]) {
        formulario.addEventListener(evento, ({target}) => { if (target.name) programar(); });
    }
    if (window.jQuery) {
        window.jQuery(formulario.querySelectorAll("select")).on("select2:select select2:unselect select2:clear", programar);
    }
    formulario.addEventListener("submit", (evento) => evento.preventDefault());
    window.addEventListener("online", () => { reintentos = 0; void guardar(); });
    window.addEventListener("beforeunload", (evento) => {
        if (guardando || cambio !== guardado) {
            evento.preventDefault();
            evento.returnValue = "";
        }
    });
}

for (const bloque of document.querySelectorAll("[data-ed-antecedente]")) {
    const dialogo = bloque.querySelector("dialog");
    if (!dialogo) continue;
    const texto = bloque.querySelector("[data-ed-texto]");
    const filtro = dialogo.querySelector("[data-ed-filtrar]");
    const opciones = [...dialogo.querySelectorAll("[data-ed-opcion]")].map(nodo => ({
        nodo, casilla: nodo.querySelector("input[type='checkbox']"), detalle: nodo.querySelector("[data-ed-detalle]"),
    }));
    const normalizar = valor => valor.normalize("NFD").replace(/\p{Mark}/gu, "").trim().toLocaleUpperCase("es");
    const buscarLinea = (linea, opcion) => {
        const nombre = normalizar(opcion.casilla.value);
        const candidata = normalizar(linea);
        return candidata === nombre || candidata.startsWith(nombre + ":");
    };
    function mostrarDetalle(opcion) {
        if (!opcion.detalle) return;
        opcion.detalle.hidden = !opcion.casilla.checked;
        opcion.detalle.querySelector("input").disabled = !opcion.casilla.checked;
    }
    function filtrar() {
        const consulta = normalizar(filtro.value);
        for (const opcion of opciones) opcion.nodo.hidden = !normalizar(opcion.casilla.value).includes(consulta);
        for (const grupo of dialogo.querySelectorAll("[data-ed-grupo]")) grupo.hidden = !grupo.querySelector("[data-ed-opcion]:not([hidden])");
    }
    for (const opcion of opciones) opcion.casilla.addEventListener("change", () => mostrarDetalle(opcion));
    filtro.addEventListener("input", filtrar);
    bloque.querySelector("[data-ed-catalogo]").addEventListener("click", () => {
        const lineas = texto.value.split("\n");
        for (const opcion of opciones) {
            const encontrada = lineas.find(linea => buscarLinea(linea, opcion));
            opcion.casilla.checked = encontrada !== undefined;
            if (opcion.detalle) {
                const separador = encontrada?.indexOf(":") ?? -1;
                opcion.detalle.querySelector("input").value = separador >= 0 ? encontrada.slice(separador + 1).trim() : "";
            }
            mostrarDetalle(opcion);
        }
        filtro.value = "";
        filtrar();
        dialogo.showModal();
        filtro.focus();
    });
    for (const cerrar of dialogo.querySelectorAll("[data-ed-cerrar]")) {
        cerrar.addEventListener("click", () => dialogo.close());
    }
    dialogo.querySelector("[data-ed-limpiar]")?.addEventListener("click", () => {
        for (const opcion of opciones) {
            opcion.casilla.checked = false;
            if (opcion.detalle) opcion.detalle.querySelector("input").value = "";
            mostrarDetalle(opcion);
        }
        filtro.value = "";
        filtrar();
        filtro.focus();
    });
    dialogo.addEventListener("keydown", evento => {
        if (evento.key === "Enter" && evento.target.matches("input")) evento.preventDefault();
    });
    dialogo.querySelector("[data-ed-aplicar]").addEventListener("click", () => {
        const lineas = texto.value.split("\n").map(l => l.trim()).filter(l => l && !opciones.some(o => buscarLinea(l,o)));
        for (const opcion of opciones.filter(o => o.casilla.checked)) {
            const campo = opcion.detalle?.querySelector("input");
            const detalle = campo?.value.trim();
            if (campo?.hasAttribute("data-ed-exigido") && !detalle) {
                filtro.value = "";
                filtrar();
                campo.setCustomValidity("Completa el detalle solicitado.");
                campo.reportValidity();
                campo.setCustomValidity("");
                return;
            }
            lineas.push(opcion.casilla.value + (detalle ? ": " + detalle : ""));
        }
        const valor = lineas.join("\n").toLocaleUpperCase("es");
        if (valor.length > texto.maxLength) {
            void avisoClinico("warning", "Antecedentes", "Reduce el texto antes de aplicar la selección.");
            return;
        }
        texto.value = valor;
        texto.dispatchEvent(new Event("input", {bubbles:true}));
        dialogo.close();
    });
}

for (const grupo of document.querySelectorAll("[data-hosp-glasgow]")) {
    const componentes = [...grupo.querySelectorAll("select")];
    const salida = grupo.querySelector("[data-hosp-glasgow-total]");
    const detalle = grupo.querySelector("[data-hosp-glasgow-componentes]");
    const rangos = [...grupo.querySelectorAll("[data-rango-desde]")];
    const actualizar = () => {
        const valores = componentes.map((select) => select.value);
        detalle.textContent = valores.map((valor, i) => `${"EVM"[i]} ${valor || "—"}`).join(" · ");
        const noValorable = valores.includes("NV");
        const total = valores.length === 3 && valores.every((valor) => /^[1-6]$/.test(valor))
            ? valores.reduce((suma, valor) => suma + Number(valor), 0)
            : null;
        salida.textContent = total === null ? (noValorable ? "Sin total · No valorable" : "Sin total") : `${total}/15`;
        delete salida.dataset.nivel;
        for (const rango of rangos) {
            const activo = total !== null && total >= Number(rango.dataset.rangoDesde) && total <= Number(rango.dataset.rangoHasta);
            rango.classList.toggle("hosp-rango-activo", activo);
            if (activo) salida.dataset.nivel = rango.dataset.nivel;
        }
    };
    grupo.addEventListener("change", actualizar);
    if (window.jQuery) window.jQuery(componentes).on("change.hospGlasgow", actualizar);
    actualizar();
}

function claveNota() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const partes = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0"));
    for (const indice of [10, 8, 6, 4]) partes.splice(indice, 0, "-");
    return partes.join("");
}

const turnoNuevo = document.querySelector("[data-nuevo-turno]");
if (turnoNuevo) {
    const elementos = turnoNuevo.elements;
    const tipo = elementos.namedItem("tipo_documento");
    const documento = elementos.namedItem("amb_documento");
    const nombres = elementos.namedItem("amb_nombre");
    const editar = elementos.namedItem("editar_persona");
    const boton = turnoNuevo.querySelector('button[type="submit"]');
    const buscar = turnoNuevo.querySelector("[data-buscar-persona]");
    const resultado = turnoNuevo.querySelector("[data-estado-busqueda]");
    const estado = turnoNuevo.querySelector("[data-form-estado]");
    const campos = Array.from(turnoNuevo.querySelectorAll("[data-persona]"));
    let personaEncontrada = false;
    let datosEncontrados;
    let consultada;
    let solicitud;
    let guardando = false;
    let actualizarCatalogos = false;
    let refrescando = false;

    const identificacion = () => documento.value.trim().toUpperCase();
    const documentoValido = () => (tipo.value === "1" ? /^\d{10}$/ : /^[A-Z0-9-]{3,30}$/).test(identificacion());
    function bloquearDatos() {
        for (const campo of campos) campo.disabled = personaEncontrada && !editar.checked;
        nombres.required = !personaEncontrada || editar.checked;
        turnoNuevo.querySelector("#amb-editar-persona-ayuda").hidden = !editar.checked;
    }
    function reiniciarConsulta() {
        solicitud?.abort();
        buscar.disabled = false;
        if (personaEncontrada) {
            for (const campo of campos) campo.value = "";
        }
        personaEncontrada = false;
        datosEncontrados = undefined;
        consultada = undefined;
        editar.checked = false;
        editar.disabled = true;
        nombres.required = false;
        turnoNuevo.querySelector("[data-editar-persona-control]").hidden = true;
        turnoNuevo.querySelector("[data-persona-ciudad]").hidden = true;
        for (const campo of campos) campo.disabled = false;
        turnoNuevo.querySelector("#amb-editar-persona-ayuda").hidden = true;
        resultado.textContent = "";
    }
    async function identificar(explicita) {
        if (!documentoValido()) {
            if (explicita) {
                resultado.textContent = "Revisa el tipo y número de identificación.";
                documento.focus();
            }
            return;
        }
        const id = identificacion();
        const actual = tipo.value + ":" + id;
        if (actual === consultada || buscar.disabled) return;
        documento.value = id;
        solicitud = new AbortController();
        const signal = solicitud.signal;
        buscar.disabled = true;
        resultado.textContent = "Buscando identificación del paciente…";
        try {
            const respuesta = await fetch(turnoNuevo.dataset.identificar, {
                method: "POST",
                headers: {Accept: "application/json"},
                body: new URLSearchParams({tipo_documento: tipo.value, amb_documento: id}),
                signal,
            });
            if (!respuesta.ok) throw new Error();
            const {paciente} = await respuesta.json();
            if (signal.aborted) return;
            consultada = actual;
            personaEncontrada = Boolean(paciente);
            datosEncontrados = paciente;
            if (paciente) {
                for (const campo of campos) campo.value = paciente[campo.dataset.persona] ?? "";
            }
            editar.disabled = !paciente;
            turnoNuevo.querySelector("[data-editar-persona-control]").hidden = !paciente;
            turnoNuevo.querySelector("[data-persona-ciudad]").hidden = !paciente?.ciudad;
            bloquearDatos();
            resultado.textContent = paciente
                ? (paciente.origen === "pacientes" ? "Paciente registrado. Puedes agendar con sus datos." : "Persona encontrada. Puedes agendar con sus datos o habilitar la edición.")
                : "Persona nueva. Completa sus datos para guardar el turno.";
            if (explicita && !paciente) nombres.focus();
        } catch {
            if (!signal.aborted) resultado.textContent = "No se pudo consultar Personas. Usa Buscar para reintentar.";
        } finally {
            if (!signal.aborted) buscar.disabled = false;
        }
    }
    function formatoDocumento() {
        documento.inputMode = tipo.value === "1" ? "numeric" : "text";
        documento.maxLength = tipo.value === "1" ? 10 : 30;
        documento.pattern = tipo.value === "1" ? "[0-9]{10}" : "[A-Za-z0-9\\-]{3,30}";
        documento.title = tipo.value === "1" ? "Ingresa los 10 dígitos de la cédula" : "Ingresa entre 3 y 30 letras, números o guiones";
    }
    formatoDocumento();
    tipo.addEventListener("change", () => { reiniciarConsulta(); formatoDocumento(); });
    documento.addEventListener("input", () => {
        reiniciarConsulta();
        if (tipo.value === "1" && documentoValido()) void identificar(false);
    });
    documento.addEventListener("blur", () => void identificar(false));
    documento.addEventListener("keydown", (evento) => {
        if (evento.key === "Enter") { evento.preventDefault(); void identificar(true); }
    });
    buscar.addEventListener("click", () => identificar(true));
    editar.addEventListener("change", () => {
        if (!editar.checked && datosEncontrados) {
            for (const campo of campos) campo.value = datosEncontrados[campo.dataset.persona] ?? "";
        }
        bloquearDatos();
    });
    turnoNuevo.addEventListener("invalid", (evento) => {
        const campo = evento.target;
        if (campo.name !== "id_profesional" || !campo.classList.contains("select2-hidden-accessible")) return;
        evento.preventDefault();
        estado.textContent = "Selecciona un profesional.";
        if (campo.options.length > 1) window.jQuery?.(campo).select2("open");
    }, true);

    async function recargarCatalogos() {
        if (!actualizarCatalogos || refrescando || document.visibilityState === "hidden") return;
        refrescando = true;
        try {
            const respuesta = await fetch(turnoNuevo.dataset.opciones, {headers: {Accept: "application/json"}, cache: "no-store"});
            if (!respuesta.ok) return;
            const datos = await respuesta.json();
            for (const selector of document.querySelectorAll("[data-opcion-agenda]")) {
                const tipo = selector.dataset.opcionAgenda;
                const anterior = selector.selectedOptions[0];
                const vacio = selector.options[0];
                selector.replaceChildren(vacio);
                const agregar = (opciones, destino) => {
                    for (const opcion of opciones) {
                        const elemento = new Option(opcion.nombre, opcion.id ?? opcion.nombre);
                        if (opcion.especialidad) elemento.dataset.especialidad = opcion.especialidad;
                        destino.append(elemento);
                    }
                };
                if (tipo === "consultorio") {
                    for (const [esQuirofano, nombre] of [[false, "Consultorios"], [true, "Quirófanos"]]) {
                        const items = datos.consultorio.filter(item => item.es_quirofano === esQuirofano);
                        if (!items.length) continue;
                        const grupo = document.createElement("optgroup");
                        grupo.label = nombre;
                        agregar(items, grupo);
                        selector.append(grupo);
                    }
                } else {
                    agregar(datos[tipo], selector);
                }
                if (anterior && !Array.from(selector.options).some(opcion => opcion.value === anterior.value)) selector.append(anterior);
                selector.value = anterior?.value ?? "";
                window.jQuery?.(selector).trigger("change.select2");
            }
            turnoNuevo.elements.namedItem("id_profesional").dispatchEvent(new Event("change", { bubbles: true }));
            for (const enlace of turnoNuevo.querySelectorAll("[data-alta-agenda]")) {
                const tipo = enlace.dataset.altaAgenda;
                if (tipo === "profesional") continue;
                enlace.hidden = tipo === "consultorio" || tipo === "quirofano"
                    ? datos.consultorio.some(item => item.es_quirofano === (tipo === "quirofano"))
                    : datos[tipo].length > 0;
            }
            actualizarCatalogos = false;
        } catch {
            // Conserva las opciones que venían con la página y reintenta al recuperar el foco.
        } finally {
            refrescando = false;
        }
    }
    for (const enlace of turnoNuevo.querySelectorAll("[data-alta-agenda]")) {
        enlace.addEventListener("click", () => { actualizarCatalogos = true; });
    }
    window.addEventListener("focus", recargarCatalogos);
    document.addEventListener("visibilitychange", recargarCatalogos);
    turnoNuevo.addEventListener("submit", async (evento) => {
        evento.preventDefault();
        if (guardando) return;
        guardando = true;
        boton.disabled = true;
        estado.textContent = "Guardando turno…";
        elementos.namedItem("clave_reserva").value ||= claveNota();
        try {
            const respuesta = await fetch(turnoNuevo.action, {
                method: "POST",
                headers: {Accept: "application/json"},
                body: new URLSearchParams(new FormData(turnoNuevo)),
                redirect: "error",
            });
            const datos = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok || !datos.destino) throw new Error(datos.message || "No se pudo guardar el turno. Revisa los datos.");
            estado.textContent = "Turno guardado.";
            const destino = new URL(datos.destino, location.href);
            if (destino.origin !== location.origin) throw new Error("El turno se guardó. Vuelve a la agenda para verlo.");
            await avisoClinico("success", "Turno guardado", "La cita quedó registrada en la agenda.");
            guardando = false;
            if (destino.pathname === location.pathname && destino.search === location.search) {
                history.replaceState(null, "", destino);
                location.reload();
            } else {
                location.assign(destino);
            }
        } catch (error) {
            estado.textContent = error instanceof TypeError ? "No se confirmó el guardado. Reintenta con los mismos datos." : error.message;
            guardando = false;
            boton.disabled = false;
            await avisoClinico("error", "No se pudo confirmar el turno", estado.textContent);
        }
    });
}

let actualizandoFicha = 0;
async function actualizarResumen() {
    const revision = ++actualizandoFicha;
    try {
        const respuesta = await fetch(window.location.href, { cache: "no-store" });
        if (!respuesta.ok || revision !== actualizandoFicha) return;
        const nueva = new DOMParser().parseFromString(await respuesta.text(), "text/html");
        if (revision !== actualizandoFicha) return;
        for (const selector of ["[data-nota-resumen]", '[data-tarjeta-clinica="consulta"] .amb-card-resumen']) {
            const reemplazo = nueva.querySelector(selector);
            if (reemplazo) document.querySelector(selector)?.replaceWith(reemplazo);
        }
        for (const panel of ["#panel-clinico", "#panel-consulta"]) {
            const selector = `${panel} [data-historial-clinico="consulta"]`;
            const historial = document.querySelector(selector);
            const reemplazo = nueva.querySelector(selector);
            if (!historial || !reemplazo) continue;
            const abiertos = new Set(Array.from(historial.querySelectorAll("details[open]"),
                detalle => detalle.closest("[data-registro-id]")?.dataset.registroId));
            for (const detalle of reemplazo.querySelectorAll("[data-registro-id] > details")) {
                detalle.open = abiertos.has(detalle.closest("[data-registro-id]").dataset.registroId);
            }
            historial.replaceWith(reemplazo);
        }
    } catch {
        // El siguiente acceso a la ficha recuperará el resumen guardado.
    }
}

async function adjuntoClinico(archivo) {
    if (archivo.size > 1536 * 1024) throw new Error("El archivo debe pesar hasta 1,5 MB.");
    const datos = await new Promise((resolver, rechazar) => {
        const lector = new FileReader();
        lector.onload = () => resolver(lector.result);
        lector.onerror = () => rechazar(new Error("No se pudo leer el archivo seleccionado."));
        lector.readAsDataURL(archivo);
    });
    return datos.slice(datos.indexOf(",") + 1);
}

for (const formulario of document.querySelectorAll("[data-registro-clinico]")) {
    const estado = formulario.querySelector("[data-registro-estado]");
    const boton = formulario.querySelector('button[type="submit"]');
    const categoria = formulario.elements.namedItem("categoria");
    const favorito = formulario.querySelector("[data-examen-favorito]");
    const clave = formulario.elements.namedItem("clave");
    let guardando = false;

    favorito?.addEventListener("change", () => {
        const opcion = favorito.selectedOptions[0];
        if (!opcion?.value) return;
        const detalle = formulario.elements.namedItem("amb_detalle");
        const examenes = new Set([detalle.value, opcion.dataset.examen || opcion.textContent]
            .flatMap((texto) => texto.split(/\r?\n/).map((linea) => linea.trim()).filter(Boolean)));
        const agrupados = [...examenes].join("\n");
        if (agrupados.length > detalle.maxLength) {
            estado.textContent = "La orden alcanzó el límite de texto. Revisa los exámenes antes de agregar más.";
            return;
        }
        formulario.elements.namedItem("amb_titulo").value ||= opcion.textContent;
        detalle.value = agrupados;
        favorito.value = "";
        window.jQuery?.(favorito).trigger("change.select2");
        detalle.focus();
    });

    categoria?.addEventListener("change", () => {
        const opcion = categoria.selectedOptions[0];
        formulario.elements.namedItem("revision").value = opcion?.dataset.revision || "0";
        formulario.elements.namedItem("amb_detalle").value = opcion?.dataset.detalle || "";
        clave.value = "";
    });
    formulario.addEventListener("submit", async (evento) => {
        evento.preventDefault();
        if (guardando) return;
        guardando = true;
        boton.disabled = true;
        estado.textContent = "Guardando…";
        try {
            clave.value ||= claveNota();
            const datos = Object.fromEntries(new FormData(formulario));
            const archivo = datos.archivo_clinico;
            if (archivo instanceof File) {
                datos.archivo_clinico = archivo.name ? await adjuntoClinico(archivo) : null;
            }
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: { "Content-Type": "application/json", Accept: "application/json" },
                redirect: "error",
                body: JSON.stringify(datos),
            });
            const resultado = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok) throw new Error(resultado.message || "No se pudo guardar. Revisa los datos y vuelve a intentarlo.");
            estado.textContent = "Registro guardado.";
            await avisoClinico("success", "Registro guardado", "Los cambios quedaron en la ficha clínica.");
            guardando = false;
            window.location.reload();
        } catch (error) {
            estado.textContent = error instanceof TypeError
                ? "Se perdió la conexión. Reintenta para confirmar el registro." : error.message;
            guardando = false;
            boton.disabled = false;
            await avisoClinico("error", "No se pudo confirmar el registro", estado.textContent);
        }
    });
    window.addEventListener("beforeunload", (evento) => {
        if (guardando) {
            evento.preventDefault();
            evento.returnValue = "";
        }
    });
}

for (const formulario of document.querySelectorAll("[data-nota-nativa]")) {
    const clave = formulario.elements.namedItem("clave");
    const revision = formulario.elements.namedItem("revision");
    const estado = formulario.querySelector("[data-nota-estado]");
    const reintentar = formulario.querySelector("[data-nota-reintentar]");
    const nuevaEvolucion = formulario.querySelector("[data-evolucion-nueva]");
    const cie10 = formulario.elements.namedItem("amb_cie10");
    let temporizador;
    let pendiente = false;
    let guardando = false;
    let fallo = false;
    let borrador = Number(revision.value) > 0 && nuevaEvolucion !== null;
    let envioSinConfirmar;

    function actualizarBotones() {
        reintentar.hidden = !fallo;
        if (nuevaEvolucion) nuevaEvolucion.disabled = pendiente || guardando || borrador || fallo;
    }

    async function guardar() {
        if ((!pendiente && !envioSinConfirmar) || guardando) return;
        guardando = true;
        fallo = false;
        estado.textContent = "Guardando…";
        actualizarBotones();
        if (!envioSinConfirmar) {
            pendiente = false;
            clave.value ||= claveNota();
            const campos = new FormData(formulario);
            const datos = Object.fromEntries(campos);
            datos.revision = Number(revision.value);
            if (cie10) {
                datos.amb_cie10 = campos.getAll("amb_cie10");
                datos.amb_tipo_diagnostico ||= null;
            }
            envioSinConfirmar = JSON.stringify(datos);
        }
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: { "Content-Type": "application/json", Accept: "application/json" },
                redirect: "error",
                body: envioSinConfirmar,
            });
            const datos = await respuesta.json().catch(() => ({}));
            if (!respuesta.ok) {
                if (respuesta.status < 500) {
                    envioSinConfirmar = undefined;
                    pendiente = true;
                }
                throw new Error(datos.message || "No se pudo guardar. Reintenta o conserva el texto.");
            }
            revision.value = datos.revision;
            envioSinConfirmar = undefined;
            borrador = datos.incompleto;
            estado.textContent = borrador ? "Borrador guardado. Completa los campos de la nota." : "Guardado.";
            void actualizarResumen();
        } catch (error) {
            fallo = true;
            estado.textContent = error instanceof TypeError
                ? "Se perdió la conexión. Reintenta para guardar." : error.message;
        } finally {
            guardando = false;
            actualizarBotones();
            if (pendiente && !fallo) void guardar();
        }
    }

    function programarGuardado() {
        pendiente = true;
        estado.textContent = "Cambios pendientes…";
        actualizarBotones();
        clearTimeout(temporizador);
        temporizador = setTimeout(guardar, 850);
    }

    formulario.addEventListener("input", programarGuardado);
    formulario.addEventListener("change", programarGuardado);
    formulario.addEventListener("submit", (evento) => {
        evento.preventDefault();
        void guardar();
    });
    if (cie10 && window.jQuery) {
        window.jQuery(cie10).on("select2:select select2:unselect select2:clear", programarGuardado);
    }
    reintentar.addEventListener("click", guardar);
    nuevaEvolucion?.addEventListener("click", () => {
        formulario.reset();
        for (const campo of formulario.querySelectorAll("[data-nota-texto]")) campo.value = "";
        const clasificacion = formulario.elements.namedItem("amb_tipo_diagnostico");
        if (clasificacion) clasificacion.value = "";
        if (cie10) {
            for (const opcion of cie10.options) opcion.selected = false;
            window.jQuery?.(cie10).trigger("change.select2");
        }
        clave.value = "";
        revision.value = "0";
        estado.textContent = "Los cambios se guardan automáticamente.";
        formulario.querySelector("[data-nota-texto]").focus();
    });
    actualizarBotones();
    window.addEventListener("beforeunload", (evento) => {
        if (pendiente || guardando || fallo) {
            evento.preventDefault();
            evento.returnValue = "";
        }
    });
}

const ingresoHospitalario = document.querySelector("[data-hosp-ingreso]");
if (ingresoHospitalario) {
    const campos = ingresoHospitalario.elements;
    const unidad = campos.namedItem("unidad");
    const cama = campos.namedItem("id_cama");
    const opcionesCama = [...cama.options].slice(1);
    const tipo = campos.namedItem("tipo_documento");
    const documento = campos.namedItem("hosp_documento");
    const botones = ingresoHospitalario.querySelector("[data-hosp-identificar]");
    const aviso = ingresoHospitalario.querySelector("[data-hosp-resultado]");
    const datosPaciente = {
        nombre: campos.namedItem("hosp_nombre"),
        apellido: campos.namedItem("hosp_apellido"),
        nacimiento: campos.namedItem("hosp_nacimiento"),
    };
    const filiacion = [...ingresoHospitalario.querySelectorAll("[data-filiacion-campo]")];
    let pacienteConsultado = false;
    let consultaActiva;
    let ultimaIdentificacion;
    let estanciaActiva = false;

    function habilitarFiliacion(mascara) {
        for (const etiqueta of filiacion) {
            const campo = etiqueta.querySelector("input, select");
            const pendiente = (mascara & (1 << Number(etiqueta.dataset.filiacionCampo))) !== 0;
            if (campo instanceof HTMLSelectElement) campo.disabled = !pendiente;
            else campo.readOnly = !pendiente;
            if (!Object.values(datosPaciente).includes(campo)) etiqueta.hidden = !pendiente;
        }
    }

    function filtrarCamas() {
        const anterior = cama.value;
        const disponibles = opcionesCama.filter(opcion => opcion.dataset.unidad === unidad.value);
        const etiqueta = unidad.value === "emergencia" ? "Sin asignar" : "Selecciona una cama";
        cama.replaceChildren(new Option(etiqueta, ""), ...disponibles.map(opcion => new Option(opcion.text, opcion.value)));
        cama.value = disponibles.some(opcion => opcion.value === anterior) ? anterior : "";
        cama.required = Boolean(unidad.value && unidad.value !== "emergencia");
        window.jQuery?.(cama).trigger("change.select2");
    }

    function cambiarDocumento() {
        consultaActiva?.abort();
        consultaActiva = undefined;
        ultimaIdentificacion = undefined;
        estanciaActiva = false;
        botones.disabled = false;
        aviso.textContent = "";
        if (!pacienteConsultado) return;
        for (const etiqueta of filiacion) etiqueta.querySelector("input, select").value = "";
        habilitarFiliacion(255);
        pacienteConsultado = false;
    }

    unidad.addEventListener("change", filtrarCamas);
    tipo.addEventListener("change", cambiarDocumento);
    documento.addEventListener("input", cambiarDocumento);
    filtrarCamas();

    async function identificar(explicita) {
        const numero = documento.value.trim().toUpperCase();
        if (!numero) return;
        const valido = tipo.value === "1" ? /^\d{10}$/.test(numero) : /^[A-Z0-9][A-Z0-9-]{2,29}$/.test(numero);
        if (!valido) {
            aviso.textContent = tipo.value === "1" ? "Ingresa los 10 dígitos de la cédula." : "Ingresa un pasaporte válido.";
            return;
        }
        const clave = `${tipo.value}:${numero}`;
        if (clave === ultimaIdentificacion || consultaActiva) return;
        documento.value = numero;
        const identificacion = {tipo_documento: tipo.value, hosp_documento: numero};
        const controlador = new AbortController();
        consultaActiva = controlador;
        botones.disabled = true;
        aviso.textContent = "Buscando paciente…";
        try {
            const respuesta = await fetch("/hospital/recepcion/identificar", {
                method: "POST",
                headers: {"Content-Type": "application/json", Accept: "application/json"},
                cache: "no-store",
                signal: controlador.signal,
                body: JSON.stringify(identificacion),
            });
            const datos = await respuesta.json();
            if (controlador.signal.aborted || documento.value.trim() !== identificacion.hosp_documento || tipo.value !== identificacion.tipo_documento) return;
            if (!respuesta.ok) {
                aviso.textContent = datos.message || "Revisa la identificación y vuelve a buscar.";
                return;
            }
            ultimaIdentificacion = clave;
            if (!datos.persona) {
                aviso.textContent = "Paciente nuevo. Completa sus datos para registrar el ingreso.";
                if (explicita) datosPaciente.nombre.focus();
                return;
            }
            for (const [clave, campo] of Object.entries(datosPaciente)) campo.value = datos.persona[clave] ?? "";
            pacienteConsultado = true;
            habilitarFiliacion(datos.persona.mascara ?? 255);
            if (datos.persona.estancia_activa) {
                estanciaActiva = true;
                aviso.textContent = "El paciente ya tiene una estancia abierta. ";
                const enlace = document.createElement("a");
                enlace.href = `/hospital/estancias/${datos.persona.estancia_activa}`;
                enlace.textContent = "Abrir estancia";
                aviso.append(enlace);
                return;
            }
            const primero = filiacion.map((etiqueta) => etiqueta.querySelector("input, select"))
                .find((campo) => !campo.disabled && !campo.readOnly && !campo.closest("label").hidden);
            const origen = datos.persona.origen === "pacientes" ? "Paciente registrado." : "Persona encontrada.";
            aviso.textContent = primero ? `${origen} Completa sus datos pendientes cuando estén disponibles.`
                : `${origen} Continúa con los datos del ingreso.`;
            if (explicita) (primero || unidad).focus();
        } catch {
            if (!controlador.signal.aborted) aviso.textContent = "No se pudo consultar al paciente. Vuelve a intentarlo.";
        } finally {
            if (consultaActiva === controlador) {
                consultaActiva = undefined;
                botones.disabled = false;
            }
        }
    }
    botones.addEventListener("click", () => void identificar(true));
    documento.addEventListener("blur", () => void identificar(false));
    documento.addEventListener("keydown", (evento) => {
        if (evento.key === "Enter") { evento.preventDefault(); void identificar(true); }
    });
    ingresoHospitalario.addEventListener("submit", (evento) => {
        if (consultaActiva || estanciaActiva) evento.preventDefault();
    });
}

document.addEventListener("submit", async (evento) => {
    const formulario = evento.target;
    if (!formulario.matches?.("[data-filiacion-guardar]")) return;
    evento.preventDefault();
    const panel = formulario.closest("[data-filiacion-caso]");
    const editor = panel.querySelector("[data-filiacion-editor]");
    const mensaje = panel.querySelector("[data-filiacion-mensaje]");
    const boton = formulario.querySelector("button[type=submit]");
    if (boton.disabled) return;
    const datos = new URLSearchParams(new FormData(formulario));
    if (![...datos.values()].some((valor) => valor.trim())) {
        mensaje.hidden = false;
        mensaje.textContent = "Ingresa al menos un dato para guardar.";
        return;
    }
    boton.disabled = true;
    mensaje.hidden = false;
    mensaje.textContent = "Guardando datos personales…";
    try {
        const respuesta = await fetch(formulario.action, {
            method: "POST", headers: {Accept: "application/json"}, body: datos, cache: "no-store",
        });
        const resultado = await respuesta.json().catch(() => ({}));
        if (!respuesta.ok || !Number.isInteger(resultado.mascara) || !Array.isArray(resultado.faltantes)) {
            mensaje.textContent = resultado.message || "No se pudieron guardar los datos personales.";
            return;
        }
        formulario.reset();
        const aviso = panel.querySelector(".amb-filiacion-estado");
        const completa = resultado.mascara === 0;
        aviso.classList.toggle("amb-filiacion-estado--completa", completa);
        const titulo = completa ? "Datos personales completos" : "Datos personales incompletos";
        aviso.setAttribute("aria-label", titulo);
        aviso.querySelector("strong").textContent = titulo;
        aviso.querySelector("p").textContent = completa ? "" : "Pendiente de registrar o revisar: " + resultado.faltantes.join(", ") + ".";
        if (completa) aviso.querySelector("svg")?.remove();
        for (const etiqueta of formulario.querySelectorAll("[data-filiacion-campo]")) {
            etiqueta.hidden = (resultado.mascara & (1 << Number(etiqueta.dataset.filiacionCampo))) === 0;
            etiqueta.querySelector("input, select").disabled = etiqueta.hidden;
        }
        if ((resultado.mascara & ~1) === 0) {
            editor.hidden = true;
            mensaje.tabIndex = -1;
            mensaje.focus();
        }
        mensaje.textContent = resultado.message;
    } catch {
        mensaje.textContent = "No se pudo completar el guardado. Revisa la conexión e inténtalo de nuevo.";
    } finally {
        boton.disabled = false;
    }
});

for (const pauta of document.querySelectorAll("[data-pauta-receta]")) {
    const form = pauta.closest("form");
    const campos = form.elements;
    const total = form.querySelector("[data-pauta-total]");

    function actualizar() {
        const personalizada = campos.namedItem("amb_frecuencia_tipo").value === "personalizada";
        for (const label of pauta.querySelectorAll("[data-pauta-personalizada], [data-pauta-horas]")) {
            const mostrar = personalizada === label.hasAttribute("data-pauta-personalizada");
            const campo = label.querySelector("input");
            label.hidden = !mostrar;
            campo.disabled = !mostrar;
            campo.required = mostrar;
        }
        const dias = campos.namedItem("amb_duracion_dias").valueAsNumber;
        const dosis = campos.namedItem("amb_dosis").valueAsNumber;
        const intervalo = campos.namedItem("amb_intervalo_horas").valueAsNumber;
        const tomas = personalizada ? campos.namedItem("amb_total_tomas").valueAsNumber : dias * 24 / intervalo;
        const valor = Math.round(dosis * 1000) * tomas / 1000;
        const unidad = campos.namedItem("amb_unidad_dosis").selectedOptions[0];
        total.textContent = Number.isInteger(tomas) && valor > 0 && valor <= 999999 && unidad?.value
            ? "Cantidad a dispensar " + new Intl.NumberFormat("es-EC", {maximumFractionDigits: 3}).format(valor) + " " + unidad.textContent
            : (dias > 0 && intervalo > 0 && !personalizada && !Number.isInteger(tomas))
                ? "El intervalo debe dar un número entero de tomas durante la duración indicada."
                : "";
    }
    pauta.addEventListener("input", actualizar);
    pauta.addEventListener("change", actualizar);
    actualizar();
}

document.querySelector("[data-imprimir-receta]")?.addEventListener("click", () => window.print());

for (const catalogo of document.querySelectorAll("[data-orden-catalogo]")) {
    const normalizar = texto => texto.normalize("NFD").replace(/\p{Diacritic}/gu, "").trim().toLowerCase();
    const buscar = catalogo.querySelector("[data-orden-buscar]");
    const agrupador = catalogo.querySelector("[data-orden-agrupador]");
    const perfil = catalogo.querySelector("[data-orden-perfil]");
    const seleccionados = catalogo.querySelector("[data-orden-solo]");
    const contador = catalogo.querySelector("[data-orden-total]");
    const vacio = catalogo.querySelector("[data-orden-vacio]");
    const grupos = Array.from(catalogo.querySelectorAll("[data-orden-grupo]"), elemento => ({
        elemento,
        nombre: normalizar(elemento.dataset.ordenGrupo),
        opciones: Array.from(elemento.querySelectorAll(".hosp-orden-items label"), fila => ({
            fila,
            control: fila.querySelector("input"),
            nombre: normalizar(fila.textContent),
        })),
    }));

    function actualizar() {
        const examen = normalizar(buscar.value);
        const grupo = normalizar(agrupador.value);
        let marcados = 0;
        let visibles = 0;
        for (const {elemento, nombre, opciones} of grupos) {
            const coincide = nombre.includes(grupo) && (!perfil?.value || perfil.value === elemento.dataset.ordenGrupo);
            let enGrupo = 0;
            for (const {fila, control, nombre} of opciones) {
                const visible = coincide && nombre.includes(examen) && (!seleccionados.checked || control.checked);
                fila.hidden = !visible;
                marcados += Number(control.checked);
                enGrupo += Number(visible);
            }
            elemento.hidden = enGrupo === 0;
            visibles += enGrupo;
        }
        contador.textContent = `${marcados} ${marcados === 1 ? "seleccionado" : "seleccionados"}`;
        vacio.textContent = seleccionados.checked && !marcados
            ? "Todavía no has seleccionado opciones."
            : "Sin coincidencias con estos filtros.";
        vacio.hidden = visibles > 0;
    }

    buscar.addEventListener("input", actualizar);
    agrupador.addEventListener("input", actualizar);
    seleccionados.addEventListener("change", () => {
        if (!seleccionados.checked) return;
        buscar.value = "";
        agrupador.value = "";
        if (perfil) perfil.value = "";
    });
    catalogo.addEventListener("change", actualizar);
    actualizar();
}

document.addEventListener("click", async evento => {
    const boton = evento.target.closest?.("[data-retirar-receta]");
    if (!boton || boton.disabled) return;
    const estado = boton.parentElement.querySelector("[data-estado-retiro]");
    boton.disabled = true;
    try {
        const confirmar = await avisoClinico("warning", "Retirar medicamento", "¿Quieres retirar este medicamento de la receta?", {
            showCancelButton: true, confirmButtonText: "Retirar", cancelButtonText: "Cancelar", focusCancel: true,
        });
        if (!confirmar.isConfirmed) return;
        const respuesta = await fetch(boton.dataset.retirarReceta, {method: "DELETE", headers: {Accept: "application/json"}});
        if (respuesta.status !== 204) {
            const resultado = await respuesta.json().catch(() => ({}));
            throw new Error(resultado.message || "No se pudo retirar el medicamento.");
        }
        await avisoClinico("success", "Medicamento retirado", "La receta quedó actualizada.");
        window.location.reload();
    } catch (error) {
        estado.textContent = error.message;
        await avisoClinico("error", "No se pudo retirar el medicamento", estado.textContent);
    } finally {
        boton.disabled = false;
    }
});

for (const formulario of document.querySelectorAll("[data-cirugia-agenda]")) {
    const boton = formulario.querySelector("[data-cirugia-disponibilidad]");
    const resultados = formulario.querySelector("[data-cirugia-horas]");
    boton.addEventListener("click", async () => {
        const campos = ["estancia", "quirofano", "cirujano", "anestesia", "inicio", "preparacion", "duracion", "limpieza"];
        const invalido = campos.map(nombre => formulario.elements[nombre]).find(campo => !campo.checkValidity());
        if (invalido) {
            invalido.reportValidity();
            return;
        }
        boton.disabled = true;
        resultados.textContent = "Consultando disponibilidad…";
        try {
            const respuesta = await fetch("/hospital/servicios/cirugia/disponibilidad", {
                method: "POST",
                headers: {Accept: "application/json"},
                body: new URLSearchParams(new FormData(formulario)),
                cache: "no-store",
            });
            const datos = await respuesta.json();
            if (!respuesta.ok) throw new Error(datos.message || "Revisa los datos del horario.");
            resultados.textContent = datos.bloques.length ? "Horarios disponibles: " : "No hay horarios disponibles próximos a la hora solicitada.";
            for (const bloque of datos.bloques) {
                const opcion = document.createElement("button");
                opcion.type = "button";
                opcion.className = "amb-btn";
                opcion.textContent = bloque.etiqueta;
                opcion.addEventListener("click", () => {
                    formulario.elements.inicio.value = bloque.hora;
                    resultados.textContent = "Horario seleccionado: " + bloque.etiqueta;
                });
                resultados.append(opcion);
            }
        } catch (error) {
            resultados.textContent = error.message;
        } finally {
            boton.disabled = false;
        }
    });
}

for (const panel of document.querySelectorAll("[data-hosp-orden]")) {
    const editar = panel.querySelector("[data-hosp-orden-editar]");
    if (!editar) continue;
    const lista = panel.querySelector("[data-hosp-orden-lista]");
    const estado = panel.querySelector("[data-hosp-orden-estado]");
    const areas = () => [...lista.querySelectorAll("[data-hosp-area]")];
    let guardado = areas();
    let activo = false;
    function actualizar() {
        areas().forEach((area, indice, elementos) => {
            area.querySelector("[data-hosp-orden-controles]").hidden = !activo;
            area.querySelector('[data-hosp-orden-mover="-1"]').disabled = indice === 0;
            area.querySelector('[data-hosp-orden-mover="1"]').disabled = indice === elementos.length - 1;
        });
        editar.textContent = activo ? "Guardar orden" : "Ordenar servicios";
    }
    lista.addEventListener("click", evento => {
        const boton = evento.target.closest("[data-hosp-orden-mover]");
        if (!activo || !boton) return;
        const area = boton.closest("[data-hosp-area]");
        const elementos = areas();
        const vecino = elementos[elementos.indexOf(area) + Number(boton.dataset.hospOrdenMover)];
        if (!vecino) return;
        if (Number(boton.dataset.hospOrdenMover) < 0) vecino.before(area);
        else vecino.after(area);
        actualizar();
        boton.focus();
    });
    editar.addEventListener("click", async () => {
        if (!activo) {
            estado.textContent = "Usa las flechas para mover cada servicio.";
            activo = true;
            actualizar();
            return;
        }
        editar.disabled = true;
        try {
            const respuesta = await fetch("/hospital/servicios/orden-personal", {
                method: "PUT",
                headers: {"Content-Type": "application/json", Accept: "application/json"},
                body: JSON.stringify({orden: areas().map(area => area.dataset.hospArea)})
            });
            if (respuesta.status !== 204) throw new Error("No se pudo guardar el orden.");
            guardado = areas();
            estado.textContent = "Orden guardado.";
        } catch (error) {
            lista.append(...guardado);
            estado.textContent = error.message;
        } finally {
            activo = false;
            editar.disabled = false;
            actualizar();
        }
    });
}

for (const formulario of document.querySelectorAll("[data-antecedente-categoria]")) {
    const estado = formulario.querySelector("[data-antecedente-estado]");
    const filas = () => [...formulario.querySelectorAll("[data-antecedente-item]")];
    function actualizar(fila) {
        const elegido = fila.querySelector("[data-antecedente-seleccion]").checked;
        fila.querySelector("[data-antecedente-campos]").hidden = !elegido;
        const paciente = fila.querySelector("[data-antecedente-paciente]");
        const familia = fila.querySelector("[data-antecedente-familiares]");
        if (!familia) return;
        familia.hidden = Boolean(paciente?.checked);
        const parentescos = [...familia.querySelector("[data-antecedente-parentescos]").selectedOptions].map(o => o.value);
        for (const datos of familia.querySelectorAll("[data-antecedente-familiar]")) {
            datos.hidden = !parentescos.includes(datos.dataset.antecedenteFamiliar);
        }
    }
    formulario.addEventListener("change", evento => {
        const fila = evento.target.closest("[data-antecedente-item]");
        if (fila) actualizar(fila);
    });
    formulario.querySelector("[data-antecedente-cie-agregar]")?.addEventListener("click", () => {
        const plantilla = formulario.querySelector("[data-antecedente-cie-plantilla]");
        const fila = plantilla.content.firstElementChild.cloneNode(true);
        fila.querySelector("[data-antecedente-seleccion]").checked = true;
        formulario.querySelector("[data-antecedente-cie-lista]").append(fila);
        actualizar(fila);
        fila.querySelector("[data-antecedente-codigo]").focus();
    });
    filas().forEach(actualizar);
    formulario.addEventListener("submit", async evento => {
        evento.preventDefault();
        const boton = formulario.querySelector('button[type="submit"]');
        const seleccion = [];
        for (const fila of filas()) {
            const check = fila.querySelector("[data-antecedente-seleccion]");
            if (!check.checked) continue;
            const codigo = fila.querySelector("[data-antecedente-codigo]");
            const detalle = fila.querySelector("[data-antecedente-detalle]");
            if ((codigo && !codigo.value.trim()) || (detalle.hasAttribute("data-detalle-requerido") && !detalle.value.trim())) {
                estado.textContent = "Completa el código o detalle del antecedente seleccionado.";
                (codigo && !codigo.value.trim() ? codigo : detalle).focus();
                return;
            }
            const item = codigo ? {codigo: codigo.value.trim().toUpperCase()} : {nombre: check.value};
            item.detalle = detalle.value;
            const paciente = fila.querySelector("[data-antecedente-paciente]");
            if (paciente) item.paciente = paciente.checked;
            const parentescos = fila.querySelector("[data-antecedente-parentescos]");
            if (parentescos && !paciente?.checked) {
                item.parentescos = [...parentescos.selectedOptions].map(o => o.value);
                if (!item.parentescos.length) {
                    estado.textContent = "Selecciona al menos un parentesco para cada antecedente familiar.";
                    parentescos.focus();
                    return;
                }
                item.familiares = [...fila.querySelectorAll("[data-antecedente-familiar]")].filter(f => item.parentescos.includes(f.dataset.antecedenteFamiliar)).map(f => {
                    const detalle = {parentesco: f.dataset.antecedenteFamiliar, referencia: f.querySelector("[data-familiar-referencia]").value,
                        situacion: f.querySelector("[data-familiar-situacion]").value, nota: f.querySelector("[data-familiar-nota]").value};
                    const edad = f.querySelector("[data-familiar-edad]").value;
                    if (edad !== "") detalle.edad_diagnostico = Number(edad);
                    return detalle;
                });
            }
            seleccion.push(item);
        }
        boton.disabled = true;
        estado.textContent = "Guardando antecedentes…";
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST", headers: {Accept: "application/json", "Content-Type": "application/json"},
                body: JSON.stringify({revision: formulario.elements.revision.value, clave: formulario.elements.clave.value,
                    amb_observacion: formulario.elements.amb_observacion.value, amb_seleccion: seleccion})
            });
            const datos = await respuesta.json();
            if (!respuesta.ok) throw new Error(datos.message || "No se pudo guardar el antecedente.");
            window.location.assign(datos.destino);
        } catch (error) {
            estado.textContent = error.message;
        } finally {
            boton.disabled = false;
        }
    });
}
