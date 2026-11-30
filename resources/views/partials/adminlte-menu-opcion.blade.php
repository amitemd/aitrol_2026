@if ($item->ruta === null)
    @php
        $hijos = collect($navegacion[$item->id] ?? [])->filter(fn ($hijo) => $hijo->ruta === null || Route::has($hijo->ruta));
        $abierto = $hijos->contains(fn ($hijo) => $hijo->ruta !== null && request()->routeIs($hijo->ruta));
        $movible = $ordenable && $item->padreId === null;
    @endphp
    <li @class(['nav-item', 'menu-open' => $abierto]) @if ($item->padreId === null) data-menu-principal="{{ $item->id }}" @endif>
        @if ($hijos->isNotEmpty())
            <a href="#" @class(['nav-link', 'active' => $abierto]) aria-expanded="{{ $abierto ? 'true' : 'false' }}"
                @if ($movible) data-menu-movible draggable="false" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown" @endif>
                @if ($movible)<i class="bi bi-grip-vertical menu-orden-agarre" aria-hidden="true"></i>@endif
                <i class="nav-icon bi {{ $item->icono }}" aria-hidden="true"></i>
                <p class="text-wrap text-break pe-3">{{ __($item->nombre) }} <i class="nav-arrow bi bi-chevron-right" aria-hidden="true"></i></p>
            </a>
            <ul class="nav nav-treeview">
                @foreach ($hijos as $hijo)
                    @include('partials.adminlte-menu-opcion', ['item' => $hijo])
                    @if ($hijo->ruta === 'inventarios.productos.index' && Route::has('inventarios.productos.verificar'))
                        <li class="nav-item">
                            <a class="nav-link" href="{{ route('inventarios.productos.verificar') }}" data-verificar-producto>
                                <i class="nav-icon bi bi-boxes" aria-hidden="true"></i>
                                <p>Verificar producto</p>
                            </a>
                        </li>
                    @endif
                @endforeach
            </ul>
        @else
            <div class="nav-link" @if ($movible) data-menu-movible tabindex="0" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown" @endif>
                @if ($movible)<i class="bi bi-grip-vertical menu-orden-agarre" aria-hidden="true"></i>@endif
                <i class="nav-icon bi {{ $item->icono }}" aria-hidden="true"></i>
                <p class="text-wrap text-break">{{ __($item->nombre) }}</p>
            </div>
        @endif
    </li>
@elseif (Route::has($item->ruta))
    @include('partials.adminlte-menu-enlace', ['enlace' => $item])
@endif
