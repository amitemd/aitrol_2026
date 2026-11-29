@php
    $tiposDocumento = [
        'retenciones' => ['Retención', 'bi-percent', 'retencion'],
        'notas-credito' => ['Nota de crédito', 'bi-file-earmark-minus', 'credito'],
        'notas-debito' => ['Nota de débito', 'bi-file-earmark-plus', 'debito'],
        'recepciones' => ['Recepción de compra', 'bi-box-arrow-in-down', 'documento'],
    ];
    $puedeVerAsiento = Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']);
    $puedeVerMovimiento = Gate::allows('permiso', ['inventarios.movimientos.index', 'leer']);
    $tieneTransacciones = filled($factura->numero_asiento) || filled($factura->numero_asiento_reversion)
        || $factura->lineas->contains(fn ($linea) => $linea->id_operacion || $linea->id_operacion_reversa);
    $usd = fn (int $importe) => 'USD '.\Aitrol\Inventarios\Domain\CantidadInventario::decimal($importe, 2);
    $fechaLocal = fn ($fecha) => \Illuminate\Support\Carbon::parse($fecha)->format('d/m/Y');
    $diaOperacion = fn ($fecha) => \Illuminate\Support\Carbon::parse($fecha, 'UTC')->setTimezone('America/Guayaquil')->toDateString();
    $mapa = 'traza-'.$modulo.'-'.$factura->id;
    $metadatos = fn ($doc) => $modulo === 'compras' && $doc->tipo === 'notas-credito' && $doc->lineas->contains(fn ($linea) => $linea->id_linea_recepcion !== null)
        ? ['Devolución de mercadería', 'bi-arrow-return-left', 'credito']
        : ($tiposDocumento[$doc->tipo] ?? ['Documento vinculado', 'bi-file-earmark-text', 'documento']);
    $eventos = collect([[$factura->fecha, $modulo === 'compras' ? 'Fecha de factura' : 'Emisión', $factura->numero, 'bi-receipt-cutoff', $mapa.'-factura', $factura->created_at]]);
    $relaciones = collect();
    foreach ($vinculados as $doc) {
        [$etiqueta, $icono] = $metadatos($doc);
        $destino = $mapa.'-documento-'.$doc->id;
        $relaciones->push([$etiqueta, $doc->numero, $icono, $destino]);
        $eventos->push([$doc->fecha, $etiqueta, $doc->numero, $icono, $destino, $doc->created_at]);
    }
    foreach ($movimientosCobro as $cobro) {
        $referencia = $cobro->referencia ?: 'N.º '.$cobro->id;
        $destino = $mapa.'-cobro-'.$cobro->id;
        $relaciones->push(['Comprobante de pago', $referencia, 'bi-credit-card', $destino]);
        $eventos->push([$cobro->fecha, 'Pago recibido', $referencia, 'bi-credit-card', $destino, $cobro->created_at]);
    }
    foreach (collect([$factura])->concat($vinculados) as $doc) {
        $destino = $doc === $factura ? $mapa.'-factura' : $mapa.'-documento-'.$doc->id;
        foreach ([$doc->id_asiento => 'Asiento contable', $doc->id_asiento_reversion => 'Asiento de reversión'] as $idAsiento => $etiqueta) {
            if ($asiento = $asientosTrazabilidad->get($idAsiento)) {
                $numero = $idAsiento == $doc->id_asiento ? $doc->numero_asiento : $doc->numero_asiento_reversion;
                $destinoAsiento = $mapa.'-asiento-'.$idAsiento;
                $relaciones->push([$etiqueta, 'N.º '.$numero, 'bi-journal-text', $destinoAsiento]);
                $eventos->push([$asiento->fecha, $etiqueta, 'N.º '.$numero, 'bi-journal-text', $destinoAsiento, $asiento->created_at]);
            }
        }
        foreach (['id_operacion' => 'Movimiento de inventario', 'id_operacion_reversa' => 'Reversión de inventario'] as $campo => $etiqueta) {
            foreach ($doc->lineas->pluck($campo)->filter()->unique() as $idOperacion) {
                $fecha = $partidasInventario->get($idOperacion)?->first()?->fecha_operacion;
                if ($fecha) {
                    $eventos->push([$diaOperacion($fecha), $etiqueta, 'N.º '.$idOperacion, 'bi-box-seam', $mapa.'-inventario-'.$doc->id.'-'.$idOperacion, $fecha]);
                }
            }
        }
        if ($doc->anulado_at) {
            $eventos->push([$diaOperacion($doc->anulado_at), 'Anulación', $doc->numero, 'bi-x-circle', $destino, $doc->anulado_at]);
        }
    }
@endphp

<details class="trazabilidad-diagrama" data-trazabilidad-diagrama>
    <summary>
        <i class="bi bi-diagram-3 trazabilidad-diagrama__icono" aria-hidden="true"></i>
        <strong>Diagrama de trazabilidad</strong>
        <i class="bi bi-chevron-down trazabilidad-diagrama__flecha" aria-hidden="true"></i>
    </summary>
    <div class="trazabilidad-diagrama__lienzo">
        <svg class="trazabilidad-diagrama__conexiones" aria-hidden="true" focusable="false"><g></g></svg>
        <div class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--origen" id="{{ $mapa }}-factura">
            <div class="trazabilidad-diagrama__emblema" aria-hidden="true"><i class="bi bi-receipt-cutoff"></i></div>
            <div class="trazabilidad-diagrama__datos">
                <span>{{ $modulo === 'compras' ? 'Factura de compra' : 'Factura de venta' }}</span>
                <strong>{{ $factura->numero }}</strong>
                <span>{{ $factura->tercero }}</span>
                <span><i class="bi bi-calendar3 me-1" aria-hidden="true"></i>{{ $fechaLocal($factura->fecha) }}</span>
                @if ($factura->id_usuario_creacion)
                    <span><i class="bi bi-person me-1" aria-hidden="true"></i>Usuario N.º {{ $factura->id_usuario_creacion }}</span>
                @endif
                @if (!$factura->numero_asiento && !$factura->anulado_at)
                    <span>Pendiente de contabilizar</span>
                @endif
            </div>
            <div class="trazabilidad-diagrama__pie-origen">
                <span class="trazabilidad-diagrama__estado {{ $factura->anulado_at ? 'trazabilidad-diagrama__estado--anulado' : 'trazabilidad-diagrama__estado--vigente' }}">{{ $factura->anulado_at ? 'Anulada' : 'Vigente' }}</span>
                <strong>{{ $usd((int) $factura->total) }}</strong>
            </div>
            @isset($saldoCobro)
                <div class="trazabilidad-diagrama__pie-origen">
                    <span>{{ $saldoCobro < 0 ? 'Saldo a favor' : 'Saldo por cobrar' }}</span><strong>{{ $usd(abs($saldoCobro)) }}</strong>
                </div>
            @endisset
        </div>
        @include('comercial::transacciones-trazabilidad', ['registro' => $factura])
        @if ($vinculados->isNotEmpty())
            <section class="trazabilidad-diagrama__rama trazabilidad-diagrama__documentos">
                <h3><i class="bi bi-link-45deg" aria-hidden="true"></i> Documentos vinculados <span>{{ $vinculados->count() }}</span></h3>
                <div class="trazabilidad-diagrama__lista">
                    @foreach ($vinculados->groupBy(fn ($documento) => $metadatos($documento)[0]) as $tipo => $grupo)
                        <section class="trazabilidad-diagrama__grupo">
                            <h4><i class="bi {{ $metadatos($grupo->first())[1] }}" aria-hidden="true"></i> {{ $tipo }} <span>{{ $grupo->count() }}</span></h4>
                            <ul class="trazabilidad-diagrama__lista" role="list">
                            @foreach ($grupo as $documento)
                                @php
                                    [, $icono, $color] = $metadatos($documento);
                                    $ruta = $modulo.'.'.$documento->tipo;
                                    $enPeriodo = $periodo === null || (int) substr($documento->fecha, 0, 4) === $periodo;
                                @endphp
                                <li id="{{ $mapa }}-documento-{{ $documento->id }}">
                                    <div class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--{{ $color }}">
                                        <i class="bi {{ $icono }} trazabilidad-diagrama__icono" aria-hidden="true"></i>
                                        <div class="trazabilidad-diagrama__datos">
                                            <span>{{ $fechaLocal($documento->fecha) }}</span>
                                            @if ($documento->tipo === 'recepciones' && Gate::allows('permiso', ['compras.ordenes-compra.index', 'leer']))
                                                <a href="{{ route('compras.ordenes-compra.recepciones.index', $documento->id_documento_origen) }}#recepcion-{{ $documento->id }}">{{ $documento->numero }}</a>
                                            @elseif ($enPeriodo && Gate::allows('permiso', [$ruta.'.index', 'leer']))
                                                <a href="{{ route($ruta.'.show', $documento->id) }}" target="_blank" rel="noopener">{{ $documento->numero }}</a>
                                            @else
                                                <strong>{{ $documento->numero }}</strong>
                                            @endif
                                            <span>{{ $usd((int) $documento->total) }}</span>
                                        </div>
                                        <span class="trazabilidad-diagrama__estado {{ $documento->anulado_at ? 'trazabilidad-diagrama__estado--anulado' : 'trazabilidad-diagrama__estado--vigente' }}">{{ $documento->anulado_at ? 'Anulado' : 'Vigente' }}</span>
                                    </div>
                                    <div class="trazabilidad-diagrama__derivaciones">
                                        @include('comercial::transacciones-trazabilidad', ['registro' => $documento])
                                    </div>
                                </li>
                            @endforeach
                            </ul>
                        </section>
                    @endforeach
                </div>
            </section>
        @endif
        @if ($factura->lineas->isNotEmpty())
            <section class="trazabilidad-diagrama__rama trazabilidad-diagrama__conceptos">
                <h3><i class="bi bi-card-checklist" aria-hidden="true"></i> Productos y servicios facturados <span>{{ $factura->lineas->count() }}</span></h3>
                <ul class="trazabilidad-diagrama__lista" role="list">
                    @foreach ($factura->lineas as $linea)
                        @php
                            $producto = $productosTrazabilidad->get($linea->id_producto);
                            $tipoLinea = match ($producto?->tipo_producto) {
                                'servicio' => 'Servicio facturado',
                                'producto' => 'Producto inventariable',
                                'no_inventariable' => 'Producto no inventariable',
                                default => 'Concepto facturado',
                            };
                        @endphp
                        <li class="trazabilidad-diagrama__nodo">
                            <div class="trazabilidad-diagrama__datos">
                                <span>{{ $tipoLinea }}@if ($producto?->codigo) · {{ $producto->codigo }}@endif</span>
                                <strong>{{ $linea->descripcion }}</strong>
                                <span>{{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $linea->cantidad, 3) }} · USD {{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $linea->total, 2) }}</span>
                            </div>
                        </li>
                    @endforeach
                </ul>
            </section>
        @endif
        @if ($movimientosCobro->isNotEmpty())
            <section class="trazabilidad-diagrama__rama trazabilidad-diagrama__cobros">
                <h3><i class="bi bi-cash-coin" aria-hidden="true"></i> Cobros registrados <span>{{ $movimientosCobro->count() }}</span></h3>
                <ul class="trazabilidad-diagrama__lista" role="list">
                    @foreach ($movimientosCobro as $cobro)
                        <li class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--inventario" id="{{ $mapa }}-cobro-{{ $cobro->id }}">
                            <i class="bi bi-credit-card trazabilidad-diagrama__icono" aria-hidden="true"></i>
                            <div class="trazabilidad-diagrama__datos">
                                <strong>{{ $usd((int) $cobro->importe) }}</strong>
                                <span>{{ $fechaLocal($cobro->fecha) }} · {{ $cobro->referencia ?: 'N.º '.$cobro->id }}</span>
                                <span>{{ $cobro->cuenta }} · {{ $cobro->tipo === 'caja' ? 'Cobrado en caja' : ($cobro->id_conciliacion ? 'Conciliado' : 'Pendiente de conciliación') }}</span>
                                @can('permiso', ['caja-bancos.movimientos.index', 'leer'])
                                    <a href="{{ route('caja-bancos.movimientos.show', $cobro->id) }}">Ver ingreso</a>
                                @endcan
                                @if ($cobro->id_conciliacion && Gate::allows('permiso', ['caja-bancos.conciliacion.index', 'leer']))
                                    <a href="{{ route('caja-bancos.conciliacion.show', $cobro->id_conciliacion) }}">Ver conciliación</a>
                                @endif
                            </div>
                        </li>
                    @endforeach
                </ul>
            </section>
        @endif
        @if ($relaciones->isNotEmpty())
            <section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__relaciones" aria-label="Documentos relacionados">
                <h3><i class="bi bi-folder2-open me-1" aria-hidden="true"></i>Documentos relacionados</h3>
                <ul class="trazabilidad-diagrama__fichas" role="list">
                    @foreach ($relaciones as [$tipo, $referencia, $icono, $destino])
                        <li><a href="#{{ $destino }}" data-traza-enlace><i class="bi {{ $icono }}" aria-hidden="true"></i><span>{{ $tipo }}<strong>{{ $referencia }}</strong></span></a></li>
                    @endforeach
                </ul>
            </section>
        @elseif (!$tieneTransacciones)
            <p class="trazabilidad-diagrama__vacio">Este documento todavía no tiene transacciones ni documentos vinculados.</p>
        @endif
        <section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__flujo" aria-label="Flujo de trazabilidad">
            <h3><i class="bi bi-clock-history me-1" aria-hidden="true"></i>Flujo de trazabilidad <span>(Recorrido)</span></h3>
            <ol class="trazabilidad-diagrama__eventos" role="list">
                @foreach ($eventos->sortBy(fn (array $evento) => [$evento[0], $evento[5] ?? '9999']) as [$fecha, $tipo, $referencia, $icono, $destino])
                    <li><a href="#{{ $destino }}" data-traza-enlace data-traza-paso="{{ $loop->iteration }}">
                        <i class="bi {{ $icono }}" aria-hidden="true"></i>
                        <span>
                            <strong>{{ $loop->iteration }}. {{ $tipo }}</strong>
                            <span>{{ $referencia }}</span>
                            <time datetime="{{ $fecha }}">{{ $fechaLocal($fecha) }}</time>
                        </span>
                    </a></li>
                @endforeach
            </ol>
        </section>
    </div>
</details>
