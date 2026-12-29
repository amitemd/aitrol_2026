<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue';

defineOptions({ inheritAttrs: false });
const registros = Array.from(document.querySelectorAll<HTMLDetailsElement>('details[data-fd-respuesta]'));
const consulta = ref('');
const visibles = ref(registros.length);

function normalizar(texto: string) {
    return texto.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
}

watch(consulta, valor => {
    const palabras = normalizar(valor).trim().split(/\s+/);
    let total = 0;
    for (const registro of registros) {
        const contenido = normalizar(Array.from(registro.querySelectorAll('summary, dt, dd'),
            parte => parte.textContent).join(' '));
        registro.hidden = !palabras.every(palabra => contenido.includes(palabra));
        if (!registro.hidden) total++;
    }
    visibles.value = total;
});

function desplegar(abierto: boolean) {
    for (const registro of registros) {
        if (!registro.hidden) registro.open = abierto;
    }
}

onBeforeUnmount(() => registros.forEach(registro => registro.hidden = false));
</script>

<template>
    <section v-if="registros.length" class="card card-body mb-3" aria-label="Filtrar respuestas">
        <div class="d-flex flex-wrap gap-2 align-items-end">
            <div class="flex-grow-1">
                <label class="form-label" for="fd-respuestas">Buscar en esta página</label>
                <input id="fd-respuestas" v-model="consulta" class="form-control" type="search" maxlength="120"
                    autocomplete="off" spellcheck="false" placeholder="Fecha, campo o respuesta">
            </div>
            <button v-if="consulta" type="button" class="btn btn-outline-secondary" @click="consulta = ''">Limpiar</button>
            <button type="button" class="btn btn-outline-primary" :disabled="!visibles" @click="desplegar(true)">Expandir visibles</button>
            <button type="button" class="btn btn-outline-secondary" :disabled="!visibles" @click="desplegar(false)">Contraer visibles</button>
        </div>
        <small class="text-body-secondary mt-2" role="status">{{ visibles }} de {{ registros.length }} respuestas en esta página</small>
    </section>
</template>
