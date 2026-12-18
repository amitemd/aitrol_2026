(() => {
    'use strict';
    const form = document.querySelector('form[data-plan-prestamo]');
    if (!form) return;
    const { cuotas, cuota_maxima: maximo, tasa } = form.elements;
    const salida = form.querySelector('output');
    const usd = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });
    const dinero = valor => usd.format(valor / 100);
    const centavos = campo => Math.round((campo.valueAsNumber || 0) * 100);
    function simular() {
        const original = Number(form.dataset.planPrestamo);
        const limite = centavos(maximo);
        const plazo = cuotas.valueAsNumber || 0;
        const pb = centavos(tasa);
        let saldo = original, interes = 0, primero = 0, ultimo = 0;
        if ((!plazo === !limite) || !cuotas.validity.valid || !maximo.validity.valid || !tasa.validity.valid || plazo > original) {
            return 'Indica solo el plazo de 1 a 60 meses o la cuota máxima mensual.';
        }
        for (let mes = 1; mes <= 60; mes++) {
            const cargo = Math.floor((saldo * pb + 60000) / 120000);
            const capital = plazo ? Math.floor(original / plazo) + Number(mes <= original % plazo)
                : Math.min(limite - cargo, saldo);
            if (capital <= 0) return 'El pago debe cubrir el interés y reducir el capital.';
            saldo -= capital;
            interes += cargo;
            ultimo = cargo + capital;
            if (mes === 1) primero = ultimo;
            if (!saldo) {
                return [mes === 1 ? '1 cuota' : mes + ' cuotas', 'Primera ' + dinero(primero),
                    'Última ' + dinero(ultimo), 'Interés ' + dinero(interes), 'Total ' + dinero(original + interes)].join(' · ');
            }
        }
        return 'Este valor requiere más de 60 meses. Revisa el acuerdo.';
    }
    const actualizar = () => { salida.textContent = simular(); };
    form.addEventListener('input', actualizar);
    actualizar();
})();
