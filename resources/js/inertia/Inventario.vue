<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { onMounted, onUnmounted, ref } from 'vue';

defineOptions({ inheritAttrs: false });
const props = defineProps<{ ruta: string; tabla?: string }>();
const formulario = document.querySelector<HTMLFormElement>('[data-inventario-filtros]');
const resultados = document.querySelector<HTMLElement>('[data-inventario-tabla]');
const campo = formulario?.querySelector<HTMLInputElement>('[name="q"]');
const desde = formulario?.querySelector<HTMLInputElement>('[name="desde"]');
const hasta = formulario?.querySelector<HTMLInputElement>('[name="hasta"]');
const aviso = ref('');
const cargando = ref(false);
let temporizador: number | undefined;
let cancelar: (() => void) | undefined;
let turno = 0;
let paginaPendiente = 1;
let filtrosAplicados = '';

function filtros() {
    const datos = new URLSearchParams();
    if (formulario) {
        for (const [nombre, valor] of new FormData(formulario)) {
            if (typeof valor === 'string' && valor.trim()) datos.set(nombre, valor.trim());
        }
    }
    return datos;
}

function detener() {
    clearTimeout(temporizador);
    turno++;
    cancelar?.();
    cancelar = undefined;
    cargando.value = false;
    resultados?.removeAttribute('aria-busy');
    aviso.value = '';
}

function consultar(pagina = 1) {
    detener();
    if (!formulario || !resultados || !formulario.reportValidity()) return;
    if (desde?.value && hasta?.value && desde.value > hasta.value) {
        aviso.value = 'La fecha inicial debe ser anterior o igual a la fecha final.';
        desde.focus();
        return;
    }
    const actual = turno;
    const datos = filtros();
    const clave = datos.toString();
    paginaPendiente = clave === filtrosAplicados ? pagina : 1;
    if (paginaPendiente > 1) datos.set('page', String(paginaPendiente));
    cargando.value = true;
    resultados.setAttribute('aria-busy', 'true');
    router.get(props.ruta, Object.fromEntries(datos), {
        preserveState: true, preserveScroll: true, replace: true,
        onCancelToken: token => { cancelar = () => token.cancel(); },
        onSuccess: pagina => {
            if (turno !== actual) return;
            const tabla = pagina.props.tabla;
            const nueva = typeof tabla === 'string'
                ? new DOMParser().parseFromString(tabla, 'text/html').querySelector('[data-inventario-tabla]')
                : null;
            if (!nueva) {
                aviso.value = 'La respuesta no contiene el listado. Se conservan los resultados anteriores.';
                return;
            }
            resultados.replaceChildren(...nueva.childNodes);
            filtrosAplicados = clave;
        },
        onFinish: () => {
            if (turno !== actual) return;
            cargando.value = false;
            cancelar = undefined;
            resultados.removeAttribute('aria-busy');
        },
    });
}
function enviar(evento: Event) {
    evento.preventDefault();
    consultar();
}
function escribir(evento: Event) {
    detener();
    if (!(evento as InputEvent).isComposing) temporizador = window.setTimeout(consultar, 350);
}
function cambiar(evento: Event) {
    if (evento.target !== campo) consultar();
}
function paginar(evento: MouseEvent) {
    if (evento.button || evento.metaKey || evento.ctrlKey || evento.shiftKey || evento.altKey) return;
    const enlace = (evento.target as Element).closest<HTMLAnchorElement>('nav a[href]');
    if (!enlace || enlace.pathname !== props.ruta || enlace.origin !== location.origin) return;
    evento.preventDefault();
    consultar(Number(new URL(enlace.href).searchParams.get('page')));
}
function fallo(evento: Event) {
    if (!cargando.value) return;
    evento.preventDefault();
    aviso.value = 'No se pudo actualizar la consulta. Se conservan los resultados anteriores.';
}
const quitar = [router.on('invalid', fallo), router.on('exception', fallo)];
onMounted(() => {
    if (!formulario || !resultados) return;
    filtrosAplicados = filtros().toString();
    formulario.addEventListener('submit', enviar);
    formulario.addEventListener('change', cambiar);
    campo?.addEventListener('input', escribir);
    resultados.addEventListener('click', paginar);
});
onUnmounted(() => {
    detener();
    quitar.forEach(salir => salir());
    formulario?.removeEventListener('submit', enviar);
    formulario?.removeEventListener('change', cambiar);
    campo?.removeEventListener('input', escribir);
    resultados?.removeEventListener('click', paginar);
});
</script>

<template>
    <Teleport v-if="formulario" :to="formulario">
        <div v-if="cargando" class="col-auto py-2 text-primary" role="status">
            <span class="spinner-border spinner-border-sm me-1" aria-hidden="true"></span> Consultando…
        </div>
        <div v-if="aviso" class="col-12" role="alert">
            <div class="alert alert-warning mb-0">
                {{ aviso }}
                <button v-if="!desde?.value || !hasta?.value || desde.value <= hasta.value"
                    type="button" class="btn btn-link btn-sm" @click="consultar(paginaPendiente)">Reintentar</button>
            </div>
        </div>
    </Teleport>
</template>
