document.querySelector('a[href="#nuevo-turno"]')?.addEventListener("click", () => {
    const formulario = document.getElementById("nuevo-turno");
    if (formulario instanceof HTMLDetailsElement) {
        formulario.open = true;
    }
});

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

function claveNota() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const partes = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0"));
    for (const indice of [10, 8, 6, 4]) partes.splice(indice, 0, "-");
    return partes.join("");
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
