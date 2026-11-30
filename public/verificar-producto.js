(() => {
    const modal = document.querySelector('[data-dialogo-verificar-producto]');
    if (!modal) return;

    const formulario = modal.querySelector('form[method="get"]');
    const selector = formulario.elements.producto;
    const resultado = modal.querySelector('[data-verificar-resultado]');
    let solicitud;

    async function consultar() {
        solicitud?.abort();
        resultado.replaceChildren();
        if (!selector.value) return;

        solicitud = new AbortController();
        const { signal } = solicitud;
        const url = new URL(formulario.action);
        url.searchParams.set('producto', selector.value);
        resultado.textContent = 'Consultando existencias…';
        try {
            const respuesta = await fetch(url, {
                signal,
                headers: { 'X-Aitrol-Fragmento': 'existencias-producto' },
                cache: 'no-store',
            });
            if (!respuesta.ok || respuesta.redirected) throw new Error();
            const contenido = new DOMParser().parseFromString(await respuesta.text(), 'text/html')
                .querySelector('[data-existencias-producto]');
            if (!contenido) throw new Error();
            if (!signal.aborted) resultado.replaceChildren(contenido);
        } catch {
            if (!signal.aborted) resultado.textContent = 'No se pudieron consultar las existencias. Vuelve a intentar.';
        }
    }

    document.addEventListener('click', (evento) => {
        const enlace = evento.target.closest('a[data-verificar-producto]');
        if (!enlace || evento.defaultPrevented || evento.button !== 0 || evento.ctrlKey || evento.metaKey || evento.shiftKey || evento.altKey) return;
        evento.preventDefault();

        const producto = enlace.dataset.verificarProducto;
        selector.replaceChildren(new Option(''));
        if (producto) selector.add(new Option(enlace.dataset.productoEtiqueta, producto, true, true));
        window.jQuery?.(selector).trigger('change.select2');
        if (!modal.open) modal.showModal();
        consultar();
    });

    formulario.addEventListener('submit', (evento) => {
        evento.preventDefault();
        consultar();
    });
    selector.addEventListener('change', consultar);
    window.addEventListener('DOMContentLoaded', () => {
        window.jQuery?.(selector).on('select2:select select2:clear', consultar);
    });
    modal.addEventListener('close', () => {
        if (!modal.open) solicitud?.abort();
    });
})();
