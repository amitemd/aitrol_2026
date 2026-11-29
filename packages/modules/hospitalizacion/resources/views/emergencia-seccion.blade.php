@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Hospital')
<div class="hosp-ed-order-content">
    <div class="hosp-ed-form-head">
        <h2>{{ $titulo }}</h2>
        <div class="hosp-actions">
            <a class="amb-btn amb-small" href="{{ $ruta }}">{{ $accion }}</a>
            @if($nueva ?? null)
                <a class="amb-btn amb-small amb-primary" href="{{ $nueva }}">@include('ambulatorio::icono', ['icono' => 'plus']) Nueva solicitud</a>
            @endif
        </div>
    </div>
    <p class="amb-muted">{{ $descripcion }}</p>
    @if(isset($registros))
        <div class="hosp-ed-order-records">
            @forelse(array_slice($registros, 0, 5) as $registro)
                <article class="amb-record">
                    <strong>{{ $registro->contenido['titulo'] }}</strong>
                    <small>{{ Hospital::AREAS[$registro->area][0] }} · {{ Hospital::TAREAS[$registro->estado] }} · @include('hospitalizacion::fecha', ['fecha' => $registro->created_at])</small>
                    <a class="amb-inline-action" href="{{ route('hospitalizacion.solicitudes.show', [$registro->area, $registro->id]) }}">Ver registro</a>
                </article>
            @empty
                <p class="amb-muted">Esta estancia todavía no tiene registros en esta sección.</p>
            @endforelse
        </div>
    @endif
</div>
