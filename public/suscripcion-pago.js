"use strict";

(() => {
    const solicitudes = new WeakSet();
    const ultimasConsultas = new WeakMap();
    const intervaloSeguimiento = 20000;
    let avanzando = false;
    let cambiandoPlan = false;
    let dialogoTransferencia;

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

    function dialogoPago(titulo, clase) {
        const origen = document.activeElement;
        const dialogo = document.createElement("dialog");
        dialogo.className = `suscripcion-dialogo suscripcion-dialogo-secundario ${clase}`;
        dialogo.setAttribute("aria-label", titulo);
        dialogo.innerHTML = `<header class="suscripcion-dialogo-cabecera">
            <h2></h2><form method="dialog"><button type="submit" class="suscripcion-cerrar" aria-label="Cerrar">×</button></form>
            </header><div class="suscripcion-dialogo-cuerpo" data-suscripcion-contenido tabindex="-1"></div>`;
        dialogo.querySelector("h2").textContent = titulo;
        document.body.append(dialogo);
        dialogo.addEventListener("close", () => {
            dialogo.remove();
            if (origen?.isConnected) origen.focus({ preventScroll: true });
        }, { once: true });
        dialogo.showModal();
        return dialogo;
    }

    async function avisoPago(titulo, mensaje, icono = "warning") {
        if (window.aitrolAlertas) {
            await window.aitrolAlertas.presentar({ icon: icono, titleText: titulo, text: mensaje, confirmButtonText: "Entendido" });
            return;
        }
        const dialogo = dialogoPago(titulo, "");
        const cuerpo = dialogo.querySelector("[data-suscripcion-contenido]");
        const texto = document.createElement("p");
        texto.textContent = mensaje;
        const cerrar = document.createElement("button");
        cerrar.className = "btn btn-primary";
        cerrar.textContent = "Entendido";
        cerrar.addEventListener("click", () => dialogo.close());
        cuerpo.append(texto, cerrar);
        cerrar.focus();
        await new Promise((resolver) => dialogo.addEventListener("close", resolver, { once: true }));
    }

    function urlInterna(ruta) {
        const url = new URL(ruta, window.location.origin);
        if (url.origin !== window.location.origin) throw new Error("Dirección inválida");
        return url;
    }

    async function solicitarVista(ruta, body) {
        let respuesta, datos;
        try {
            respuesta = await fetch(urlInterna(ruta), {
                method: body ? "POST" : "GET",
                body,
                headers: { Accept: "application/json" },
                redirect: "error",
                cache: "no-store",
                signal: AbortSignal.timeout(55000),
            });
            datos = await respuesta.json();
        } catch {
            throw new Error("No se pudo completar la solicitud. Inténtalo de nuevo.");
        }
        if (!respuesta.ok) {
            const error = new Error(datos.message || "No se pudo completar la solicitud. Inténtalo de nuevo.");
            error.titulo = datos.titulo;
            error.conflicto = respuesta.status === 409;
            throw error;
        }
        return datos;
    }

    async function cambiarPlan(formulario, boton) {
        if (cambiandoPlan || avanzando) return;
        cambiandoPlan = true;
        const datos = new URLSearchParams(new FormData(formulario, boton));
        const botones = [...formulario.querySelectorAll("button:not([disabled])")];
        botones.forEach((accion) => { accion.disabled = true; });
        formulario.setAttribute("aria-busy", "true");
        try {
            const resultado = await solicitarVista(formulario.action, datos);
            if (!resultado.siguiente?.url) throw new Error("No se pudo actualizar el plan.");
            const destino = urlInterna(resultado.siguiente.url);
            avanzando = true;
            window.location.assign(destino);
        } catch (error) {
            await avisoPago(error.titulo || "No se pudo cambiar el plan", error.message, error.conflicto ? "warning" : "error");
            if (boton?.isConnected) boton.disabled = false;
            boton?.focus({ preventScroll: true });
        } finally {
            botones.forEach((accion) => { accion.disabled = false; });
            formulario.removeAttribute("aria-busy");
            cambiandoPlan = false;
        }
    }

    async function cargarTransferencia(dialogo, ruta, formulario, boton) {
        if (solicitudes.has(dialogo)) return;
        const cuerpo = dialogo.querySelector("[data-suscripcion-contenido]");
        const envio = formulario?.hasAttribute("data-transferencia-enviar");
        let datos;
        if (formulario) {
            datos = new FormData(formulario, boton);
            if (!envio) datos = new URLSearchParams(datos);
        }
        const cerrar = dialogo.querySelector(".suscripcion-cerrar");
        const estado = document.createElement("p");
        estado.setAttribute("role", "status");
        estado.textContent = envio ? "Enviando comprobante…" : formulario ? "Comprobando el estado del pago…" : "Cargando opciones de transferencia…";
        cuerpo.querySelector("[data-transferencia-estado]")?.remove();
        estado.setAttribute("data-transferencia-estado", "");
        cuerpo.append(estado);
        solicitudes.add(dialogo);
        cuerpo.setAttribute("aria-busy", "true");
        if (envio) cerrar.disabled = true;
        if (boton) boton.disabled = true;

        try {
            let resultado = await solicitarVista(ruta, datos);
            if (resultado.formulario) {
                const destino = urlInterna(resultado.formulario);
                if (destino.pathname !== "/registro/transferencia") throw new Error("No se pudo abrir el formulario de transferencia.");
                resultado = await solicitarVista(destino);
            }
            if (!dialogo.open) return;
            if (typeof resultado.contenido !== "string") throw new Error("No se pudo mostrar la transferencia.");
            const fragmento = new DOMParser().parseFromString(resultado.contenido, "text/html");
            cuerpo.replaceChildren(...fragmento.body.childNodes);
            if (resultado.actualizar) dialogo.dataset.actualizarPago = "true";
            dialogo.scrollTop = 0;
            cuerpo.focus({ preventScroll: true });
        } catch (error) {
            if (!dialogo.open) return;
            estado.setAttribute("role", "alert");
            estado.className = "alert alert-danger mb-0";
            estado.textContent = error.message;
            estado.tabIndex = -1;
            estado.focus();
            if (!formulario) {
                const reintentar = document.createElement("button");
                reintentar.className = "btn btn-outline-primary mt-3";
                reintentar.textContent = "Volver a intentar";
                reintentar.addEventListener("click", () => {
                    reintentar.remove();
                    void cargarTransferencia(dialogo, ruta);
                }, { once: true });
                cuerpo.append(reintentar);
            }
        } finally {
            solicitudes.delete(dialogo);
            cuerpo.removeAttribute("aria-busy");
            cerrar.disabled = false;
            if (boton) boton.disabled = false;
        }
    }

    function abrirTransferencia(ruta) {
        if (dialogoTransferencia?.open || cambiandoPlan || avanzando) return;
        const dialogo = dialogoPago("Transferencia o depósito", "suscripcion-dialogo-transferencia");
        dialogoTransferencia = dialogo;
        dialogo.addEventListener("cancel", (evento) => {
            if (dialogo.querySelector(".suscripcion-cerrar").disabled) evento.preventDefault();
        });
        dialogo.addEventListener("close", () => {
            dialogoTransferencia = null;
            if (dialogo.dataset.actualizarPago) {
                avanzando = true;
                window.location.reload();
            }
        }, { once: true });
        void cargarTransferencia(dialogo, ruta);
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
            evento.preventDefault();
            abrirTransferencia(transferencia.href);
            return;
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
        if (!bloque || avanzando || cambiandoPlan || dialogoTransferencia?.open || solicitudes.has(bloque)) return;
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
            if (dialogoTransferencia?.open || (automatica && cambiandoPlan)) return;
            if (!respuesta.ok || typeof resultado.contenido !== "string") {
                if ([401, 403, 404].includes(respuesta.status)) formulario.removeAttribute("data-payphone-seguimiento");
                if (!automatica) mostrarMensaje(bloque, resultado.message || "No se pudo consultar esta orden. Inténtalo otra vez.", true);
                return;
            }
            if (automatica && resultado.seguimiento === true && !resultado.vencido_por_revisar) return;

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
        if (!(formulario instanceof HTMLFormElement)) return;
        if (formulario.hasAttribute("data-suscripcion-cambiar-plan")) {
            evento.preventDefault();
            void cambiarPlan(formulario, evento.submitter);
            return;
        }
        if (dialogoTransferencia?.contains(formulario) && formulario.matches("[data-transferencia-comprobar], [data-transferencia-enviar]")) {
            evento.preventDefault();
            void cargarTransferencia(dialogoTransferencia, formulario.action, formulario, evento.submitter);
            return;
        }
        if (!formulario.hasAttribute("data-payphone-accion")) return;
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
