@extends('ambulatorio::layout')
@section('title', 'Agenda ambulatoria')
@section('section', 'Agenda')
@section('content')
    <section class="amb-hero">
        <div>
            <span class="amb-hero-label">Consultorios</span>
            <h1>Agenda ambulatoria</h1>
            <p>{{ ucfirst(\Illuminate\Support\Carbon::parse($hoy)->locale('es')->isoFormat('dddd, D [de] MMMM [de] YYYY')) }}</p>
        </div>
        @can('permiso', ['ambulatorio.index', 'escribir'])
            <a class="amb-btn amb-primary" href="#nuevo-turno">＋ Nuevo turno</a>
        @endcan
    </section>

    <section class="amb-stats" aria-label="Actividad de hoy">
        @foreach ([
            ['calendar', 'Agendados hoy', $conteos->get('agendado', 0)],
            ['clock', 'En espera', $conteos->get('espera', 0)],
            ['activity', 'En atención', $conteos->get('atencion', 0)],
            ['check', 'Atendidos hoy', $conteos->get('atendido', 0)]
        ] as [$icono, $titulo, $total])
            <article class="amb-stat">
                <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                <div><span>{{ $titulo }}</span><strong>{{ $total }}</strong></div>
            </article>
        @endforeach
    </section>

    <div class="amb-agenda-grid">
        <div class="amb-stack">
            @unless($laboratorio)
                <section class="amb-panel">
                    <div class="amb-panel-head"><h2>Buscar turnos y pacientes</h2><a href="{{ route('ambulatorio.index') }}">Limpiar filtros</a></div>
                    <form method="post" action="{{ route('ambulatorio.buscar') }}" class="amb-form amb-filters">
                        @csrf
                        <label>Desde<input name="desde" type="date" value="{{ old('desde', $filtros['desde']) }}" required></label>
                        <label>Hasta<input name="hasta" type="date" value="{{ old('hasta', $filtros['hasta']) }}" required></label>
                        <label>Tipo<select name="tipo"><option value="">Todos</option>@foreach($tipos as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['tipo'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                        <label>Estado<select name="estado"><option value="">Todos</option>@foreach($estados as $id => $nombre)<option value="{{ $id }}" @selected(($filtros['estado'] ?? '') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                        <label>Profesional<select name="id_profesional"><option value="">Todos</option>@foreach($profesionales as $persona)<option value="{{ $persona->id }}" @selected(($filtros['id_profesional'] ?? null) == $persona->id)>{{ $persona->name }}</option>@endforeach</select></label>
                        <label>Especialidad<input name="especialidad" maxlength="100" value="{{ $filtros['especialidad'] ?? '' }}"></label>
                        <label>Seguro o convenio<input name="seguro" maxlength="100" value="{{ $filtros['seguro'] ?? '' }}"></label>
                        <label>Identificación<input name="amb_documento" maxlength="30" autocomplete="off" value="{{ $filtros['amb_documento'] ?? '' }}"></label>
                        <label>Nombres<input name="amb_nombre" maxlength="80" autocomplete="off" value="{{ $filtros['amb_nombre'] ?? '' }}"></label>
                        <label>Apellidos<input name="amb_apellido" maxlength="80" autocomplete="off" value="{{ $filtros['amb_apellido'] ?? '' }}"></label>
                        <button class="amb-btn amb-primary">Buscar</button>
                    </form>
                </section>
            @endunless

            <section class="amb-panel" id="turnos">
                <div class="amb-panel-head">
                    <h2>{{ $laboratorio ? 'Órdenes de laboratorio pendientes' : 'Listado de turnos' }}</h2>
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
                            <thead><tr><th scope="col">Fecha y hora</th><th scope="col">Paciente</th><th scope="col">Atención</th><th scope="col">Profesional</th><th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead>
                            <tbody>
                                @foreach($turnos as $turno)
                                    <tr>
                                        <td><strong>{{ substr($turno->inicio, 11, 5) }}–{{ substr($turno->fin, 11, 5) }}</strong><small>{{ \Illuminate\Support\Carbon::parse($turno->inicio)->format('d/m/Y') }}</small></td>
                                        <td><strong>{{ trim($turno->nombre.' '.$turno->apellido) }}</strong><small>{{ $turno->identificacion }}</small></td>
                                        <td>{{ $tipos[$turno->tipo] }}<small>{{ $turno->seguro ?: ($turno->especialidad ?: $turno->consultorio) }}</small></td>
                                        <td>{{ $turno->profesional }}</td>
                                        <td><span class="amb-badge amb-{{ $turno->estado }}">{{ $estados[$turno->estado] }}</span></td>
                                        <td>
                                            <div class="amb-actions">
                                                @can('permiso', ['ambulatorio.ficha', 'leer'])
                                                    <a class="amb-btn amb-small" href="{{ route('ambulatorio.ficha', ['turno' => $turno->id, 'panel' => $laboratorio ? 'laboratorio' : 'resumen']) }}">{{ $laboratorio ? 'Ver laboratorio' : 'Abrir ficha' }}</a>
                                                @endcan
                                                @can('permiso', ['ambulatorio.index', 'actualizar'])
                                                    @if(isset($recepcion[$turno->estado]))
                                                        <details class="amb-row-actions">
                                                            <summary>Gestionar</summary>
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

        <aside class="amb-stack">
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Accesos rápidos</h2></div>
                <div class="amb-quick">
                    <a href="{{ route('ambulatorio.index') }}">@include('ambulatorio::icono', ['icono' => 'users']) <span>Pacientes del día</span><b aria-hidden="true">›</b></a>
                    <a href="{{ route('ambulatorio.index', ['vista' => 'semana']) }}">@include('ambulatorio::icono', ['icono' => 'grid']) <span>Agenda de los próximos 7 días</span><b aria-hidden="true">›</b></a>
                    @if($pendientes !== null)
                        <a href="{{ route('ambulatorio.index', ['vista' => 'laboratorio']) }}">@include('ambulatorio::icono', ['icono' => 'droplet']) <span>Laboratorio<small>{{ $pendientes }} órdenes pendientes</small></span><b aria-hidden="true">›</b></a>
                    @endif
                </div>
            </section>
            @can('permiso', ['ambulatorio.index', 'escribir'])
                <details id="nuevo-turno" class="amb-panel amb-new" @if(old('inicio') || old('tipo_documento')) open @endif>
                    <summary class="amb-panel-head"><h2>Nuevo turno</h2><span class="amb-plus" aria-hidden="true"></span></summary>
                    @include('ambulatorio::turno-form')
                </details>
            @endcan
        </aside>
    </div>
@endsection
