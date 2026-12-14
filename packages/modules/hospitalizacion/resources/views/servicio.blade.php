@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
@section('title', $config[0])
@section('main-class', $estancia ? 'hosp-main--home' : '')
@section('content')
    @php
        $rutaServicio = match ($area) {
            'emergencia', 'cirugia' => 'hospitalizacion.'.$area.'.registros',
            default => 'hospitalizacion.servicio',
        };
        $parametrosServicio = $rutaServicio === 'hospitalizacion.servicio' ? ['area' => $area] : [];
    @endphp
    @include('hospitalizacion::navegacion')
    <section class="amb-hero">
        <div>
            <h1>{{ $config[0] }}</h1>
            <p>{{ $estancia ? '#'.$estancia->id.' · '.trim($estancia->nombre.' '.$estancia->apellido) : $config[1] }}</p>
        </div>
        <div class="hosp-actions">
            @if($area === 'cirugia')
                <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.cirugia.index') }}">Agenda quirúrgica</a>
            @endif
            @if($estancia)
                @can('permiso', ['hospitalizacion.ficha', 'leer'])
                    <a class="amb-btn amb-btn-on-blue" href="{{ route('hospitalizacion.ficha', $estancia->id) }}">Volver a la ficha</a>
                @endcan
                <a class="amb-btn amb-btn-on-blue" href="{{ route($rutaServicio, $parametrosServicio) }}">Ver todo el servicio</a>
            @elseif($config[4] !== null)
                @can('permiso', [Flujo::permiso($area), 'escribir'])
                    <a class="amb-btn amb-primary" href="#nueva-solicitud">Nuevo registro</a>
                @endcan
            @endif
        </div>
    </section>
    @if($estancia)
        <div class="amb-ficha-grid hosp-espacio-estancia hosp-ficha-por-servicio">
        <div class="amb-stack amb-ficha-contenido">
        @if(($filtros['modo'] ?? '') !== 'registro')
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Datos principales de la estancia</h2></div>
                <dl class="hosp-facts">
                    <div><dt>Paciente</dt><dd>{{ trim($estancia->nombre.' '.$estancia->apellido) }}</dd></div>
                    <div><dt>Unidad</dt><dd>{{ Flujo::UNIDADES[$estancia->unidad] }}</dd></div>
                    <div><dt>Estado</dt><dd>{{ $estancia->egreso_at ? 'Egresada' : 'Activa' }}</dd></div>
                </dl>
            </section>
        @endif
    @endif
    @if($estancias !== null && $estancia === null)
        @include('hospitalizacion::censo', ['tituloCenso' => $area === 'alta' ? 'Estancias para egreso' : 'Censo de la unidad'])
    @endif
    @if($solicitudes !== null && ($filtros['modo'] ?? '') !== 'registro')
        @include('hospitalizacion::bandeja', ['tituloBandeja' => 'Bandeja del servicio', 'mostrarPaciente' => $estancia === null, 'filtrarBandeja' => true])
    @endif
    @if($config[4] !== null && ($filtros['modo'] ?? '') !== 'consulta')
        @can('permiso', [Flujo::permiso($area), 'escribir'])
            @if($estancia === null)
                <section class="amb-panel" id="nueva-solicitud">
                    <div class="amb-panel-head"><h2>Seleccionar estancia</h2></div>
                    <form class="amb-form hosp-inline-form" action="{{ route($rutaServicio, $parametrosServicio) }}#nueva-solicitud" method="get">
                        <label>Número de estancia<input name="estancia" type="number" min="1" required></label>
                        <button class="amb-btn amb-primary" type="submit">Abrir estancia</button>
                    </form>
                </section>
            @elseif($estancia->egreso_at === null && (! in_array($area, Flujo::SERVICIOS_DE_UNIDAD, true) || $estancia->unidad === $area))
                <section class="amb-panel" id="nueva-solicitud">
                    <div class="amb-panel-head"><h2>Nuevo registro · {{ trim($estancia->nombre.' '.$estancia->apellido) }}</h2></div>
                    <form class="amb-form hosp-form-grid" action="{{ route('hospitalizacion.solicitudes.store', $area) }}" method="post">
                        @csrf
                        <input type="hidden" name="clave" value="{{ old('clave', (string) \Illuminate\Support\Str::uuid()) }}">
                        <input type="hidden" name="estancia" value="{{ $estancia->id }}">
                        <label>Prioridad<select name="prioridad">@foreach(Flujo::PRIORIDADES as $id => $nombre)<option value="{{ $id }}" @selected(old('prioridad') === $id)>{{ $nombre }}</option>@endforeach</select></label>
                        <label>{{ $config[4] }}<input name="hosp_titulo" maxlength="180" required></label>
                        @foreach(Flujo::CAMPOS_SERVICIO[$area] ?? [] as $campo => [$etiqueta, $tipo])
                            <label>{{ $etiqueta }}<input name="hosp_campos[{{ $campo }}]" type="{{ $tipo }}" @if($tipo === 'text') maxlength="240" @endif></label>
                        @endforeach
                        <label class="hosp-wide">Indicaciones o detalle<textarea name="hosp_detalle" rows="3" maxlength="6000" required></textarea></label>
                        <div class="hosp-wide"><button class="amb-btn amb-primary" type="submit">Guardar registro</button></div>
                    </form>
                </section>
            @else
                <p class="amb-alert" id="nueva-solicitud">{{ $estancia->egreso_at ? 'La estancia está cerrada.' : 'El paciente se encuentra en otra unidad.' }}</p>
            @endif
        @endcan
    @endif
    @if($estancia)
        @if($area === 'alta')
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Epicrisis y egreso</h2></div>
                <div class="hosp-copy"><a class="amb-btn" href="{{ route('hospitalizacion.ficha', $estancia->id) }}#resumen-estancia">Abrir ficha de estancia</a></div>
            </section>
        @endif
        </div>
        @include('hospitalizacion::indice-estancia', ['pacienteEstancia' => $estancia, 'areaPrincipal' => $area])
        </div>
    @endif
@endsection
