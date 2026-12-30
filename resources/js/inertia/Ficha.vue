<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef } from 'vue';

defineOptions({ inheritAttrs: false });
const destino = shallowRef<HTMLElement | null>(null);
const modificado = ref(false);
const guardando = ref(false);
const pendientes = ref(0);
let ficha: HTMLFormElement | null = null;

function faltantes() {
    return Array.from(ficha?.querySelectorAll<HTMLElement>('input:required:invalid, select:required:invalid, textarea:required:invalid') ?? [])
        .filter(campo => campo.getClientRects().length && !campo.closest('[hidden]'));
}
function cambiar() {
    modificado.value = true;
    pendientes.value = faltantes().length;
}
function enfocar() {
    const campo = faltantes()[0];
    if (!campo) return;
    campo.scrollIntoView({ block: 'center' });
    campo.focus({ preventScroll: true });
}
function conectar(formulario: HTMLFormElement | null) {
    ficha?.removeEventListener('input', cambiar);
    ficha?.removeEventListener('change', cambiar);
    ficha = formulario;
    modificado.value = false;
    guardando.value = false;
    destino.value = ficha?.querySelector('.card-footer') ?? null;
    pendientes.value = faltantes().length;
    ficha?.addEventListener('input', cambiar);
    ficha?.addEventListener('change', cambiar);
}
function actualizar(evento: Event) {
    const { form, estado } = (evento as CustomEvent).detail;
    if (estado === 'abierta') conectar(form);
    else if (form === ficha && estado === 'cerrada') conectar(null);
    else if (form === ficha) guardando.value = estado === 'guardando';
}

onMounted(() => {
    conectar(document.querySelector('form[data-ajax-form]:not(dialog form)'));
    window.addEventListener('aitrol:ficha', actualizar);
});
onUnmounted(() => {
    window.removeEventListener('aitrol:ficha', actualizar);
    conectar(null);
});
</script>

<template>
    <Teleport v-if="destino" :to="destino">
        <div v-if="guardando || modificado || pendientes" class="order-first me-auto align-self-center small" role="status">
            <span v-if="guardando">Guardando…</span>
            <template v-else>
                <span v-if="modificado" class="text-body-secondary me-2">Cambios sin guardar</span>
                <button v-if="pendientes" type="button" class="btn btn-sm btn-link p-0" @click="enfocar">
                    {{ pendientes === 1 ? 'Revisar 1 campo' : 'Revisar ' + pendientes + ' campos' }}
                </button>
            </template>
        </div>
    </Teleport>
</template>
