(() => {
    document.querySelectorAll('[data-formulario-diseno]').forEach((formulario) => {
        if (formulario.dataset.editorInicializado) return;
        formulario.dataset.editorInicializado = 'true';

        const campos = formulario.querySelector('[data-formulario-campos]');
        const agregar = formulario.querySelector('[data-formulario-agregar]');
        const plantilla = formulario.querySelector('[data-formulario-plantilla]');
        let indice = campos.childElementCount;

        function actualizarBotones() {
            agregar.disabled = campos.childElementCount >= 30;
            campos.querySelectorAll('[data-formulario-quitar]').forEach((boton) => {
                boton.disabled = campos.childElementCount <= 1;
            });
        }

        agregar.addEventListener('click', () => {
            if (agregar.disabled) return;
            const campo = plantilla.content.cloneNode(true);
            campo.querySelectorAll('[id], [for], [name]').forEach((elemento) => {
                for (const atributo of ['id', 'for', 'name']) {
                    const valor = elemento.getAttribute(atributo);
                    if (valor) elemento.setAttribute(atributo, valor.replace('__IDX__', String(indice)));
                }
            });
            campos.append(campo);
            indice++;
            actualizarBotones();
            campos.lastElementChild.querySelector('input').focus();
        });

        campos.addEventListener('click', (evento) => {
            const boton = evento.target.closest('[data-formulario-quitar]');
            if (!boton || boton.disabled) return;
            boton.closest('[data-formulario-campo]').remove();
            actualizarBotones();
            agregar.focus();
        });

        campos.addEventListener('change', (evento) => {
            if (!evento.target.matches('[data-formulario-tipo]')) return;
            const campo = evento.target.closest('[data-formulario-campo]');
            campo.querySelector('[data-formulario-opciones]').hidden = evento.target.value !== 'opciones';
        });

        actualizarBotones();
    });
})();
