<article class="amb-clinical-card hosp-ed-order-card @if($crear) hosp-card-edita @endif">
    <div class="amb-clinical-head">
        <span class="amb-icon-tile">@include('ambulatorio::icono')</span>
        <strong>{{ $titulo }}</strong>
    </div>
    <div class="amb-card-resumen"><small>{{ $descripcion }}</small></div>
    @if($crear)
        <a class="amb-plus amb-card-plus" href="{{ $crear }}" aria-label="Registrar en {{ $titulo }}" title="Registrar en {{ $titulo }}"
            @isset($abrirPanel) data-hosp-open="{{ $abrirPanel }}" @endisset @if($abrirCirugia ?? false) data-hosp-surgery-open @endif></a>
    @endif
    @if($ruta)
        <a class="amb-card-ver" href="{{ $ruta }}" aria-label="Ver {{ $titulo }}" title="Ver {{ $titulo }}"
            @isset($vistaPrevia) data-hosp-order-preview="{{ $vistaPrevia }}" @endisset>
            @include('ambulatorio::icono', ['icono' => 'eye'])
        </a>
    @endif
</article>
