@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoEmergencia', 'Flujo')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
@use('Illuminate\Support\Carbon')

@section('title', 'Emergencia')
@section('main-class', 'hosp-main--home')

@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero hosp-ed-hero">
        <div>
            <h1>Emergencia</h1>
            <p>Pacientes activos, prioridad de triaje y etapa de atención.</p>
        </div>
        <div class="hosp-actions">
            <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.emergencia.registros') }}">Registros previos</a>
            <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.emergencia.index', array_filter(['fase' => $fase])) }}">@include('ambulatorio::icono', ['icono' => 'clock']) Actualizar cola</a>
            @can('permiso', ['hospitalizacion.recepcion', 'leer'])
                @can('permiso', ['hospitalizacion.recepcion', 'escribir'])
                    <a class="amb-btn amb-primary" href="{{ route('hospitalizacion.recepcion', ['unidad' => 'emergencia', 'desde_emergencia' => 1]) }}">
                        @include('ambulatorio::icono', ['icono' => 'plus']) Nuevo ingreso
                    </a>
                @endcan
            @endcan
        </div>
    </section>
    <nav class="hosp-ed-filters" aria-label="Filtrar cola por etapa">
        @foreach(['' => 'Todos los activos', ...Flujo::FASES] as $id => $nombre)
            <a class="hosp-ed-filter" href="{{ route('hospitalizacion.emergencia.index', array_filter(['fase' => $id])) }}" @if(($fase ?? '') === $id) aria-current="page" @endif>
                <span>{{ $nombre }}</span><strong>{{ $id === '' ? $conteos->sum() : $conteos->get($id, 0) }}</strong>
            </a>
        @endforeach
        <a class="hosp-ed-filter" href="{{ route('hospitalizacion.emergencia.index', ['fase' => 'salidas']) }}" @if($fase === 'salidas') aria-current="page" @endif>
            <span>Salidas recientes</span>@include('ambulatorio::icono', ['icono' => 'login'])
        </a>
    </nav>
    <section class="amb-panel hosp-ed-panel" id="cola">
        <div class="amb-panel-head">
            <h2>{{ $fase === 'salidas' ? 'Salidas de Emergencia' : 'Cola clínica' }}</h2>
            @if($fase === 'salidas')
                <span>Últimos 7 días</span>
            @else
                <span>Actualizada a las {{ $ahora->copy()->timezone(config('auditoria.zona_horaria'))->format('H:i') }}</span>
            @endif
        </div>
        @if($pacientes->isEmpty())
            <div class="amb-empty"><p>No hay pacientes en esta vista.</p></div>
        @else
            <ul class="hosp-ed-list" role="list">
                @foreach($pacientes as $fila)
                    <li>
                        @if($fase === 'salidas')
                            <a class="hosp-ed-row hosp-ed-row--salida" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $fila->id, 'panel' => 'historial']) }}">
                                <span class="hosp-ed-name"><strong>{{ trim($fila->nombre.' '.$fila->apellido) }}</strong><small>Estancia #{{ $fila->id }}</small></span>
                                <span class="hosp-ed-stage">{{ $fila->tipo === 'egreso' ? 'Egreso' : 'Traslado a '.Hospital::UNIDADES[$fila->unidad] }}</span>
                                <span class="hosp-ed-time">@include('hospitalizacion::fecha', ['fecha' => $fila->created_at])</span>
                                <span class="hosp-ed-open" aria-hidden="true">@include('ambulatorio::icono', ['icono' => 'arrow-right'])</span>
                            </a>
                        @else
                        <a class="hosp-ed-row" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $fila->id, 'panel' => match ($fila->fase) { 'sin_triaje' => 'triaje', 'espera' => 'valoracion', default => 'historial' }]) }}">
                            <span class="hosp-ed-priority hosp-ed-level-{{ $fila->nivel ?? 0 }}">
                                {{ $fila->nivel ? $fila->nivel.' · '.Flujo::NIVELES[$fila->nivel] : 'Sin clasificar' }}
                            </span>
                            <span class="hosp-ed-name">
                                <strong>{{ trim($fila->nombre.' '.$fila->apellido) }}</strong>
                                <small>Estancia #{{ $fila->id }} · {{ $fila->codigo ? 'Hab. '.$fila->habitacion.' · Cama '.$fila->codigo : 'Sin cama asignada' }}</small>
                            </span>
                            <span class="hosp-ed-stage">{{ Flujo::FASES[$fila->fase] }}</span>
                            <span class="hosp-ed-time">
                                <strong>{{ max(0, (int) Carbon::parse($fila->llegada)->diffInMinutes($ahora)) }} min</strong>
                                <small>En Emergencia</small>
                            </span>
                            <span class="hosp-ed-open" aria-hidden="true">@include('ambulatorio::icono', ['icono' => 'arrow-right'])</span>
                        </a>
                        @endif
                    </li>
                @endforeach
            </ul>
            @include('hospitalizacion::paginacion', ['pagina' => $pacientes, 'ancla' => 'cola'])
        @endif
    </section>
@endsection
