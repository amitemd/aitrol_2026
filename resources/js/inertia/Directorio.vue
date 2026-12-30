<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import Ficha from './Ficha.vue';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string }>();
type Directorio = {
    activo: boolean;
    buscar(url: URL): Promise<boolean | undefined>;
    actualizar(): Promise<boolean | undefined>;
    cancelar(): void;
};
const lista = document.querySelector<HTMLElement & { aitrolDirectorio?: Directorio }>('[data-ajax-list]');
const productos = lista?.hasAttribute('data-ajax-listado-productos');
const controlador = lista?.aitrolDirectorio;
const formulario = lista?.querySelector<HTMLFormElement>('form[data-ajax-search]');
const campo = formulario?.querySelector<HTMLInputElement>('input[name="q"]');
const estado = formulario?.querySelector<HTMLSelectElement>('select[name="activo"]');
const fecha = formulario?.querySelector<HTMLInputElement>('input[name="vencimiento_hasta"]');
const limpiar = formulario?.querySelector<HTMLAnchorElement>('[data-ajax-list-link]');
const ventana = window as Window & { aitrolActualizarListado?: () => Promise<boolean> };
const anterior = ventana.aitrolActualizarListado;
const activo = ref(false);
const texto = ref(campo?.value ?? '');
const cargando = ref(false);
const fallo = ref(false);
let espera: number | undefined;
let secuencia = 0;

function detener() {
    window.clearTimeout(espera);
    espera = undefined;
    secuencia++;
    controlador?.cancelar();
    cargando.value = false;
    fallo.value = false;
}

async function buscar(evento?: Event) {
    evento?.preventDefault();
    if (!controlador || !campo || !formulario?.reportValidity()) return false;
    detener();
    const turno = secuencia;
    const url = new URL(props.ruta, location.origin);
    for (const [clave, valor] of new FormData(formulario)) {
        if (typeof valor === 'string' && valor.trim()) url.searchParams.set(clave, valor.trim());
    }
    texto.value = campo.value;
    cargando.value = true;
    const resultado = await controlador.buscar(url);
    if (secuencia === turno) {
        fallo.value = resultado === false;
        cargando.value = false;
    }
    return resultado === true;
}

function escribir(evento: Event) {
    if (!campo) return;
    detener();
    texto.value = campo.value;
    if ((evento as InputEvent).isComposing) return;
    espera = window.setTimeout(buscar, 350);
}

function restablecer() {
    if (!campo) return;
    campo.value = '';
    if (estado) estado.value = '';
    if (fecha) fecha.value = '';
    campo.focus();
    void buscar();
}

async function actualizar() {
    if (espera !== undefined || fallo.value) return buscar();
    if (cargando.value) return false;
    return await controlador?.actualizar() === true;
}

onMounted(() => {
    if (!controlador || !formulario || !campo || formulario.action !== new URL(props.ruta, location.origin).href) return;
    controlador.activo = true;
    activo.value = true;
    if (limpiar) limpiar.hidden = true;
    formulario.addEventListener('submit', buscar);
    campo.addEventListener('input', escribir);
    estado?.addEventListener('change', buscar);
    fecha?.addEventListener('change', buscar);
    ventana.aitrolActualizarListado = actualizar;
});
onUnmounted(() => {
    if (!activo.value || !controlador) return;
    detener();
    controlador.activo = false;
    if (limpiar) limpiar.hidden = false;
    formulario?.removeEventListener('submit', buscar);
    campo?.removeEventListener('input', escribir);
    estado?.removeEventListener('change', buscar);
    fecha?.removeEventListener('change', buscar);
    ventana.aitrolActualizarListado = anterior;
});
</script>

<template>
    <Ficha />
    <Teleport v-if="activo && formulario" :to="productos ? (limpiar?.parentElement ?? formulario) : formulario">
        <button v-if="productos || texto || fallo" type="button" class="btn btn-outline-secondary" @click="restablecer">Limpiar</button>
        <span class="align-self-center" role="status">
            <span v-if="cargando" class="spinner-border spinner-border-sm text-primary" aria-hidden="true"></span>
            <span v-if="cargando" class="visually-hidden">Buscando…</span>
        </span>
        <button v-if="fallo" type="submit" class="btn btn-outline-danger">Reintentar búsqueda</button>
    </Teleport>
</template>
