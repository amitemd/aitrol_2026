@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
@section('title', 'Recepción y camas')
@push('scripts')
    <script defer nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('hospitalizacion.js') }}?v={{ filemtime(public_path('hospitalizacion.js')) }}"></script>
@endpush
@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero">
        <div><h1>Recepción y gestión de camas</h1><p>Revisa las estancias abiertas y la disponibilidad por unidad.</p></div>
        <div class="hosp-actions">
            @can('permiso', ['hospitalizacion.recepcion', 'escribir'])
                <a class="amb-btn amb-primary" href="#ingreso" data-hosp-open>@include('ambulatorio::icono', ['icono' => 'plus']) Nuevo ingreso</a>
            @endcan
            @can('permiso', ['hospitalizacion.camas', 'escribir'])
                <a class="amb-btn amb-btn-on-blue" href="#nueva-cama" data-hosp-open>Registrar cama</a>
            @endcan
        </div>
    </section>
    <div class="hosp-counter-grid" aria-label="Estado de las camas en la empresa">
        @foreach(['disponible' => 'Disponibles', 'ocupada' => 'Ocupadas', 'limpieza' => 'En limpieza', 'bloqueada' => 'Bloqueadas'] as $estado => $etiqueta)
            <a class="amb-shortcut hosp-counter" href="{{ route('hospitalizacion.recepcion', ['cama_estado' => $estado]) }}#camas">
                <strong>{{ $indicadores->get($estado, 0) }}</strong><span>{{ $etiqueta }}</span>
            </a>
        @endforeach
    </div>

    @can('permiso', ['hospitalizacion.recepcion', 'escribir'])
        <details class="amb-panel" id="ingreso" @if($errors->hasAny(['hosp_documento', 'hosp_nombre', 'hosp_motivo', 'id_cama', 'id_responsable'])) open @endif>
            <summary class="amb-panel-head"><h2>Nuevo ingreso</h2>@include('ambulatorio::icono', ['icono' => 'plus'])</summary>
            @include('hospitalizacion::ingreso-form')
        </details>
    @endcan
    @can('permiso', ['hospitalizacion.camas', 'escribir'])
        <details class="amb-panel" id="nueva-cama" @if($errors->hasAny(['codigo', 'habitacion'])) open @endif>
            <summary class="amb-panel-head"><h2>Registrar cama</h2>@include('ambulatorio::icono', ['icono' => 'plus'])</summary>
            <form class="amb-form hosp-form-grid" method="post" action="{{ route('hospitalizacion.camas.store') }}">
                @csrf
                <label>Unidad<select name="unidad" required><option value="">Selecciona</option>@foreach(Flujo::UNIDADES as $id => $unidad)<option value="{{ $id }}">{{ $unidad }}</option>@endforeach</select></label>
                <label>Habitación<input name="habitacion" maxlength="40" required></label>
                <label>Código de cama<input name="codigo" maxlength="30" required></label>
                <div class="hosp-wide"><button class="amb-btn amb-primary" type="submit">Guardar cama</button></div>
            </form>
        </details>
    @endcan

    <section class="amb-panel" id="camas">
        <div class="amb-panel-head"><h2>Tablero de camas</h2></div>
        <form class="amb-form hosp-inline-form" action="{{ route('hospitalizacion.recepcion') }}#camas" method="get">
            <label>Unidad<select name="unidad"><option value="">Todas</option>@foreach(Flujo::UNIDADES as $id => $unidad)<option value="{{ $id }}" @selected(($filtros['unidad'] ?? null) === $id)>{{ $unidad }}</option>@endforeach</select></label>
            <label>Estado<select name="cama_estado"><option value="">Todos</option>@foreach(['ocupada' => 'Ocupada', ...Flujo::CAMAS] as $id => $estado)<option value="{{ $id }}" @selected(($filtros['cama_estado'] ?? null) === $id)>{{ $estado }}</option>@endforeach</select></label>
            <button class="amb-btn" type="submit">Filtrar</button>
            <a href="{{ route('hospitalizacion.recepcion') }}#camas">Limpiar</a>
        </form>
        @if($camas->isEmpty())
            <div class="amb-empty"><p>No hay camas para esta selección.</p></div>
        @else
            <div class="amb-table-wrap">
                <table class="amb-table">
                    <thead><tr><th scope="col">Unidad</th><th scope="col">Habitación</th><th scope="col">Cama</th><th scope="col">Estado</th><th scope="col">Acción</th></tr></thead>
                    <tbody>
                        @foreach($camas as $cama)
                            <tr>
                                <td>{{ Flujo::UNIDADES[$cama->unidad] }}</td><td>{{ $cama->habitacion }}</td><td><strong>{{ $cama->codigo }}</strong></td>
                                <td><span class="hosp-status hosp-status-{{ $cama->estancia ? 'ocupada' : $cama->estado }}">{{ $cama->estancia ? 'Ocupada' : Flujo::CAMAS[$cama->estado] }}</span></td>
                                <td>
                                    @if($cama->estancia)
                                        @can('permiso', ['hospitalizacion.ficha', 'leer'])
                                            <a href="{{ route('hospitalizacion.ficha', $cama->estancia) }}">Abrir estancia</a>
                                        @endcan
                                    @else
                                        @can('permiso', ['hospitalizacion.camas', 'actualizar'])
                                            <form class="hosp-row-form" action="{{ route('hospitalizacion.camas.update', $cama->id) }}" method="post">
                                                @csrf
                                                <select name="estado" aria-label="Estado de la cama {{ $cama->codigo }}" required>
                                                    @foreach(Flujo::CAMAS as $id => $estado)<option value="{{ $id }}" @selected($cama->estado === $id)>{{ $estado }}</option>@endforeach
                                                </select>
                                                <button class="amb-btn amb-small" type="submit">Actualizar</button>
                                            </form>
                                        @endcan
                                    @endif
                                </td>
                            </tr>
                        @endforeach
                    </tbody>
                </table>
            </div>
            @include('hospitalizacion::paginacion', ['pagina' => $camas, 'ancla' => 'camas'])
        @endif
    </section>
    @include('hospitalizacion::censo', ['tituloCenso' => 'Pacientes ingresados'])
@endsection
