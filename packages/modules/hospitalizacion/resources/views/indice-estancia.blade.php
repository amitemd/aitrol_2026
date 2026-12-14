@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
@use('Illuminate\Support\Facades\Gate')
@php
    $principal = $areaPrincipal ?? $pacienteEstancia->unidad;
    $activa = $pacienteEstancia->egreso_at === null;
    $params = ['estancia' => $pacienteEstancia->id];
    $accesoFicha = Gate::allows('permiso', ['hospitalizacion.ficha', 'leer']);
    $dentroFicha = request()->routeIs('hospitalizacion.ficha');
    $apoyo = ['ordenes', 'farmacia', 'laboratorio', 'imagenes', 'cirugia', 'interconsultas', 'banco-sangre', 'enfermeria', 'nutricion'];
    $segunUnidad = match ($pacienteEstancia->unidad) {
        'emergencia' => ['emergencia'],
        'hospitalizacion' => ['hospitalizacion', 'oncologia', 'odontologia'],
        'uci' => ['uci', 'hospitalizacion'],
        'ucin' => ['ucin'],
        'cirugia' => ['cirugia'],
        default => [],
    };
    $relacionadas = match ($principal) {
        'laboratorio' => ['ordenes', 'banco-sangre'],
        'farmacia' => ['enfermeria', 'ordenes'],
        'enfermeria' => ['farmacia', 'nutricion', 'ordenes'],
        'imagenes', 'odontologia' => ['ordenes', 'interconsultas'],
        'cirugia' => ['ordenes', 'laboratorio', 'imagenes', 'farmacia', 'enfermeria', 'banco-sangre'],
        'interconsultas', 'oncologia' => ['ordenes', 'laboratorio', 'imagenes'],
        'banco-sangre' => ['laboratorio', 'ordenes'],
        'nutricion' => ['enfermeria', 'ordenes'],
        default => $apoyo,
    };
    $secciones = $accesoFicha ? array_unique([$principal, ...$segunUnidad, ...$relacionadas, 'alta']) : [$principal];
    $urlFicha = route('hospitalizacion.ficha', $pacienteEstancia->id);
@endphp
<aside class="amb-indice-clinico amb-stack" aria-label="Secciones clínicas de la estancia">
    <nav class="amb-card-grid">
        @foreach($secciones as $seccion)
            @continue(! isset(Flujo::AREAS[$seccion]) || ! Gate::allows('permiso', [Flujo::permiso($seccion), 'leer']))
            @php
                [$titulo, $descripcion, $icono, , $campoRegistro] = Flujo::AREAS[$seccion];
                $compatible = ! in_array($seccion, Flujo::SERVICIOS_DE_UNIDAD, true) || $seccion === $pacienteEstancia->unidad;
                $puedeCrear = $activa && $compatible && $campoRegistro !== null && Gate::allows('permiso', [Flujo::permiso($seccion), 'escribir']);
                $nombreRuta = $seccion === 'cirugia' ? 'hospitalizacion.cirugia.registros' : 'hospitalizacion.servicio';
                $datos = $params + ($seccion === 'cirugia' ? [] : ['area' => $seccion]);
                $consultar = route($nombreRuta, $datos + ['modo' => 'consulta']).'#solicitudes';
                $crear = $puedeCrear ? route($nombreRuta, $datos + ['modo' => 'registro']).'#nueva-solicitud' : null;
                if ($seccion === 'emergencia') {
                    $consultar = route('hospitalizacion.emergencia.index', $params + ['panel' => 'historial']);
                    $crear = $puedeCrear ? route('hospitalizacion.emergencia.index', $params) : null;
                }
                if ($seccion === 'alta') {
                    $consultar = $dentroFicha ? '#resumen-estancia' : $urlFicha.'#resumen-estancia';
                    $crear = $activa && Gate::allows('permiso', [Flujo::permiso('alta'), 'actualizar'])
                        ? ($dentroFicha ? '#egreso' : $urlFicha.'#egreso') : null;
                }
                if ($seccion === 'farmacia') {
                    $titulo = 'Medicamentos';
                }
            @endphp
            @include('hospitalizacion::tarjeta-clinica', ['seleccionada' => ! $dentroFicha && $seccion === $principal])
        @endforeach
    </nav>
</aside>
