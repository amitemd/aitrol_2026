(() => {
    'use strict';
    const formulario = document.querySelector('[data-liquidacion-compra]');
    if (!formulario) return;
    const contenedor = formulario.querySelector('[data-liquidacion-lineas]');
    const plantilla = formulario.querySelector('[data-liquidacion-plantilla]');
    const aviso = formulario.querySelector('[data-liquidacion-error]');
    const guardar = formulario.querySelector('button[type="submit"]');
    const moneda = new Intl.NumberFormat('es-EC', { style: 'currency', currency: 'USD' });
    let tarifas = {};
    let consulta;
    const etiquetaIva = (codigo, tasa) => codigo === '6' ? 'No objeto de IVA' : codigo === '7' ? 'Exento de IVA' : tasa + ' %';

    function alertar(mensaje) {
        aviso.textContent = mensaje;
        aviso.hidden = !mensaje;
    }

    function cargarSelector(selector) {
        const anterior = selector.value;
        selector.replaceChildren(new Option('Seleccionar', ''));
        for (const [codigo, tasa] of Object.entries(tarifas)) {
            selector.add(new Option(etiquetaIva(codigo, tasa), codigo));
        }
        selector.value = anterior;
    }

    const escalar = (control, escala) => {
        const numero = Math.round(control.valueAsNumber * escala);
        return Number.isSafeInteger(numero) && numero >= 0 ? BigInt(numero) : 0n;
    };
    const mostrar = valor => moneda.format(Number(valor) / 100);

    function actualizar() {
        let subtotal = 0n;
        let impuesto = 0n;
        for (const linea of contenedor.querySelectorAll('fieldset')) {
            const cantidad = escalar(linea.querySelector('[name="cantidad"]'), 1000);
            const precio = escalar(linea.querySelector('[name="precio"]'), 10000);
            const descuento = escalar(linea.querySelector('[name="descuento"]'), 100);
            const codigo = linea.querySelector('[name="iva_codigo"]').value;
            const bruto = (cantidad * precio + 50000n) / 100000n;
            linea.querySelector('[name="descuento"]').setCustomValidity(descuento > bruto ? 'El descuento supera el importe de la línea.' : '');
            const base = bruto >= descuento ? bruto - descuento : 0n;
            const iva = (base * BigInt(tarifas[codigo] ?? 0) + 50n) / 100n;
            linea.querySelector('[data-liquidacion-total-linea]').textContent = mostrar(base + iva);
            subtotal += base;
            impuesto += iva;
        }
        for (const [campo, valor] of Object.entries({ subtotal, iva: impuesto, total: subtotal + impuesto })) {
            formulario.querySelector('[data-liquidacion-total="' + campo + '"]').textContent = mostrar(valor);
        }
        formulario.querySelector('[data-liquidacion-agregar]').disabled = contenedor.children.length >= 100;
        contenedor.querySelectorAll('[data-liquidacion-quitar]').forEach(boton => { boton.disabled = contenedor.children.length === 1; });
    }

    async function cargarTarifas() {
        consulta?.abort();
        const actual = consulta = new AbortController();
        guardar.disabled = true;
        try {
            const parametros = new URLSearchParams({ fecha: formulario.elements.fecha.value });
            const respuesta = await fetch(formulario.action + '/opciones/tarifas?' + parametros, {
                signal: actual.signal, headers: { Accept: 'application/json' },
            });
            if (!respuesta.ok) throw new Error('No se pudieron cargar las tarifas de IVA de la fecha.');
            const datos = await respuesta.json();
            if (actual.signal.aborted) return;
            tarifas = datos;
            contenedor.querySelectorAll('[name="iva_codigo"]').forEach(cargarSelector);
            alertar('');
            guardar.disabled = false;
            actualizar();
        } catch (error) {
            if (!actual.signal.aborted) alertar(error.message);
        }
    }

    function agregarLinea() {
        contenedor.append(plantilla.content.cloneNode(true));
        cargarSelector(contenedor.lastElementChild.querySelector('[name="iva_codigo"]'));
        actualizar();
    }

    formulario.querySelector('[data-liquidacion-agregar]').addEventListener('click', agregarLinea);
    contenedor.addEventListener('click', evento => {
        const quitar = evento.target.closest('[data-liquidacion-quitar]');
        if (quitar && contenedor.children.length > 1) {
            quitar.closest('fieldset').remove();
            actualizar();
        }
    });
    contenedor.addEventListener('input', actualizar);
    contenedor.addEventListener('change', actualizar);
    formulario.elements.fecha.addEventListener('change', cargarTarifas);
    formulario.addEventListener('submit', async evento => {
        evento.preventDefault();
        if (guardar.disabled || !formulario.reportValidity()) return;
        const leer = nodo => Object.fromEntries([...nodo.querySelectorAll('[name]')].filter(campo => campo.value !== '').map(campo => [campo.name, campo.value]));
        const lineas = [...contenedor.children].map(leer);
        const datos = leer(formulario);
        for (const nombre of ['id_producto', 'descripcion', 'cantidad', 'precio', 'descuento', 'iva_codigo']) delete datos[nombre];
        datos.lineas = lineas;
        guardar.disabled = true;
        alertar('');
        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST', headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
                body: JSON.stringify(datos),
            });
            const resultado = await respuesta.json();
            if (!respuesta.ok) throw new Error(Object.values(resultado.errors ?? {}).flat().join(' ') || resultado.message || 'No se pudo registrar la liquidación.');
            const id = String(resultado.data.id);
            if (!/^[1-9]\d*$/.test(id)) throw new Error('Revisa el listado antes de volver a registrar el comprobante.');
            window.location.assign(formulario.action + '/' + id);
        } catch (error) {
            alertar(error instanceof SyntaxError ? 'No se pudo confirmar el registro. Reintenta desde este mismo formulario.' : error.message);
            aviso.scrollIntoView({ block: 'nearest' });
            guardar.disabled = false;
        }
    });
    agregarLinea();
    cargarTarifas();
})();
