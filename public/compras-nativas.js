(() => {
    'use strict';

    const formulario = document.querySelector('[data-compra-nativa], [data-venta-nativa]');
    if (!formulario) return;

    const lineas = formulario.querySelector('[data-compra-lineas]');
    const plantilla = formulario.querySelector('[data-compra-plantilla]');
    const serie = formulario.querySelector('[data-compra-serie]');
    const aviso = formulario.querySelector('[data-compra-error]');
    const guardar = formulario.querySelector('button[type="submit"]');

    function prepararCampos() {
        for (const [selector, visible] of serie ? [['[data-campos-serie]', serie.checked], ['[data-campo-numero]', !serie.checked]] : []) {
            const grupo = formulario.querySelector(selector);
            grupo.hidden = !visible;
            grupo.classList.toggle('d-none', !visible);
            grupo.querySelectorAll('input').forEach(campo => { campo.disabled = !visible; });
        }
        const filas = [...lineas.children];
        for (const fila of filas) {
            const tasa = fila.querySelector('[data-compra-tasa]');
            const producto = fila.querySelector('[name="id_producto"]');
            if (serie) {
                tasa.hidden = serie.checked;
                tasa.classList.toggle('d-none', serie.checked);
                tasa.querySelector('input').disabled = serie.checked;
                producto.required = serie.checked;
            } else {
                const iva = fila.querySelector('[data-venta-iva]');
                const bodega = fila.querySelector('[data-venta-bodega]');
                iva.classList.toggle('d-none', !!producto.value);
                iva.querySelector('select').disabled = !!producto.value;
                bodega.classList.toggle('d-none', !producto.value);
                bodega.querySelector('select').disabled = !producto.value;
            }
            fila.querySelector('[data-compra-quitar]').disabled = filas.length < 2;
        }
        formulario.querySelector('[data-compra-agregar]').disabled = filas.length >= 100;
    }

    function agregarLinea() {
        lineas.append(plantilla.content.cloneNode(true));
        prepararCampos();
    }

    formulario.querySelector('[data-compra-agregar]').addEventListener('click', agregarLinea);
    serie?.addEventListener('change', prepararCampos);
    lineas.addEventListener('change', prepararCampos);
    if (!serie && window.jQuery) {
        window.jQuery(lineas).on('select2:select select2:clear', '[name="id_producto"]', prepararCampos);
    }
    lineas.addEventListener('click', evento => {
        const quitar = evento.target.closest('[data-compra-quitar]');
        if (!quitar || lineas.children.length < 2) return;
        quitar.closest('fieldset').remove();
        prepararCampos();
    });

    formulario.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (guardar.disabled) return;
        const campos = region => Object.fromEntries([...region.querySelectorAll('[name]:enabled:not([type=checkbox]), [name]:enabled:checked')]
            .map(campo => [campo.name, campo.value.trim()]).filter(([, valor]) => valor !== ''));
        const cabecera = campos(formulario);
        for (const campo of lineas.querySelectorAll('[name]')) delete cabecera[campo.name];
        const datos = { ...cabecera, lineas: [...lineas.children].map(campos) };
        aviso.hidden = true;
        guardar.disabled = true;
        let id = '';

        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                body: JSON.stringify(datos),
            });
            const resultado = await respuesta.json();
            if (!respuesta.ok) {
                throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo registrar el documento.');
            }
            id = String(resultado.data.id);
            if (!/^[1-9][0-9]*$/.test(id)) throw new Error('El servidor devolvió un identificador inválido. Revisa el listado antes de volver a guardar.');
            window.location.assign(`${formulario.action}/${id}`);
        } catch (error) {
            aviso.textContent = error instanceof Error && !(error instanceof SyntaxError)
                ? error.message : 'No se pudo confirmar el guardado. Revisa el listado antes de volver a intentar.';
            aviso.hidden = false;
            aviso.scrollIntoView({ block: 'nearest' });
            guardar.disabled = false;
        }
    });

    agregarLinea();
})();
