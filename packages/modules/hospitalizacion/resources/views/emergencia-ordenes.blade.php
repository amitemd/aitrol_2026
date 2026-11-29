@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
@use('Illuminate\Support\Facades\Gate')
@php
    $verFicha = Gate::allows('permiso', ['hospitalizacion.ficha', 'leer']);
    $parametros = $verFicha ? ['estancia' => $paciente->id] : [];
    $tarjetas = [];
    foreach (['ordenes', 'laboratorio', 'imagenes', 'farmacia', 'interconsultas'] as $area) {
        if (Gate::allows('permiso', [Hospital::permiso($area), 'leer'])) {
            [$titulo, $descripcion, $icono] = Hospital::AREAS[$area];
            $tarjetas[$area] = [$titulo, $descripcion, $icono, route('hospitalizacion.servicio', ['area' => $area] + $parametros)];
        }
    }
    if ($activo && $verFicha && Gate::allows('permiso', ['hospitalizacion.recepcion', 'actualizar'])) {
        $tarjetas['traslado'] = ['Hospitalizar o trasladar', 'Cambio de unidad o cama', 'bed', route('hospitalizacion.ficha', $paciente->id).'#traslado'];
    }
    if ($activo && $verFicha && Gate::allows('permiso', [Hospital::permiso('alta'), 'leer'])
        && Gate::allows('permiso', [Hospital::permiso('alta'), 'actualizar'])) {
        $tarjetas['egreso'] = ['Alta o traslado externo', 'Destino y motivo del egreso', 'login', route('hospitalizacion.ficha', $paciente->id).'#egreso'];
    }
    $tarjetas['registros'] = ['Registros previos de Emergencia', 'Consultar el historial del servicio', 'clock', route('hospitalizacion.emergencia.registros', $parametros)];
@endphp
<section class="amb-panel hosp-ed-panel">
    <div class="amb-panel-head"><h2>Órdenes y destino</h2></div>
    <div class="hosp-ed-order-grid">
        @foreach($tarjetas as $id => [$titulo, $descripcion, $icono, $ruta])
            <a class="amb-clinical-card hosp-ed-order-card" href="{{ $ruta }}"
                data-hosp-order-preview="{{ route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'seccion' => $id]) }}">
                <span class="amb-clinical-head">
                    <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
                    <strong>{{ $titulo }}</strong>
                    <span class="amb-plus amb-card-plus" aria-hidden="true"></span>
                </span>
                <small>{{ $descripcion }}</small>
            </a>
        @endforeach
    </div>
</section>
