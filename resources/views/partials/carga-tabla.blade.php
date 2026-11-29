<div class="tabla-esqueleto" data-tabla-esqueleto>
    <p class="tabla-resumen" role="status" data-ajax-carga-mensaje>{{ $mensaje ?? __('Cargando datos…') }}</p>
    <div aria-hidden="true" data-ajax-esqueleto>
        @for ($fila = 0; $fila < 4; $fila++)
            <div class="tabla-esqueleto-fila">
                <span></span><span></span><span></span>
            </div>
        @endfor
    </div>
</div>
