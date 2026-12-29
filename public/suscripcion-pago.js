"use strict";

(() => {
    const solicitudes = new WeakSet();

    function abrirPestana() {
        let pestana;
        try {
            pestana = window.open("about:blank", "_blank");
            if (!pestana) return null;
            pestana.opener = null;
            pestana.document.title = "PayPhone · Aitrol";
            pestana.document.body?.append("Conectando con PayPhone…");
            return pestana;
        } catch {
            if (pestanaReservada(pestana)) pestana.close();
            return null;
        }
    }

    function pestanaReservada(pestana) {
        try {
            return pestana && !pestana.closed && pestana.location.href === "about:blank";
        } catch {
            return false;
        }
    }

    function mostrarMensaje(bloque, texto, error = false) {
        const mensaje = bloque.querySelector("[data-payphone-mensaje]");
        mensaje.textContent = texto;
        mensaje.hidden = false;
        mensaje.classList.toggle("text-danger", error);
    }

    function mostrarDestino(bloque, destino, externo = false) {
        const contenedor = bloque.querySelector("[data-payphone-destino]");
        contenedor.hidden = !destino;
        const enlace = contenedor.querySelector("a");
        enlace.removeAttribute("href");
        enlace.removeAttribute("target");
        enlace.removeAttribute("rel");
        if (!destino) return;
        enlace.href = destino.url;
        enlace.textContent = destino.etiqueta;
        if (externo) {
            enlace.target = "_blank";
            enlace.rel = "noopener";
        }
    }

    document.addEventListener("submit", async (evento) => {
        const formulario = evento.target;
        if (!(formulario instanceof HTMLFormElement) || !formulario.matches("[data-payphone-accion]")) return;
        const bloque = formulario.closest("[data-payphone]");
        if (!bloque) return;
        evento.preventDefault();
        if (solicitudes.has(bloque)) return;

        const datos = new URLSearchParams(new FormData(formulario));
        const iniciar = formulario.dataset.payphoneAccion === "iniciar";
        const pestana = iniciar ? abrirPestana() : null;
        let enlaceAbierto = false;
        const botones = [...bloque.querySelectorAll("form[data-payphone-accion] button:not([disabled])")];
        solicitudes.add(bloque);
        bloque.setAttribute("aria-busy", "true");
        botones.forEach((boton) => { boton.disabled = true; });
        mostrarDestino(bloque, null);
        mostrarMensaje(bloque, iniciar ? "Preparando el enlace de PayPhone…" : "Comprobando el pago…");
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: { Accept: "application/json" },
                body: datos,
                redirect: "error",
                signal: AbortSignal.timeout(55000),
            });
            const resultado = respuesta.headers.get("content-type")?.includes("application/json")
                ? await respuesta.json() : {};
            if (!respuesta.ok || typeof resultado.contenido !== "string") {
                mostrarMensaje(bloque, resultado.message || "No se pudo consultar esta orden. Inténtalo otra vez.", true);
                return;
            }

            const contenido = bloque.querySelector("[data-payphone-contenido]");
            const fragmento = new DOMParser().parseFromString(resultado.contenido, "text/html");
            contenido.replaceChildren(...fragmento.body.childNodes);

            if (resultado.enlace) {
                mostrarDestino(bloque, { url: resultado.enlace, etiqueta: "Abrir PayPhone" }, true);
                if (pestanaReservada(pestana)) {
                    pestana.location.replace(resultado.enlace);
                    enlaceAbierto = true;
                    mostrarMensaje(bloque, "Completa el pago en PayPhone y luego vuelve aquí para comprobarlo.");
                } else {
                    mostrarMensaje(bloque, "Usa Abrir PayPhone para continuar en otra pestaña.");
                }
            } else {
                mostrarMensaje(bloque, resultado.mensaje);
                mostrarDestino(bloque, resultado.siguiente);
            }
        } catch {
            mostrarMensaje(bloque, "No se pudo consultar esta orden. Inténtalo otra vez.", true);
        } finally {
            if (!enlaceAbierto && pestanaReservada(pestana)) pestana.close();
            botones.forEach((boton) => { boton.disabled = false; });
            bloque.removeAttribute("aria-busy");
            solicitudes.delete(bloque);
        }
    });
})();
