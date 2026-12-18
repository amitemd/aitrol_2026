@can('permiso', ['contabilidad.asientos.index', 'leer'])
    <a href="{{ route('contabilidad.asientos.show', $asiento->id) }}" data-workspace-link="contabilidad.asientos.{{ $asiento->id }}" data-workspace-label="Asiento {{ $asiento->numero }}" data-workspace-forward>Asiento N.º {{ $asiento->numero }}</a>
@else
    Contabilizado
@endcan
