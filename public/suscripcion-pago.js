"use strict";

(() => {
    const solicitudes = new WeakSet();
    const ultimasConsultas = new WeakMap();
    const intervaloSeguimiento = 20000;
    let avanzando = false;

    function dimensionesVentana() {
        const { availWidth, availHeight, availLeft, availTop } = window.screen;
        if (availWidth < 800 || availHeight < 680 || window.matchMedia("(pointer: coarse)").matches) return "";
        const ancho = Math.min(880, availWidth - 32);
        const alto = Math.min(800, availHeight - 40);
        const x = Math.round(availLeft == null
            ? window.screenX + (window.outerWidth - ancho) / 2 : availLeft + (availWidth - ancho) / 2);
        const y = Math.round(availTop == null
            ? window.screenY + (window.outerHeight - alto) / 2 : availTop + (availHeight - alto) / 2);
        return `popup=yes,resizable=yes,scrollbars=yes,width=${ancho},height=${alto},left=${x},top=${y}`;
    }

    function reservarVentana() {
        let ventana;
        try {
            ventana = window.open("about:blank", "_blank", dimensionesVentana());
            if (!ventana) return null;
            ventana.opener = null;
            ventana.document.title = "PayPhone · Aitrol";
            ventana.document.body.textContent = "Abriendo el pago en PayPhone…";
            return ventana;
        } catch {
            ventana?.close();
            return null;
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
        enlace.removeAttribute("data-payphone-abrir");
        enlace.classList.toggle("btn-primary", externo);
        enlace.classList.toggle("btn-outline-primary", !externo);
        if (!destino) return;
        enlace.href = destino.url;
        enlace.textContent = destino.etiqueta;
        if (externo) {
            enlace.target = "_blank";
            enlace.rel = "noopener";
            enlace.setAttribute("data-payphone-abrir", "");
        }
    }

    document.addEventListener("click", (evento) => {
        if (evento.defaultPrevented || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        const transferencia = evento.target.closest("a[data-plan-transferencia]");
        if (transferencia) {
            const contexto = transferencia.closest("dialog, .access-card, main");
            const plan = contexto?.querySelector('input[name="plan"]:checked');
            if (plan) {
                const destino = new URL(transferencia.href);
                destino.searchParams.set("plan", plan.value);
                transferencia.href = destino.href;
            }
        }
        const enlace = evento.target.closest("a[data-payphone-abrir]");
        if (!enlace) return;
        if (!dimensionesVentana()) return;
        const ventana = reservarVentana();
        if (!ventana) return;
        try {
            ventana.location.replace(enlace.href);
            evento.preventDefault();
        } catch {
            ventana.close();
        }
    });

    async function consultar(formulario, automatica = false) {
        const bloque = formulario.closest("[data-payphone]");
        if (!bloque || avanzando || solicitudes.has(bloque)) return;
        const ahora = Date.now();
        if (automatica && ahora - (ultimasConsultas.get(bloque) ?? 0) < intervaloSeguimiento) return;

        const datos = new URLSearchParams(new FormData(formulario));
        const accion = formulario.dataset.payphoneAccion;
        const ventana = !automatica && accion !== "consultar" ? reservarVentana() : null;
        let abrioPayPhone = false;
        const botones = automatica ? [] : [...bloque.querySelectorAll("form[data-payphone-accion] button:not([disabled])")];
        solicitudes.add(bloque);
        ultimasConsultas.set(bloque, ahora);
        if (!automatica) {
            bloque.setAttribute("aria-busy", "true");
            botones.forEach((boton) => { boton.disabled = true; });
            mostrarDestino(bloque, null);
            const mensajes = {
                iniciar: "Abriendo PayPhone…",
                consultar: "Comprobando el pago…",
                reintentar: "Verificando el intento anterior…",
            };
            mostrarMensaje(bloque, mensajes[accion]);
        }
        try {
            const respuesta = await fetch(formulario.action, {
                method: "POST",
                headers: { Accept: "application/json" },
                body: datos,
                redirect: "error",
                signal: AbortSignal.timeout(accion === "reintentar" ? 80000 : 55000),
            });
            const resultado = respuesta.headers.get("content-type")?.includes("application/json")
                ? await respuesta.json() : {};
            if (!respuesta.ok || typeof resultado.contenido !== "string") {
                if ([401, 403, 404].includes(respuesta.status)) formulario.removeAttribute("data-payphone-seguimiento");
                if (!automatica) mostrarMensaje(bloque, resultado.message || "No se pudo consultar esta orden. Inténtalo otra vez.", true);
                return;
            }
            if (automatica && resultado.seguimiento === true) return;

            const contenido = bloque.querySelector("[data-payphone-contenido]");
            const fragmento = new DOMParser().parseFromString(resultado.contenido, "text/html");
            contenido.replaceChildren(...fragmento.body.childNodes);
            if (resultado.seguimiento === false) contenido.querySelector("[data-payphone-seguimiento]")?.removeAttribute("data-payphone-seguimiento");

            if (resultado.confirmado === true && resultado.siguiente && !avanzando) {
                avanzando = true;
                mostrarMensaje(bloque, resultado.mensaje);
                mostrarDestino(bloque, resultado.siguiente);
                const desdePanel = bloque.closest("#suscripcion-dialogo");
                window.location.replace(resultado.estado === "aplicado" && desdePanel ? "/" : resultado.siguiente.url);
                return;
            }

            if (resultado.enlace) {
                const preparar = contenido.querySelector('[data-payphone-accion="iniciar"]');
                if (preparar) preparar.hidden = true;
                mostrarDestino(bloque, { url: resultado.enlace, etiqueta: "Abrir PayPhone" }, true);
                if (ventana && !ventana.closed) {
                    try {
                        ventana.location.replace(resultado.enlace);
                        abrioPayPhone = true;
                    } catch {
                        // El botón sigue disponible si el navegador impide navegar la ventana.
                    }
                }
                mostrarMensaje(bloque, abrioPayPhone
                    ? "Completa el pago en la ventana de PayPhone. Aquí comprobaremos su estado."
                    : "Selecciona Abrir PayPhone para continuar con el pago.");
            } else {
                mostrarMensaje(bloque, resultado.mensaje);
                mostrarDestino(bloque, resultado.siguiente);
            }
        } catch {
            if (!automatica) mostrarMensaje(bloque, "No se pudo consultar esta orden. Inténtalo otra vez.", true);
        } finally {
            if (ventana && !abrioPayPhone) ventana.close();
            botones.forEach((boton) => { boton.disabled = false; });
            bloque.removeAttribute("aria-busy");
            solicitudes.delete(bloque);
        }
    }

    document.addEventListener("submit", (evento) => {
        const formulario = evento.target;
        if (!(formulario instanceof HTMLFormElement) || !formulario.matches("[data-payphone-accion]")) return;
        evento.preventDefault();
        void consultar(formulario);
    });

    function revisarPagos() {
        if (document.hidden || avanzando) return;
        for (const formulario of document.querySelectorAll("form[data-payphone-seguimiento]")) {
            void consultar(formulario, true);
        }
    }

    document.addEventListener("visibilitychange", revisarPagos);
    window.addEventListener("focus", revisarPagos);
    window.setInterval(revisarPagos, intervaloSeguimiento);
})();
