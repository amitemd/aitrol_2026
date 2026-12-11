(() => {
    document.querySelectorAll('[data-formulario-diseno]').forEach((formulario) => {
        if (formulario.dataset.editorInicializado) return;
        formulario.dataset.editorInicializado = 'true';

        const campos = formulario.querySelector('[data-formulario-campos]');
        const agregar = formulario.querySelector('[data-formulario-agregar]');
        const plantilla = formulario.querySelector('[data-formulario-plantilla]');
        const total = formulario.querySelector('[data-formulario-total]');
        const maximo = Number(formulario.dataset.maxCampos || 30);
        let indice = campos.childElementCount;

        function actualizarBotones() {
            const cantidad = campos.childElementCount;
            agregar.disabled = cantidad >= maximo;
            if (total) total.textContent = `${cantidad} de ${maximo} campos`;
            campos.querySelectorAll('[data-formulario-quitar]').forEach((boton) => {
                boton.disabled = cantidad <= 1;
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

    document.querySelectorAll('[data-formulario-modal]').forEach((formulario) => {
        const ventana = document.createElement('dialog');
        if (typeof ventana.showModal !== 'function') return;
        ventana.className = 'border-0 rounded-3 p-0 shadow bg-body text-body';
        ventana.setAttribute('aria-labelledby', 'formulario-modal-titulo');

        const cabecera = document.createElement('div');
        cabecera.className = 'd-flex align-items-center justify-content-between gap-3 p-3';
        const titulo = document.createElement('h2');
        titulo.className = 'h5 mb-0';
        titulo.id = 'formulario-modal-titulo';
        titulo.textContent = formulario.dataset.formularioModal;
        const cerrar = document.createElement('button');
        cerrar.type = 'button';
        cerrar.className = 'btn-close';
        cerrar.setAttribute('aria-label', 'Cerrar formulario');
        cerrar.addEventListener('click', () => ventana.close());
        cabecera.append(titulo, cerrar);

        const abrir = document.createElement('button');
        abrir.type = 'button';
        abrir.className = 'btn btn-primary';
        abrir.textContent = 'Abrir formulario';
        abrir.addEventListener('click', () => ventana.showModal());
        ventana.addEventListener('close', () => abrir.focus());
        formulario.before(abrir, ventana);
        ventana.append(cabecera, formulario);
        ventana.showModal();
    });
})();
