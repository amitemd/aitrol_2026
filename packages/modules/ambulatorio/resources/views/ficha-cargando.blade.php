<div class="amb-ficha-cargando">
    <p data-ficha-aviso role="status">{{ $mensaje }}</p>
    <a class="amb-inline-action" href="{{ $urlCompleta }}#{{ $ancla ?? 'panel-clinico' }}" data-ficha-alternativa hidden>@include('ambulatorio::icono', ['icono' => 'arrow-right']) Abrir ficha completa</a>
    <noscript><a class="amb-inline-action" href="{{ $urlCompleta }}#{{ $ancla ?? 'panel-clinico' }}">@include('ambulatorio::icono', ['icono' => 'arrow-right']) Abrir ficha completa</a></noscript>
</div>
