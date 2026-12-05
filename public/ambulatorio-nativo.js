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
