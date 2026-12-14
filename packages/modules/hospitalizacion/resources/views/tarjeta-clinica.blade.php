<article class="amb-clinical-card @if($crear) hosp-card-edita @endif @if($seleccionada ?? false) amb-card-open @endif">
    <div class="amb-clinical-head">
        <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
        <strong>{{ $titulo }}</strong>
    </div>
    <div class="amb-card-resumen"><small>{{ $descripcion }}</small></div>
    @if($crear)
        <a class="amb-plus amb-card-plus" href="{{ $crear }}" aria-label="Registrar en {{ $titulo }}" title="Registrar en {{ $titulo }}"></a>
    @endif
    <a class="amb-card-ver" href="{{ $consultar }}" aria-label="Ver {{ $titulo }}" title="Ver {{ $titulo }}"
        @isset($vistaPrevia) data-hosp-order-preview="{{ $vistaPrevia }}" @endisset
        @if($seleccionada ?? false) aria-current="page" @endif>
        @include('ambulatorio::icono', ['icono' => 'eye'])
    </a>
</article>
