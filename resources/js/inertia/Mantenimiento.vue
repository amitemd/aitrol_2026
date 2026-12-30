<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string }>();
type Informe = { detalle: string };
const panel = document.querySelector<HTMLElement & {
    aitrolConsultarServicio?: () => Promise<Informe | null | undefined>
}>('[data-mantenimiento]');
const enlace = document.querySelector<HTMLAnchorElement>('[data-actualizar-servicio]');
const salida = document.querySelector<HTMLElement>('[aria-labelledby="mantenimiento-rust-titulo"] pre');
const destino = document.createElement('span');
const activo = ref(false);
const pendiente = ref(false);
const aviso = ref('');
const error = ref(false);
const hora = new Intl.DateTimeFormat('es-EC', { timeZone: 'America/Guayaquil', timeStyle: 'medium' });

async function actualizar() {
    if (pendiente.value || !salida || !panel?.aitrolConsultarServicio) return;
    pendiente.value = true;
    error.value = false;
    aviso.value = '';
    try {
        const resultado = await panel.aitrolConsultarServicio();
        if (resultado === null) {
            aviso.value = 'Hay una consulta en curso. Intenta de nuevo en unos segundos.';
            return;
        }
        if (!resultado) throw new Error();
        salida.textContent = resultado.detalle;
        aviso.value = 'Informe actualizado a las ' + hora.format(new Date());
    } catch {
        error.value = true;
        aviso.value = 'Se conserva el último informe.';
    } finally {
        pendiente.value = false;
    }
}
onMounted(() => {
    if (!enlace || !salida || !panel?.aitrolConsultarServicio || !panel.dataset.estadoUrl) return;
    if (new URL(panel.dataset.estadoUrl, location.href).pathname !== props.ruta) return;
    enlace.before(destino);
    enlace.hidden = true;
    activo.value = true;
});
onUnmounted(() => {
    if (enlace) enlace.hidden = false;
    destino.remove();
});
</script>
<template>
    <Teleport v-if="activo" :to="destino">
        <button type="button" class="btn btn-outline-primary" :disabled="pendiente" @click="actualizar">
            <i class="bi bi-arrow-clockwise me-1" aria-hidden="true"></i>{{ pendiente ? 'Consultando…' : 'Actualizar estado' }}
        </button>
        <span v-if="aviso" class="small ms-2" :role="error ? 'alert' : 'status'">
            {{ aviso }} <a v-if="error" :href="enlace?.href">Recargar página</a>
        </span>
    </Teleport>
</template>
