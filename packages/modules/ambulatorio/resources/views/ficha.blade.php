@extends('ambulatorio::layout')
@section('title', 'Ficha clínica')
@section('content')
    <nav class="amb-ficha-shortcuts" aria-label="Accesos de consultorios">
        @foreach ([
            ['calendar', 'Agenda del día', route('ambulatorio.index')],
            ['users', 'Pacientes del día', route('ambulatorio.index').'#turnos'],
            ['droplet', 'Laboratorio', route('ambulatorio.index', ['vista' => 'laboratorio'])],
        ] as [$icono, $titulo, $ruta])
            <a class="amb-shortcut" href="{{ $ruta }}"><span class="amb-icon-tile">@include('ambulatorio::icono')</span><strong>{{ $titulo }}</strong></a>
        @endforeach
    </nav>
    <a class="amb-back" href="{{ route('ambulatorio.index') }}">← Volver a la agenda</a>
    <section class="amb-hero amb-patient">
        <div>
            <span class="amb-hero-label">Historia clínica</span>
            <h1>{{ trim($cita->nombre.' '.$cita->apellido) }}</h1>
            <p>{{ $cita->identificacion }} @if($cita->fecha_nacimiento) · Nació el {{ \Illuminate\Support\Carbon::parse($cita->fecha_nacimiento)->format('d/m/Y') }} @endif</p>
        </div>
        <div class="amb-patient-actions">
            <span class="amb-badge amb-{{ $cita->estado }}">{{ $estados[$cita->estado] }}</span>
            @foreach($acciones as $estado => $accion)
                <form method="post" action="{{ route('ambulatorio.atencion.update', $cita->id) }}">
                    @csrf
                    <button class="amb-btn amb-primary" name="estado" value="{{ $estado }}" @if($estado === 'atendido') data-confirm="¿Cerrar esta atención?" @endif>{{ $accion }}</button>
                </form>
            @endforeach
        </div>
    </section>
    <div class="amb-ficha-grid">
        <div class="amb-stack">
            <section class="amb-panel amb-patient-details">
                <div class="amb-panel-head"><h2>Datos principales del paciente</h2></div>
                <div class="amb-patient-strip">
                    <span><small>Atención</small><strong>{{ $tipos[$cita->tipo] }} · {{ \Illuminate\Support\Carbon::parse($cita->inicio)->format('d/m/Y H:i') }}</strong></span>
                    <span><small>Profesional</small><strong>{{ $cita->profesional }}</strong></span>
                    <span><small>Consultorio</small><strong>{{ $cita->consultorio ?: 'Sin asignar' }}</strong></span>
                    <span><small>Seguro o convenio</small><strong>{{ $cita->seguro ?: 'Sin registrar' }}</strong>@if($cita->cortesia)<small>Cortesía</small>@endif</span>
                </div>
                <div class="amb-allergy @if($alergias) amb-allergy-note @endif">
                    @include('ambulatorio::icono', ['icono' => 'shield-plus'])
                    <div>
                        <strong>Alergias</strong>
                        @if($alergias)
                            <p>{{ $alergias['amb_titulo'] }} · {{ $alergias['amb_detalle'] }}</p>
                        @else
                            <p>Sin información registrada.</p>
                        @endif
                    </div>
                    <a href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'antecedentes']) }}">Ver antecedentes</a>
                </div>
                <details class="amb-filiacion">
                    <summary>Ver detalles de filiación</summary>
                    <dl class="amb-record-body">
                        <dt>Teléfono</dt><dd>{{ $cita->telefono ?: 'Sin registrar' }}</dd>
                        <dt>Celular</dt><dd>{{ $cita->celular ?: 'Sin registrar' }}</dd>
                        <dt>Correo electrónico</dt><dd>{{ $cita->email ?: 'Sin registrar' }}</dd>
                        <dt>Dirección</dt><dd>{{ $cita->direccion ?: 'Sin registrar' }}</dd>
                        @foreach(['ciudad' => 'Ciudad', 'urbanizacion' => 'Urbanización', 'etapa' => 'Etapa', 'manzana' => 'Manzana', 'villa' => 'Villa', 'referencia' => 'Referencia'] as $campo => $etiqueta)
                            @if(filled($cita->{$campo}))
                                <dt>{{ $etiqueta }}</dt><dd>{{ $cita->{$campo} }}</dd>
                            @endif
                        @endforeach
                    </dl>
                </details>
            </section>
            <section class="amb-panel amb-records" id="panel-clinico">
                <div class="amb-panel-head">
                    <h2>{{ $tarjetas[$panel][0] ?? match($panel) { 'bitacora' => 'Bitácora del turno', 'proximos' => 'Próximos turnos', 'historia' => 'Historia clínica del paciente', default => 'Resumen de la atención' } }}</h2>
                    @if($panel !== 'resumen')<a href="{{ route('ambulatorio.ficha', $cita->id) }}">Resumen</a>@endif
                    @if($panel === 'historia')<button class="amb-btn amb-small" type="button" data-imprimir>Imprimir esta página</button>@endif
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
                                <a href="{{ route('ambulatorio.ficha', $citaFutura->id) }}">Abrir ficha del turno</a>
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
                    @endif
                    <div class="amb-record-list">
                        @forelse($registros as $registro)
                            <details class="amb-record" @if($loop->first || $panel === 'historia') open @endif>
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
                                <dl class="amb-record-body">
                                    @foreach(['amb_motivo' => 'Motivo', 'amb_examen' => 'Examen y hallazgos', 'amb_signos' => 'Signos vitales', 'amb_diagnostico' => 'Diagnóstico', 'amb_cie10' => 'CIE-10', 'amb_plan' => 'Plan y seguimiento', 'amb_detalle' => 'Detalle'] as $campo => $etiqueta)
                                        @if(filled($registro->contenido[$campo] ?? null))
                                            <dt>{{ $etiqueta }}</dt><dd>{{ $registro->contenido[$campo] }}</dd>
                                        @endif
                                    @endforeach
                                </dl>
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
                                    <a href="{{ route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id]) }}">Descargar adjunto</a>
                                @endif
                                @if($registro->id_turno !== $cita->id)
                                    <a href="{{ route('ambulatorio.ficha', ['turno' => $registro->id_turno, 'panel' => $panel]) }}">Ir al turno de origen</a>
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
                    <div class="amb-record-list">
                        <a class="amb-btn amb-primary" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $cita->tipo === 'consulta' ? 'consulta' : 'procedimientos']) }}">{{ $cita->tipo === 'consulta' ? 'Ir a consultas y evoluciones' : 'Ir a procedimientos' }}</a>
                        <a class="amb-btn" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'bitacora']) }}">Ver bitácora del turno</a>
                        <a class="amb-btn" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'historia']) }}">Ver historia clínica</a>
                    </div>
                @endif
            </section>
        </div>
        <aside class="amb-stack">
            <section aria-label="Secciones de la historia clínica" class="amb-card-grid">
                @foreach($tarjetas + ['proximos' => ['Próximos turnos', 'calendar', []]] as $id => [$titulo, $icono, $tiposTarjeta])
                    <a @class(['amb-clinical-card', 'amb-card-open' => $id === $panel])
                        href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $id === $panel ? 'resumen' : $id]) }}#panel-clinico"
                        @if($id === $panel) aria-label="Cerrar {{ $titulo }}" @endif>
                        <span class="amb-clinical-head">
                            <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                            <strong>{{ $titulo }}</strong>
                        </span>
                        <small>{{ $tiposTarjeta !== [] ? $conteos->only($tiposTarjeta)->sum().' registros' : 'Ver agenda del paciente' }}</small>
                        <span class="amb-card-plus" aria-hidden="true">{{ $id === $panel ? '−' : '+' }}</span>
                    </a>
                @endforeach
            </section>
        </aside>
    </div>
@endsection
