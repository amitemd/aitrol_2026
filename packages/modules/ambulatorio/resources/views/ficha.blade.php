@extends('ambulatorio::layout')
@section('title', 'Ficha clínica')
@section('ambulatorio-catalogos')
    @include('ambulatorio::select2-recursos')
@endsection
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
    <a class="amb-back amb-inline-action" href="{{ route('ambulatorio.index') }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Volver a la agenda</a>
    <section class="amb-hero amb-patient">
        @include('ambulatorio::ficha-identidad')
        <div class="amb-patient-actions">
            <a class="amb-btn amb-small amb-btn-on-blue" data-panel-navegacion="historia" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'historia']) }}#panel-clinico">
                @include('ambulatorio::icono', ['icono' => 'file-earmark-text']) Historia completa
            </a>
            <span class="amb-badge amb-patient-state amb-{{ $cita->estado }}">{{ $estados[$cita->estado] }}</span>
            @if($puedeRegistrarLlegada)
                <form method="post" action="{{ route('ambulatorio.recepcion.update', $cita->id) }}">
                    @csrf
                    <input type="hidden" name="panel" value="{{ $panel }}">
                    <button class="amb-btn amb-primary" name="estado" value="espera">@include('ambulatorio::icono', ['icono' => 'login']) Registrar llegada</button>
                </form>
            @endif
            @foreach($acciones as $estado => $accion)
                <form method="post" action="{{ route('ambulatorio.atencion.update', $cita->id) }}">
                    @csrf
                    <input type="hidden" name="panel" value="{{ $panel }}">
                    <button class="amb-btn amb-primary" name="estado" value="{{ $estado }}" @if($estado === 'atendido') data-confirm="¿Cerrar esta atención?" @endif>
                        @include('ambulatorio::icono', ['icono' => $estado === 'atendido' ? 'check' : 'play']) {{ $accion }}
                    </button>
                </form>
            @endforeach
        </div>
    </section>
    <div class="amb-ficha-grid" data-panel-activo="{{ $panel }}" data-ficha-vista="{{ $vistaDividida ? 'dividida' : 'habitual' }}"
        data-conteos-url="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'fragmento' => 'conteos']) }}">
        <div class="amb-stack amb-ficha-contenido">
            <div id="resumen-paciente" class="amb-contexto-clinico amb-stack" role="region" aria-label="Resumen del paciente">
            <div class="amb-panel amb-resumen-dividido"><div class="amb-panel-head">
                <h2>Resumen del paciente</h2>
            </div></div>
            <section class="amb-panel amb-patient-details">
                <div class="amb-panel-head">
                    <h2>Datos principales del paciente</h2>
                    @if($puedeEditarAntecedentes)
                        <a class="amb-inline-action" data-panel-navegacion="antecedentes" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'antecedentes']) }}#panel-clinico">
                            @include('ambulatorio::icono', ['icono' => 'contact']) Editar datos clínicos
                        </a>
                    @endif
                </div>
                <div class="amb-patient-strip">
                    <span><small>Atención</small><strong>{{ $tipos[$cita->tipo] }} · {{ \Illuminate\Support\Carbon::parse($cita->inicio)->format('d/m/Y H:i') }}</strong></span>
                    <span><small>Profesional</small><strong>{{ $cita->profesional }}</strong></span>
                    <span><small>Consultorio</small><strong>{{ $cita->consultorio ?: 'Sin asignar' }}</strong></span>
                    <span><small>Seguro o convenio</small><strong>{{ $cita->seguro ?: 'Sin registrar' }}</strong>@if($cita->cortesia)<small>Cortesía</small>@endif</span>
                </div>
                <div data-ficha-alergias @unless($completa) data-ficha-fragmento="{{ $urlResumen }}" aria-busy="true" @endunless>
                    @if($completa)
                        @include('ambulatorio::ficha-alergias')
                    @else
                        @include('ambulatorio::ficha-cargando', ['mensaje' => 'Cargando información clínica…'])
                    @endif
                </div>
                <details class="amb-filiacion">
                    <summary><span>@include('ambulatorio::icono', ['icono' => 'contact']) Contacto y domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary>
                    <dl class="amb-filiacion-grid amb-filiacion-contacto">
                        @foreach(['telefono' => 'Teléfono', 'celular' => 'Celular', 'email' => 'Correo electrónico'] as $campo => $etiqueta)
                            <div @class(['amb-filiacion-correo' => $campo === 'email'])>
                                <dt>{{ $etiqueta }}</dt>
                                <dd>{{ filled($cita->{$campo}) && trim($cita->{$campo}) !== '.' ? $cita->{$campo} : 'Sin registrar' }}</dd>
                            </div>
                        @endforeach
                    </dl>
                    <dl class="amb-filiacion-grid amb-filiacion-domicilio">
                        @foreach(['direccion' => 'Dirección', 'ciudad' => 'Ciudad', 'urbanizacion' => 'Urbanización', 'etapa' => 'Etapa', 'manzana' => 'Manzana', 'villa' => 'Villa', 'referencia' => 'Referencia'] as $campo => $etiqueta)
                            @if($campo === 'direccion' || (filled($cita->{$campo}) && trim($cita->{$campo}) !== '.'))
                                <div @class(['amb-filiacion-largo' => in_array($campo, ['direccion', 'referencia'], true)])>
                                    <dt>{{ $etiqueta }}</dt>
                                    <dd>{{ filled($cita->{$campo}) && trim($cita->{$campo}) !== '.' ? $cita->{$campo} : 'Sin registrar' }}</dd>
                                </div>
                            @endif
                        @endforeach
                    </dl>
                </details>
            </section>
            <div data-ficha-visita="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'fragmento' => 'visita']) }}">
                @if($completa)
                    @include('ambulatorio::ficha-visita')
                @else
                    @include('ambulatorio::ficha-cargando', ['mensaje' => 'Cargando visita y plan.'])
                @endif
            </div>
            <div id="antecedentes-paciente" data-ficha-antecedentes>
                @if($completa)
                    @include('ambulatorio::ficha-antecedentes')
                @else
                    <section class="amb-panel amb-antecedentes">
                        <div class="amb-panel-head"><h2>Antecedentes del paciente</h2></div>
                        @include('ambulatorio::ficha-cargando', ['mensaje' => 'Cargando antecedentes.'])
                    </section>
                @endif
            </div>
            <div data-ficha-triaje>
                @if($completa)@include('ambulatorio::ficha-triaje')@endif
            </div>
            </div>
            <div id="panel-clinico" @unless($completa) data-ficha-fragmento="{{ $urlPanel }}" aria-busy="true" @endunless>
                @if($completa)
                    @include('ambulatorio::ficha-panel')
                @else
                    @include('ambulatorio::ficha-cargando', ['mensaje' => 'Cargando sección clínica…'])
                @endif
            </div>
        </div>
        <aside class="amb-stack amb-indice-clinico">
            <details class="amb-selector-secciones" data-selector-secciones @unless($vistaDividida) open @endunless>
                <summary class="amb-selector-secciones-titulo">
                    @include('ambulatorio::icono', ['icono' => 'grid'])
                    <strong>Secciones clínicas</strong>
                    @include('ambulatorio::icono', ['icono' => 'chevron-down'])
                </summary>
                <nav aria-label="Secciones de la historia clínica" class="amb-card-grid">
                    @foreach($tarjetas + ['proximos' => ['Próximos turnos', 'calendar', []]] as $id => [$titulo, $icono, $tiposTarjeta])
                        @php($abiertoHabitual = $id === $panel && !$vistaDividida)
                        <div @class(['amb-clinical-card', 'amb-card-open' => $id === $panel])>
                            <a class="amb-card-principal" data-panel-navegacion="{{ $id }}" data-panel-titulo="{{ $titulo }}"
                                href="{{ $abiertoHabitual ? route('ambulatorio.ficha', $cita->id) : route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $id]).'#panel-clinico' }}"
                                aria-controls="panel-clinico" @if($abiertoHabitual) aria-current="page" aria-label="Cerrar {{ $titulo }}" @endif>
                                <span class="amb-clinical-head">
                                    <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                                    <strong>{{ $titulo }}</strong>
                                </span>
                                @if($id === 'cobertura')
                                    <small>Documentos de esta atención</small>
                                @elseif($tiposTarjeta === [])
                                    <small>Ver agenda del paciente</small>
                                @elseif($completa)
                                    @php($cantidad = $conteos->only($tiposTarjeta)->sum())
                                    <small data-ficha-conteo="{{ $id }}">{{ $cantidad }} {{ $cantidad === 1 ? 'registro' : 'registros' }}</small>
                                @else
                                    <small data-ficha-conteo="{{ $id }}">Cargando…</small>
                                @endif
                                <span class="amb-plus amb-card-plus" aria-hidden="true"></span>
                            </a>
                            <a class="amb-card-ver" data-panel-navegacion="{{ $id }}"
                                href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $id, 'vista' => 'dividida']) }}#panel-clinico"
                                aria-controls="panel-clinico" aria-label="Ver {{ $titulo }} junto al resumen" title="Ver junto al resumen"
                                @if($vistaDividida && $id === $panel) aria-current="page" @endif>
                                @include('ambulatorio::icono', ['icono' => 'eye'])
                            </a>
                        </div>
                    @endforeach
                </nav>
            </details>
            <a class="amb-btn amb-small amb-ir-resumen" href="#resumen-paciente">Resumen del paciente</a>
        </aside>
    </div>
    <dialog class="amb-antecedente-modal" data-antecedente-modal aria-labelledby="amb-antecedente-titulo"></dialog>
    <template data-antecedente-cargando>
        <header class="amb-panel-head">
            <h2 id="amb-antecedente-titulo">Antecedentes</h2>
            <button class="amb-btn amb-small amb-btn-on-blue" type="button" data-cerrar-antecedente aria-label="Cerrar">
                @include('ambulatorio::icono', ['icono' => 'x-circle'])
            </button>
        </header>
        <p class="amb-antecedente-contenido" role="status">Cargando formulario…</p>
    </template>
@endsection
