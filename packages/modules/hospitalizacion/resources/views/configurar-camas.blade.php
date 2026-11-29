@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')

@section('title', 'Configurar salas, habitaciones y camas')

@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero">
        <div>
            <h1>Salas, habitaciones y camas</h1>
            <p>Crea una sala o habitación en su unidad y agrega las camas que se podrán asignar en recepción.</p>
        </div>
    </section>
    @if(!$catalogoInstalado)
        <div class="amb-alert amb-error" role="status">El catálogo de salas y habitaciones se habilita al aplicar la migración correspondiente.</div>
    @else
        <div class="hosp-room-config">
            <section class="amb-panel" id="nueva-habitacion">
                <div class="amb-panel-head"><h2>Crear sala o habitación</h2></div>
                <form class="amb-form" method="post" action="{{ route('hospitalizacion.habitaciones.store') }}">
                    @csrf
                    <label>Unidad<select name="unidad_habitacion" required>
                        <option value="">Selecciona una unidad</option>
                        @foreach(Flujo::UNIDADES as $id => $unidad)
                            <option value="{{ $id }}" @selected(old('unidad_habitacion', request()->query('unidad')) === $id)>{{ $unidad }}</option>
                        @endforeach
                    </select></label>
                    <label>Tipo de espacio<select name="tipo_habitacion" required>
                        <option value="habitacion" @selected(old('tipo_habitacion') === 'habitacion')>Habitación</option>
                        <option value="sala" @selected(old('tipo_habitacion') === 'sala')>Sala</option>
                    </select></label>
                    <label>Nombre o código<input name="nombre_habitacion" maxlength="40" value="{{ old('nombre_habitacion') }}" placeholder="Ej. Observación 1" required></label>
                    <div><button class="amb-btn amb-primary" type="submit">Guardar espacio</button></div>
                </form>
            </section>
            <section class="amb-panel" id="nueva-cama">
                <div class="amb-panel-head"><h2>Agregar cama</h2></div>
                @if($habitaciones->isEmpty())
                    <div class="hosp-copy"><p>Crea una sala o habitación antes de agregar camas.</p></div>
                @else
                    <form class="amb-form" method="post" action="{{ route('hospitalizacion.camas.store') }}" data-hosp-config-bed>
                        @csrf
                        <label>Unidad<select name="unidad" required>
                            <option value="">Selecciona una unidad</option>
                            @foreach(Flujo::UNIDADES as $id => $unidad)
                                <option value="{{ $id }}" @selected(old('unidad', request()->query('unidad')) === $id)>{{ $unidad }}</option>
                            @endforeach
                        </select></label>
                        <label>Sala o habitación<select name="id_habitacion" required>
                            <option value="">Selecciona un espacio</option>
                            @foreach($habitaciones as $espacio)
                                <option value="{{ $espacio->id }}" data-hosp-unit="{{ $espacio->unidad }}" @selected(old('id_habitacion') == $espacio->id)>
                                    {{ $espacio->nombre }} · {{ Flujo::UNIDADES[$espacio->unidad] }}
                                </option>
                            @endforeach
                        </select></label>
                        <p class="amb-muted" data-hosp-empty-room hidden aria-live="polite">Esta unidad aún no tiene salas o habitaciones. Créala en el formulario anterior.</p>
                        <label>Código de cama<input name="codigo" maxlength="30" value="{{ old('codigo') }}" placeholder="Ej. C-01" required></label>
                        <div><button class="amb-btn amb-primary" type="submit">Guardar cama</button></div>
                    </form>
                @endif
            </section>
        </div>
        @if($habitaciones->isNotEmpty())
            <section class="amb-panel">
                <div class="amb-panel-head">
                    <h2>Espacios registrados</h2>
                    <a href="{{ route('hospitalizacion.recepcion') }}#camas">Ver tablero de camas</a>
                </div>
                <div class="amb-table-wrap">
                    <table class="amb-table">
                        <thead><tr><th scope="col">Unidad</th><th scope="col">Espacio</th><th scope="col">Tipo</th></tr></thead>
                        <tbody>
                            @foreach($habitaciones as $espacio)
                                <tr><td>{{ Flujo::UNIDADES[$espacio->unidad] }}</td><td><strong>{{ $espacio->nombre }}</strong></td><td>{{ $espacio->tipo === 'sala' ? 'Sala' : 'Habitación' }}</td></tr>
                            @endforeach
                        </tbody>
                    </table>
                </div>
            </section>
        @endif
    @endif
@endsection
