<nav class="hosp-actions hosp-breadcrumb" aria-label="Ubicación">
    <a class="amb-inline-action" href="{{ route('hospitalizacion.index') }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Inicio hospitalario</a>
    @can('permiso', ['hospitalizacion.recepcion', 'leer'])
        @unless(request()->routeIs('hospitalizacion.recepcion'))
            <a href="{{ route('hospitalizacion.recepcion') }}">Recepción y camas</a>
        @endunless
    @endcan
</nav>
