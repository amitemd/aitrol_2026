import { onMounted, onUnmounted, ref } from 'vue';
import { enviar, mensaje } from './enviar';

export function guardadoAdministrativo(formulario: HTMLFormElement | null, confirmar: (mensaje: string) => void) {
    const pendiente = ref(false);
    const error = ref('');
    async function guardar(evento: SubmitEvent) {
        if (!formulario || evento.defaultPrevented) return;
        evento.preventDefault();
        if (pendiente.value) return;
        pendiente.value = true;
        error.value = '';
        formulario.inert = true;
        formulario.setAttribute('aria-busy', 'true');
        try {
            const datos = await enviar(formulario);
            confirmar(datos.message);
        } catch (fallo) {
            error.value = mensaje(fallo);
        } finally {
            formulario.inert = false;
            formulario.removeAttribute('aria-busy');
            pendiente.value = false;
        }
    }
    onMounted(() => formulario?.addEventListener('submit', guardar));
    onUnmounted(() => formulario?.removeEventListener('submit', guardar));
    return { pendiente, error };
}
