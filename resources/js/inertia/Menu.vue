<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { onMounted, onUnmounted, ref, watch } from 'vue';
import { guardadoAdministrativo } from './guardadoAdministrativo';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string; q: string; tabla?: string }>();
const buscador = document.querySelector<HTMLFormElement>('[data-menu-buscar]');
const campo = buscador?.querySelector<HTMLInputElement>('[name=q]');
const editor = document.querySelector<HTMLFormElement>('[data-menu-editar]');
const resultados = document.querySelector<HTMLElement>('[data-menu-resultados]');
const contenedor = document.createElement('div');
const texto = ref(props.q);
const cargando = ref(false);
const fallo = ref(false);
const { pendiente, error } = guardadoAdministrativo(editor, () => {
    location.assign(props.ruta + '?estado=actualizado');
});
let espera: number | undefined;
let cancelar: (() => void) | undefined;
let turno = 0;

function detener() {
    clearTimeout(espera);
    turno++;
    cancelar?.();
    cancelar = undefined;
    cargando.value = false;
}

function buscar(evento?: Event) {
    if (!campo || editor) return;
    evento?.preventDefault();
    detener();
    const actual = turno;
    texto.value = campo.value;
    const q = texto.value.trim();
    fallo.value = false;
    cargando.value = true;
    router.get(props.ruta, q ? { q } : {}, {
        preserveState: true, preserveScroll: true, replace: true,
        onCancelToken: token => { cancelar = () => token.cancel(); },
        onSuccess: () => {
            if (actual === turno && props.tabla === undefined) fallo.value = true;
        },
        onFinish: () => {
            if (actual !== turno) return;
            cargando.value = false;
            cancelar = undefined;
        },
    });
}

function escribir(evento: Event) {
    detener();
    texto.value = campo?.value ?? '';
    if (!(evento as InputEvent).isComposing) espera = window.setTimeout(buscar, 350);
}
function limpiar() {
    if (!campo) return;
    campo.value = '';
    campo.focus();
    buscar();
}
function avisar(evento: Event) {
    if (!cargando.value) return;
    evento.preventDefault();
    fallo.value = true;
    cargando.value = false;
}
const quitar = [router.on('invalid', avisar), router.on('exception', avisar)];
watch(() => props.tabla, tabla => {
    if (tabla && resultados) resultados.hidden = true;
});
onMounted(() => {
    if (editor || !resultados) return;
    resultados.before(contenedor);
    buscador?.addEventListener('submit', buscar);
    campo?.addEventListener('input', escribir);
});
onUnmounted(() => {
    detener();
    quitar.forEach(salir => salir());
    buscador?.removeEventListener('submit', buscar);
    campo?.removeEventListener('input', escribir);
    if (resultados) resultados.hidden = false;
    contenedor.remove();
});
</script>

<template>
    <Teleport v-if="editor" :to="editor">
        <p v-if="pendiente || error" class="col-12" :class="{ 'alert alert-danger': error }" :role="error ? 'alert' : 'status'">
            {{ error || 'Guardando opción…' }}
        </p>
    </Teleport>
    <Teleport v-else-if="buscador" :to="buscador">
        <button v-if="texto" type="button" class="btn btn-outline-secondary" @click="limpiar">Limpiar</button>
        <span v-if="cargando" role="status" class="spinner-border spinner-border-sm align-self-center" aria-label="Buscando"></span>
    </Teleport>
    <Teleport v-if="!editor" :to="contenedor">
        <div v-if="fallo" class="alert alert-warning" role="alert">
            No se pudo actualizar el menú. Se conservan los resultados anteriores.
            <button class="btn btn-link" type="button" @click="buscar()">Reintentar</button>
        </div>
        <!-- Rust escapa los datos y autoriza las acciones de cada fila. -->
        <div v-if="tabla" v-html="tabla"></div>
    </Teleport>
</template>
