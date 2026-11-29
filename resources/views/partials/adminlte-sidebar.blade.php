<aside class="app-sidebar bg-body-secondary shadow" data-bs-theme="dark">
    <div class="sidebar-brand">
        <a href="{{ route('dashboard') }}" class="brand-link" data-workspace-link="dashboard">
            @include('partials.aitrol-mark')
            <span class="brand-text aitrol-wordmark">Aitrol</span>
        </a>
    </div>
    <div class="sidebar-search" role="search">
        <label for="sidebar-search-input" class="visually-hidden">{{ __('Buscar en el menú') }}</label>
        <div class="aitrol-menu-search">
            <i class="bi bi-search" aria-hidden="true"></i>
            <input type="search" id="sidebar-search-input" class="form-control form-control-sm"
                placeholder="{{ __('Buscar en el menú') }}" autocomplete="off" data-lte-toggle="sidebar-search" data-lte-target="#navigation">
        </div>
        <p class="fs-7 text-secondary mt-2 mb-0" data-lte-search-empty role="status" hidden>{{ __('Sin coincidencias.') }}</p>
    </div>
    @if ($ordenable)
        <div class="px-3 pt-1 menu-orden-acceso">
            <button class="btn btn-sm btn-outline-light" type="button" data-menu-orden-abrir aria-haspopup="dialog" aria-controls="menu-orden-dialogo">
                <i class="bi bi-list-ol me-1" aria-hidden="true"></i>{{ __('Ordenar menú') }}
            </button>
            <span class="visually-hidden" role="status" data-menu-orden-estado></span>
        </div>
    @endif
    <div class="sidebar-wrapper">
        <nav class="mt-2" aria-label="{{ __('Menú principal') }}">
            <ul class="nav sidebar-menu flex-column" data-lte-toggle="treeview" data-accordion="false" id="navigation">
                @foreach ($navegacion[0] ?? [] as $item)
                    @include('partials.adminlte-menu-opcion', ['item' => $item])
                @endforeach
            </ul>
        </nav>
    </div>
</aside>
@if ($ordenable)
    <dialog class="cliente-dialog menu-orden-dialogo" id="menu-orden-dialogo" aria-labelledby="menu-orden-titulo"
        data-menu-orden-url="{{ route('menu.preferencias') }}" data-menu-orden-csrf="{{ csrf_token() }}">
        <div class="d-flex justify-content-between align-items-center gap-3 border-bottom p-3">
            <h2 id="menu-orden-titulo" class="h5 mb-0">{{ __('Ordenar menú principal') }}</h2>
            <button type="button" class="btn-close" aria-label="{{ __('Cerrar') }}" data-menu-orden-cancelar></button>
        </div>
        <div class="p-3">
            <p class="small text-body-secondary mb-2">{{ __('Arrastra las opciones o usa las flechas para moverlas.') }}</p>
            <ol class="list-unstyled d-grid gap-1 mb-0" data-menu-orden-lista></ol>
            <p class="small text-danger-emphasis mt-2 mb-0" role="alert" data-menu-orden-error hidden></p>
            <span class="visually-hidden" role="status" data-menu-orden-movimiento></span>
        </div>
        <div class="d-flex flex-wrap justify-content-between gap-2 border-top p-3">
            <button type="button" class="btn btn-outline-secondary" data-menu-orden-restablecer>{{ __('Restablecer orden') }}</button>
            <button type="button" class="btn btn-primary" data-menu-orden-guardar>{{ __('Guardar orden') }}</button>
        </div>
    </dialog>
@endif
