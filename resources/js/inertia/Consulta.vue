<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue';
import Ficha from './Ficha.vue';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string }>();
const clinica = ['ambulatorio', 'hospitalizacion', 'emergencia'].includes(props.ruta);
const raiz = document.querySelector<HTMLElement>('[data-workspace-initial], main.amb-main, main');
const destino = document.createElement('div');
const buscar = ref('');
const indice = ref(0);
const coincidencias = shallowRef<HTMLElement[]>([]);
const secciones = shallowRef<{ nodo: HTMLElement; titulo: string }[]>([]);
const faltantes = shallowRef<HTMLElement[]>([]);
const disponible = ref(false);
const pendienteBusqueda = ref(false);
const texto = computed(() => buscar.value.trim());
let resaltado: HTMLElement | undefined;
let espera: number | undefined;
let buscados: { nodo: HTMLElement; contenido: string }[] | undefined;
let navegada = false;
const excluir = 'dialog, [role=dialog], [data-inertia-consulta], .modal, .pagination, [popover]';

function visible(nodo: HTMLElement) {
    return !nodo.closest('[hidden], [inert]') && nodo.getClientRects().length > 0;
}
function normalizar(valor: string) {
    return valor.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
}
function marcar(nodo?: HTMLElement, mover = false) {
    if (resaltado !== nodo) {
        resaltado?.classList.remove('aitrol-coincidencia');
        resaltado = nodo;
        nodo?.classList.add('aitrol-coincidencia');
    }
    if (!nodo) return;
    if (mover) nodo.scrollIntoView({ block: 'center', inline: 'nearest' });
}
function localizar(conservar = false) {
    if (!raiz) return;
    clearTimeout(espera);
    if (texto.value) {
        buscados ??= Array.from(raiz.querySelectorAll<HTMLElement>('tbody > tr, h2, h3, legend, label, summary'))
            .filter(nodo => !nodo.closest(excluir) && (nodo.tagName === 'TR' || !nodo.closest('tr')))
            .map(nodo => ({ nodo, contenido: normalizar(nodo.textContent ?? '') }));
        const terminos = normalizar(texto.value).split(/\s+/);
        coincidencias.value = buscados.filter(({ nodo, contenido }) => {
            if (!terminos.every(t => contenido.includes(t)) || nodo.closest(excluir) || !visible(nodo)) return false;
            const mostrado = normalizar(nodo.innerText);
            return terminos.every(t => mostrado.includes(t));
        }).map(({ nodo }) => nodo);
    } else {
        coincidencias.value = [];
    }
    const anterior = conservar && resaltado ? coincidencias.value.indexOf(resaltado) : -1;
    indice.value = Math.max(0, anterior);
    if (anterior < 0) navegada = false;
    pendienteBusqueda.value = false;
    marcar(coincidencias.value[indice.value]);
}
function programar(evento: Event) {
    if ((evento as InputEvent).isComposing) return;
    clearTimeout(espera);
    pendienteBusqueda.value = true;
    espera = window.setTimeout(() => localizar(), 160);
}
function ir(paso: number, teclado = false) {
    if (pendienteBusqueda.value) localizar();
    const total = coincidencias.value.length;
    if (!total) return;
    if (!teclado || navegada || paso < 0) {
        indice.value = (indice.value + paso + total) % total;
    }
    marcar(coincidencias.value[indice.value], true);
    navegada = true;
}
function limpiar() {
    buscar.value = '';
    localizar();
}
function revisarCampo(evento: Event) {
    if (!(evento.target instanceof HTMLElement) || evento.target.closest(excluir)) return;
    if (evento.type === 'change') revisar();
    else if (evento.target.matches('[required]')) revisarCampos();
}
function revisarCampos() {
    if (!raiz) return;
    faltantes.value = Array.from(raiz.querySelectorAll<HTMLElement>('form input:required:invalid, form select:required:invalid, form textarea:required:invalid'))
        .filter(nodo => !nodo.closest(excluir) && visible(nodo) && nodo.closest('form')?.method === 'post');
}
function revisar() {
    if (!raiz) return;
    secciones.value = Array.from(raiz.querySelectorAll<HTMLElement>('h2, h3, legend, summary, .card-title'))
        .filter(nodo => !nodo.closest(excluir + ', table') && visible(nodo))
        .map(nodo => ({ nodo, titulo: nodo.innerText.trim().slice(0, 75) }))
        .filter(seccion => seccion.titulo);
    revisarCampos();
    disponible.value = secciones.value.length > 1 || !!raiz.querySelector('tbody, form label, summary, legend');
}
function enfocar() {
    revisarCampos();
    const primero = faltantes.value[0];
    primero?.scrollIntoView({ block: 'center' });
    primero?.focus({ preventScroll: true });
}
function saltar(evento: Event) {
    const campo = evento.target as HTMLSelectElement;
    const nodo = secciones.value[Number(campo.value)]?.nodo;
    campo.value = '';
    if (nodo) {
        if (nodo.parentElement instanceof HTMLDetailsElement) nodo.parentElement.open = true;
        nodo.scrollIntoView({ block: 'center' });
    }
}
let pendiente = 0;
const observador = new MutationObserver(cambios => {
    if (cambios.every(cambio => {
        const elemento = cambio.target instanceof Element ? cambio.target : cambio.target.parentElement;
        return elemento?.closest(excluir);
    })) return;
    buscados = undefined;
    if (pendiente) return;
    pendiente = window.setTimeout(() => {
        pendiente = 0;
        revisar();
        if (texto.value && !pendienteBusqueda.value) localizar(true);
    }, 80);
});
onMounted(() => {
    if (!raiz) return;
    destino.dataset.inertiaConsulta = '';
    const encabezado = raiz.querySelector(':scope > .app-content-header, :scope > .hosp-module-cover');
    if (encabezado) encabezado.after(destino);
    else raiz.prepend(destino);
    revisar();
    observador.observe(raiz, { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['hidden', 'open', 'required', 'inert', 'role'] });
    raiz.addEventListener('change', revisarCampo);
    raiz.addEventListener('input', revisarCampo);
});
onUnmounted(() => {
    clearTimeout(espera);
    clearTimeout(pendiente);
    observador.disconnect();
    raiz?.removeEventListener('change', revisarCampo);
    raiz?.removeEventListener('input', revisarCampo);
    marcar();
    destino.remove();
});
</script>

<template>
    <Ficha v-if="!clinica" />
    <Teleport :to="destino">
        <div v-if="disponible" class="consulta-local" role="search" aria-label="Buscar en la página actual">
            <input v-model="buscar" type="search" autocomplete="off" maxlength="120"
                placeholder="Buscar en esta página" aria-label="Buscar en esta página"
                @input="programar" @keydown.enter.prevent="!$event.isComposing && ir($event.shiftKey ? -1 : 1, true)" @keydown.esc.stop="limpiar">
            <template v-if="texto">
                <span role="status">{{ pendienteBusqueda ? 'Buscando…' : coincidencias.length ? (indice + 1) + ' de ' + coincidencias.length : 'Sin coincidencias' }}</span>
                <button type="button" :disabled="!coincidencias.length || pendienteBusqueda" aria-label="Coincidencia anterior" @click="ir(-1)">↑</button>
                <button type="button" :disabled="!coincidencias.length || pendienteBusqueda" aria-label="Coincidencia siguiente" @click="ir(1)">↓</button>
                <button type="button" @click="limpiar">Limpiar</button>
            </template>
            <select v-if="secciones.length > 1" aria-label="Ir a sección" @change="saltar">
                <option value="">Ir a sección</option>
                <option v-for="(seccion, i) in secciones" :key="i" :value="i">{{ seccion.titulo }}</option>
            </select>
            <button v-if="faltantes.length" type="button" class="pendientes" @click="enfocar">
                {{ faltantes.length === 1 ? 'Revisar 1 campo' : 'Revisar ' + faltantes.length + ' campos' }}
            </button>
        </div>
    </Teleport>
</template>
