"use strict";

(() => {
    const pago = document.querySelector("a[data-payphone-continuar]");
    if (pago && window.top === window) {
        window.location.replace(pago.href);
    }
})();
