<script setup lang="ts">
import { ref } from 'vue';
import { guardadoAdministrativo } from './guardadoAdministrativo';

defineOptions({ inheritAttrs: false });
const { ruta } = defineProps<{ ruta: string }>();
const categorias = ruta.endsWith('/categorias');
const formulario = Array.from(document.forms).find(form =>
    form.method === 'post' && form.getAttribute('action') === ruta &&
    form.elements.namedItem('codigo') && form.elements.namedItem('plantilla')
) ?? null;
const aviso = ref('');
let revision = 0;

async function actualizarCategorias(turno: number) {
    const tarjeta = formulario?.closest('section');
    if (!tarjeta) return;
    try {
        const respuesta = await fetch(ruta, { cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(15000) });
        if (!respuesta.ok) throw new Error();
        const pagina = new DOMParser().parseFromString(await respuesta.text(), 'text/html');
        const registros = pagina.querySelector('[data-registros-configuracion]');
        if (!registros) throw new Error();
        if (turno !== revision || !tarjeta.isConnected) return;
        const anterior = tarjeta.parentElement?.querySelector('[data-registros-configuracion]');
        if (anterior) anterior.replaceWith(registros);
        else tarjeta.before(registros);
    } catch {
        if (turno === revision) aviso.value = 'Categoría guardada. No se pudo actualizar la lista.';
    }
}

const { pendiente, error } = guardadoAdministrativo(formulario, () => {
    if (!formulario) return;
    aviso.value = categorias ? 'Categoría guardada.' : 'Plantilla asignada a las categorías seleccionadas.';
    formulario.reset();
    const ventana = window as Window & { jQuery?: (elemento: Element) => { trigger(evento: string): void } };
    for (const selector of formulario.querySelectorAll<HTMLSelectElement>('select[data-select2-url]')) {
        selector.value = '';
        if (selector.multiple) selector.selectedIndex = -1;
        ventana.jQuery?.(selector).trigger('change');
    }
    if (categorias) void actualizarCategorias(++revision);
});
</script>

<template>
    <Teleport v-if="formulario" :to="formulario">
        <div v-if="pendiente || error || aviso" class="col-12" :role="error ? 'alert' : 'status'">
            <div class="alert mb-0" :class="pendiente ? 'alert-info' : error ? 'alert-danger' : 'alert-success'">
                {{ pendiente ? 'Guardando…' : error || aviso }}
            </div>
        </div>
    </Teleport>
</template>
