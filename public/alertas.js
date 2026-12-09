(() => {
    'use strict';

    const confirmados = new WeakSet();
    const pendientes = new WeakSet();

    function presentar(opciones) {
        if (!window.Swal) return dialogoLocal(opciones);
        const dialogo = [...document.querySelectorAll('dialog[open]')].at(-1);
        const oscuro = (document.body.dataset.bsTheme || document.documentElement.dataset.bsTheme) === 'dark';
        const clinica = Boolean(document.querySelector(".amb-main"));

        return window.Swal.fire({
            target: dialogo || document.body,
            theme: oscuro ? 'dark' : 'light',
            heightAuto: false,
            buttonsStyling: false,
            customClass: {
                popup: 'aitrol-alerta',
                actions: 'gap-2',
                confirmButton: clinica ? 'amb-btn amb-primary' : 'btn btn-primary',
                cancelButton: clinica ? 'amb-btn' : 'btn btn-outline-secondary',
            },
            ...opciones,
        });
    }

    function dialogoLocal(opciones) {
        const dialogo = document.createElement("dialog");
        dialogo.className = "aitrol-alerta-local";
        const formulario = document.createElement("form");
        formulario.method = "dialog";
        const titulo = document.createElement("h2");
        titulo.textContent = opciones.titleText || "Aviso";
        dialogo.setAttribute("aria-label", titulo.textContent);
        const mensaje = document.createElement("p");
        mensaje.textContent = opciones.text || "";
        const acciones = document.createElement("div");
        acciones.className = "aitrol-alerta-local-acciones";
        const aceptar = document.createElement("button");
        aceptar.className = "btn btn-primary amb-btn amb-primary";
        aceptar.value = "aceptar";
        aceptar.textContent = opciones.confirmButtonText || "Aceptar";
        if (opciones.showCancelButton) {
            const cancelar = document.createElement("button");
            cancelar.className = "btn btn-outline-secondary amb-btn";
            cancelar.value = "cancelar";
            cancelar.textContent = opciones.cancelButtonText || "Cancelar";
            cancelar.autofocus = true;
            acciones.append(cancelar);
        }
        acciones.append(aceptar);
        formulario.append(titulo, mensaje, acciones);
        dialogo.append(formulario);
        document.body.append(dialogo);
        return new Promise((resolver) => {
            dialogo.addEventListener("close", () => {
                dialogo.remove();
                resolver({isConfirmed: dialogo.returnValue === "aceptar"});
            }, {once: true});
            dialogo.showModal();
        });
    }

    window.aitrolAlertas = {presentar};

    document.addEventListener('submit', async (evento) => {
        const formulario = evento.target;
        const mensaje = formulario.dataset?.accionConfirmar || evento.submitter?.dataset.confirm;
        if (!mensaje || confirmados.has(formulario)) return;

        evento.preventDefault();
        evento.stopImmediatePropagation();
        if (pendientes.has(formulario)) return;

        pendientes.add(formulario);
        const boton = evento.submitter;
        formulario.closest('[popover]')?.hidePopover();
        try {
            const resultado = await presentar({
                    icon: 'warning',
                    titleText: formulario.dataset.confirmarTitulo || 'Confirmar acción',
                    text: mensaje,
                    showCancelButton: true,
                    confirmButtonText: formulario.dataset.confirmarBoton || 'Confirmar',
                    cancelButtonText: formulario.dataset.confirmarCancelar || 'Cancelar',
                    focusCancel: true,
                    reverseButtons: true,
                    allowOutsideClick: false,
                });

            if (resultado.isConfirmed) {
                confirmados.add(formulario);
                formulario.requestSubmit(boton || undefined);
            }
        } finally {
            confirmados.delete(formulario);
            pendientes.delete(formulario);
        }
    }, true);

    document.addEventListener('DOMContentLoaded', async () => {
        const mensajes = [...document.querySelectorAll('[data-aitrol-mensaje]')];
        if (!mensajes.length) return;

        const regreso = document.querySelector('[data-aitrol-volver-inicio]');
        if (regreso) regreso.hidden = true;
        const errores = mensajes.filter((mensaje) => mensaje.dataset.aitrolMensaje === 'error');
        const avisos = errores.length ? errores : mensajes;
        const tipo = avisos[0].dataset.aitrolMensaje;
        const titulos = {error: 'Revisa la información', warning: 'Atención', info: 'Información', success: 'Operación completada'};
        const textos = [...new Set(avisos.map((mensaje) => mensaje.textContent.trim()))];

        if (tipo === 'success') {
            document.querySelectorAll('.alert-success, .access-status, .amb-success').forEach((mensaje) => {
                if (textos.includes(mensaje.textContent.trim())) mensaje.hidden = true;
            });
        }

        await presentar({icon: tipo, titleText: titulos[tipo], text: textos.join('\n'), confirmButtonText: 'Aceptar'});

        const marco = window.frameElement;
        if (regreso && marco?.hasAttribute('data-workspace-frame')) {
            const volver = new CustomEvent('aitrol:volver-inicio', {cancelable: true, detail: marco});
            if (window.parent.dispatchEvent(volver)) window.top.location.replace(regreso.dataset.aitrolVolverInicio);
        }
    });
})();
