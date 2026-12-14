@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
@use('Illuminate\Support\Facades\Gate')
@php
    $verFicha = Gate::allows('permiso', ['hospitalizacion.ficha', 'leer']);
    $parametros = $verFicha ? ['estancia' => $paciente->id] : [];
    $tarjetas = [];
    foreach (['ordenes', 'laboratorio', 'imagenes', 'farmacia', 'cirugia', 'interconsultas', 'banco-sangre', 'oncologia', 'enfermeria', 'nutricion', 'odontologia'] as $area) {
        if (Gate::allows('permiso', [Hospital::permiso($area), 'leer'])) {
            [$titulo, $descripcion, $icono] = Hospital::AREAS[$area];
            $ruta = $area === 'cirugia'
                ? route('hospitalizacion.cirugia.registros', $parametros)
                : route('hospitalizacion.servicio', ['area' => $area] + $parametros);
            $crear = $activo && $area !== 'ordenes' && Gate::allows('permiso', [Hospital::permiso($area), 'escribir'])
                ? route($area === 'cirugia' ? 'hospitalizacion.cirugia.registros' : 'hospitalizacion.servicio',
                    ($area === 'cirugia' ? [] : ['area' => $area]) + ['estancia' => $paciente->id]).'#nueva-solicitud'
                : null;
            $tarjetas[$area] = [$area === 'farmacia' ? 'Medicamentos' : $titulo, $descripcion, $icono, $ruta, $crear];
        }
    }
    if ($activo && $verFicha && Gate::allows('permiso', ['hospitalizacion.recepcion', 'actualizar'])) {
        $ruta = route('hospitalizacion.ficha', $paciente->id).'#traslado';
        $tarjetas['traslado'] = ['Hospitalizar o trasladar', 'Cambio de unidad o cama', 'bed', $ruta, $ruta];
    }
    if ($activo && $verFicha && Gate::allows('permiso', [Hospital::permiso('alta'), 'leer'])
        && Gate::allows('permiso', [Hospital::permiso('alta'), 'actualizar'])) {
        $ruta = route('hospitalizacion.ficha', $paciente->id).'#egreso';
        $tarjetas['egreso'] = ['Alta o traslado externo', 'Destino y motivo del egreso', 'login', $ruta, $ruta];
    }
    $tarjetas['registros'] = ['Registros previos de Emergencia', 'Consultar el historial del servicio', 'clock', route('hospitalizacion.emergencia.registros', $parametros), null];
@endphp
<section class="amb-panel hosp-ed-panel">
    <div class="amb-panel-head"><h2>Órdenes y destino</h2></div>
    <div class="hosp-ed-order-grid">
        @foreach($tarjetas as $id => [$titulo, $descripcion, $icono, $ruta, $crear])
            @include('hospitalizacion::tarjeta-acciones', ['vistaPrevia' => route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'seccion' => $id])])
        @endforeach
    </div>
</section>
