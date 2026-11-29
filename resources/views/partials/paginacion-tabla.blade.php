<div class="d-flex flex-wrap align-items-center justify-content-between gap-2" data-tabla-paginacion>
    @include('partials.resumen-tabla', ['total' => $paginator->total(), 'desde' => $paginator->firstItem(), 'hasta' => $paginator->lastItem()])
    @if ($paginator->hasPages())
        <nav aria-label="{{ __('Paginación de registros') }}">
            <ul class="pagination pagination-sm mb-0">
                <li @class(['page-item', 'disabled' => $paginator->onFirstPage()])>
                    @if ($paginator->onFirstPage())
                        <span class="page-link" aria-disabled="true">‹</span>
                    @else
                        <a class="page-link" href="{{ $paginator->previousPageUrl() }}" rel="prev" aria-label="@lang('pagination.previous')">‹</a>
                    @endif
                </li>
                @foreach ($elements as $element)
                    @if (is_string($element))
                        <li class="page-item disabled d-none d-sm-block" aria-hidden="true"><span class="page-link">{{ $element }}</span></li>
                    @else
                        @foreach ($element as $pagina => $url)
                            @if ($pagina === $paginator->currentPage())
                                <li class="page-item active" aria-current="page"><span class="page-link">{{ $pagina }}</span></li>
                            @else
                                <li class="page-item d-none d-sm-block"><a class="page-link" href="{{ $url }}">{{ $pagina }}</a></li>
                            @endif
                        @endforeach
                    @endif
                @endforeach
                <li @class(['page-item', 'disabled' => ! $paginator->hasMorePages()])>
                    @if ($paginator->hasMorePages())
                        <a class="page-link" href="{{ $paginator->nextPageUrl() }}" rel="next" aria-label="@lang('pagination.next')">›</a>
                    @else
                        <span class="page-link" aria-disabled="true">›</span>
                    @endif
                </li>
            </ul>
        </nav>
    @endif
</div>
