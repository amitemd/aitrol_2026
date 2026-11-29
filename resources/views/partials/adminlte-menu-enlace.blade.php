@php $movible = $ordenable && $enlace->padreId === null; @endphp
<li class="nav-item" @if ($enlace->padreId === null) data-menu-principal="{{ $enlace->id }}" @endif>
    <a href="{{ route($enlace->ruta) }}" @unless($enlace->ruta === 'ambulatorio.index') data-workspace-link="{{ $enlace->ruta }}" data-workspace-label="{{ __($enlace->nombre) }}" @endunless
        @class(['nav-link', 'active' => request()->routeIs($enlace->ruta)])
        @if ($movible) data-menu-movible draggable="false" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown" @endif
        @if (request()->routeIs($enlace->ruta)) aria-current="page" @endif>
        @if ($movible)<i class="bi bi-grip-vertical menu-orden-agarre" aria-hidden="true"></i>@endif
        <i class="nav-icon bi {{ $enlace->icono }}" aria-hidden="true"></i>
        <p class="text-wrap text-break">{{ __($enlace->nombre) }}</p>
    </a>
</li>
