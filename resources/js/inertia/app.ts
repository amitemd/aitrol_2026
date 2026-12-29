import { createInertiaApp } from '@inertiajs/vue3';
import { createApp, h } from 'vue';
import Buscar from './Buscar.vue';

const id = 'aitrol-filtros';
const destino = document.getElementById(id);
const original = destino?.parentElement?.querySelector('form[role="search"]');

if (destino && original instanceof HTMLFormElement) {
    const formulario = original;
    createInertiaApp({
        id,
        progress: false,
        resolve: () => Buscar,
        setup({ el, App, props, plugin }) {
            if (!el || formulario.contains(document.activeElement)) return;
            const datos = new FormData(formulario);
            if (['q', 'tipo', 'estado'].some(campo =>
                datos.get(campo) !== props.initialPage.props[campo])) return;

            const app = createApp({ render: () => h(App, props) });
            app.use(plugin);
            app.mount(el);
            if (el.querySelector('form[role="search"]')) {
                formulario.remove();
            } else {
                app.unmount();
            }
        },
    }).catch(() => destino.replaceChildren());
}
