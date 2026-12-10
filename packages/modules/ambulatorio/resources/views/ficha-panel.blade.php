<section class="amb-panel amb-records">
    <div class="amb-panel-head">
        <h2>{{ $tarjetas[$panel][0] ?? match($panel) { 'bitacora' => 'Bitácora del turno', 'proximos' => 'Próximos turnos', 'historia' => 'Historia clínica del paciente', default => 'Resumen de la atención' } }}</h2>
        <div class="amb-panel-actions">
            @if($vistaDividida ?? false)
                <a class="amb-btn amb-small amb-btn-on-blue" data-cerrar-consulta href="{{ $urlTrabajo }}#panel-clinico">
                    @include('ambulatorio::icono', ['icono' => 'x-circle']) Cerrar consulta
                </a>
            @elseif($panel !== 'resumen')
                <a class="amb-btn amb-small amb-btn-on-blue" data-panel-navegacion="resumen" href="{{ route('ambulatorio.ficha', $cita->id) }}">@include('ambulatorio::icono', ['icono' => 'grid']) Resumen</a>
            @endif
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
        @if($soloEstaVisita ?? false)
            <div class="amb-clinical-status amb-visita-historial">
                <span>Registros de esta visita</span>
                <a class="amb-inline-action" data-panel-navegacion="{{ $panel }}" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $panel] + (($vistaDividida ?? false) ? ['vista' => 'dividida', 'principal' => $panelPrincipal] : [])) }}#{{ ($vistaDividida ?? false) ? 'panel-consulta' : 'panel-clinico' }}">Ver historial de la sección</a>
            </div>
        @endif
        @if($tiposDisponibles !== [])
            <div class="amb-create-list">
                @foreach($tiposDisponibles as $tipoRegistro)
                    @include('ambulatorio::registro-form')
                @endforeach
            </div>
        @elseif(isset($tarjetas[$panel]) && !($vistaDividida ?? false))
            <div class="amb-clinical-status">
                @if(!$escrituraPanel)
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
            @if($panel === 'banco-imagenes')
                <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'imagenes']) }}#panel-clinico">
                    @include('ambulatorio::icono', ['icono' => 'arrow-right']) Imágenes y estudios diagnósticos
                </a>
            @endif
            @if($panel === 'historia')
                <h3 class="amb-record-group">Visitas del paciente</h3>
                @forelse($visitas as $visita)
                    <article class="amb-record amb-visita-historial">
                        <div>
                            <strong>{{ $tipos[$visita->tipo] }} · {{ \Illuminate\Support\Carbon::parse($visita->inicio)->format('d/m/Y H:i') }}</strong>
                            <small>{{ $visita->profesional }} · {{ $estados[$visita->estado] }}</small>
                        </div>
                        @if((int) $visita->id === (int) $cita->id)
                            <span class="amb-badge amb-agendado">Esta visita</span>
                        @else
                            <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $visita->id, 'panel' => $visita->tipo === 'procedimiento' ? 'procedimientos' : 'consulta']) }}#panel-clinico">
                                @include('ambulatorio::icono', ['icono' => 'arrow-right']) Abrir visita
                            </a>
                        @endif
                    </article>
                @empty
                    <p class="amb-muted">No hay visitas en esta página.</p>
                @endforelse
                @include('ambulatorio::paginas', ['paginas' => $visitas])
                <h3 class="amb-record-group">Registros clínicos del paciente</h3>
            @endif
            @if($panel === 'recetas')
                <h3 class="amb-record-group amb-receta-titulo">
                    Receta de esta atención
                    <span>{{ $recetaActual->count() }} {{ $recetaActual->count() === 1 ? 'medicamento' : 'medicamentos' }}</span>
                </h3>
                @if($recetaActual->isNotEmpty())
                    <div class="amb-panel-actions">
                        <a class="amb-btn amb-small" href="{{ route('ambulatorio.recetas.imprimir', $cita->id) }}" target="_blank" rel="noopener" data-imprimir-receta>
                            @include('ambulatorio::icono', ['icono' => 'printer']) Imprimir receta
                        </a>
                    </div>
                @endif
                @forelse($recetaActual as $registro)
                    @include('ambulatorio::ficha-registro', [
                        'abierto' => false,
                        'puedeRetirarReceta' => !($vistaDividida ?? false) && $cita->estado === 'atencion' && $escrituraClinica
                            && (auth()->user()->is_admin || (int) $registro->id_usuario === (int) auth()->id()),
                    ])
                @empty
                    <p class="amb-muted">Esta atención aún no tiene medicamentos registrados.</p>
                @endforelse
                @if($registros->isNotEmpty())
                    <h3 class="amb-record-group">Recetas anteriores</h3>
                @endif
                @foreach($registros->getCollection()->groupBy('id_turno') as $turnoReceta => $medicamentosAnteriores)
                    <div class="amb-panel-actions">
                        <a class="amb-btn amb-small" href="{{ route('ambulatorio.recetas.imprimir', $turnoReceta) }}" target="_blank" rel="noopener">
                            @include('ambulatorio::icono', ['icono' => 'printer'])
                            Imprimir receta del {{ \Illuminate\Support\Carbon::parse($medicamentosAnteriores->first()->inicio_turno)->format('d/m/Y H:i') }}
                        </a>
                    </div>
                    @foreach($medicamentosAnteriores as $registro)
                        @include('ambulatorio::ficha-registro', ['abierto' => false, 'puedeRetirarReceta' => false])
                    @endforeach
                @endforeach
            @else
            @forelse($registros as $registro)
                @if(!in_array($panel, ['historia', 'recetas'], true) && !($soloEstaVisita ?? false))
                    @if(($loop->first && !$registros->onFirstPage()) || ($loop->index === 1 && $registros->onFirstPage()))
                        <h3 class="amb-record-group">Historial</h3>
                    @elseif($loop->first)
                        <h3 class="amb-record-group">{{ $panel === 'triaje' ? 'Última toma' : 'Último registro' }}</h3>
                    @endif
                @endif
                @include('ambulatorio::ficha-registro', [
                    'abierto' => $registro->tipo !== 'receta' && (($loop->first && $registros->onFirstPage()) || $panel === 'historia'),
                    'puedeRetirarReceta' => false,
                ])
            @empty
                @if($panel !== 'recetas')<p class="amb-muted">No hay registros en esta sección.</p>@endif
            @endforelse
            @endif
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
