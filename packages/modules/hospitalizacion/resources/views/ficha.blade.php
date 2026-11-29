@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
@section('title', 'Ficha de estancia')
@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero">
        <div>
            <span class="amb-hero-label">Estancia #{{ $ficha->id }}</span>
            <h1>{{ trim($ficha->nombre.' '.$ficha->apellido) }}</h1>
            <p>{{ Flujo::UNIDADES[$ficha->unidad] }} · {{ $ficha->egreso_at ? Flujo::EGRESOS[$ficha->egreso] : 'En atención' }}</p>
        </div>
        @if($ficha->egreso_at === null)
            <div class="hosp-actions">
                @if($disponibles->isNotEmpty())<a class="amb-btn amb-btn-on-blue" href="#traslado">Trasladar</a>@endif
                @can('permiso', [Flujo::permiso('alta'), 'leer'])
                    @can('permiso', [Flujo::permiso('alta'), 'actualizar'])
                        <a class="amb-btn amb-btn-on-blue" href="#egreso">Registrar egreso</a>
                    @endcan
                @endcan
            </div>
        @endif
    </section>
    <section class="amb-panel">
        <div class="amb-panel-head"><h2>Resumen de la estancia</h2></div>
        <dl class="hosp-facts">
            <div><dt>Identificación</dt><dd>{{ $ficha->identificacion }}</dd></div>
            <div><dt>Edad</dt><dd>
                @if($edad === null) Sin registrar
                @elseif($edad->y > 0) {{ $edad->y }} {{ $edad->y === 1 ? 'año' : 'años' }}
                @elseif($edad->m > 0) {{ $edad->m }} {{ $edad->m === 1 ? 'mes' : 'meses' }}
                @else {{ $edad->d }} {{ $edad->d === 1 ? 'día' : 'días' }}
                @endif
            </dd></div>
            <div><dt>Sexo registrado</dt><dd>{{ Flujo::SEXOS[$ficha->sexo_registrado] ?? 'Sin registrar' }}</dd></div>
            <div><dt>Grupo sanguíneo registrado</dt><dd>{{ $ficha->grupo_sanguineo[0] ?? 'Sin registrar' }} @if($ficha->grupo_sanguineo)<small>{{ $ficha->grupo_sanguineo[1] }}</small>@endif</dd></div>
            <div><dt>Cama actual</dt><dd>{{ $ficha->codigo ? 'Hab. '.$ficha->habitacion.' · '.$ficha->codigo : 'Sin cama asignada' }}</dd></div>
            <div><dt>Responsable</dt><dd>{{ $ficha->responsable ?? 'Por asignar' }}</dd></div>
            <div><dt>Fecha de ingreso</dt><dd>@include('hospitalizacion::fecha', ['fecha' => $ficha->ingreso_at])</dd></div>
            @if($ficha->egreso_at)<div><dt>Fecha de egreso</dt><dd>@include('hospitalizacion::fecha', ['fecha' => $ficha->egreso_at])</dd></div>@endif
        </dl>
        <div class="hosp-copy"><h3>Motivo de ingreso</h3><p class="amb-catalog-detail">{{ $ficha->motivo }}</p></div>
        @if($ficha->resumen_alta)
            <div class="hosp-copy"><h3>Resumen del egreso</h3><p class="amb-catalog-detail">{{ $ficha->resumen_alta }}</p></div>
        @endif
    </section>
    @if($ficha->egreso_at === null && $areas !== [])
        <section class="amb-panel">
            <div class="amb-panel-head"><h2>Servicios de esta estancia</h2></div>
            <div class="hosp-service-grid">
                @foreach($areas as $area => [$nombre, $descripcion, $icono, $tono])
                    <a class="amb-shortcut hosp-service hosp-{{ $tono }}" href="{{ route('hospitalizacion.servicio', [$area, 'estancia' => $ficha->id]) }}">
                        <span class="amb-icon-tile">@include('ambulatorio::icono')</span><strong>{{ $nombre }}</strong>
                    </a>
                @endforeach
            </div>
        </section>
    @endif
    @include('hospitalizacion::bandeja', ['tituloBandeja' => 'Registros y solicitudes de la estancia', 'mostrarPaciente' => false])
    <section class="amb-panel">
        <div class="amb-panel-head"><h2>Movimientos de la estancia</h2></div>
        <div class="amb-table-wrap">
            <table class="amb-table">
                <thead><tr><th scope="col">Movimiento</th><th scope="col">Unidad</th><th scope="col">Cama anterior</th><th scope="col">Cama de destino</th><th scope="col">Registrado por</th><th scope="col">Fecha</th></tr></thead>
                <tbody>
                    @foreach($movimientos as $movimiento)
                        <tr>
                            <td>{{ ucfirst($movimiento->tipo) }}</td><td>{{ Flujo::UNIDADES[$movimiento->unidad] }}</td>
                            <td>{{ $movimiento->anterior ? $movimiento->habitacion_anterior.' · '.$movimiento->anterior : '—' }}</td>
                            <td>{{ $movimiento->destino ? $movimiento->habitacion_destino.' · '.$movimiento->destino : '—' }}</td>
                            <td>{{ $movimiento->name }}</td><td>@include('hospitalizacion::fecha', ['fecha' => $movimiento->created_at])</td>
                        </tr>
                    @endforeach
                </tbody>
            </table>
        </div>
    </section>
    @if($disponibles->isNotEmpty())
        <section class="amb-panel" id="traslado">
            <div class="amb-panel-head"><h2>Trasladar a otra cama</h2></div>
            <form class="amb-form hosp-inline-form" action="{{ route('hospitalizacion.estancias.traslado', $ficha->id) }}" method="post">
                @csrf
                @include('hospitalizacion::select-camas', ['etiquetaCama' => 'Cama de destino', 'camaRequerida' => true])
                <button class="amb-btn amb-primary" type="submit">Confirmar traslado</button>
            </form>
        </section>
    @endif
    @if($ficha->egreso_at === null)
        @can('permiso', [Flujo::permiso('alta'), 'leer'])
            @can('permiso', [Flujo::permiso('alta'), 'actualizar'])
                <section class="amb-panel" id="egreso">
                    <div class="amb-panel-head"><h2>Epicrisis y egreso</h2></div>
                    <form class="amb-form" action="{{ route('hospitalizacion.estancias.egreso', $ficha->id) }}" method="post">
                        @csrf
                        <label>Tipo de egreso<select name="egreso" required><option value="">Selecciona</option>@foreach(Flujo::EGRESOS as $id => $tipo)<option value="{{ $id }}" @selected(old('egreso') === $id)>{{ $tipo }}</option>@endforeach</select></label>
                        <label>Epicrisis o resumen del egreso<textarea name="hosp_resumen" rows="5" maxlength="12000" required placeholder="Diagnóstico de egreso, curso clínico, indicaciones y plan de seguimiento"></textarea></label>
                        <div><button class="amb-btn amb-primary" type="submit">Confirmar egreso</button></div>
                    </form>
                </section>
            @endcan
        @endcan
    @endif
@endsection
