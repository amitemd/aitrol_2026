export async function enviar(formulario: HTMLFormElement) {
    const cuerpo = new URLSearchParams();
    for (const [clave, valor] of new FormData(formulario)) {
        if (typeof valor === 'string') cuerpo.append(clave, valor);
    }
    const respuesta = await fetch(formulario.action, {
        method: 'POST', body: cuerpo, headers: { Accept: 'application/json' },
        redirect: 'error', signal: AbortSignal.timeout(30000),
    });
    const datos = await respuesta.json().catch(() => null);
    if (respuesta.status === 401) throw new Error('La sesión venció. Vuelve a iniciar sesión antes de continuar.');
    if (respuesta.status === 403) throw new Error('Tu cuenta no tiene permiso para esta acción.');
    if (!respuesta.ok || !datos?.message) {
        const errores = Object.values(datos?.errors ?? {}).flat();
        throw new Error(String(errores[0] || datos?.message || 'No se pudo confirmar la operación. Revisa el listado antes de repetirla.'));
    }
    return datos;
}

export function mensaje(error: unknown) {
    return error instanceof Error && error.name === 'Error' ? error.message
        : 'Se perdió la conexión. Tus datos siguen aquí. Comprueba el resultado antes de repetir la operación.';
}
