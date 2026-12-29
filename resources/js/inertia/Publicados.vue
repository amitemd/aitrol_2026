<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { onUnmounted, ref } from 'vue';

defineOptions({ inheritAttrs: false });
defineProps<{ contenido: string; anterior: string | null; siguiente: string | null }>();
const cargando = ref(false);
const recuperar = ref('');
let destino = '';

function visitar(url: string) {
    if (cargando.value) return;
    destino = url;
    cargando.value = true;
    recuperar.value = '';
    router.get(url, {}, { preserveState: true, onFinish: () => { cargando.value = false; } });
}
function fallo(evento: Event) {
    if (!destino) return;
    evento.preventDefault();
    recuperar.value = destino;
    cargando.value = false;
}
const quitar = [router.on('invalid', fallo), router.on('exception', fallo)];
onUnmounted(() => quitar.forEach(salir => salir()));
</script>
<template>
    <div :aria-busy="cargando" v-html="contenido"></div>
    <nav class="d-flex align-items-center gap-2" aria-label="Páginas de formularios publicados">
        <a v-if="anterior" class="btn btn-outline-secondary" :href="anterior" @click.exact.prevent="visitar(anterior)">Anterior</a>
        <a v-if="siguiente" class="btn btn-outline-secondary" :href="siguiente" @click.exact.prevent="visitar(siguiente)">Siguiente</a>
        <span v-if="cargando" role="status">Cargando…</span>
    </nav>
    <p v-if="recuperar" class="alert alert-warning mt-2" role="alert">
        No se pudo actualizar la lista. <a :href="recuperar" class="alert-link">Volver a cargar</a>
    </p>
</template>
