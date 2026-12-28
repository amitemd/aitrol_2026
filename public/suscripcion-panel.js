"use strict";

const suscripcion = document.querySelector("#suscripcion-dialogo");
const abrirSuscripcion = document.querySelector("[data-suscripcion-abrir]");

if (suscripcion instanceof HTMLDialogElement && abrirSuscripcion) {
    const abrir = () => {
        if (!suscripcion.open) {
            suscripcion.showModal();
        }
    };
    if (suscripcion.open) {
        suscripcion.close();
    }
    abrir();
    abrirSuscripcion.addEventListener("click", abrir);
    suscripcion.addEventListener("close", () => {
        if (!suscripcion.open) {
            abrirSuscripcion.focus();
        }
    });
}
