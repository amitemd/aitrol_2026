<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { enviar, mensaje } from './enviar';

defineOptions({ inheritAttrs: false });
defineProps<{ revision: number; volver: string }>();
const formulario = document.querySelector<HTMLFormElement>('form[data-formulario-ejecucion]')!;
const aviso = formulario.querySelector<HTMLElement>('[data-formulario-aviso]');
const cabecera = document.querySelector('.clientes-cabecera .d-flex.flex-wrap.gap-2');
const pendiente = ref(false);
const error = ref('');
const exito = ref('');
const publicar = ref('');

async function validar(evento: SubmitEvent) {
    if (evento.defaultPrevented) return;
    evento.preventDefault();
    if (pendiente.value) return;
    pendiente.value = true;
    error.value = '';
    exito.value = '';
    const campo = formulario.querySelector('fieldset');
    try {
        const peticion = enviar(formulario);
        if (campo) campo.disabled = true;
        const datos = await peticion;
        exito.value = datos.message;
        if (!cabecera?.querySelector('form[action*="/publicar"]')) publicar.value = datos.acciones ?? '';
    } catch (fallo) {
        error.value = mensaje(fallo);
    } finally {
        if (campo) campo.disabled = false;
        pendiente.value = false;
    }
}

onMounted(() => {
    if (aviso) formulario.addEventListener('submit', validar);
});
onUnmounted(() => formulario.removeEventListener('submit', validar));
</script>

<template>
    <Teleport v-if="aviso" :to="aviso.parentElement!">
        <div v-if="pendiente || exito || error" class="alert mt-3 mb-0"
            :class="pendiente ? 'alert-info' : error ? 'alert-danger' : 'alert-success'"
            :role="error ? 'alert' : 'status'">
            {{ pendiente ? 'Validando la prueba…' : error || exito }}
            <a v-if="exito" :href="volver" class="alert-link ms-2">Volver al listado</a>
        </div>
    </Teleport>
    <Teleport v-if="cabecera && publicar" :to="cabecera">
        <div v-html="publicar"></div>
    </Teleport>
</template>
