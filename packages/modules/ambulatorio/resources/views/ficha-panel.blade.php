<section class="amb-panel amb-records">
    <div class="amb-panel-head">
        <h2>{{ $tarjetas[$panel][0] ?? match($panel) { 'bitacora' => 'Bitácora del turno', 'proximos' => 'Próximos turnos', 'historia' => 'Historia clínica del paciente', default => 'Resumen de la atención' } }}</h2>
        <div class="amb-panel-actions">
            @if($panel !== 'resumen')<a class="amb-btn amb-small amb-btn-on-blue" data-panel-navegacion="resumen" href="{{ route('ambulatorio.ficha', $cita->id) }}#panel-clinico">@include('ambulatorio::icono', ['icono' => 'grid']) Resumen</a>@endif
            @if($panel === 'historia')<button class="amb-btn amb-small amb-btn-on-blue" type="button" data-imprimir>@include('ambulatorio::icono', ['icono' => 'printer']) Imprimir esta página</button>@endif
        </div>
    </div>
    @if($panel === 'bitacora')
        <ol class="amb-timeline">
            @foreach($bitacora as $paso)
                <li>
                    <strong>{{ $paso->estado === 'reprogramado' ? 'Reprogramado' : $estados[$paso->estado] }}</strong>
                    <small>{{ $paso->name }} · {{ \Illuminate\Support\Carbon::parse($paso->created_at)->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i') }}</small>
                    @if($paso->detalle)
                        <small>{{ \Illuminate\Support\Carbon::parse($paso->detalle['anterior']['inicio'])->format('d/m/Y H:i') }} → {{ \Illuminate\Support\Carbon::parse($paso->detalle['nuevo']['inicio'])->format('d/m/Y H:i') }}</small>
                    @endif
                </li>
            @endforeach
        </ol>
    @elseif($panel === 'proximos')
        <div class="amb-record-list">
            @forelse($proximos as $citaFutura)
                <article class="amb-record">
                    <strong>{{ $tipos[$citaFutura->tipo] }} · {{ \Illuminate\Support\Carbon::parse($citaFutura->inicio)->format('d/m/Y H:i') }}</strong>
                    <p>{{ $citaFutura->profesional }} · {{ $estados[$citaFutura->estado] }}</p>
                    <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', $citaFutura->id) }}">@include('ambulatorio::icono', ['icono' => 'file-earmark-text']) Abrir ficha del turno</a>
                </article>
            @empty
                <p class="amb-muted">No hay otros turnos programados.</p>
            @endforelse
        </div>
        @include('ambulatorio::paginas', ['paginas' => $proximos])
    @elseif($registros !== null)
        @if($tiposDisponibles !== [])
            <div class="amb-create-list">
                @foreach($tiposDisponibles as $tipoRegistro)
                    @include('ambulatorio::registro-form')
                @endforeach
            </div>
        @elseif(isset($tarjetas[$panel]))
            <div class="amb-clinical-status">
                @if(!$escrituraClinica)
                    Tu acceso a esta atención es de lectura.
                @elseif(in_array($cita->estado, ['agendado', 'confirmado'], true))
                    {{ $panel === 'triaje' ? 'Registra la llegada para tomar el triaje.' : 'Registra la llegada e inicia la atención para agregar registros.' }}
                @elseif($cita->estado === 'espera')
                    Inicia la atención para agregar registros en esta sección.
                @elseif($cita->estado === 'atendido')
                    La atención está cerrada. Puedes consultar los registros de esta sección.
                @else
                    El estado del turno permite consultar los registros de esta sección.
                @endif
            </div>
        @endif
        <div class="amb-record-list" @if(in_array($panel, ['consulta', 'recetas'], true)) data-historial-notas="{{ $urlPanel }}" @endif>
            @forelse($registros as $registro)
                @if($panel !== 'historia')
                    @if(($loop->first && !$registros->onFirstPage()) || ($loop->index === 1 && $registros->onFirstPage()))
                        <h3 class="amb-record-group">Historial</h3>
                    @elseif($loop->first)
                        <h3 class="amb-record-group">{{ $panel === 'triaje' ? 'Última toma' : 'Último registro' }}</h3>
                    @endif
                @endif
                <details class="amb-record" @if(($loop->first && $registros->onFirstPage()) || $panel === 'historia') open @endif>
                    <summary>
                        <div>
                            <strong>{{ $registro->contenido['amb_titulo'] ?? $nombresRegistro[$registro->tipo] }}</strong>
                            <small>{{ $nombresRegistro[$registro->tipo] }} · {{ $registro->autor }} · {{ \Illuminate\Support\Carbon::parse($registro->created_at)->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i') }}</small>
                        </div>
                        @if(in_array($registro->tipo, $relaciones, true))
                            <span class="amb-badge {{ $registro->id_resultado ? 'amb-atendido' : 'amb-espera' }}">{{ $registro->id_resultado ? 'Con resultado' : 'Pendiente' }}</span>
                        @endif
                        <span class="amb-plus" aria-hidden="true"></span>
                    </summary>
                    @if($registro->tipo === 'triaje')
                        @include('ambulatorio::mediciones-triaje', ['toma' => $registro])
                    @else
                    <dl class="amb-record-body">
                        @if($registro->tipo === 'receta' && filled($registro->contenido['amb_cantidad'] ?? null))
                            @php
                                $receta = $registro->contenido;
                                $unidadesReceta = \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::UNIDADES_RECETA;
                            @endphp
                            <dt>Dosis por toma</dt><dd>{{ $receta['amb_dosis'] }} · {{ $unidadesReceta[$receta['amb_unidad_dosis']] ?? '' }}</dd>
                            <dt>Vía de administración</dt><dd>{{ $receta['amb_via'] }}</dd>
                            <dt>Frecuencia</dt><dd>{{ $receta['amb_frecuencia_tipo'] === 'personalizada' ? $receta['amb_frecuencia'] : 'Cada '.$receta['amb_intervalo_horas'].' horas' }}</dd>
                            <dt>Duración</dt><dd>{{ $receta['amb_duracion_dias'] }} {{ $receta['amb_duracion_dias'] === '1' ? 'día' : 'días' }}</dd>
                            <dt>Cantidad a dispensar</dt><dd>{{ $receta['amb_cantidad'] }} {{ mb_strtolower($unidadesReceta[$receta['amb_unidad_cantidad']] ?? '') }} ({{ $receta['amb_cantidad_letras'] }})</dd>
                        @endif
                        @if(isset($registro->contenido['medicamento']['presentacion']))
                            @foreach(['generico' => 'Nombre genérico', 'comercial' => 'Nombre comercial', 'composicion' => 'Composición',
                                'concentracion' => 'Concentración', 'presentacion' => 'Presentación', 'forma' => 'Forma farmacéutica',
                                'via' => 'Vía del producto', 'laboratorio' => 'Laboratorio', 'atc' => 'ATC', 'referencia' => 'Fuente y referencia'] as $campo => $etiqueta)
                                @if(filled($registro->contenido['medicamento'][$campo] ?? null))
                                    <dt>{{ $etiqueta }}</dt><dd>{{ $registro->contenido['medicamento'][$campo] }}</dd>
                                @endif
                            @endforeach
                        @endif
                        @foreach(['amb_motivo' => 'Motivo', 'amb_examen' => 'Examen y hallazgos', 'amb_signos' => 'Signos vitales', 'amb_diagnostico' => 'Diagnóstico', 'amb_cie10' => 'CIE-10', 'amb_plan' => 'Plan y seguimiento', 'amb_detalle' => 'Detalle'] as $campo => $etiqueta)
                            @if(filled($registro->contenido[$campo] ?? null))
                                <dt>{{ $etiqueta }}</dt><dd>{{ is_array($registro->contenido[$campo]) ? implode(', ', $registro->contenido[$campo]) : $registro->contenido[$campo] }}</dd>
                            @endif
                        @endforeach
                    </dl>
                    @endif
                    @if(isset($registro->contenido['subtipo_procedimiento']))
                        <p>{{ $subtiposProcedimiento[$registro->contenido['subtipo_procedimiento']] }}</p>
                    @endif
                    @if($registro->procedimiento)
                        <p><strong>Procedimiento:</strong> {{ $registro->procedimiento }}</p>
                    @endif
                    @if($registro->id_adjunto)
                        @if(in_array($panel, ['banco-imagenes', 'estudios'], true) && in_array($registro->adjunto_mime, ['image/jpeg', 'image/png'], true))
                            <img class="amb-estudio-img" src="{{ route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id, 'vista' => 1]) }}" alt="{{ $registro->contenido['amb_titulo'] }}" loading="lazy">
                        @endif
                        <a class="amb-inline-action" href="{{ route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id]) }}">@include('ambulatorio::icono', ['icono' => 'download']) Descargar adjunto</a>
                    @endif
                    @if($registro->id_turno !== $cita->id)
                        <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $registro->id_turno, 'panel' => $panel]) }}">@include('ambulatorio::icono', ['icono' => 'arrow-right']) Ir al turno de origen</a>
                    @endif
                </details>
            @empty
                <p class="amb-muted">No hay registros en esta sección.</p>
            @endforelse
        </div>
        @include('ambulatorio::paginas', ['paginas' => $registros])
    @else
        <ol class="amb-flow">
            @foreach(['agendado', 'espera', 'atencion', 'atendido'] as $etapa)
                <li @if($cita->estado === $etapa || ($etapa === 'agendado' && $cita->estado === 'confirmado')) aria-current="step" @endif><span>{{ $loop->iteration }}</span>{{ $estados[$etapa] }}</li>
            @endforeach
        </ol>
        <div class="amb-resumen-acciones">
            <a class="amb-btn amb-primary" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $cita->tipo === 'consulta' ? 'consulta' : 'procedimientos']) }}#panel-clinico">
                @include('ambulatorio::icono', ['icono' => 'activity'])
                <span>{{ $cita->tipo === 'consulta' ? 'Consultas y evoluciones' : 'Procedimientos' }}</span>
            </a>
            <a class="amb-btn" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'bitacora']) }}#panel-clinico">
                @include('ambulatorio::icono', ['icono' => 'clock']) <span>Bitácora del turno</span>
            </a>
            <a class="amb-btn" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'historia']) }}#panel-clinico">
                @include('ambulatorio::icono', ['icono' => 'file-earmark-text']) <span>Historia clínica</span>
            </a>
        </div>
    @endif
</section>
