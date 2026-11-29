@extends('ambulatorio::layout')
@section('title', 'Agenda ambulatoria')
@section('ambulatorio-catalogos')
    <meta name="ambulatorio-catalogos" content="{{ route('ambulatorio.catalogos.opciones') }}">
    <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/css/select2.min.css">
    <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://code.jquery.com/jquery-3.7.1.min.js"
        integrity="sha256-/JqT3SQfawRcv/BIHPThkBvs0OEvtFFmqPF/lYI/Cxo=" crossorigin="anonymous" defer></script>
    <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/js/select2.min.js" defer></script>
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
                <div class="amb-panel-head"><h2>Historia clínica por paciente</h2><a href="{{ route('ambulatorio.index') }}">Limpiar filtros</a></div>
                <form method="post" action="{{ route('ambulatorio.buscar') }}" class="amb-form amb-filters">
                    @csrf
                    <label>Desde<input name="desde" type="date" value="{{ old('desde', $filtros['desde']) }}" required></label>
                    <label>Hasta<input name="hasta" type="date" value="{{ old('hasta', $filtros['hasta']) }}" required></label>
                    <label>Tipo<select name="tipo"><option value="">Todos</option>@foreach($tipos as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['tipo'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                    <label>Estado<select name="estado"><option value="">Todos</option>@foreach($estados as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['estado'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                    <label>Profesional<select name="id_profesional"><option value="">Todos</option>@foreach($profesionales as $persona)<option value="{{ $persona->id }}" @selected(($filtros['id_profesional'] ?? null) == $persona->id)>{{ $persona->name }}</option>@endforeach</select></label>
                    @include('ambulatorio::catalogo-select', ['campo' => 'especialidad', 'etiqueta' => 'Especialidad', 'seleccion' => $filtros['especialidad'] ?? null, 'vacio' => 'Todas'])
                    @include('ambulatorio::catalogo-select', ['campo' => 'seguro', 'etiqueta' => 'Seguro o convenio', 'seleccion' => $filtros['seguro'] ?? null, 'vacio' => 'Todos'])
                    <label>Identificación<input name="amb_documento" maxlength="30" autocomplete="off" value="{{ $filtros['amb_documento'] ?? '' }}"></label>
                    <label>Nombres<input name="amb_nombre" maxlength="80" autocomplete="off" value="{{ $filtros['amb_nombre'] ?? '' }}"></label>
                    <label>Apellidos<input name="amb_apellido" maxlength="80" autocomplete="off" value="{{ $filtros['amb_apellido'] ?? '' }}"></label>
                    <button class="amb-btn amb-primary">Buscar</button>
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
                                                    <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => $laboratorio ? 'laboratorio' : 'resumen']) }}">{{ $laboratorio ? 'Ver laboratorio' : 'Abrir ficha' }}</a>
                                                    @unless($laboratorio)
                                                        <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => 'bitacora']) }}">Bitácora</a>
                                                    @endunless
                                            @endcan
                                            @can('permiso', ['ambulatorio.index', 'actualizar'])
                                                @if(isset($recepcion[$turno->estado]))
                                                    <details class="amb-row-actions">
                                                        <summary>Gestionar</summary>
                                                        @if(in_array($turno->estado, ['agendado', 'confirmado'], true))
                                                            <details class="amb-reschedule">
                                                                <summary>Reprogramar</summary>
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
                                                                    <button class="amb-btn amb-small">Confirmar cambio</button>
                                                                </form>
                                                            </details>
                                                        @endif
                                                        @foreach($recepcion[$turno->estado] as $estado => $accion)
                                                            <form method="post" action="{{ route('ambulatorio.recepcion.update', $turno->id) }}">
                                                                @csrf
                                                                <button class="amb-btn amb-small" name="estado" value="{{ $estado }}" @if($estado !== 'espera') data-confirm="¿{{ $accion }}?" @endif>{{ $accion }}</button>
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
                @include('ambulatorio::paginas', ['paginas' => $turnos])
            @endif
        </section>
    </div>
@endsection
