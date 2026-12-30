<script setup lang="ts">
import { ref } from 'vue';
import { guardadoAdministrativo } from './guardadoAdministrativo';

defineOptions({ inheritAttrs: false });
const formulario = document.querySelector<HTMLFormElement>('form[data-alta-ubicacion]');
const pie = formulario?.querySelector('.card-footer');
const exito = ref('');
const { pendiente, error } = guardadoAdministrativo(formulario, mensaje => {
    exito.value = mensaje;
    const nombre = formulario?.querySelector<HTMLInputElement>('[name=nombre]');
    const codigo = formulario?.querySelector<HTMLInputElement>('[name=codigo]');
    if (nombre) nombre.value = '';
    if (codigo) codigo.value = '';
    requestAnimationFrame(() => nombre?.focus());
});
</script>

<template>
    <Teleport v-if="pie" :to="pie">
        <div v-if="pendiente || error || exito" class="alert text-start mt-2 mb-0"
            :class="pendiente ? 'alert-info' : error ? 'alert-danger' : 'alert-success'"
            :role="error ? 'alert' : 'status'">
            {{ pendiente ? 'Guardando ubicación…' : error || exito }}
        </div>
    </Teleport>
</template>
