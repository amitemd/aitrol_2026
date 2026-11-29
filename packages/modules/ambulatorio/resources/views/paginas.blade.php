@if($paginas->hasPages() || $paginas instanceof \Illuminate\Contracts\Pagination\LengthAwarePaginator)
    <nav class="amb-pages" aria-label="Paginación" data-tabla-paginacion>
        @if($paginas->previousPageUrl())<a class="amb-btn amb-small" href="{{ $paginas->previousPageUrl() }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Anterior</a>@endif
        @if($paginas instanceof \Illuminate\Contracts\Pagination\LengthAwarePaginator)
            @include('partials.resumen-tabla', ['total' => $paginas->total(), 'desde' => $paginas->firstItem(), 'hasta' => $paginas->lastItem()])
        @else
            <span>Página {{ $paginas->currentPage() }}</span>
        @endif
        @if($paginas->nextPageUrl())<a class="amb-btn amb-small" href="{{ $paginas->nextPageUrl() }}">Siguiente @include('ambulatorio::icono', ['icono' => 'arrow-right'])</a>@endif
    </nav>
@endif
