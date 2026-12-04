(() => {
    const root = document.documentElement;
    if (window.frameElement?.hasAttribute('data-workspace-frame')) {
        root.setAttribute('data-workspace-embedded', '');
    }
    let preferencia;
    try {
        preferencia = localStorage.getItem('lte-theme');
    } catch {
        // La preferencia del sistema también funciona con localStorage bloqueado.
    }
    const tema = preferencia === 'light' || preferencia === 'dark'
        ? preferencia
        : (window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
    root.setAttribute('data-bs-theme', tema);
    root.setAttribute('data-lte-theme-resolved', '');
    root.style.colorScheme = tema;

    document.addEventListener('submit', event => {
        if (event.target.getAttribute('action') !== '/logout') return;
        try {
            sessionStorage.removeItem('aitrol.workspace');
        } catch {
            // La sesión se cierra incluso cuando no hay almacenamiento local.
        }
    });
})();
