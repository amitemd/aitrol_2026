(() => {
    const formulario = document.querySelector('form[data-empresa-logo]');
    if (!formulario) return;

    const entrada = formulario.elements.logo;
    const boton = formulario.querySelector('button[type="submit"]');
    const aviso = formulario.querySelector('[role="status"]');
    const limite = 1024 * 1024;

    formulario.addEventListener('submit', async (evento) => {
        evento.preventDefault();
        const archivo = entrada.files[0];
        if (!archivo || boton.disabled) return;
        aviso.hidden = true;
        aviso.className = 'mt-3 mb-0 text-danger';
        if (archivo.size > limite) {
            aviso.textContent = 'El logo debe pesar como máximo 1 MB.';
            aviso.hidden = false;
            return;
        }

        boton.disabled = true;
        try {
            const imagen = await createImageBitmap(archivo);
            imagen.close();
            const url = await new Promise((resolver, rechazar) => {
                const lector = new FileReader();
                lector.onload = () => resolver(lector.result);
                lector.onerror = () => rechazar(lector.error);
                lector.readAsDataURL(archivo);
            });
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: { Accept: 'application/json' },
                body: archivo,
            });
            if (!respuesta.ok) {
                const resultado = await respuesta.json().catch(() => ({}));
                throw new Error(resultado.errors?.logo?.[0] || 'No se pudo guardar el logo.');
            }
            const resultado = await respuesta.json();
            const vista = document.querySelector('[data-empresa-logo-vista]');
            const logo = document.createElement('img');
            logo.src = url;
            logo.alt = vista.dataset.empresaLogoVista;
            logo.className = 'visor-factura__logo mb-3';
            vista.replaceChildren(logo);
            formulario.reset();
            aviso.className = 'mt-3 mb-0 text-success';
            aviso.textContent = resultado.message;
        } catch (error) {
            aviso.textContent = error instanceof DOMException
                ? 'El archivo no se pudo abrir como imagen.'
                : error.message;
        } finally {
            aviso.hidden = false;
            boton.disabled = false;
        }
    });
})();
