@extends('partials.detalle-ficha-simple')

@section('detalle-adicional')
    @php
        use Aitrol\Rrhh\Application\DatosRrhh;
        $dinero = static fn (int $n) => DatosRrhh::importe($n);
        $capital = $registro->importe - $saldo;
    @endphp
    <section class="mt-3 border-top pt-3">
        <div class="d-flex justify-content-between align-items-center mb-2">
            <h2 class="h6 mb-0">Estado de cuenta</h2>
            <small class="text-body-secondary">Al {{ now('America/Guayaquil')->toDateString() }}</small>
        </div>
        <div class="row g-2">
            @foreach ([
                [$registro->tipo === 'anticipo' ? 'Total del anticipo' : 'Total del préstamo', $registro->importe, 'body'],
                ['Total pagado', $capital + $interesPagado, 'success'],
                ['Saldo a la fecha', $saldo, 'primary'],
            ] as [$texto, $valor, $color])
                <div class="col-sm-4">
                    <div class="border rounded p-2 h-100 text-end">
                        <small>{{ $texto }}</small>
                        <strong class="d-block text-{{ $color }}">USD {{ $dinero($valor) }}</strong>
                    </div>
                </div>
            @endforeach
        </div>
        <p class="small text-body-secondary my-2">Capital pagado USD {{ $dinero($capital) }} · Interés pagado USD {{ $dinero($interesPagado) }}. El saldo incluye el capital aplicado por nómina y los pagos externos confirmados.</p>
        @if ($pagos->isEmpty())
            <p class="small mb-0">Sin pagos aplicados.</p>
        @else
            <div class="table-responsive">
                <table class="table table-sm align-middle text-end small mb-0">
                    <caption class="caption-top">Pagos aplicados (USD)</caption>
                    <thead><tr><th>Cuota</th><th>Capital</th><th>Interés</th><th>Pagado</th><th>Saldo</th></tr></thead>
                    <tbody>
                    @foreach ($pagos->reverse() as $pago)
                        <tr>
                            <td>{{ $pago->inicio }}<small class="d-block text-body-secondary">{{ $pago->referencia_cobro ? 'Pago externo · '.$pago->referencia_cobro : config('rrhh.procesos.decimos.tipos.'.$pago->beneficio, 'Cuota').' · Nómina #'.$pago->id_nomina }}</small></td>
                            <td>{{ $dinero($pago->importe) }}</td>
                            <td>{{ $dinero($pago->interes_cuota) }}</td>
                            <td class="fw-semibold">{{ $dinero($pago->importe + $pago->interes_cuota) }}</td>
                            <td>{{ $dinero($pago->saldo) }}</td>
                        </tr>
                    @endforeach
                    </tbody>
                </table>
            </div>
        @endif
    </section>
@endsection
