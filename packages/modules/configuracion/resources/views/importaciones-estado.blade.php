<section class="card" data-importaciones-historial @if ($tareas['activas']->isNotEmpty()) data-importaciones-activas @endif>
    <div class="card-header">
        <h2 class="h5 mb-0">Historial de importaciones</h2>
    </div>
    <div class="table-responsive">
        <table class="table align-middle mb-0">
            <thead>
                <tr>
                    <th scope="col">Archivo</th>
                    <th scope="col">Estado y avance</th>
                    <th scope="col">Siguiente paso</th>
                    <th scope="col">Filas nuevas / existentes / omitidas</th>
                </tr>
            </thead>
            <tbody>
                @forelse ($tareas['activas']->concat($tareas['pendientes'] ?? [])->concat($tareas['historial']) as $tarea)
                    @php
                        $porcentaje = $tarea->total > 0 ? min(100, (int) floor($tarea->procesadas * 100 / $tarea->total)) : 0;
                        $situacion = $tareas['cola'][$tarea->id] ?? null;
                        $mostrandoFilas = in_array($tarea->estado, ['procesando', 'completada', 'fallida'], true) && $tarea->total > 0;
                        $etiqueta = match ($situacion) {
                            'en_espera', 'espera_prolongada' => 'En cola',
                            'en_ejecucion' => match ($tarea->estado) {
                                'preparando' => 'Leyendo el archivo',
                                'procesando' => 'Importando',
                                default => 'Iniciando',
                            },
                            'reintento' => 'Reintento en espera',
                            'reserva_vencida' => 'Intento vencido',
                            'sin_avance' => 'Sin avance reciente',
                            'sin_trabajo' => 'Sin trabajo en la cola',
                            'consulta_fallida', 'verificando' => 'Estado por verificar',
                            default => match ($tarea->estado) {
                                'por_confirmar' => 'Pendiente de revisión',
                                'completada' => 'Completada',
                                'fallida' => 'Interrumpida',
                                default => 'Estado por verificar',
                            },
                        };
                        $detalle = match ($situacion) {
                            'en_espera' => ! empty($tarea->confirmada_en) ? 'Confirmada. Esperando a que se procese.' : 'Esperando a que se procese.',
                            'espera_prolongada' => 'El archivo sigue en cola. Pide al administrador que revise si el trabajador de importaciones está en ejecución.',
                            'reintento' => 'La cola volverá a intentar esta tarea cuando esté disponible.',
                            'reserva_vencida' => 'El trabajador dejó vencer el intento. Pide al administrador que revise el registro de esta referencia.',
                            'sin_avance' => 'La tarea sigue reservada. Hace más de dos minutos que no informa avance.',
                            'sin_trabajo' => 'No hay un trabajo en la cola para esta referencia. Pide al administrador que revise el registro antes de volver a cargar el archivo.',
                            'consulta_fallida' => 'No se pudo consultar la cola. Se volverá a verificar automáticamente.',
                            'verificando' => 'Esperando la próxima actualización del estado.',
                            default => null,
                        };
                        $advertencia = in_array($situacion, ['espera_prolongada', 'reserva_vencida', 'sin_avance', 'consulta_fallida'], true);
                        $filasEnIntento = $tarea->procesadas - $tarea->procesadas_inicio;
                        $segundos = $situacion === 'en_ejecucion' && $tarea->estado === 'procesando' && $filasEnIntento > 0
                            ? (int) ceil(max(1, strtotime($tarea->updated_at) - strtotime($tarea->inicio_progreso))
                                * max(0, $tarea->total - $tarea->procesadas) / $filasEnIntento)
                            : null;
                    @endphp
                    <tr>
                        <th scope="row">
                            {{ $tarea->archivo }}
                            <small class="d-block fw-normal text-body-secondary">{{ $tarea->created_at }}</small>
                            <small class="d-block fw-normal text-body-secondary text-break">Referencia {{ $tarea->id }}</small>
                        </th>
                        <td class="importacion-avance">
                            <div class="d-flex justify-content-between gap-2">
                                <span @class([
                                    'fw-semibold',
                                    'text-warning-emphasis' => $advertencia,
                                    'text-danger' => $tarea->estado === 'fallida' || $situacion === 'sin_trabajo',
                                    'text-success' => $tarea->estado === 'completada',
                                ])>{{ $etiqueta }}</span>
                                @if ($mostrandoFilas)
                                    <span class="text-nowrap fw-semibold">{{ $porcentaje }} %</span>
                                @endif
                            </div>
                            @if ($mostrandoFilas || $situacion === 'en_ejecucion')
                                <progress @class([
                                    'importacion-barra w-100 d-block my-1',
                                    'text-success' => $tarea->estado === 'completada',
                                    'text-danger' => $tarea->estado === 'fallida',
                                ])
                                    @if ($mostrandoFilas) value="{{ $tarea->procesadas }}" max="{{ $tarea->total }}" @endif
                                    aria-label="{{ $etiqueta }}: {{ $tarea->archivo }}"></progress>
                            @endif
                            @if ($mostrandoFilas)
                                <small class="text-body-secondary">{{ number_format($tarea->procesadas, 0, ',', '.') }} de {{ number_format($tarea->total, 0, ',', '.') }} filas procesadas</small>
                            @elseif ($tarea->estado === 'por_confirmar')
                                <small class="text-body-secondary">{{ number_format($tarea->total, 0, ',', '.') }} filas detectadas. Confirma para importar.</small>
                            @endif
                            @if ($tarea->error)
                                <small class="d-block text-danger">{{ $tarea->error }}</small>
                            @endif
                            @if ($situacion !== null)
                                <small class="d-block text-body-secondary">Último cambio {{ $tarea->updated_at }}</small>
                            @endif
                        </td>
                        <td>
                            @if ($tarea->estado === 'por_confirmar')
                                <a class="btn btn-sm btn-outline-primary" href="{{ route('configuracion.importaciones.productos.revisar', $tarea->id) }}">Revisar y continuar</a>
                            @elseif ($segundos !== null)
                                ~{{ $segundos >= 60 ? ceil($segundos / 60).' min' : $segundos.' s' }}
                            @elseif ($detalle !== null)
                                {{ $detalle }}
                            @elseif ($situacion === 'en_ejecucion')
                                {{ $tarea->estado === 'procesando' ? 'Calculando el tiempo restante con las primeras filas.' : 'Espera a que termine la preparación.' }}
                            @else
                                —
                            @endif
                        </td>
                        <td>{{ $tarea->importadas }} / {{ $tarea->existentes }} / {{ $tarea->omitidas }}
                            @if (($tarea->ingresos_iniciales ?? 0) > 0)
                                <small class="d-block text-body-secondary">{{ trans_choice(':count ingreso inicial contabilizado|:count ingresos iniciales contabilizados', $tarea->ingresos_iniciales) }}</small>
                            @endif
                            @if (! empty($tarea->preparacion) && $tarea->estado === 'completada' && $tarea->omitidas > 0)
                                @php($incidencias = json_decode($tarea->preparacion, true, flags: JSON_THROW_ON_ERROR)['incidencias'] ?? [])
                                @if ($incidencias !== [])
                                    <details class="small mt-1"><summary>Ver primeras observaciones</summary>
                                        <ul class="mb-0 ps-3">
                                            @foreach ($incidencias as $incidencia)
                                                <li>Registro {{ $incidencia['fila'] }}. {{ $incidencia['motivo'] }}</li>
                                            @endforeach
                                        </ul>
                                    </details>
                                @endif
                            @endif
                        </td>
                    </tr>
                @empty
                    <tr><td colspan="4" class="p-4 text-center text-body-secondary">Todavía no hay importaciones.</td></tr>
                @endforelse
            </tbody>
        </table>
    </div>
</section>
