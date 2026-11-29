@extends('hospitalizacion::layout')
@use('Aitrol\Hospitalizacion\Domain\FlujoCirugia', 'Flujo')
@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
@section('title', 'Ficha quirúrgica')
@section('main-class', 'hosp-main--home')
@section('content')
    <nav class="hosp-actions hosp-breadcrumb" aria-label="Ubicación">
        <a class="amb-inline-action" href="{{ route('hospitalizacion.cirugia.index', ['fecha' => \Illuminate\Support\Carbon::parse($caso->inicio, config('app.timezone'))->timezone(config('auditoria.zona_horaria'))->toDateString()]) }}">
            @include('ambulatorio::icono', ['icono' => 'arrow-left']) Agenda de cirugía
        </a>
        @can('permiso', ['hospitalizacion.ficha', 'leer'])
            <a href="{{ route('hospitalizacion.ficha', $caso->id_estancia) }}">Ficha hospitalaria</a>
        @endcan
    </nav>
    <section class="amb-hero hosp-ed-hero">
        <div><span class="amb-hero-label">Cirugía · Estancia #{{ $caso->id_estancia }}</span>
            <h1>{{ trim($caso->nombre.' '.$caso->apellido) }}</h1><p>{{ $caso->contenido['procedimiento'] }}</p>
        </div>
        <span class="hosp-status hosp-status-{{ $caso->prioridad }}">{{ Flujo::ESTADOS[$caso->estado] }}</span>
    </section>
    <section class="amb-panel">
        <dl class="hosp-facts">
            <div><dt>Quirófano</dt><dd>{{ $caso->quirofano }}</dd></div>
            <div><dt>Cirujano</dt><dd>{{ $caso->cirujano }}</dd></div>
            <div><dt>Anestesia</dt><dd>{{ $caso->anestesia }}</dd></div>
            <div><dt>Inicio de preparación</dt><dd>@include('hospitalizacion::fecha', ['fecha' => $caso->inicio])</dd></div>
            <div><dt>Fin del bloque</dt><dd>@include('hospitalizacion::fecha', ['fecha' => $caso->fin])</dd></div>
        </dl>
    </section>
    <div class="hosp-ed-workspace">
        <section class="amb-panel">
            <div class="amb-panel-head"><h2>Cronología perioperatoria</h2></div>
            <ol class="hosp-timeline hosp-ed-timeline">
                @foreach($eventos as $evento)
                    <li><strong>{{ Flujo::ESTADOS[$evento->tipo] ?? 'Reprogramada' }}</strong>
                        <small>{{ $evento->name }} · @include('hospitalizacion::fecha', ['fecha' => $evento->created_at])</small>
                        <p class="amb-catalog-detail">{{ $evento->detalle }}</p>
                    </li>
                @endforeach
            </ol>
        </section>
        <aside class="hosp-ed-sidebar">
            <section class="amb-panel">
                <div class="amb-panel-head"><h2>Datos del procedimiento</h2></div>
                <div class="hosp-copy">
                    <p><strong>Prioridad</strong> {{ Hospital::PRIORIDADES[$caso->prioridad] }}</p>
                    @if($caso->contenido['sitio'])<p><strong>Sitio o lateralidad</strong> {{ $caso->contenido['sitio'] }}</p>@endif
                    @if($caso->contenido['indicacion'])<p class="amb-catalog-detail">{{ $caso->contenido['indicacion'] }}</p>@endif
                </div>
            </section>
            @if($puedeActualizar && isset(Flujo::SIGUIENTE[$caso->estado]))
                <section class="amb-panel">
                    <div class="amb-panel-head"><h2>Siguiente etapa</h2></div>
                    @php($siguiente = Flujo::SIGUIENTE[$caso->estado])
                    <form class="amb-form" method="post" action="{{ route('hospitalizacion.cirugia.avanzar', $caso->id) }}">
                        @csrf
                        <input type="hidden" name="estado" value="{{ $siguiente }}">
                        @if(isset(Flujo::CONFIRMACIONES[$siguiente]))
                            <label class="hosp-shared-check"><input type="checkbox" name="verificado" value="1" required> {{ Flujo::CONFIRMACIONES[$siguiente] }}</label>
                        @endif
                        <label>{{ Flujo::NOTAS[$siguiente] }}<textarea name="detalle" maxlength="6000" rows="3" required>{{ old('estado') === $siguiente ? old('detalle') : '' }}</textarea></label>
                        <button class="amb-btn amb-primary" type="submit">Registrar {{ Flujo::ESTADOS[$siguiente] }}</button>
                    </form>
                </section>
            @endif
            @if($puedeActualizar && in_array($caso->estado, ['programada', 'preparacion'], true))
                <details class="amb-panel">
                    <summary class="amb-panel-head"><h2>Cancelar cirugía</h2><span class="amb-plus" aria-hidden="true"></span></summary>
                    <form class="amb-form" method="post" action="{{ route('hospitalizacion.cirugia.avanzar', $caso->id) }}">
                        @csrf
                        <input type="hidden" name="estado" value="cancelada">
                        <label>Motivo de cancelación<textarea name="detalle" maxlength="6000" rows="2" required></textarea></label>
                        <button class="amb-btn" type="submit">Confirmar cancelación</button>
                    </form>
                </details>
            @endif
        </aside>
    </div>
    @if($reprogramable)
        <details class="amb-panel" @if($errors->hasAny(['inicio', 'quirofano', 'cirujano', 'anestesia', 'preparacion', 'duracion', 'limpieza'])) open @endif>
            <summary class="amb-panel-head"><h2>Reprogramar cirugía</h2><span class="amb-plus" aria-hidden="true"></span></summary>
            <form class="amb-form hosp-form-grid" method="post" action="{{ route('hospitalizacion.cirugia.reprogramar', $caso->id) }}">
                @csrf
                @include('hospitalizacion::cirugia-horario')
                <label class="hosp-wide">Motivo del cambio<textarea name="detalle" maxlength="4000" rows="2" required></textarea></label>
                <div class="hosp-wide"><button class="amb-btn amb-primary" type="submit">Guardar reprogramación</button></div>
            </form>
        </details>
    @endif
@endsection
