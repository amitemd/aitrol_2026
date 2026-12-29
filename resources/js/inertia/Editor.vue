<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { enviar, mensaje } from './enviar';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ revision: number | null }>();
type Lienzo = {
    leer(): { campos: string[]; seleccionado: number; vista: number; pendiente: boolean };
    enfocar(indice: number): void;
    visualizar(ancho: number): void;
};
type Guardado = CustomEvent<{ probar: boolean; confirmar(): boolean }>;
const formulario = document.querySelector<HTMLFormElement>('form[data-formulario-visual]')! as HTMLFormElement & { aitrolLienzo?: Lienzo };
const motor = formulario.aitrolLienzo;
const estado = ref(motor?.leer());
const revision = ref(props.revision);
const guardando = ref(false);
const error = ref('');
const aviso = ref('');
const barra = formulario.querySelector('.fd-edicion');
const pie = formulario.querySelector('.card-footer');
const vistas = formulario.querySelectorAll<HTMLButtonElement>('[data-lienzo-vista]');
const espacio = vistas[0]?.parentElement;
const selecciones = formulario.querySelectorAll<HTMLButtonElement>('[data-lienzo-guardar],[data-fd-probar]');
const enlace = ref('');

function sincronizar() {
    estado.value = motor?.leer();
    if (estado.value?.pendiente) aviso.value = '';
}

async function guardar(evento: Event) {
    evento.preventDefault();
    if (guardando.value) return;
    const { probar, confirmar } = (evento as Guardado).detail;
    guardando.value = true;
    error.value = '';
    aviso.value = '';
    selecciones.forEach(boton => boton.disabled = true);
    try {
        const datos = await enviar(formulario);
        if (!Number.isSafeInteger(datos.revision) || !datos.accion || !datos.editar) {
            throw new Error('Revisa el borrador en el listado antes de volver a guardar.');
        }
        let campo = formulario.querySelector<HTMLInputElement>('input[name="revision"]');
        if (!campo) {
            campo = document.createElement('input');
            campo.type = 'hidden';
            campo.name = 'revision';
            formulario.append(campo);
        }
        campo.value = String(datos.revision);
        revision.value = datos.revision;
        formulario.action = datos.accion;
        const sinCambios = confirmar();
        const cabecera = formulario.querySelector('.card-header .badge');
        if (cabecera) cabecera.textContent = 'Revisión ' + datos.revision;
        const titulo = document.querySelector('.clientes-cabecera h1');
        if (titulo) titulo.textContent = formulario.querySelector<HTMLInputElement>('[name="titulo"]')?.value ?? '';
        if (!document.querySelector('.clientes-cabecera a[href*="/sandbox"]')) enlace.value = datos.sandbox || '';
        history.replaceState(history.state, '', datos.editar);
        aviso.value = sinCambios ? 'Borrador guardado.' : 'Se guardó la revisión anterior. Hay cambios nuevos por guardar.';
        if (probar && datos.sandbox && sinCambios) location.assign(datos.sandbox);
    } catch (fallo) {
        error.value = mensaje(fallo);
    } finally {
        guardando.value = false;
        selecciones.forEach(boton => boton.disabled = false);
    }
}

onMounted(() => {
    if (!motor) return;
    vistas.forEach(boton => boton.hidden = true);
    formulario.addEventListener('aitrol:lienzo', sincronizar);
    formulario.addEventListener('aitrol:guardar-borrador', guardar);
});
onUnmounted(() => {
    vistas.forEach(boton => boton.hidden = false);
    formulario.removeEventListener('aitrol:lienzo', sincronizar);
    formulario.removeEventListener('aitrol:guardar-borrador', guardar);
});
</script>

<template>
    <Teleport v-if="barra && estado && motor" :to="barra">
        <select class="form-select form-select-sm w-auto" style="max-width: 16rem" aria-label="Ir a las propiedades del campo"
            :value="estado.seleccionado" @change="motor.enfocar(Number(($event.target as HTMLSelectElement).value))">
            <option value="-1">Propiedades del formulario</option>
            <option v-for="(nombre, indice) in estado.campos" :key="indice" :value="indice">{{ indice + 1 }}. {{ nombre }}</option>
        </select>
        <a v-if="enlace" class="btn btn-sm btn-outline-primary" :href="enlace">Abrir sandbox</a>
        <span v-if="revision && !props.revision" class="badge text-bg-secondary">Revisión {{ revision }}</span>
        <span v-if="guardando || aviso" role="status" class="small text-body-secondary">{{ guardando ? 'Guardando…' : aviso }}</span>
        <div v-if="error" role="alert" class="alert alert-danger w-100 mb-0">{{ error }}</div>
    </Teleport>
    <Teleport v-if="espacio && estado && motor" :to="espacio">
        <div class="btn-group btn-group-sm" aria-label="Vista previa del formulario" role="group">
            <button v-for="vista in [0, 390, 1080]" :key="vista" type="button" class="btn btn-outline-secondary"
                :aria-pressed="estado.vista === vista" :class="{ active: estado.vista === vista }"
                @click="motor.visualizar(vista)">{{ vista === 0 ? 'Lienzo' : vista === 390 ? 'Móvil' : 'Escritorio' }}</button>
        </div>
    </Teleport>
    <Teleport v-if="pie" :to="pie">
        <span v-if="guardando || error || aviso" class="small" :class="error ? 'text-danger' : 'text-body-secondary'">
            {{ guardando ? 'Guardando…' : error || aviso }}
        </span>
    </Teleport>
</template>
