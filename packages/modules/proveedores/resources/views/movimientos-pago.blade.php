@foreach ($movimientosPago as $abono)
    @foreach (['pago' => $abono->id, 'reversa' => $abono->id_reversa] as $tipoMovimiento => $idMovimiento)
        @continue(!$idMovimiento)
        @php
            $esReverso = $tipoMovimiento === 'reversa';
            $idAsientoPago = $abono->{'id_asiento_'.$tipoMovimiento};
        @endphp
        <div @class(['border-top py-1', 'text-danger' => $esReverso])>
            <strong>{{ $esReverso ? 'Reversión' : 'Pago' }} #{{ $idMovimiento }} · USD {{ number_format($abono->importe / 100, 2) }}</strong>
            · {{ $esReverso ? $abono->revertido : $abono->fecha }} · {{ $esReverso ? $abono->motivo_reversa : $abono->referencia }}
            <span class="d-block">
                {{ $abono->{'usuario_'.$tipoMovimiento} ?? 'Sin responsable registrado' }}
                @can('permiso', ['caja-bancos.movimientos.index', 'leer'])
                    · <a href="{{ route('caja-bancos.movimientos.show', $idMovimiento) }}" @if ($enModal) data-ajax-modal-page @else data-ajax-open="Movimiento de tesorería" @endif>Ver movimiento</a>
                @endcan
                @can('permiso', ['contabilidad.asientos.index', 'leer'])
                    @if ($idAsientoPago)
                        · <a href="{{ route('contabilidad.asientos.show', $idAsientoPago) }}" @if ($enModal) data-ajax-modal-page @else data-ajax-open="Asiento contable" @endif>Asiento N.º {{ $abono->{'asiento_'.$tipoMovimiento} }}</a>
                    @else
                        · Sin asiento al corte
                    @endif
                @endcan
            </span>
        </div>
    @endforeach
@endforeach
