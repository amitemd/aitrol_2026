@if($pagina->previousPageUrl() || $pagina->nextPageUrl())
    <nav class="hosp-actions hosp-pagination" aria-label="Paginación">
        @if($pagina->previousPageUrl())<a class="amb-btn amb-small" href="{{ $pagina->previousPageUrl() }}#{{ $ancla }}">Anterior</a>@endif
        @if($pagina->nextPageUrl())<a class="amb-btn amb-small" href="{{ $pagina->nextPageUrl() }}#{{ $ancla }}">Siguiente</a>@endif
    </nav>
@endif
