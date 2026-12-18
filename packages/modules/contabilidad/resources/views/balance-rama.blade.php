@php $importeRama = \Aitrol\Inventarios\Domain\CantidadInventario::decimal($rama['importe'], 2); @endphp
@if ($rama['hijas'] !== [])
    <details class="balance-rama" @if ($nivel < 2) open @endif>
        <summary class="balance-fila" style="--balance-nivel: {{ min($nivel, 4) }}">
            <span class="balance-codigo">{{ $rama['codigo'] }}</span>
            <span>{{ $rama['nombre'] }}</span><strong class="text-end">@include('contabilidad::balance-importe', ['importe' => $importeRama, 'tipoSaldo' => $clase === 'activo' ? 'Resta · acreedor' : 'Resta · deudor'])</strong>
        </summary>
        @foreach ($rama['hijas'] as $hija)
            @include('contabilidad::balance-rama', ['rama' => $hija, 'nivel' => $nivel + 1, 'clase' => $clase])
        @endforeach
    </details>
@else
    <div class="balance-fila" style="--balance-nivel: {{ min($nivel, 4) }}">
        <span class="balance-codigo">{{ $rama['codigo'] }}</span>
        <span>{{ $rama['nombre'] }}</span><span class="text-end">@include('contabilidad::balance-importe', ['importe' => $importeRama, 'tipoSaldo' => $clase === 'activo' ? 'Resta · acreedor' : 'Resta · deudor'])</span>
    </div>
@endif
