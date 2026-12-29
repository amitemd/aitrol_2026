<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { onMounted, onUnmounted, ref, watch } from 'vue';

defineOptions({ inheritAttrs: false });

type Opcion = [string, string];
const props = defineProps<{
    ruta: string;
    q: string;
    tipo: string;
    estado: string;
    tipos: Opcion[];
    estados: Opcion[];
    filas: string;
    biblioteca: string;
    enlaces: Opcion[];
    nueva: string;
}>();

const texto = ref(props.q);
const tipoElegido = ref(props.tipo);
const estadoElegido = ref(props.estado);
const cargando = ref(false);
const error = ref(false);
let espera: number | undefined;
let cancelar: (() => void) | undefined;
let solicitud = 0;
let ultimoDestino = '';
const ventana = window as Window & { aitrolActualizarListado?: () => Promise<boolean> };
let desuscribir: Array<() => void> = [];

watch(() => props.nueva, url => {
    const alta = document.querySelector<HTMLAnchorElement>('a[data-fd-nuevo]');
    if (alta) alta.href = url;
}, { immediate: true });

function detener() {
    window.clearTimeout(espera);
    espera = undefined;
    solicitud++;
    cancelar?.();
    cancelar = undefined;
    cargando.value = false;
}

function visitar(url: string, reemplazar = false, terminar?: (ok: boolean) => void) {
    detener();
    const actual = solicitud;
    let exito = false;
    ultimoDestino = url;
    cargando.value = true;
    error.value = false;
    router.get(url, {}, {
        preserveState: true,
        preserveScroll: true,
        replace: reemplazar,
        onCancelToken: token => { cancelar = () => token.cancel(); },
        onSuccess: () => {
            if (actual !== solicitud) return;
            exito = true;
            texto.value = props.q;
            tipoElegido.value = props.tipo;
            estadoElegido.value = props.estado;
            document.querySelectorAll('[data-fd-aviso]').forEach(aviso => aviso.remove());
        },
        onFinish: () => {
            terminar?.(exito);
            if (actual !== solicitud) return;
            cancelar = undefined;
            cargando.value = false;
        },
    });
}

function buscar(reemplazar = false) {
    const url = new URL(props.ruta, location.origin);
    if (texto.value.trim()) url.searchParams.set('q', texto.value.trim());
    if (tipoElegido.value) url.searchParams.set('tipo', tipoElegido.value);
    if (estadoElegido.value) url.searchParams.set('estado', estadoElegido.value);
    visitar(url.pathname + url.search, reemplazar);
}

function programar() {
    detener();
    espera = window.setTimeout(() => buscar(true), 350);
}

function recargarListado(): Promise<boolean> {
    if (cargando.value || espera !== undefined) return Promise.resolve(false);
    return new Promise(resolve => visitar(location.pathname + location.search, true, resolve));
}

function actualizar() {
    if (!cargando.value && espera === undefined && !document.hidden && !error.value) {
        visitar(location.pathname + location.search, true);
    }
}

function fallo(evento: Event) {
    if (!ultimoDestino) return;
    evento.preventDefault();
    error.value = true;
    cargando.value = false;
}

onMounted(() => {
    ventana.aitrolActualizarListado = recargarListado;
    desuscribir = [router.on('invalid', fallo), router.on('exception', fallo)];
    document.addEventListener('visibilitychange', actualizar);
    window.addEventListener('pageshow', alVolver);
    document.addEventListener('aitrol:refrescar-listado', actualizar);
});

function alVolver(evento: PageTransitionEvent) {
    if (evento.persisted) actualizar();
}

onUnmounted(() => {
    detener();
    if (ventana.aitrolActualizarListado === recargarListado) delete ventana.aitrolActualizarListado;
    desuscribir.forEach(salir => salir());
    document.removeEventListener('visibilitychange', actualizar);
    window.removeEventListener('pageshow', alVolver);
    document.removeEventListener('aitrol:refrescar-listado', actualizar);
});
</script>

<template>
    <section class="card clientes-directorio" :aria-busy="cargando">
        <div class="card-header bg-body">
            <form @submit.prevent="buscar()" method="get" :action="ruta" role="search" class="row g-2 align-items-end">
                <div class="col-12 col-lg">
                    <label class="form-label" for="fd-listado-q">Buscar formulario</label>
                    <input id="fd-listado-q" v-model="texto" @input="programar" type="search" class="form-control"
                        name="q" maxlength="120" placeholder="Nombre, módulo o código clínico">
                </div>
                <div class="col-6 col-lg-auto">
                    <label class="form-label" for="fd-listado-tipo">Tipo</label>
                    <select id="fd-listado-tipo" v-model="tipoElegido" @change="buscar()" class="form-select" name="tipo">
                        <option v-for="[valor, nombre] in tipos" :key="valor" :value="valor">{{ nombre }}</option>
                    </select>
                </div>
                <div class="col-6 col-lg-auto">
                    <label class="form-label" for="fd-listado-estado">Estado</label>
                    <select id="fd-listado-estado" v-model="estadoElegido" @change="buscar()" class="form-select" name="estado">
                        <option v-for="[valor, nombre] in estados" :key="valor" :value="valor">{{ nombre }}</option>
                    </select>
                </div>
                <div class="col-auto d-flex gap-2">
                    <button class="btn btn-primary" type="submit">
                        <span v-if="cargando" class="spinner-border spinner-border-sm me-1" aria-hidden="true"></span>
                        <i v-else class="bi bi-search me-1" aria-hidden="true"></i>Buscar
                    </button>
                    <a v-if="q || tipo || estado" class="btn btn-outline-secondary" :href="ruta" @click.exact.prevent="visitar(ruta)">Limpiar</a>
                </div>
            </form>
            <span role="status" class="visually-hidden">{{ cargando ? 'Buscando formularios' : '' }}</span>
            <div v-if="error" role="alert" class="alert alert-warning mt-2 mb-0">
                No se pudo actualizar el listado. Se conservan los resultados anteriores.
                <a class="alert-link" :href="ultimoDestino">Volver a cargar</a>
            </div>
        </div>
        <template v-if="filas">
            <div class="table-responsive">
                <table class="table align-middle table-hover mb-0">
                    <thead class="clientes-tabla-cabecera">
                        <tr>
                            <th scope="col">Formulario</th>
                            <th scope="col">Tipo</th>
                            <th scope="col">Estado</th>
                            <th scope="col">Revisión publicada</th>
                            <th scope="col">Acciones</th>
                        </tr>
                    </thead>
                    <!-- Rust escapa los valores y genera solo las acciones autorizadas. -->
                    <tbody v-html="filas"></tbody>
                </table>
            </div>
            <nav v-if="enlaces.length" class="card-footer d-flex flex-wrap gap-2" aria-label="Páginas del listado">
                <a v-for="[etiqueta, url] in enlaces" :key="url" class="btn btn-sm btn-outline-secondary"
                    :href="url" @click.exact.prevent="visitar(url)">{{ etiqueta }}</a>
            </nav>
        </template>
    </section>
    <div v-if="biblioteca" v-html="biblioteca"></div>
</template>
