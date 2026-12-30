(() => {
    'use strict';
    const panel = document.querySelector('[data-mantenimiento]');
    if (!panel) return;

    const aviso = panel.querySelector('[data-mantenimiento-error]');
    let conexion = panel.querySelector('[data-mantenimiento-conexion]');
    if (!conexion) {
        conexion = document.createElement('p');
        conexion.className = 'alert alert-warning';
        conexion.setAttribute('role', 'status');
        conexion.hidden = true;
        aviso.before(conexion);
    }
    const tarjetas = [...panel.querySelectorAll('[data-mantenimiento-accion]')];
    const reiniciar = document.querySelector('[data-reinicio-rust]');
    let reinicioDisponible = reiniciar && !reiniciar.disabled;
    const horaGuayaquil = new Intl.DateTimeFormat('es-EC', {
        timeZone: 'America/Guayaquil',
        year: 'numeric', month: '2-digit', day: '2-digit',
        hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
    });
    const fechaSinZona = /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d+)?$/;
    const opciones = {
        pendiente: ['Pendiente', 'secondary'],
        ejecutando: ['En ejecución', 'primary'],
        correcto: ['Completado', 'success'],
        fallido: ['Fallido', 'danger'],
    };
    let enviando = false;
    let ocupado = false;
    let consultando = false;
    let estadoDisponible = true;
    let revision = 0;
    let temporizador;

    function actualizarBotones() {
        if (reiniciar) {
            reiniciar.disabled = enviando || ocupado || !estadoDisponible || !reinicioDisponible;
        }
        for (const tarjeta of tarjetas) {
            tarjeta.querySelector('button').disabled = enviando || ocupado || !estadoDisponible || tarjeta.dataset.disponible !== '1';
        }
    }

    function mostrarFecha(elemento, valor) {
        const iso = valor.replace(' ', 'T').replace(/(\.\d{3})\d+/, '$1');
        // La cola guarda en UTC y los motores SQL pueden devolver la fecha sin zona.
        const fecha = new Date(fechaSinZona.test(valor) ? iso + 'Z' : iso);
        if (Number.isNaN(fecha.getTime())) {
            elemento.removeAttribute('datetime');
            elemento.removeAttribute('title');
            elemento.textContent = valor;
            return;
        }
        elemento.dateTime = fecha.toISOString();
        elemento.title = 'Hora de Guayaquil, Ecuador';
        elemento.textContent = horaGuayaquil.format(fecha);
    }

    function mostrar(datos) {
        ocupado = datos.ocupado;
        const rust = datos.servicioRust;
        if (reiniciar && rust) {
            reinicioDisponible = rust.disponible === true && !rust.pendiente;
            const distintivo = document.querySelector('[data-rust-estado]');
            distintivo.className = 'badge text-bg-' + rust.color;
            distintivo.textContent = rust.estado;
            document.querySelector('[data-rust-nota]').textContent = rust.nota;
        }
        const resultado = document.querySelector('[data-rust-resultado]');
        const solicitud = datos.estados?.reiniciar;
        if (resultado && solicitud) {
            const [estado, color] = opciones[solicitud.estado] ?? ['Sin confirmar', 'secondary'];
            const momento = document.createElement('time');
            mostrarFecha(momento, solicitud.finalizado_at ?? solicitud.iniciado_at ?? '');
            resultado.className = 'mb-0 mt-2 text-' + color;
            resultado.textContent = ['Último reinicio', estado, momento.textContent, solicitud.detalle].filter(Boolean).join(' · ');
        }
        for (const tarjeta of tarjetas) {
            const registro = datos.estados[tarjeta.dataset.mantenimientoAccion];
            const [estado, color] = opciones[registro?.estado] ?? ['Sin ejecutar', 'secondary'];
            const distintivo = tarjeta.querySelector('[data-mantenimiento-estado]');
            distintivo.className = 'badge text-bg-' + color;
            distintivo.textContent = estado;
            tarjeta.querySelector('[data-mantenimiento-detalle]').textContent = registro?.detalle ?? '';
            mostrarFecha(tarjeta.querySelector('[data-mantenimiento-fecha]'), registro?.finalizado_at ?? registro?.iniciado_at ?? '');
        }
        actualizarBotones();
    }

    async function consultar(rutaManual) {
        if (consultando) return;
        consultando = true;
        const anterior = revision;
        try {
            const respuesta = await fetch(rutaManual || panel.dataset.estadoUrl, {
                headers: {Accept: 'application/json'}, cache: 'no-store', signal: AbortSignal.timeout(4500),
            });
            if (!respuesta.ok) throw new Error('Estado no disponible.');
            const datos = await respuesta.json();
            if (anterior === revision) {
                estadoDisponible = true;
                conexion.hidden = true;
                if (rutaManual) {
                    if (typeof datos.detalle !== 'string') throw new Error('Informe incompleto.');
                    if (!datos.servicioRust) {
                        const activo = datos.activo;
                        datos.servicioRust = {
                            estado: activo === true ? 'Activo' : activo === false ? 'No activo' : 'Estado no disponible',
                            color: activo === true ? 'success' : activo === false ? 'warning' : 'secondary',
                            disponible: datos.reinicio_disponible,
                            pendiente: datos.reinicio_pendiente,
                            nota: datos.problema_reinicio || (datos.reinicio_pendiente ? 'Hay un reinicio pendiente.' : ''),
                        };
                    }
                }
                mostrar(datos);
                return datos;
            }
        } catch {
            if (anterior === revision) {
                estadoDisponible = false;
                conexion.textContent = 'El estado de mantenimiento no está disponible por el momento. El panel volverá a consultarlo automáticamente.';
                conexion.hidden = false;
                actualizarBotones();
            }
        } finally {
            consultando = false;
            clearTimeout(temporizador);
            temporizador = setTimeout(consultar, !estadoDisponible ? 5000 : ocupado ? 1500 : 12000);
        }
    }

    panel.aitrolConsultarServicio = async () => {
        if (consultando || enviando) return null;
        const url = new URL(panel.dataset.estadoUrl, location.href);
        url.searchParams.delete('cola');
        return consultar(url);
    };

    panel.addEventListener('submit', async (evento) => {
        const formulario = evento.target;
        if (!formulario.matches('[data-mantenimiento-form]')) return;
        evento.preventDefault();
        if (enviando || ocupado || !estadoDisponible) return;

        enviando = true;
        revision++;
        aviso.hidden = true;
        actualizarBotones();
        try {
            const respuesta = await fetch(formulario.action, {
                method: 'POST',
                headers: {Accept: 'application/json'},
                body: new FormData(formulario),
                signal: AbortSignal.timeout(8000),
            });
            const datos = await respuesta.json();
            if (!respuesta.ok) throw new Error(datos.message || 'No se pudo iniciar la acción.');
            mostrar(datos);
        } catch (error) {
            aviso.textContent = error.name === 'TimeoutError'
                ? 'El servidor tardó en confirmar la solicitud. El panel comprobará si quedó registrada.'
                : error instanceof SyntaxError ? 'No se pudo iniciar la acción. Revisa el estado del servidor.' : error.message;
            aviso.hidden = false;
        } finally {
            revision++;
            enviando = false;
            actualizarBotones();
            clearTimeout(temporizador);
            consultar();
        }
    });

    for (const tarjeta of tarjetas) {
        const fecha = tarjeta.querySelector('[data-mantenimiento-fecha]');
        mostrarFecha(fecha, fecha.dateTime || fecha.textContent.trim());
    }
    consultar();
})();
