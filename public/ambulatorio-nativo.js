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
