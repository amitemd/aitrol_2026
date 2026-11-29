(() => {
    'use strict';

    const balance = document.querySelector('[data-balance-financiero]');
    if (!balance) return;

    let ramasCerradas = [];

    window.addEventListener('beforeprint', () => {
        if (ramasCerradas.length) return;
        ramasCerradas = [...balance.querySelectorAll('.balance-rama:not([open])')];
        ramasCerradas.forEach(rama => { rama.open = true; });
    });

    window.addEventListener('afterprint', () => {
        ramasCerradas.forEach(rama => { rama.open = false; });
        ramasCerradas = [];
    });

    balance.querySelector('[data-imprimir-balance]')?.addEventListener('click', () => window.print());
})();
