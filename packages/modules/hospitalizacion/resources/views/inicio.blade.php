@extends('hospitalizacion::layout')
@section('title', 'Área médica y hospitalización')
@section('main-class', 'hosp-main--home')
@section('content')
    <section class="amb-hero hosp-home-hero">
        <div class="hosp-home-title">
            <h1>Área médica y hospitalización</h1>
            <p>Gestiona el ingreso, la estancia y la atención del paciente por servicio.</p>
        </div>
        <div class="hosp-jornada">
            @include('ambulatorio::icono', ['icono' => 'calendar'])
            <div><small>Jornada hospitalaria</small><strong>{{ ucfirst($jornada) }}</strong></div>
        </div>
        @can('permiso', ['hospitalizacion.recepcion', 'leer'])
            @can('permiso', ['hospitalizacion.camas', 'escribir'])
                <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.camas.configurar') }}">@include('ambulatorio::icono', ['icono' => 'adjust']) Configurar salas, habitaciones y camas</a>
            @endcan
        @endcan
    </section>
    <div class="hosp-home-grid @if($camas === null) hosp-without-reception @endif">
        @if($camas !== null)
            <a class="hosp-reception-card" href="{{ route('hospitalizacion.recepcion') }}" aria-labelledby="hosp-reception-title">
                <span class="hosp-reception-icon">@include('ambulatorio::icono', ['icono' => 'bed'])</span>
                <div class="hosp-reception-intro">
                    <h2 id="hosp-reception-title">Recepción y gestión de camas</h2>
                    <p>Registra ingresos, consulta la ocupación y asigna camas por unidad.</p>
                </div>
                <div class="hosp-home-stats">
                    <div><strong>{{ $camas->get('disponible', 0) }}</strong><small class="hosp-stat-available">Disponibles</small></div>
                    <div><strong>{{ $camas->get('ocupada', 0) }}</strong><small class="hosp-stat-occupied">Ocupadas</small></div>
                    <div><strong>{{ $camas->get('limpieza', 0) }}</strong><small class="hosp-stat-cleaning">En limpieza</small></div>
                </div>
                <span class="hosp-reception-link">Ir a recepción @include('ambulatorio::icono', ['icono' => 'arrow-right'])</span>
            </a>
        @endif
        <section class="hosp-home-services" aria-labelledby="hosp-services-title">
            <div class="hosp-home-services-head">
                <h2 id="hosp-services-title">Servicios hospitalarios</h2>
                @if(count($areas) > 0)
                    <span class="hosp-service-count">{{ count($areas) }} {{ count($areas) === 1 ? 'área disponible' : 'áreas disponibles' }}</span>
                @endif
            </div>
            @if($areas === [])
                <div class="amb-empty"><p>Tu perfil aún no tiene servicios hospitalarios asignados.</p></div>
            @else
                <ul class="hosp-home-service-grid">
                    @foreach($areas as $area => [$nombre, $descripcion, $icono, $tono])
                        <li>
                            <a class="hosp-home-service hosp-{{ $tono }}" href="{{ route('hospitalizacion.servicio', $area) }}">
                                <span class="hosp-service-icon">@include('ambulatorio::icono', ['icono' => $icono])</span>
                                <span class="hosp-service-copy"><strong>{{ $nombre }}</strong><small>{{ $descripcion }}</small></span>
                                <span class="hosp-chevron">@include('ambulatorio::icono', ['icono' => 'arrow-right'])</span>
                            </a>
                        </li>
                    @endforeach
                </ul>
            @endif
        </section>
    </div>
@endsection
