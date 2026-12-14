@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
@section('title', $config[0].' · Registro')
@section('main-class', 'hosp-main--home')
@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero">
        <div><span class="amb-hero-label">{{ $config[0] }} · Registro #{{ $registro->id }}</span>
            <h1>{{ $registro->contenido['titulo'] }}</h1>
            <p>{{ trim($registro->nombre.' '.$registro->apellido) }} · Estancia #{{ $registro->id_estancia }} · {{ Flujo::UNIDADES[$registro->unidad] }}</p>
        </div>
        @php
            $rutaBandeja = in_array($area, ['emergencia', 'cirugia'], true)
                ? route('hospitalizacion.'.$area.'.registros', ['estancia' => $registro->id_estancia, 'modo' => 'consulta'])
                : route('hospitalizacion.servicio', [$area, 'estancia' => $registro->id_estancia, 'modo' => 'consulta']);
        @endphp
        <a class="amb-btn amb-btn-on-blue" href="{{ $rutaBandeja }}">Volver a la bandeja</a>
    </section>
    <div class="amb-ficha-grid hosp-espacio-estancia hosp-ficha-por-servicio">
    <div class="amb-stack amb-ficha-contenido">
    <section class="amb-panel">
        <div class="amb-panel-head"><h2>Detalle del registro</h2>
            <div class="hosp-actions">
                <span class="hosp-status hosp-status-{{ $registro->prioridad }}">{{ Flujo::PRIORIDADES[$registro->prioridad] }}</span>
                <span class="hosp-status hosp-status-{{ $registro->estado }}">{{ Flujo::TAREAS[$registro->estado] }}</span>
            </div>
        </div>
        <div class="hosp-copy"><p class="amb-catalog-detail">{{ $registro->contenido['detalle'] }}</p></div>
        @if(! empty($registro->contenido['campos']))
            <dl class="hosp-facts">
                @foreach($registro->contenido['campos'] as $campo => $valor)
                    <div><dt>{{ Flujo::CAMPOS_SERVICIO[$area][$campo][0] }}</dt><dd>{{ Flujo::CAMPOS_SERVICIO[$area][$campo][1] === 'datetime-local' ? str_replace('T', ' ', $valor) : $valor }}</dd></div>
                @endforeach
            </dl>
        @endif
    </section>
    <section class="amb-panel">
        <div class="amb-panel-head"><h2>Seguimiento y resultados</h2></div>
        <ol class="hosp-timeline">
            @foreach($registro->eventos as $evento)
                <li>
                    <strong>{{ Flujo::TAREAS[$evento->estado] }}</strong>
                    <small>{{ $evento->name }} · @include('hospitalizacion::fecha', ['fecha' => $evento->created_at])</small>
                    @if($evento->detalle)<p class="amb-catalog-detail">{{ $evento->detalle }}</p>@endif
                </li>
            @endforeach
        </ol>
    </section>
    @can('permiso', [Flujo::permiso($area), 'actualizar'])
        @if(Flujo::TRANSICIONES[$registro->estado] !== [])
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Actualizar registro</h2></div>
                <form class="amb-form" method="post" action="{{ route('hospitalizacion.solicitudes.update', [$area, $registro->id]) }}">
                    @csrf
                    <label>Acción<select name="estado" required>
                        <option value="">Selecciona</option>
                        @foreach(Flujo::TRANSICIONES[$registro->estado] as $id)
                            <option value="{{ $id }}" @selected(old('estado') === $id)>{{ ['en_atencion' => 'Tomar en atención', 'completada' => 'Completar y guardar resultado', 'cancelada' => 'Cancelar registro'][$id] }}</option>
                        @endforeach
                    </select></label>
                    <label>{{ $config[5] }} o motivo de cancelación<textarea name="hosp_resultado" rows="4" maxlength="12000"></textarea></label>
                    <div><button class="amb-btn amb-primary" type="submit">Guardar cambio</button></div>
                </form>
            </section>
        @endif
    @endcan
    </div>
    @include('hospitalizacion::indice-estancia', [
        'pacienteEstancia' => (object) ['id' => $registro->id_estancia, 'unidad' => $registro->unidad, 'egreso_at' => $registro->egreso_at],
        'areaPrincipal' => $area,
    ])
    </div>
@endsection
