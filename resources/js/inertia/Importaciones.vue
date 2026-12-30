<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue';

defineOptions({ inheritAttrs: false });
const historial = document.querySelector<HTMLElement>('[data-importacion-estado]');
const titulos = Array.from(document.querySelectorAll<HTMLElement>('[data-importaciones-titulo]'));
const destino = document.createElement('div');
const consulta = ref('');
const estado = ref('');
const total = ref(0);
const visibles = ref(0);
const estados = [
    ['', 'Todos'], ['activa', 'En curso'], ['por_confirmar', 'Por revisar'],
    ['completada', 'Completadas'], ['fallida', 'Interrumpidas'],
];

function normalizar(texto: string) {
    return texto.trim().toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
}
function aplicar() {
    const palabras = normalizar(consulta.value).split(/\s+/);
    total.value = 0;
    visibles.value = 0;
    function evaluar(nodo: HTMLElement) {
        const fase = nodo.dataset.importacionFase ?? '';
        const coincide = !estado.value || (estado.value === 'activa'
            ? ['pendiente', 'preparando', 'procesando'].includes(fase) : fase === estado.value);
        const texto = normalizar(nodo.textContent ?? '');
        nodo.hidden = !coincide || palabras.some(palabra => !texto.includes(palabra));
        total.value++;
        if (!nodo.hidden) visibles.value++;
    }
    if (historial) {
        historial.querySelectorAll<HTMLElement>('tr[data-importacion-fase]').forEach(evaluar);
    } else {
        for (const titulo of titulos) {
            const antes = visibles.value;
            titulo.nextElementSibling?.querySelectorAll<HTMLElement>(':scope > .col').forEach(evaluar);
            titulo.hidden = antes === visibles.value;
        }
    }
}
const observador = new MutationObserver(aplicar);
watch([consulta, estado], aplicar);
onMounted(() => {
    (historial ?? titulos[0])?.before(destino);
    if (historial) observador.observe(historial, { childList: true });
    aplicar();
});
onUnmounted(() => {
    observador.disconnect();
    consulta.value = estado.value = '';
    aplicar();
    destino.remove();
});
</script>

<template>
    <Teleport :to="destino">
        <section class="card card-body mb-3" aria-label="Filtrar importaciones">
            <div class="d-flex flex-wrap align-items-center gap-2">
                <input type="search" class="form-control flex-grow-1 w-auto" v-model="consulta" autocomplete="off"
                    :placeholder="historial ? 'Buscar archivo o referencia' : 'Buscar catálogo o saldo'"
                    aria-label="Buscar en importaciones">
                <div v-if="historial" class="d-flex flex-wrap gap-1" role="group" aria-label="Estado de importación">
                    <button v-for="[valor, nombre] in estados" :key="valor" type="button"
                        class="btn btn-sm btn-outline-primary" :class="{active: estado === valor}"
                        :aria-pressed="estado === valor" @click="estado = valor">{{ nombre }}</button>
                </div>
                <button type="button" class="btn btn-outline-secondary" v-if="consulta || estado"
                    @click="consulta = ''; estado = ''">Limpiar</button>
            </div>
            <small class="mt-2 text-body-secondary" role="status">
                {{ visibles }} de {{ total }} {{ historial ? 'importaciones en el historial' : 'opciones disponibles' }}
            </small>
        </section>
    </Teleport>
</template>
