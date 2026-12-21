(() => {
    document.addEventListener('click', (event) => {
        const operacion = event.target.closest('[data-fabricacion-agregar-operacion], [data-fabricacion-retirar-operacion]');
        if (operacion) {
            const formulario = operacion.closest('[data-fabricacion-receta]');
            if (!formulario) return;
            const filas = formulario.querySelector('[data-fabricacion-operaciones]');
            if (operacion.matches('[data-fabricacion-agregar-operacion]') && filas.children.length < 50) {
                filas.append(formulario.querySelector('[data-fabricacion-plantilla-operacion]').content.cloneNode(true));
            } else if (operacion.matches('[data-fabricacion-retirar-operacion]')) {
                operacion.closest('[data-fabricacion-operacion]').remove();
            }
            formulario.querySelector('[data-fabricacion-agregar-operacion]').disabled = filas.children.length >= 50;
            return;
        }
        const agregar = event.target.closest('[data-fabricacion-agregar]');
        const retirar = event.target.closest('[data-fabricacion-retirar]');
        const boton = agregar || retirar;
        const formulario = boton?.closest('[data-fabricacion-receta]');
        if (!formulario) return;
        const filas = formulario.querySelector('[data-fabricacion-componentes]');
        if (agregar && filas.children.length < 50) {
            filas.append(formulario.querySelector('[data-fabricacion-plantilla-material]').content.cloneNode(true));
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
