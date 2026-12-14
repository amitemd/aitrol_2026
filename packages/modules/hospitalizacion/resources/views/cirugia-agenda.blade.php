@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoCirugia', 'Flujo')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
@section('title', 'Cirugía')
@section('main-class', 'hosp-main--home')
@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero hosp-ed-hero">
        <div><h1>Cirugía</h1><p>Agenda de quirófanos y seguimiento perioperatorio</p></div>
    </section>
    <nav class="amb-card-grid" aria-label="Acciones de Cirugía">
        @include('hospitalizacion::tarjeta-acciones', [
            'titulo' => 'Cirugías', 'descripcion' => 'Programar intervenciones y consultar los registros anteriores', 'icono' => 'shield-plus',
            'crear' => $puedeProgramar && $quirofanos->isNotEmpty() ? '#programar-cirugia' : null,
            'ruta' => route('hospitalizacion.cirugia.registros'), 'abrirCirugia' => true,
        ])
    </nav>

    <div class="hosp-ed-workspace">
        <section class="amb-panel" id="agenda-quirurgica">
            <div class="amb-panel-head">
                <h2>Agenda quirúrgica</h2>
                <div class="hosp-actions">
                    <a class="amb-btn amb-small" href="{{ route('hospitalizacion.cirugia.index', array_replace($filtros, ['fecha' => $dia->copy()->subDay()->toDateString()])) }}">Día anterior</a>
                    <a class="amb-btn amb-small" href="{{ route('hospitalizacion.cirugia.index') }}">Hoy</a>
                    <a class="amb-btn amb-small" href="{{ route('hospitalizacion.cirugia.index', array_replace($filtros, ['fecha' => $dia->copy()->addDay()->toDateString()])) }}">Día siguiente</a>
                </div>
            </div>
            <form class="amb-form hosp-inline-form" action="{{ route('hospitalizacion.cirugia.index') }}" method="get">
                <label>Fecha<input type="date" name="fecha" value="{{ $dia->toDateString() }}" required></label>
                <label>Quirófano<select name="quirofano"><option value="">Todos</option>
                    @foreach($quirofanos as $sala)<option value="{{ $sala->id }}" @selected((string) ($filtros['quirofano'] ?? '') === (string) $sala->id)>{{ $sala->nombre }}</option>@endforeach
                </select></label>
                <label>Etapa<select name="estado"><option value="">Todas</option>
                    @foreach(Flujo::ESTADOS as $id => $estado)<option value="{{ $id }}" @selected(($filtros['estado'] ?? '') === $id)>{{ $estado }}</option>@endforeach
                </select></label>
                <button class="amb-btn" type="submit">Filtrar</button>
            </form>
            @if($casos->isEmpty())
                <div class="amb-empty"><p>No hay cirugías para la fecha y los filtros seleccionados.</p></div>
            @else
                <div class="amb-table-wrap"><table class="amb-table">
                    <thead><tr><th scope="col">Horario previsto</th><th scope="col">Paciente y procedimiento</th><th scope="col">Quirófano y equipo</th><th scope="col">Etapa</th><th scope="col">Acción</th></tr></thead>
                    <tbody>
                        @foreach($casos as $caso)
                            <tr>
                                <td class="hosp-numeric">@include('hospitalizacion::fecha', ['fecha' => $caso->inicio])<small>Fin @include('hospitalizacion::fecha', ['fecha' => $caso->fin])</small></td>
                                <td><strong>{{ trim($caso->nombre.' '.$caso->apellido) }}</strong><small>{{ $caso->contenido['procedimiento'] }}</small></td>
                                <td>{{ $caso->quirofano }}<small>{{ $caso->cirujano }} · {{ $caso->anestesia }}</small></td>
                                <td><span @class(['hosp-status', 'hosp-status-'.$caso->prioridad])>{{ Flujo::ESTADOS[$caso->estado] }}</span><small>{{ Hospital::PRIORIDADES[$caso->prioridad] }}</small></td>
                                <td><a class="amb-btn amb-small" href="{{ route('hospitalizacion.cirugia.ficha', $caso->id) }}">Abrir caso</a></td>
                            </tr>
                        @endforeach
                    </tbody>
                </table></div>
                @include('hospitalizacion::paginacion', ['pagina' => $casos, 'ancla' => 'agenda-quirurgica'])
            @endif
        </section>
        <aside class="hosp-ed-sidebar">
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Quirófanos</h2></div>
                <div class="hosp-copy">
                    @forelse($quirofanos as $sala)<p>{{ $sala->nombre }}</p>
                    @empty<p class="amb-muted">Registra un quirófano para poder programar.</p>@endforelse
                </div>
                @can('permiso', [Hospital::permiso('cirugia'), 'actualizar'])
                    <form class="amb-form" method="post" action="{{ route('hospitalizacion.cirugia.quirofano') }}">
                        @csrf
                        <label>Nombre del quirófano<input name="nombre" maxlength="60" placeholder="Ej. Quirófano 1" required></label>
                        <div><button class="amb-btn" type="submit">Registrar quirófano</button></div>
                    </form>
                @endcan
            </section>
        </aside>
    </div>
    @if($puedeProgramar && $quirofanos->isNotEmpty())
        <dialog class="hosp-surgery-dialog" data-hosp-surgery-dialog aria-labelledby="titulo-programacion"></dialog>
        <section class="amb-panel" id="programar-cirugia" @if($seleccion || $errors->hasAny(['estancia', 'procedimiento', 'inicio', 'quirofano', 'cirujano', 'anestesia', 'preparacion', 'duracion', 'limpieza'])) data-hosp-surgery-auto @endif>
            <div class="amb-panel-head"><h2 id="titulo-programacion">Programar cirugía</h2><button class="amb-btn amb-small" type="button" data-hosp-surgery-close hidden>Cerrar</button></div>
            @if($errors->hasAny(['estancia', 'procedimiento', 'inicio', 'quirofano', 'cirujano', 'anestesia', 'preparacion', 'duracion', 'limpieza']))
                <ul class="amb-alert amb-error" role="alert">@foreach($errors->all() as $error)<li>{{ $error }}</li>@endforeach</ul>
            @endif
            <form class="amb-form hosp-form-grid" method="post" action="{{ route('hospitalizacion.cirugia.programar') }}">
                @csrf
                <input type="hidden" name="clave" value="{{ old('clave', (string) \Illuminate\Support\Str::uuid()) }}">
                <label>Paciente con estancia activa
                    <select name="estancia" data-hosp-surgery-search="{{ route('hospitalizacion.cirugia.buscar') }}">
                        <option value=""></option>
                        @if($seleccion)<option value="{{ $seleccion->id }}" selected>#{{ $seleccion->id }} · {{ trim($seleccion->nombre.' '.$seleccion->apellido) }}</option>@endif
                    </select>
                </label>
                <label data-hosp-surgery-manual>Número de estancia<input name="estancia_manual" type="number" min="1"></label>
                <label>Procedimiento previsto<input name="procedimiento" value="{{ old('procedimiento') }}" maxlength="180" required></label>
                <label>Sitio o lateralidad<input name="sitio" value="{{ old('sitio') }}" maxlength="100"></label>
                <label>Prioridad<select name="prioridad">
                    @foreach(Hospital::PRIORIDADES as $id => $prioridad)<option value="{{ $id }}" @selected(old('prioridad') === $id)>{{ $prioridad }}</option>@endforeach
                </select></label>
                @include('hospitalizacion::cirugia-horario')
                <div class="hosp-wide hosp-surgery-availability" data-hosp-surgery-availability="{{ route('hospitalizacion.cirugia.disponibilidad') }}" hidden>
                    <button class="amb-btn amb-small" type="button" data-hosp-surgery-check>Consultar cruces de agenda</button>
                    <p class="amb-muted" role="status" data-hosp-surgery-status></p>
                    <div class="hosp-actions" data-hosp-surgery-slots></div>
                </div>
                <label class="hosp-wide">Indicación y observaciones<textarea name="indicacion" rows="2" maxlength="4000">{{ old('indicacion') }}</textarea></label>
                <div class="hosp-wide"><button class="amb-btn amb-primary" type="submit">Guardar programación</button></div>
            </form>
        </section>
    @endif
@endsection
