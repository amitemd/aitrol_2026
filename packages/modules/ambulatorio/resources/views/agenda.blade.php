@extends('ambulatorio::layout')
@section('title', 'Agenda ambulatoria')
@section('ambulatorio-catalogos')
    <meta name="ambulatorio-catalogos" content="{{ route('ambulatorio.catalogos.opciones') }}">
    @include('ambulatorio::select2-recursos')
@endsection
@section('content')
    <section class="amb-agenda-cards" aria-label="Agenda ambulatoria">
        <a href="{{ route('ambulatorio.index') }}" class="amb-calendar">
            <div class="amb-calendar-head">@include('ambulatorio::icono', ['icono' => 'calendar']) <h1>Agenda del día</h1></div>
            <span class="amb-date-line">
                <strong>{{ \Illuminate\Support\Carbon::parse($hoy)->format('d') }}</strong>
                <span>{{ ucfirst(\Illuminate\Support\Carbon::parse($hoy)->locale('es')->isoFormat('dddd')) }}<small>{{ \Illuminate\Support\Carbon::parse($hoy)->locale('es')->isoFormat('MMMM [de] YYYY') }}</small></span>
            </span>
            <span>{{ $conteos->get('agendado', 0) + $conteos->get('confirmado', 0) }} agendados · {{ $conteos->get('espera', 0) }} en espera</span>
        </a>
        <div class="amb-agenda-shortcuts">
            <a class="amb-shortcut" href="{{ route('ambulatorio.index', ['vista' => 'semana']) }}">
                <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => 'grid'])</span>
                <span><strong>Agenda semanal</strong><small>Turnos de los próximos 7 días</small></span>
            </a>
            <a class="amb-shortcut" href="{{ route('ambulatorio.index') }}#turnos">
                <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => 'users'])</span>
                <span><strong>Pacientes del día</strong><small>{{ $conteos->get('atencion', 0) }} en atención · {{ $conteos->get('atendido', 0) }} atendidos</small></span>
            </a>
            @if($pendientes !== null)
                <a class="amb-shortcut" href="{{ route('ambulatorio.index', ['vista' => 'laboratorio']) }}">
                    <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => 'droplet'])</span>
                    <span><strong>Laboratorio</strong><small>{{ $pendientes }} órdenes pendientes</small></span>
                </a>
            @endif
            <a class="amb-shortcut" href="{{ $laboratorio ? route('ambulatorio.index').'#busqueda-paciente' : '#busqueda-paciente' }}">
                <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => 'clipboard2-pulse'])</span>
                <span><strong>Buscar paciente</strong><small>Acceder a la historia clínica desde un turno</small></span>
            </a>
            @can('permiso', ['ambulatorio.ficha', 'leer'])
                @foreach(\Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio::TIPOS as $recurso => [$titulo, $icono])
                    <a class="amb-shortcut" href="{{ route('ambulatorio.recursos.index', $recurso) }}">
                        <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                        <strong>{{ $titulo }}</strong>
                    </a>
                @endforeach
            @endcan
            @can('permiso', ['ambulatorio.index', 'escribir'])
                <a class="amb-shortcut" href="#nuevo-turno" data-abrir-turno>
                    <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => 'calendar'])</span>
                    <span><strong>Nuevo turno</strong><small>Agendar consulta o procedimiento</small></span>
                </a>
            @endcan
        </div>
    </section>
    @can('permiso', ['ambulatorio.index', 'escribir'])
        <details id="nuevo-turno" class="amb-panel amb-new" @if(old('inicio') || old('tipo_documento')) open @endif>
            <summary class="amb-panel-head"><h2>Nuevo turno</h2><span class="amb-plus" aria-hidden="true"></span></summary>
            @include('ambulatorio::turno-form')
        </details>
    @endcan

    <div class="amb-stack">
        @unless($laboratorio)
            <section class="amb-panel amb-filter-panel" id="busqueda-paciente">
                <div class="amb-panel-head"><h2>Historia clínica por paciente</h2><a class="amb-inline-action" href="{{ route('ambulatorio.index') }}">@include('ambulatorio::icono', ['icono' => 'x-circle']) Limpiar filtros</a></div>
                <form method="post" action="{{ route('ambulatorio.buscar') }}" class="amb-form amb-filters" data-tabla-filtro="turnos">
                    @csrf
                    <label>Desde<input name="desde" type="date" value="{{ old('desde', $filtros['desde']) }}" required></label>
                    <label>Hasta<input name="hasta" type="date" value="{{ old('hasta', $filtros['hasta']) }}" required></label>
                    <label>Tipo<select name="tipo"><option value="">Todos</option>@foreach($tipos as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['tipo'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                    <label>Estado<select name="estado"><option value="">Todos</option>@foreach($estados as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['estado'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                    <label>Profesional<select name="id_profesional"><option value="">Todos</option>@foreach($profesionales as $persona)<option value="{{ $persona->id }}" @selected(($filtros['id_profesional'] ?? null) == $persona->id)>{{ $persona->name }}</option>@endforeach</select></label>
                    @include('ambulatorio::catalogo-select', ['campo' => 'especialidad', 'etiqueta' => 'Especialidad', 'seleccion' => $filtros['especialidad'] ?? null, 'vacio' => 'Todas'])
                    @include('ambulatorio::catalogo-select', ['campo' => 'seguro', 'etiqueta' => 'Seguro o convenio', 'seleccion' => $filtros['seguro'] ?? null, 'vacio' => 'Todos'])
                    <label>Identificación<input name="amb_documento" maxlength="30" autocomplete="off" value="{{ $filtros['amb_documento'] ?? '' }}"></label>
                    <label>Nombres y apellidos<input name="amb_paciente" maxlength="160" autocomplete="off" value="{{ $filtros['amb_paciente'] ?? trim(($filtros['amb_nombre'] ?? '').' '.($filtros['amb_apellido'] ?? '')) }}"></label>
                    <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'search']) Buscar</button>
                </form>
            </section>
        @endunless

        <section class="amb-panel" id="turnos">
            <div class="amb-panel-head">
                <h2>{{ $laboratorio ? 'Órdenes de laboratorio pendientes' : 'Resultados de la búsqueda' }}</h2>
                <span>{{ $laboratorio ? $pendientes.' órdenes' : \Illuminate\Support\Carbon::parse($filtros['desde'])->format('d/m/Y').' – '.\Illuminate\Support\Carbon::parse($filtros['hasta'])->format('d/m/Y') }}</span>
            </div>
            @if($turnos->isEmpty())
                <div class="amb-empty">
                    <span class="amb-icon-tile">@include('ambulatorio::icono', ['icono' => $laboratorio ? 'droplet' : 'calendar'])</span>
                    <h3>{{ $laboratorio ? 'Sin órdenes pendientes' : 'Sin turnos para estos filtros' }}</h3>
                    @unless($laboratorio)<p>Elige otra fecha o registra un turno.</p>@endunless
                </div>
            @else
                <div class="amb-table-wrap">
                    <table class="amb-table">
                        <thead><tr><th scope="col">Fecha y hora</th><th scope="col">Paciente</th><th scope="col">Atención</th><th scope="col">Seguro o convenio</th><th scope="col">Profesional</th><th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead>
                        <tbody>
                            @foreach($turnos as $turno)
                                <tr>
                                    <td><strong>{{ substr($turno->inicio, 11, 5) }}–{{ substr($turno->fin, 11, 5) }}</strong><small>{{ \Illuminate\Support\Carbon::parse($turno->inicio)->format('d/m/Y') }}</small></td>
                                    <td>
                                        <strong>{{ trim($turno->nombre.' '.$turno->apellido) }}</strong>
                                        <small>{{ $turno->identificacion }} @if($turno->fecha_nacimiento) · {{ \Illuminate\Support\Carbon::parse($turno->fecha_nacimiento)->format('d/m/Y') }} @endif</small>
                                    </td>
                                    <td>{{ $tipos[$turno->tipo] }}<small>{{ $turno->especialidad ?: $turno->consultorio }}</small></td>
                                    <td>{{ $turno->seguro ?: '—' }} @if($turno->cortesia)<small>Cortesía</small>@endif</td>
                                    <td>{{ $turno->profesional }}</td>
                                    <td><span class="amb-badge amb-{{ $turno->estado }}">{{ $estados[$turno->estado] }}</span></td>
                                    <td>
                                        <div class="amb-actions">
                                            @can('permiso', ['ambulatorio.ficha', 'leer'])
                                                    <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => $laboratorio ? 'laboratorio' : 'resumen']) }}">@include('ambulatorio::icono', ['icono' => $laboratorio ? 'droplet' : 'file-earmark-text']) {{ $laboratorio ? 'Ver laboratorio' : 'Abrir ficha' }}</a>
                                                    @unless($laboratorio)
                                                        <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => 'bitacora']) }}">@include('ambulatorio::icono', ['icono' => 'clock']) Bitácora</a>
                                                        @can('permiso', ['ambulatorio.triaje', 'escribir'])
                                                            @if(in_array($turno->estado, ['espera', 'atencion'], true))
                                                                <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => 'triaje']) }}">@include('ambulatorio::icono', ['icono' => 'activity']) Registrar triaje</a>
                                                            @endif
                                                        @endcan
                                                    @endunless
                                            @endcan
                                            @can('permiso', ['ambulatorio.index', 'actualizar'])
                                                @if(isset($recepcion[$turno->estado]))
                                                    <details class="amb-row-actions">
                                                        <summary><span>@include('ambulatorio::icono', ['icono' => 'adjust']) Gestionar</span><span class="amb-plus" aria-hidden="true"></span></summary>
                                                        @if(in_array($turno->estado, ['agendado', 'confirmado'], true))
                                                            <details class="amb-reschedule">
                                                                <summary><span>@include('ambulatorio::icono', ['icono' => 'calendar']) Reprogramar</span><span class="amb-plus" aria-hidden="true"></span></summary>
                                                                <form method="post" action="{{ route('ambulatorio.turnos.reprogramar', $turno->id) }}" class="amb-form">
                                                                    @csrf
                                                                    <input type="hidden" name="revision" value="{{ $turno->revision }}">
                                                                    <label>Profesional<select name="id_profesional" required>
                                                                        @foreach($profesionales as $profesional)
                                                                            <option value="{{ $profesional->id }}" @selected($profesional->id == $turno->id_profesional)>{{ $profesional->name }}</option>
                                                                        @endforeach
                                                                    </select></label>
                                                                    <label>Fecha y hora<input name="inicio" type="datetime-local" required value="{{ str_replace(' ', 'T', substr($turno->inicio, 0, 16)) }}"></label>
                                                                    <label>Duración (min)<input name="duracion" type="number" min="5" max="480" required value="{{ (int) \Illuminate\Support\Carbon::parse($turno->inicio)->diffInMinutes(\Illuminate\Support\Carbon::parse($turno->fin)) }}"></label>
                                                                    @include('ambulatorio::catalogo-select', ['campo' => 'consultorio', 'etiqueta' => 'Consultorio o quirófano', 'seleccion' => $turno->consultorio])
                                                                    <button class="amb-btn amb-small" type="submit">@include('ambulatorio::icono', ['icono' => 'check']) Confirmar cambio</button>
                                                                </form>
                                                            </details>
                                                        @endif
                                                        @foreach($recepcion[$turno->estado] as $estado => $accion)
                                                            <form method="post" action="{{ route('ambulatorio.recepcion.update', $turno->id) }}">
                                                                @csrf
                                                                <button class="amb-btn amb-small" name="estado" value="{{ $estado }}" @if($estado !== 'espera') data-confirm="¿{{ $accion }}?" @endif>
                                                                    @include('ambulatorio::icono', ['icono' => match($estado) { 'espera' => 'login', 'confirmado' => 'check', 'ausente' => 'clock', default => 'x-circle' }])
                                                                    {{ $accion }}
                                                                </button>
                                                            </form>
                                                        @endforeach
                                                    </details>
                                                @endif
                                            @endcan
                                        </div>
                                    </td>
                                </tr>
                            @endforeach
                        </tbody>
                    </table>
                </div>
            @endif
            @include('ambulatorio::paginas', ['paginas' => $turnos])
        </section>
    </div>
@endsection
