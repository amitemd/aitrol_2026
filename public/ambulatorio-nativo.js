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
            const respuesta = await fetch("/hospital/recepcion/camas/" + boton.dataset.hospBedDetail + "/detalle", {
                headers: { Accept: "application/json" },
                signal: AbortSignal.any([actual.signal, AbortSignal.timeout(10000)]),
            });
            if (!respuesta.ok) throw new Error("Detalle no disponible");
            const datos = await respuesta.json();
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

const dialogoCamas = tableroCamas?.querySelector("[data-hosp-bed-dialog]");
if (dialogoCamas) {
    const formulario = dialogoCamas.querySelector("form");
    const destino = formulario.elements.id_habitacion;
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
        for (const opcion of destino.options) opcion.disabled = opcion.value === origen;
        destino.value = idDestino;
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
    });
}

document.addEventListener("submit", (evento) => {
    if (evento.submitter?.hasAttribute("data-confirmar-turno")
        && !window.confirm(`¿${evento.submitter.textContent.trim()}?`)) {
        evento.preventDefault();
    }
});

const barrasClinicas = document.querySelectorAll('[data-ficha-nativa][data-ficha-vista="dividida"] [data-selector-ficha]');
for (const barra of barrasClinicas) {
    barra.addEventListener("toggle", () => {
        if (!barra.open) return;
        for (const otra of barrasClinicas) {
            if (otra !== barra) otra.open = false;
        }
    });
    barra.addEventListener("pointerenter", (evento) => {
        if (evento.pointerType === "mouse") barra.open = true;
    });
    barra.addEventListener("pointerleave", (evento) => {
        if (evento.pointerType === "mouse" && !barra.contains(document.activeElement)) barra.open = false;
    });
    barra.addEventListener("keydown", (evento) => {
        if (evento.key === "Escape" && barra.open) {
            evento.preventDefault();
            barra.open = false;
            barra.querySelector("summary").focus();
        }
    });
}

const estanciaClinica = document.querySelector(".hosp-espacio-estancia");
if (estanciaClinica) {
    let consultaEnCurso;
    estanciaClinica.addEventListener("click", async (evento) => {
        const enlace = evento.target.closest(".amb-card-ver, #panel-consulta .amb-panel-head a");
        if (!enlace || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        const formulario = estanciaClinica.querySelector("#panel-clinico form");
        if (!formulario || typeof DOMParser !== "function") return;
        const destino = new URL(enlace.href);
        if (destino.origin !== location.origin || destino.pathname !== location.pathname) return;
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
            const consulta = formulario.elements.namedItem("consulta_estancia");
            if (consulta) consulta.value = destino.searchParams.get("consulta") || "";
            history.pushState(null, "", destino);
            const barra = estanciaClinica.querySelector(".amb-selector-secciones");
            barra.open = false;
            const titulo = estanciaClinica.querySelector("#panel-consulta h2");
            if (titulo) {
                titulo.tabIndex = -1;
                titulo.focus({ preventScroll: true });
                titulo.closest("#panel-consulta").scrollIntoView({ block: "nearest" });
            } else {
                barra.querySelector("summary").focus();
            }
        } catch (error) {
            if (error.name !== "AbortError") location.assign(destino);
        }
    });
    window.addEventListener("popstate", () => location.reload());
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
        resultado.textContent = "Buscando en Personas…";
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
                ? "Persona encontrada. Puedes agendar con estos datos o habilitar la edición."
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
                    for (const opcion of opciones) destino.append(new Option(opcion.nombre, opcion.id ?? opcion.nombre));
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
            guardando = false;
            const destino = new URL(datos.destino, location.href);
            if (destino.origin !== location.origin) throw new Error("El turno se guardó. Vuelve a la agenda para verlo.");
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
    const clave = formulario.elements.namedItem("clave");
    let guardando = false;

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
            guardando = false;
            estado.textContent = "Registro guardado.";
            window.location.reload();
        } catch (error) {
            estado.textContent = error instanceof TypeError
                ? "Se perdió la conexión. Reintenta para confirmar el registro." : error.message;
            guardando = false;
            boton.disabled = false;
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
    const tipo = campos.namedItem("tipo_documento");
    const documento = campos.namedItem("hosp_documento");
    const botones = ingresoHospitalario.querySelector("[data-hosp-identificar]");
    const aviso = ingresoHospitalario.querySelector("[data-hosp-resultado]");
    const datosPaciente = {
        nombre: campos.namedItem("hosp_nombre"),
        apellido: campos.namedItem("hosp_apellido"),
        nacimiento: campos.namedItem("hosp_nacimiento"),
    };
    let pacienteConsultado = false;

    function filtrarCamas() {
        for (const opcion of cama.options) {
            if (!opcion.value) continue;
            opcion.hidden = opcion.dataset.unidad !== unidad.value;
            opcion.disabled = opcion.hidden;
            if (opcion.disabled && opcion.selected) cama.value = "";
        }
        cama.required = Boolean(unidad.value && unidad.value !== "emergencia");
        cama.options[0].textContent = unidad.value === "emergencia" ? "Sin asignar" : "Selecciona una cama";
    }

    function cambiarDocumento() {
        aviso.textContent = "";
        if (!pacienteConsultado) return;
        for (const campo of Object.values(datosPaciente)) campo.value = "";
        pacienteConsultado = false;
    }

    unidad.addEventListener("change", filtrarCamas);
    tipo.addEventListener("change", cambiarDocumento);
    documento.addEventListener("input", cambiarDocumento);
    filtrarCamas();

    botones.addEventListener("click", async () => {
        if (!documento.reportValidity()) return;
        const identificacion = {tipo_documento: tipo.value, hosp_documento: documento.value.trim()};
        botones.disabled = true;
        aviso.textContent = "Buscando paciente…";
        try {
            const respuesta = await fetch("/hospital/recepcion/identificar", {
                method: "POST",
                headers: {"Content-Type": "application/json", Accept: "application/json"},
                cache: "no-store",
                body: JSON.stringify(identificacion),
            });
            const datos = await respuesta.json();
            if (documento.value.trim() !== identificacion.hosp_documento || tipo.value !== identificacion.tipo_documento) return;
            if (!respuesta.ok) {
                aviso.textContent = datos.message || "Revisa la identificación y vuelve a buscar.";
                return;
            }
            if (!datos.persona) {
                aviso.textContent = "Paciente nuevo. Completa sus datos para registrar el ingreso.";
                datosPaciente.nombre.focus();
                return;
            }
            for (const [clave, campo] of Object.entries(datosPaciente)) campo.value = datos.persona[clave] ?? "";
            pacienteConsultado = true;
            aviso.textContent = "Paciente encontrado. Completa los datos del ingreso.";
            unidad.focus();
        } catch {
            aviso.textContent = "No se pudo consultar al paciente. Vuelve a intentarlo.";
        } finally {
            botones.disabled = false;
        }
    });
}

for (const pauta of document.querySelectorAll("[data-pauta-receta]")) {
    const form = pauta.closest("form");
    const campos = form.elements;
    const medicamento = campos.namedItem("amb_medicamento");
    const total = form.querySelector("[data-pauta-total]");
    window.jQuery?.(medicamento)?.select2?.({
        width: "100%", minimumInputLength: 2, placeholder: "Buscar medicamento",
        ajax: {
            url: "/ambulatorio/catalogos/medicamentos", delay: 250,
            data: params => ({q: params.term, page: params.page ?? 1}),
        },
    });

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

document.addEventListener("click", async evento => {
    const boton = evento.target.closest?.("[data-retirar-receta]");
    if (!boton || boton.disabled || !window.confirm("¿Retirar este medicamento de la receta?")) return;
    const estado = boton.parentElement.querySelector("[data-estado-retiro]");
    boton.disabled = true;
    try {
        const respuesta = await fetch(boton.dataset.retirarReceta, {method: "DELETE", headers: {Accept: "application/json"}});
        if (respuesta.status !== 204) {
            const resultado = await respuesta.json().catch(() => ({}));
            throw new Error(resultado.message || "No se pudo retirar el medicamento.");
        }
        window.location.reload();
    } catch (error) {
        estado.textContent = error.message;
        boton.disabled = false;
    }
});
