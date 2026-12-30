import { createInertiaApp } from '@inertiajs/vue3';
import { createApp, h, type DefineComponent } from 'vue';

const paginas = import.meta.glob<DefineComponent>('./*.vue', {
    import: 'default',
});

let iniciado = false;
function iniciar() {
    if (iniciado) return;
    iniciado = true;
    const piloto = document.body.hasAttribute('data-aitrol-laravel');
    const destino = piloto ? document.getElementById('app')
        : document.getElementById('aitrol-directorio') ?? document.getElementById('aitrol-formularios') ?? document.getElementById('aitrol-filtros');
    const datos = destino?.dataset.page || (piloto && document.querySelector('script[data-page="app"]')?.textContent);
    if (!destino || !datos) return;
    const pagina = JSON.parse(datos);
    const respaldo = destino.id === 'aitrol-directorio' ? null : destino.parentElement?.querySelector('[data-fd-original]');
    if (!piloto && pagina.component === 'Formularios/Buscar' && !respaldo) return;
    if (pagina.component === 'Formularios/Editor' && !document.querySelector('form[data-formulario-visual]')) return;
    if (!pagina.url) pagina.url = location.pathname + location.search;
    createInertiaApp({
        id: destino.id,
        page: pagina,
        progress: false,
        resolve(nombre) {
            const componente = paginas[nombre.replace(/^(?:Formularios|Administracion)\//, './') + '.vue'];
            if (!componente) throw new Error('Página desconocida');
            return componente();
        },
        setup({ el, App, props, plugin }) {
            if (!el || respaldo?.contains(document.activeElement)) return;
            const original = respaldo?.querySelector('form[role="search"]');
            if (original instanceof HTMLFormElement) {
                const datos = new FormData(original);
                if (['q', 'tipo', 'estado'].some(campo =>
                    datos.get(campo) !== props.initialPage.props[campo])) return;
            }
            const app = createApp({ render: () => h(App, props) });
            app.use(plugin);
            app.mount(el);
            if (respaldo) {
                const selector = original ? 'form[role="search"]' : '.list-group';
                if (el.querySelector(selector)) respaldo.remove();
                else app.unmount();
            }
        },
    }).catch(() => destino.replaceChildren());
}

if (document.readyState === 'complete') iniciar();
else {
    document.addEventListener('DOMContentLoaded', iniciar, { once: true });
    window.addEventListener('load', iniciar, { once: true });
}
