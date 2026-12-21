(() => {
    document.addEventListener('click', (event) => {
        const agregar = event.target.closest('[data-fabricacion-agregar]');
        const retirar = event.target.closest('[data-fabricacion-retirar]');
        const boton = agregar || retirar;
        const formulario = boton?.closest('[data-fabricacion-receta]');
        if (!formulario) return;
        const filas = formulario.querySelector('[data-fabricacion-componentes]');
        if (agregar && filas.children.length < 50) {
            filas.append(formulario.querySelector('template').content.cloneNode(true));
        } else if (retirar && filas.children.length > 1) {
            retirar.closest('[data-fabricacion-componente]').remove();
        }
        agregar?.blur();
        formulario.querySelector('[data-fabricacion-agregar]').disabled = filas.children.length >= 50;
        filas.querySelectorAll('[data-fabricacion-retirar]').forEach((el) => {
            el.disabled = filas.children.length === 1;
        });
    });
})();
