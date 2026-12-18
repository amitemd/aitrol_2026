@php
    $indicadoresBalance = [
        'liquidez_corriente' => ['Liquidez corriente', 'Activo corriente ÷ pasivo corriente', 'veces'],
        'prueba_acida' => ['Prueba ácida', '(Activo corriente − inventarios) ÷ pasivo corriente', 'veces'],
        'liquidez_inmediata' => ['Liquidez inmediata', 'Efectivo y equivalentes ÷ pasivo corriente', 'veces'],
        'capital_trabajo' => ['Capital de trabajo', 'Activo corriente − pasivo corriente', 'USD'],
        'endeudamiento' => ['Endeudamiento', 'Pasivo total ÷ activo total', '%'],
        'endeudamiento_patrimonial' => ['Pasivo sobre patrimonio', 'Pasivo total ÷ patrimonio total', 'veces'],
        'proporcion_patrimonio' => ['Patrimonio sobre activos', 'Patrimonio total ÷ activo total', '%'],
    ];
    $cuadrado = (float) $totales['diferencia'] === 0.0;
@endphp

<section class="balance-hoja p-3 p-lg-4" aria-label="Detalle del estado de situación financiera">
    <header class="balance-encabezado">
        <h2 class="d-none d-print-block h4">Estado de situación financiera</h2>
        <strong>{{ $empresaBalance }}</strong>
        <p class="small text-body-secondary mb-0">Al {{ \Illuminate\Support\Carbon::parse($filtros['hasta'])->format('d/m/Y') }} · Expresado en USD</p>
        <p class="small text-body-secondary mb-0">Valores absolutos · Los importes marcados como «Resta» disminuyen el saldo de su grupo.</p>
    </header>

    <div class="balance-columnas">
        @foreach ([['activo' => ['Activos', 'activos']], ['pasivo' => ['Pasivos', 'pasivos'], 'patrimonio' => ['Patrimonio', 'patrimonio']]] as $columna)
            <div class="balance-columna">
                @foreach ($columna as $clase => [$etiqueta, $total])
                    <section class="balance-grupo" aria-labelledby="balance-{{ $clase }}">
                        <header class="balance-grupo-titulo">
                            <h3 id="balance-{{ $clase }}" class="h6 mb-0">{{ $etiqueta }}</h3>
                            <strong class="text-end">@include('contabilidad::balance-importe', ['importe' => $totales[$total], 'tipoSaldo' => $clase === 'activo' ? 'Saldo acreedor' : 'Saldo deudor'])</strong>
                        </header>
                        <div class="balance-fila balance-columnas-etiquetas" aria-hidden="true">
                            <span>Código</span><span>Concepto</span><span class="text-end">Valor (USD)</span>
                        </div>
                        @forelse ($balance['arbol'][$clase] ?? [] as $rama)
                            @include('contabilidad::balance-rama', ['rama' => $rama, 'nivel' => 0, 'clase' => $clase])
                        @empty
                            <p class="small text-body-secondary m-0 px-2 py-3">No hay cuentas para este grupo.</p>
                        @endforelse
                        @if ($clase === 'patrimonio')
                            <div class="balance-fila balance-resultado">
                                <span aria-hidden="true">—</span><span>Resultado acumulado pendiente de traspaso</span>
                                <strong class="text-end">@include('contabilidad::balance-importe', ['importe' => $totales['resultado_acumulado'], 'tipoSaldo' => 'Resta · pérdida'])</strong>
                            </div>
                        @endif
                    </section>
                @endforeach
            </div>
        @endforeach
    </div>

    <p @class(['balance-cuadre small mb-0 mt-3', 'text-success-emphasis' => $cuadrado, 'text-warning-emphasis' => ! $cuadrado])>
        <i class="bi {{ $cuadrado ? 'bi-check-circle' : 'bi-exclamation-triangle' }} me-1" aria-hidden="true"></i>
        @if ($cuadrado)
            Balance cuadrado · Activos @include('contabilidad::balance-importe', ['importe' => $totales['activos'], 'tipoSaldo' => 'Negativo']) = Pasivo más patrimonio @include('contabilidad::balance-importe', ['importe' => $totales['pasivo_patrimonio'], 'tipoSaldo' => 'Negativo'])
        @else
            {{ $totales['diferencia'] < 0 ? 'El pasivo más patrimonio supera a los activos' : 'Los activos superan al pasivo más patrimonio' }} por {{ ltrim($totales['diferencia'], '-') }} USD.
        @endif
    </p>
</section>

<section class="balance-indicadores p-3 p-lg-4 border-top" aria-labelledby="balance-indicadores-titulo">
    <h2 id="balance-indicadores-titulo" class="h5 mb-3">Indicadores financieros al corte</h2>
    <dl class="row g-2 mb-0">
        @foreach ($indicadoresBalance as $clave => [$etiqueta, $formula, $unidad])
            @php $valor = $balance['indicadores'][$clave]; @endphp
            <div class="col-12 col-sm-6 col-xl-3">
                <div class="border rounded bg-body-tertiary h-100 p-3">
                    <dt class="small">{{ $etiqueta }}</dt>
                    <dd class="h5 my-1">@if ($valor === null) No aplica @else @include('contabilidad::balance-importe', ['importe' => ($unidad === 'USD' ? $valor : number_format($valor, 2, ',', '.')).' '.$unidad, 'tipoSaldo' => 'Negativo']) @endif</dd>
                    <dd class="small text-body-secondary mb-0">{{ $formula }}</dd>
                </div>
            </div>
        @endforeach
    </dl>
    @if (in_array(null, $balance['indicadores'], true))
        <p class="small text-body-secondary mt-3 mb-0">«No aplica» indica que falta un grupo del plan de cuentas o que el denominador es cero o negativo.</p>
    @endif
</section>
