<li class="nav-item" @if ($enlace->padreId === null) data-menu-principal="{{ $enlace->id }}" @endif>
    <a href="{{ route($enlace->ruta) }}" data-workspace-link="{{ $enlace->ruta }}" data-workspace-label="{{ __($enlace->nombre) }}"
        @class(['nav-link', 'active' => request()->routeIs($enlace->ruta)])
        @if (request()->routeIs($enlace->ruta)) aria-current="page" @endif>
        <i class="nav-icon bi {{ $enlace->icono }}" aria-hidden="true"></i>
        <p class="text-wrap text-break">{{ __($enlace->nombre) }}</p>
    </a>
</li>
