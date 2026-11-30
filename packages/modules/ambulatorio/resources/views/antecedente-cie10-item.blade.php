<article class="amb-antecedente-opcion" data-antecedente-opcion>
    <div class="amb-antecedente-cie10-cabecera">
        <strong data-antecedente-etiqueta>{{ $item ? $item['codigo'].' · '.$item['nombre'] : '' }}</strong>
        <button type="button" class="amb-btn amb-small" data-quitar-antecedente>Quitar</button>
    </div>
    <input type="checkbox" value="{{ $item['codigo'] ?? '' }}" data-antecedente-check data-antecedente-codigo checked hidden>
    <div class="amb-antecedente-detalle" data-antecedente-detalle>
        @include('ambulatorio::antecedente-detalle', ['opcion' => []])
    </div>
</article>
