<script setup lang="ts">
import { ref } from 'vue';

type Opcion = [string, string];
const props = defineProps<{
    ruta: string;
    q: string;
    tipo: string;
    estado: string;
    tipos: Opcion[];
    estados: Opcion[];
}>();

const texto = ref(props.q);
const tipoElegido = ref(props.tipo);
const estadoElegido = ref(props.estado);
</script>

<template>
    <form method="get" :action="ruta" role="search" class="row g-2 align-items-end">
        <div class="col-12 col-lg">
            <label class="form-label" for="fd-listado-q">Buscar formulario</label>
            <input id="fd-listado-q" v-model="texto" type="search" class="form-control"
                name="q" maxlength="120" placeholder="Nombre, módulo o código clínico">
        </div>
        <div class="col-6 col-lg-auto">
            <label class="form-label" for="fd-listado-tipo">Tipo</label>
            <select id="fd-listado-tipo" v-model="tipoElegido" class="form-select" name="tipo">
                <option v-for="[valor, nombre] in tipos" :key="valor" :value="valor">{{ nombre }}</option>
            </select>
        </div>
        <div class="col-6 col-lg-auto">
            <label class="form-label" for="fd-listado-estado">Estado</label>
            <select id="fd-listado-estado" v-model="estadoElegido" class="form-select" name="estado">
                <option v-for="[valor, nombre] in estados" :key="valor" :value="valor">{{ nombre }}</option>
            </select>
        </div>
        <div class="col-auto d-flex gap-2">
            <button class="btn btn-primary" type="submit">
                <i class="bi bi-search me-1" aria-hidden="true"></i>Buscar
            </button>
            <a v-if="q || tipo || estado" class="btn btn-outline-secondary" :href="ruta">Limpiar</a>
        </div>
    </form>
</template>
