@if($paginas->hasPages())
    <nav class="amb-pages" aria-label="Paginación">
        @if($paginas->previousPageUrl())<a class="amb-btn amb-small" href="{{ $paginas->previousPageUrl() }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Anterior</a>@endif
        <span>Página {{ $paginas->currentPage() }}</span>
        @if($paginas->nextPageUrl())<a class="amb-btn amb-small" href="{{ $paginas->nextPageUrl() }}">Siguiente @include('ambulatorio::icono', ['icono' => 'arrow-right'])</a>@endif
    </nav>
@endif
