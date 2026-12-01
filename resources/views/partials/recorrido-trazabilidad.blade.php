@if ($relaciones->isNotEmpty())
    <section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__relaciones" aria-label="Documentos relacionados">
        <h3><i class="bi bi-folder2-open me-1" aria-hidden="true"></i>Documentos relacionados</h3>
        <ul class="trazabilidad-diagrama__fichas" role="list">
            @foreach ($relaciones as [$tipo, $referencia, $icono, $destino])
                <li><a href="#{{ $destino }}" data-traza-enlace><i class="bi {{ $icono }}" aria-hidden="true"></i><span>{{ $tipo }}<strong>{{ $referencia }}</strong></span></a></li>
            @endforeach
        </ul>
    </section>
@endif
<section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__flujo" aria-label="Flujo de trazabilidad">
    <h3><i class="bi bi-clock-history me-1" aria-hidden="true"></i>Flujo de trazabilidad <span>(Recorrido)</span></h3>
    <ol class="trazabilidad-diagrama__eventos" role="list">
        @foreach ($eventos->sortBy(fn (array $evento) => [$evento[0], $evento[5] ?? '9999']) as [$fecha, $tipo, $referencia, $icono, $destino])
            <li><a href="#{{ $destino }}" data-traza-enlace data-traza-paso="{{ $loop->iteration }}">
                <i class="bi {{ $icono }}" aria-hidden="true"></i>
                <span>
                    <strong>{{ $loop->iteration }}. {{ $tipo }}</strong>
                    <span>{{ $referencia }}</span>
                    <time datetime="{{ $fecha }}">{{ $fechaLocal($fecha) }}</time>
                </span>
            </a></li>
        @endforeach
    </ol>
</section>
