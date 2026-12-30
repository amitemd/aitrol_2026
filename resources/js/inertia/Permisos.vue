<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { guardadoAdministrativo } from './guardadoAdministrativo';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string }>();
const formulario = document.querySelector<HTMLFormElement>('form[data-accesos]');
const usuario = formulario?.dataset.accesos === 'usuario';
const grupos = Array.from(formulario?.querySelectorAll<HTMLFieldSetElement>('[data-grupo-acceso]') ?? []);
const lista = document.querySelector<HTMLElement>('[data-lista-roles]');
const roles = Array.from(lista?.querySelectorAll('a') ?? []);
const filtros = document.createElement('div');
const filtroRoles = document.createElement('div');
const consulta = ref('');
const rol = ref('');
const estado = ref('');
const estados = usuario
    ? [['', 'Todos'], ['1', 'Permitir'], ['0', 'Denegar'], ['vacio', 'Heredar']]
    : [['', 'Todos'], ['1', 'Marcados'], ['vacio', 'Sin marcar']];
const visibles = ref(0);
const cantidadRoles = ref(roles.length);
const cambios = ref(0);
const alerta = ref<HTMLElement>();
const confirmado = ref(false);
const { pendiente, error } = guardadoAdministrativo(formulario, () => {
    confirmado.value = true;
    location.assign(props.ruta + (usuario ? '?estado=permisos' : '?estado=guardado'));
});

function normalizar(texto: string) {
    return texto.trim().toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
}

const opciones = grupos.flatMap(grupo => {
    const nombre = grupo.querySelector('legend')?.textContent ?? '';
    return Array.from(grupo.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input,select')).map(control => {
        const etiqueta = control.closest('label')!;
        const accion = Array.from(etiqueta.childNodes).filter(n => n.nodeType === 3).map(n => n.textContent).join(' ');
        return { control, etiqueta, texto: normalizar(nombre + ' ' + accion) };
    });
});

function valor(control: HTMLInputElement | HTMLSelectElement) {
    return control instanceof HTMLInputElement ? (control.checked ? '1' : '') : control.value;
}

const controles = Array.from(formulario?.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input:not([type=hidden]), select') ?? []);
const inicial = controles.map(valor);
function filtrar() {
    const palabras = normalizar(consulta.value).split(/\s+/);
    let total = 0;
    for (const { control, etiqueta, texto } of opciones) {
        const coincide = palabras.every(p => texto.includes(p))
            && (!estado.value || (valor(control) || 'vacio') === estado.value);
        etiqueta.hidden = !coincide;
        if (coincide) total++;
    }
    for (const grupo of grupos) grupo.hidden = !grupo.querySelector('label:not([hidden])');
    visibles.value = total;
    cambios.value = controles.filter((control, i) => inicial[i] !== valor(control)).length;
}

watch([consulta, estado], filtrar);
watch(rol, texto => {
    const q = normalizar(texto);
    for (const enlace of roles) enlace.hidden = !normalizar(enlace.textContent ?? '').includes(q);
    cantidadRoles.value = roles.filter(enlace => !enlace.hidden).length;
});
watch(error, async texto => {
    if (texto) {
        await nextTick();
        alerta.value?.focus();
    }
});

const selectores = (window as Window & { jQuery?: (elemento: Element) => {
    on(evento: string, accion: () => void): void; off(evento: string): void;
} }).jQuery;
onMounted(() => {
    if (!formulario) return;
    if (grupos.length) grupos[0].before(filtros);
    else formulario.prepend(filtros);
    lista?.before(filtroRoles);
    formulario.addEventListener('input', filtrar);
    formulario.addEventListener('change', filtrar);
    selectores?.(formulario).on('change.aitrolPermisos', filtrar);
    filtrar();
});
onUnmounted(() => {
    formulario?.removeEventListener('input', filtrar);
    formulario?.removeEventListener('change', filtrar);
    if (formulario) selectores?.(formulario).off('change.aitrolPermisos');
    for (const { etiqueta } of opciones) etiqueta.hidden = false;
    for (const nodo of [...grupos, ...roles]) nodo.hidden = false;
    filtros.remove();
    filtroRoles.remove();
});
</script>

<template>
    <Teleport v-if="roles.length" :to="filtroRoles">
        <div class="p-3 border-bottom">
            <input v-model="rol" type="search" class="form-control" placeholder="Buscar rol" aria-label="Buscar rol">
            <small v-if="!cantidadRoles" role="status">No hay roles que coincidan.</small>
        </div>
    </Teleport>
    <Teleport v-if="formulario" :to="filtros">
        <div class="d-flex flex-wrap gap-2 align-items-center py-2">
            <input v-model="consulta" class="form-control flex-grow-1 w-auto" type="search" maxlength="120"
                aria-label="Buscar permiso" placeholder="Buscar módulo o acción" @keydown.enter.prevent>
            <div class="btn-group btn-group-sm" role="group" aria-label="Filtrar permisos">
                <button v-for="[valor, nombre] in estados" :key="valor" type="button"
                    class="btn btn-outline-primary" :class="{ active: estado === valor }"
                    :aria-pressed="estado === valor" @click="estado = valor">{{ nombre }}</button>
            </div>
            <button v-if="consulta || estado" type="button" class="btn btn-outline-secondary" @click="consulta = ''; estado = ''">Limpiar</button>
        </div>
        <p class="small text-body-secondary mb-2" role="status">
            {{ visibles }} de {{ opciones.length }} permisos visibles
            <strong v-if="pendiente"> · Guardando…</strong>
            <strong v-else-if="cambios && !confirmado"> · Cambios sin guardar ({{ cambios }})</strong>
        </p>
        <p v-if="error" ref="alerta" tabindex="-1" class="alert alert-danger" role="alert">{{ error }}</p>
    </Teleport>
</template>
