<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from 'vue';
import { enviar, mensaje } from './enviar';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ volver: string; revision: number }>();
const formulario = document.querySelector<HTMLFormElement>('form[data-formulario-ejecucion]');
const campos = formulario?.querySelector('fieldset');
const destino = formulario?.querySelector('[data-formulario-aviso]')?.parentElement;
const pendiente = ref(false);
const confirmado = ref('');
const error = ref('');
const aviso = ref<HTMLElement>();

function nuevaRespuesta() { window.location.reload(); }

async function registrar(evento: SubmitEvent) {
    if (evento.defaultPrevented || !formulario || !campos) return;
    evento.preventDefault();
    if (pendiente.value || confirmado.value || campos.disabled) return;
    pendiente.value = true;
    error.value = '';
    formulario.setAttribute('aria-busy', 'true');
    const botones = formulario.querySelectorAll<HTMLButtonElement>('button[type="submit"]:enabled, button:not([type]):enabled');
    try {
        const peticion = enviar(formulario);
        campos.disabled = true;
        botones.forEach(boton => boton.disabled = true);
        const datos = await peticion;
        confirmado.value = datos.message;
    } catch (fallo) {
        error.value = mensaje(fallo);
        campos.disabled = false;
        botones.forEach(boton => boton.disabled = false);
    } finally {
        pendiente.value = false;
        formulario.removeAttribute('aria-busy');
        await nextTick();
        aviso.value?.focus();
    }
}

onMounted(() => {
    if (destino && campos && !campos.disabled && formulario?.elements.namedItem('clave')
        && formulario.querySelector<HTMLInputElement>('[name="revision"]')?.value === String(props.revision)) {
        formulario.addEventListener('submit', registrar);
    }
});
onUnmounted(() => formulario?.removeEventListener('submit', registrar));
</script>

<template>
    <Teleport v-if="destino" :to="destino">
        <div v-if="pendiente || error || confirmado" ref="aviso" tabindex="-1"
            class="alert mt-3 mb-0" :class="error ? 'alert-danger' : confirmado ? 'alert-success' : 'alert-info'"
            :role="error ? 'alert' : 'status'">
            {{ pendiente ? 'Guardando respuesta…' : error || confirmado }}
            <div v-if="confirmado" class="d-flex flex-wrap gap-3 mt-2">
                <a :href="formulario?.action" class="alert-link" @click.prevent="nuevaRespuesta">Registrar otra respuesta</a>
                <a :href="volver" class="alert-link">Volver al listado</a>
            </div>
        </div>
    </Teleport>
</template>
