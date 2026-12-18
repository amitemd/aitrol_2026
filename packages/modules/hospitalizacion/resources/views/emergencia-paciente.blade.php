@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoEmergencia', 'Flujo')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')

@section('title', 'Atención en Emergencia')
@section('main-class', 'hosp-main--home')

@section('content')
    <nav class="hosp-actions hosp-breadcrumb" aria-label="Ubicación">
        <a class="amb-inline-action" href="{{ route('hospitalizacion.emergencia.index') }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Cola de Emergencia</a>
        @can('permiso', ['hospitalizacion.ficha', 'leer'])
            <a href="{{ route('hospitalizacion.ficha', $paciente->id) }}">Ficha hospitalaria</a>
        @endcan
    </nav>
    <section class="amb-hero hosp-ed-hero">
        <div>
            <span class="amb-hero-label">Emergencia · Estancia #{{ $paciente->id }}</span>
            <h1>{{ trim($paciente->nombre.' '.$paciente->apellido) }}</h1>
            <p><span data-hosp-current-phase>{{ $activo ? Flujo::FASES[$fase] : ($paciente->egreso_at ? 'Estancia egresada' : 'Paciente trasladado') }}</span>
                @if($activo && $paciente->codigo) · Hab. {{ $paciente->habitacion }} · Cama {{ $paciente->codigo }} @endif
            </p>
        </div>
        <div class="hosp-actions">
            <span data-hosp-current-priority class="hosp-ed-priority hosp-ed-level-{{ $nivel ?? 0 }}">{{ $nivel ? $nivel.' · '.Flujo::NIVELES[$nivel] : 'Sin clasificar' }}</span>
            @if($panel !== 'triaje' && in_array('triaje', $acciones, true))
                <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => 'triaje']) }}">
                    @include('ambulatorio::icono', ['icono' => 'activity']) Triaje y signos vitales
                </a>
            @endif
            @if(in_array('iniciar', $acciones, true))
                <form id="iniciar-atencion" method="post" action="{{ route('hospitalizacion.emergencia.eventos.store', $paciente->id) }}" data-hosp-start>
                    @include('hospitalizacion::emergencia-datos-envio', ['accion' => 'iniciar'])
                    <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'play']) Iniciar atención</button>
                </form>
            @endif
        </div>
    </section>
    <section class="amb-panel hosp-ed-panel">
        <dl class="hosp-facts">
            <div><dt>Edad</dt><dd>
                @if($edad === null) Sin registrar
                @elseif($edad->y > 0) {{ $edad->y }} {{ $edad->y === 1 ? 'año' : 'años' }}
                @elseif($edad->m > 0) {{ $edad->m }} {{ $edad->m === 1 ? 'mes' : 'meses' }}
                @else {{ $edad->d }} {{ $edad->d === 1 ? 'día' : 'días' }}
                @endif
            </dd></div>
            <div><dt>Sexo registrado</dt><dd>{{ Hospital::SEXOS[$paciente->sexo_registrado] ?? 'Sin registrar' }}</dd></div>
            <div><dt>Grupo sanguíneo registrado</dt><dd>{{ $paciente->grupo_sanguineo[0] ?? 'Sin registrar' }} @if($paciente->grupo_sanguineo)<small>{{ $paciente->grupo_sanguineo[1] }}</small>@endif</dd></div>
            <div><dt>Llegada a Emergencia</dt><dd>@include('hospitalizacion::fecha', ['fecha' => $paciente->llegada])</dd></div>
            <div><dt>Responsable</dt><dd>{{ $paciente->responsable ?? 'Por asignar' }}</dd></div>
        </dl>
    </section>
    <div class="amb-ficha-grid hosp-espacio-estancia hosp-ficha-por-servicio">
        <section class="amb-panel hosp-ed-panel" id="registro">
            <nav class="hosp-ed-tabs" aria-label="Registro clínico">
                @foreach(['historial' => 'Cronología clínica', ...\Illuminate\Support\Arr::except(Flujo::EVENTOS, ['iniciar'])] as $id => $nombre)
                    @if($id === 'historial' || $acciones !== [])
                        <a class="amb-btn amb-small" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => $id]) }}#registro"
                            @if($id !== 'historial') data-hosp-clinical-panel="{{ $id }}" @if(! in_array($id, $acciones, true)) hidden @endif @endif
                            @if($panel === $id) aria-current="page" @endif>{{ $id === 'triaje' ? 'Triaje y signos vitales' : $nombre }}</a>
                    @endif
                @endforeach
            </nav>
            @if($panel === 'historial' && ($eventoConsultado ?? null))
                <div class="hosp-copy">
                    <strong>{{ Flujo::EVENTOS[$eventoConsultado] }}</strong>
                    <a class="amb-btn amb-small" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => 'historial']) }}#registro">Ver cronología completa</a>
                </div>
            @endif

            <section data-hosp-order-panel hidden>
                <div class="hosp-ed-order-bar">
                    <button class="amb-btn amb-small" type="button" data-hosp-order-back>
                        @include('ambulatorio::icono', ['icono' => 'arrow-left']) Volver al registro clínico
                    </button>
                </div>
                <div data-hosp-order-content></div>
            </section>
            <div data-hosp-clinical-content>
            @if($panel !== 'historial')
                @include('hospitalizacion::emergencia-form', ['accion' => $panel])
            @elseif($historial->isEmpty())
                <div class="amb-empty"><p>Aún no hay registros clínicos para esta atención.</p></div>
            @else
                <ol class="hosp-timeline hosp-ed-timeline">
                    @foreach($historial as $evento)
                        <li>
                            <strong>{{ Flujo::EVENTOS[$evento->tipo] ?? 'Registro de Emergencia' }}</strong>
                            <small>{{ $evento->autor }} · @include('hospitalizacion::fecha', ['fecha' => $evento->created_at])</small>
                            @if($evento->tipo === 'triaje')
                                <span class="hosp-ed-priority hosp-ed-level-{{ $evento->nivel }}">{{ $evento->nivel }} · {{ Flujo::NIVELES[$evento->nivel] ?? 'Sin clasificar' }}</span>
                            @endif
                            @if(isset($evento->contenido['clasificacion']))
                                @php($clasificacion = $evento->contenido['clasificacion'])
                                <dl class="hosp-ed-event-facts">
                                    @foreach([
                                        'motivo' => ['Motivo principal', Flujo::MOTIVOS_TRIAJE],
                                        'inicio' => ['Inicio o evolución', null],
                                        'dolor' => ['Dolor (0 a 10)', null],
                                        'hallazgo' => ['Hallazgo de mayor urgencia', Flujo::HALLAZGOS_TRIAJE],
                                        'recursos' => ['Recursos previstos', Flujo::RECURSOS_TRIAJE],
                                        'sugerido' => ['Color sugerido', Flujo::NIVELES],
                                        'justificacion' => ['Motivo del cambio', null],
                                    ] as $campo => [$etiqueta, $opciones])
                                        @if(isset($clasificacion[$campo]))
                                            <div><dt>{{ $etiqueta }}</dt><dd>{{ $opciones[$clasificacion[$campo]] ?? $clasificacion[$campo] }}</dd></div>
                                        @endif
                                    @endforeach
                                </dl>
                            @endif
                            @if(isset($evento->contenido['glasgow']))
                                @php($glasgow = $evento->contenido['glasgow'])
                                <div class="hosp-ed-glasgow-history">
                                    <strong>Glasgow {{ isset($glasgow['total']) ? $glasgow['total'].' / 15' : '· Sin total' }}</strong>
                                    <dl class="hosp-ed-event-facts">
                                        @foreach(Flujo::GLASGOW as $componente => [$etiqueta, $sigla, $opciones])
                                            <div><dt>{{ $etiqueta }}</dt><dd>{{ isset($glasgow[$componente]) ? $sigla.$glasgow[$componente].' · '.$opciones[$glasgow[$componente]] : 'Sin registrar' }}</dd></div>
                                        @endforeach
                                    </dl>
                                </div>
                            @endif
                            @if(is_scalar($evento->contenido['nota'] ?? null) && filled($evento->contenido['nota']))
                                <p class="amb-catalog-detail">{{ $evento->contenido['nota'] }}</p>
                            @endif
                            @if(!empty($evento->contenido['campos']) && is_array($evento->contenido['campos']))
                                <dl class="hosp-ed-event-facts">
                                    @foreach($evento->contenido['campos'] as $id => $valor)
                                        @continue(!is_scalar($valor) || blank($valor))
                                        @php([$etiqueta, $unidad] = Flujo::etiquetaHistorial($evento->tipo, (string) $id))
                                        <div><dt>{{ $etiqueta }}</dt><dd class="amb-catalog-detail @if($unidad !== '') hosp-numeric @endif">{{ in_array($id, ['toma', 'evento_fecha'], true) ? str_replace('T', ' ', (string) $valor) : $valor }}@if($unidad !== '') <span class="hosp-unit-symbol">{{ $unidad }}</span>@endif</dd></div>
                                    @endforeach
                                </dl>
                            @endif
                        </li>
                    @endforeach
                </ol>
                @include('hospitalizacion::paginacion', ['pagina' => $historial, 'ancla' => 'registro'])
            @endif
            </div>
        </section>
        <aside class="hosp-ed-sidebar" aria-label="Secciones clínicas de Emergencia">
            <section class="amb-panel hosp-ed-panel">
                <div class="amb-panel-head"><h2>{{ $paciente->tipo_ingreso === 'traslado' ? 'Motivo del ingreso hospitalario' : 'Motivo de consulta' }}</h2></div>
                <div class="hosp-copy"><p class="amb-catalog-detail">{{ $paciente->motivo }}</p></div>
            </section>
            <section class="amb-panel hosp-ed-panel">
                <div class="amb-panel-head"><h2>Atención de Emergencia</h2></div>
                <div class="amb-card-grid hosp-ed-order-grid">
                    @foreach(['triaje' => 'activity', 'iniciar' => 'clock', 'valoracion' => 'medkit', 'evolucion' => 'history', 'observacion' => 'bed'] as $tipo => $icono)
                        @include('hospitalizacion::tarjeta-clinica', [
                            'titulo' => Flujo::EVENTOS[$tipo], 'descripcion' => 'Registros de la atención', 'icono' => $icono,
                            'crear' => in_array($tipo, $acciones, true)
                                ? ($tipo === 'iniciar' ? '#iniciar-atencion' : route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => $tipo]).'#registro') : null,
                            'consultar' => route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => 'historial', 'evento' => $tipo]).'#registro',
                            'seleccionada' => $panel === $tipo || ($eventoConsultado ?? null) === $tipo,
                        ])
                    @endforeach
                </div>
            </section>
            @include('hospitalizacion::emergencia-ordenes')
        </aside>
    </div>
@endsection
