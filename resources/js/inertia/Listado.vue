<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { onMounted, onUnmounted, ref } from 'vue';
import Ficha from './Ficha.vue';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string; listado?: string }>();
type Control = {
    buscar(url: URL): Promise<boolean | undefined>;
    cancelar(): void;
    visitar?: (url: URL, signal: AbortSignal) => Promise<Document>;
};
const lista = document.querySelector<HTMLElement & { aitrolDirectorio?: Control }>('[data-ajax-list]');
const control = lista?.aitrolDirectorio;
const form = lista?.querySelector<HTMLFormElement>('form[data-ajax-search]');
const campo = form?.querySelector<HTMLInputElement>('[name=q]');
const desde = form?.querySelector<HTMLInputElement>('[name=desde]');
const hasta = form?.querySelector<HTMLInputElement>('[name=hasta]');
const limpiar = form?.querySelector<HTMLAnchorElement>('a[data-ajax-list-link]');
const activo = ref(false);
const cargando = ref(false);
const mensaje = ref('');
const reintento = ref<URL>();
let espera: number | undefined;
let turno = 0;
let enCurso: string | undefined;

function detener() {
    clearTimeout(espera);
    enCurso = undefined;
    control?.cancelar();
    mensaje.value = '';
    reintento.value = undefined;
}
function visitar(url: URL, signal: AbortSignal): Promise<Document> {
    clearTimeout(espera);
    const actual = ++turno;
    enCurso = url.href;
    cargando.value = true;
    mensaje.value = '';
    reintento.value = undefined;
    return new Promise((resolve, reject) => {
        let correcta = false;
        router.get(url.href, {}, {
            replace: true, preserveState: true, preserveScroll: true,
            onCancelToken: token => {
                if (signal.aborted) token.cancel();
                else signal.addEventListener('abort', () => token.cancel(), { once: true });
            },
            onSuccess: pagina => {
                if (signal.aborted || pagina.component !== 'Administracion/Listado' ||
                    pagina.props.ruta !== props.ruta || typeof pagina.props.listado !== 'string') return;
                const doc = new DOMParser().parseFromString(pagina.props.listado, 'text/html');
                if (!doc.querySelector('[data-ajax-list] > form[data-ajax-search]')) return;
                correcta = true;
                resolve(doc);
            },
            onFinish: () => {
                if (turno === actual) {
                    enCurso = undefined;
                    cargando.value = false;
                }
                if (!correcta) {
                    if (!signal.aborted && turno === actual) reintento.value = url;
                    reject(new Error('No se pudo actualizar el listado. Se conservan los resultados anteriores.'));
                }
            },
        });
    });
}
function destinoBusqueda() {
    if (!form) return;
    const url = new URL(form.action);
    for (const [clave, valor] of new FormData(form)) {
        if (typeof valor === 'string' && valor.trim()) url.searchParams.set(clave, valor.trim());
    }
    return url;
}
function enviar(evento?: Event) {
    evento?.preventDefault();
    clearTimeout(espera);
    mensaje.value = '';
    if (!form?.reportValidity()) {
        detener();
        return;
    }
    if (desde?.value && hasta?.value && desde.value > hasta.value) {
        detener();
        mensaje.value = 'La fecha inicial debe ser anterior o igual a la fecha final.';
        desde.focus();
        return;
    }
    const url = destinoBusqueda();
    if (url && url.href !== enCurso) void control?.buscar(url);
}
function escribir(evento: Event) {
    clearTimeout(espera);
    if ((evento as InputEvent).isComposing) {
        detener();
        return;
    }
    if (destinoBusqueda()?.href === enCurso) return;
    detener();
    espera = window.setTimeout(enviar, 350);
}
function cambiar(evento: Event) {
    if (evento.target !== campo && evento.target instanceof HTMLElement && evento.target.matches('select, input[type=date], input[type=number]')) enviar();
}
function restablecer() {
    for (const elemento of form?.elements ?? []) {
        if ((elemento instanceof HTMLInputElement || elemento instanceof HTMLSelectElement) &&
            ['q', 'desde', 'hasta', 'comprobante', 'destino', 'id_cuenta', 'id_extracto', 'activo', 'abierta', 'conciliado'].includes(elemento.name)) {
            elemento.value = elemento instanceof HTMLSelectElement ? elemento.options[0]?.value ?? '' : '';
            if (elemento.matches('select.select2-hidden-accessible')) {
                const ventana = window as Window & { jQuery?: (campo: Element) => { trigger(evento: string): void } };
                ventana.jQuery?.(elemento).trigger('change.select2');
            }
        }
    }
    campo?.focus();
    enviar();
}
function fallo(evento: Event) {
    if (cargando.value) evento.preventDefault();
}
const quitar = [router.on('invalid', fallo), router.on('exception', fallo)];
onMounted(() => {
    if (!control || !form || !campo || form.action !== new URL(props.ruta, location.origin).href) return;
    activo.value = true;
    control.visitar = visitar;
    if (limpiar) limpiar.hidden = true;
    campo.addEventListener('input', escribir);
    form.addEventListener('submit', enviar);
    form.addEventListener('change', cambiar);
});
onUnmounted(() => {
    quitar.forEach(salir => salir());
    if (!activo.value || !control) return;
    detener();
    delete control.visitar;
    if (limpiar) limpiar.hidden = false;
    campo?.removeEventListener('input', escribir);
    form?.removeEventListener('submit', enviar);
    form?.removeEventListener('change', cambiar);
});
</script>

<template>
    <Ficha />
    <Teleport v-if="activo && form" :to="form">
        <div class="col-auto d-flex align-items-center gap-2">
            <button type="button" class="btn btn-outline-secondary" @click="restablecer">Limpiar</button>
            <span class="small text-primary" role="status">{{ cargando ? 'Consultando…' : '' }}</span>
            <button v-if="reintento" type="button" class="btn btn-outline-danger" @click="control?.buscar(reintento)">Reintentar</button>
        </div>
        <div v-if="mensaje" role="alert" class="col-12 text-danger">{{ mensaje }}</div>
    </Teleport>
</template>
