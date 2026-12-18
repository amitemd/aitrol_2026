(() => {
    'use strict';
    const usd = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });
    const dinero = n => usd.format(n / 100);
    const centavos = campo => Math.round((campo.valueAsNumber || 0) * 100);
    const ayuda = 'Escribe los meses o la cuota mensual. El otro valor se calcula automáticamente.';

    for (const form of document.querySelectorAll('form[data-plan-prestamo]')) {
        const { cuotas: meses, cuota_maxima: cuota, tasa, calcular_por: modo } = form.elements;
        const salida = form.querySelector('output');
        const original = Number(form.dataset.planPrestamo);
        const fuente = () => modo.value === 'meses' ? meses : cuota;
        const calculado = () => modo.value === 'meses' ? cuota : meses;
        const definir = campo => {
            modo.value = campo === meses ? 'meses' : 'cuota';
        };

        function actualizar() {
            meses.setCustomValidity('');
            cuota.setCustomValidity('');
            const porMeses = modo.value === 'meses';
            const base = fuente();
            const resultado = calculado();
            const mostrar = (mensaje, error = false) => {
                salida.textContent = mensaje;
                salida.classList.toggle('alert-info', !error);
                salida.classList.toggle('alert-warning', error);
                if (error) base.setCustomValidity(mensaje);
            };
            form.querySelector('[data-auto-meses]').textContent = !porMeses && base.value ? '· Calculado' : '';
            form.querySelector('[data-auto-cuota]').textContent = porMeses && base.value ? '· Primera cuota calculada' : '';
            if (!modo.value) return mostrar(ayuda);
            resultado.value = '';
            if (!base.value) return mostrar(ayuda);
            if (!base.validity.valid || !tasa.validity.valid) return mostrar('Revisa el importe, el plazo y la tasa anual.', true);
            const plazo = porMeses ? meses.valueAsNumber : 0;
            const limite = porMeses ? 0 : centavos(cuota);
            const puntos = centavos(tasa);
            if (plazo > original) return mostrar('Cada mes debe abonar al menos un centavo al capital.', true);
            let saldo = original, intereses = 0, primero = 0;
            for (let mes = 1; mes <= 60; mes++) {
                const interes = Math.floor((saldo * puntos + 60000) / 120000);
                const capital = porMeses
                    ? Math.floor(original / plazo) + Number(mes <= original % plazo)
                    : Math.min(limite - interes, saldo);
                if (capital <= 0) return mostrar('La cuota debe cubrir el interés y reducir el capital.', true);
                saldo -= capital;
                intereses += interes;
                const pago = capital + interes;
                if (mes === 1) primero = pago;
                if (saldo === 0) {
                    resultado.value = porMeses ? (primero / 100).toFixed(2) : String(mes);
                    const valores = [mes === 1 ? '1 mes' : mes + ' meses', 'Primera cuota ' + dinero(primero)];
                    if (mes > 1) valores.push('Última cuota ' + dinero(pago));
                    valores.push('Interés total ' + dinero(intereses), 'Total a pagar ' + dinero(original + intereses));
                    if (porMeses && puntos && mes > 1) valores.push('El interés disminuye con el saldo.');
                    return mostrar(valores.join(' · '));
                }
            }
            mostrar('Con esta cuota se necesitan más de 60 meses. Aumenta el pago mensual.', true);
        }

        if (!modo.value && (meses.value || cuota.value)) definir(cuota.value ? cuota : meses);
        form.addEventListener('input', ({target}) => {
            if (target === meses || target === cuota) definir(target);
            if (target === meses || target === cuota || target === tasa) actualizar();
        });
        form.addEventListener('formdata', ({formData}) => {
            if (modo.value) formData.delete(calculado().name);
        });
        form.addEventListener('submit', evento => {
            if (!meses.value && !cuota.value) {
                evento.preventDefault();
                meses.setCustomValidity(ayuda);
                meses.reportValidity();
            }
        });
        actualizar();
    }
})();
