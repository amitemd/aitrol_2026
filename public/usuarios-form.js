(() => {
    'use strict';

    const formulariosPreparados = new WeakSet();
    const propietarioDialogo = Symbol.for('aitrol.dialogo.propietario');

    function setup(form) {
        const propietario = form.closest('[data-ajax-dialog]')?.[propietarioDialogo];
        if (propietario && propietario !== window) return;
        const tablist = form.querySelector('.usuario-tabs');
        if (!tablist || formulariosPreparados.has(form)) return;
        formulariosPreparados.add(form);
        const tabs = [...tablist.querySelectorAll('[data-usuario-tab]')];
        const panels = [...form.querySelectorAll('[data-usuario-panel]')];

        function select(name) {
            for (const tab of tabs) {
                const active = tab.dataset.usuarioTab === name;
                tab.classList.toggle('active', active);
                tab.setAttribute('aria-selected', String(active));
                tab.tabIndex = active ? 0 : -1;
            }
            for (const panel of panels) panel.hidden = panel.dataset.usuarioPanel !== name;
        }

        tablist.addEventListener('click', (event) => {
            const tab = event.target.closest('[data-usuario-tab]');
            if (tab) select(tab.dataset.usuarioTab);
        });
        tablist.addEventListener('keydown', (event) => {
            const index = tabs.indexOf(event.target);
            const destinations = {
                ArrowLeft: (index + tabs.length - 1) % tabs.length,
                ArrowRight: (index + 1) % tabs.length,
                Home: 0,
                End: tabs.length - 1,
            };
            if (index < 0 || !Object.hasOwn(destinations, event.key)) return;
            const next = tabs[destinations[event.key]];
            event.preventDefault();
            select(next.dataset.usuarioTab);
            next.focus();
        });

        form.addEventListener('aitrol:ficha-error', (event) => select(event.target.dataset.usuarioPanel));
        form.addEventListener('invalid', (event) => {
            const panel = event.target.closest('[data-usuario-panel]');
            if (panel?.hidden && !form.querySelector('[data-usuario-panel]:not([hidden]) :invalid')) {
                select(panel.dataset.usuarioPanel);
            }
        }, true);

        const invalid = form.querySelector('.is-invalid')?.closest('[data-usuario-panel]');
        const inicial = tabs.find(tab => tab.classList.contains('active')) ?? tabs[0];
        select(invalid?.dataset.usuarioPanel ?? inicial?.dataset.usuarioTab);
        tablist.hidden = false;

        if (form.hasAttribute('data-ficha-activo')) {
            const campo = (nombre) => form.querySelector(`#af-${nombre}`);
            const subtipo = campo('id_subtipo');
            const compra = campo('id_compra');
            const vida = campo('vida_util_meses');
            const configuracion = JSON.parse(form.querySelector('[data-af-contabilidad]').dataset.afContabilidad);
            const formato = (centavos) => (centavos / 100).toFixed(2);
            const datosSeleccion = (selector) => selector?.value && window.jQuery?.(selector).data('select2')
                ? window.jQuery(selector).select2('data')[0] : null;
            function actualizarContabilidad() {
                const costo = Math.round(Number(campo('costo').value) * 100);
                const residual = Math.round(Number(campo('valor_residual').value) * 100);
                const depreciado = Math.round(Number(campo('depreciado').value) * 100);
                const meses = vida.value === '' ? datosSeleccion(subtipo)?.vida_util_meses : Number(vida.value);
                campo('metodo').value = meses === 0 ? 'No depreciable' : 'Línea recta mensual';
                campo('tasa').value = meses > 0 ? `${(1200 / meses).toFixed(2)} %` : '—';
                campo('cuota').value = meses > 0 && costo >= residual ? formato(Math.floor((costo - residual) / meses)) : '—';
                campo('libros').value = costo >= depreciado ? formato(costo - depreciado) : '—';
                const aviso = form.querySelector('[data-af-aviso]');
                if (!aviso) return;
                const vinculada = compra ? Boolean(compra.value) : campo('procedencia').value === 'Compra vinculada';
                const cuenta = configuracion.cuentas?.[vinculada ? 'compras' : 'pasivo_activo'];
                campo('cuenta-contra').value = cuenta || 'Sin configurar';
                const fecha = campo('adquisicion')?.value || campo('fecha_adquisicion')?.value;
                const vigente = configuracion.activa && configuracion.desde && fecha >= configuracion.desde;
                const disponible = vigente && cuenta && configuracion.cuentas?.activo_fijo;
                aviso.textContent = costo === 0 && campo('costo').value !== ''
                    ? 'El alta con costo cero se registra sin importe contable.'
                    : disponible ? (vinculada ? 'Al registrar se capitaliza el costo contra la cuenta de compras.' : 'Al registrar se reconoce el activo contra el pasivo configurado.')
                    : 'Revisa las reglas de contabilización automática para la fecha de adquisición antes de registrar un costo.';
                aviso.classList.toggle('text-danger', costo > 0 && !disponible);
            }
            function actualizarSubtipo() {
                const datos = datosSeleccion(subtipo);
                campo('grupo').value = datos?.grupo || 'Según el subtipo';
                campo('tipo').value = datos?.tipo || 'Según el subtipo';
                vida.placeholder = datos?.vida_util_meses ?? '';
                actualizarContabilidad();
            }
            function actualizarCompra() {
                const datos = datosSeleccion(compra);
                campo('proveedor').value = datos?.proveedor || 'Sin vincular';
                campo('fecha-factura').value = datos?.fecha || '—';
                campo('saldo-compra').value = datos?.disponible == null ? '—' : formato(datos.disponible);
                campo('procedencia').value = compra.value ? 'Compra vinculada' : 'Alta directa';
                actualizarContabilidad();
            }
            subtipo?.addEventListener('change', actualizarSubtipo);
            compra?.addEventListener('change', actualizarCompra);
            for (const nombre of ['costo', 'valor_residual', 'vida_util_meses', 'adquisicion']) {
                campo(nombre)?.addEventListener('input', actualizarContabilidad);
            }
            actualizarContabilidad();
        }

        if (form.hasAttribute('data-ficha-producto')) {
            const tipo = form.querySelector('[data-producto-tipo]');
            const stock = form.querySelector('[data-producto-stock]');
            const minimo = stock.querySelector('input');
            const actualizarStock = () => {
                const sinInventario = tipo.value !== 'producto';
                stock.hidden = sinInventario;
                minimo.disabled = sinInventario;
            };
            tipo.addEventListener('change', actualizarStock);
            actualizarStock();

            const categoria = form.querySelector('[data-producto-categoria]');
            const herencia = form.querySelector('[data-producto-herencia]');
            const manual = form.querySelector('[data-producto-manual]');
            const plantillas = JSON.parse(herencia.dataset.plantillas);
            const nombre = herencia.querySelector('[data-producto-plantilla]');
            const cuentas = herencia.querySelectorAll('[data-producto-cuenta]');
            const cuentasManuales = manual.querySelectorAll('select');

            function actualizarCuentas() {
                const plantilla = plantillas[categoria.selectedOptions[0]?.dataset.plantilla];
                herencia.hidden = !plantilla;
                manual.hidden = Boolean(plantilla);
                for (const cuenta of cuentasManuales) cuenta.disabled = Boolean(plantilla);
                if (!plantilla) return;
                nombre.textContent = plantilla.nombre;
                for (const cuenta of cuentas) {
                    cuenta.textContent = plantilla.cuentas[cuenta.dataset.productoCuenta] ?? 'Sin asignar';
                }
            }

            categoria.onchange = actualizarCuentas;
            actualizarCuentas();
        }
    }

    document.querySelectorAll('[data-usuario-form]').forEach(setup);
    function prepararFormulario(event) {
        if (event.target.matches('[data-usuario-form]')) setup(event.target);
    }

    document.addEventListener('aitrol:form-ready', prepararFormulario);
    document.querySelector('[data-ajax-dialog]')?.addEventListener('aitrol:form-ready', prepararFormulario);
})();
