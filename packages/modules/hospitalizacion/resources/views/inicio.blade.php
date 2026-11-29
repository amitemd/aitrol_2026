@extends('hospitalizacion::layout')
@section('title', 'Área médica y hospitalización')
@section('content')
    <section class="amb-hero hosp-home-hero">
        <div>
            <h1>Área médica y hospitalización</h1>
            <p>Gestiona el ingreso, la estancia y la atención del paciente por servicio.</p>
        </div>
        <div class="hosp-jornada">
            @include('ambulatorio::icono', ['icono' => 'calendar'])
            <div><small>Jornada hospitalaria</small><strong>{{ ucfirst($jornada) }}</strong></div>
        </div>
    </section>
    <div class="hosp-home-grid @if($camas === null) hosp-without-reception @endif">
        @if($camas !== null)
            <a class="amb-calendar hosp-reception-card" href="{{ route('hospitalizacion.recepcion') }}">
                <span class="hosp-reception-icon">@include('ambulatorio::icono', ['icono' => 'grid'])</span>
                <div class="hosp-reception-body">
                    <h2>Recepción y gestión de camas</h2>
                    <p>Registra ingresos, consulta la ocupación y asigna camas por unidad.</p>
                    <div class="hosp-home-stats">
                        <div><strong>{{ $camas->get('disponible', 0) }}</strong><small>Disponibles</small></div>
                        <div><strong>{{ $camas->get('ocupada', 0) }}</strong><small>Ocupadas</small></div>
                        <div><strong>{{ $camas->get('limpieza', 0) }}</strong><small>En limpieza</small></div>
                    </div>
                    <div class="hosp-reception-link">Ir a recepción @include('ambulatorio::icono', ['icono' => 'arrow-right'])</div>
                </div>
            </a>
        @endif
        <section class="amb-panel">
            <div class="amb-panel-head"><h2>Servicios hospitalarios</h2></div>
            @if($areas === [])
                <div class="amb-empty"><p>Tu perfil aún no tiene servicios hospitalarios asignados.</p></div>
            @else
                <div class="hosp-service-grid">
                    @foreach($areas as $area => [$nombre, $descripcion, $icono, $tono])
                        <a class="amb-shortcut hosp-service hosp-{{ $tono }}" href="{{ route('hospitalizacion.servicio', $area) }}">
                            <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                            <span><strong>{{ $nombre }}</strong><small>{{ $descripcion }}</small></span>
                            <span class="hosp-chevron">@include('ambulatorio::icono', ['icono' => 'arrow-right'])</span>
                        </a>
                    @endforeach
                </div>
            @endif
        </section>
    </div>
@endsection
