@php
    $tituloCaptura = $solicitud ? 'Nueva solicitud de compra' : 'Nueva orden de compra';
    $regreso = $solicitud ? 'compras.presupuestos.index' : 'compras.ordenes-compra.index';
    $etiquetaRegreso = $solicitud ? 'Presupuestos de compra' : 'Órdenes de compra';
    $destino = $solicitud ? 'compras.solicitudes.store' : 'compras.ordenes-compra.store';
    $lineasCaptura = count($lineasCaptura) ? $lineasCaptura : [[]];
@endphp
<main class="app-content factura-venta py-3 py-lg-4">
    <div class="container-fluid">
        <header class="factura-cabecera">
            <div>
                <a href="{{ route($regreso) }}" data-workspace-link="{{ $regreso }}" data-workspace-label="{{ $etiquetaRegreso }}" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> {{ $etiquetaRegreso }}</a>
                <h1>{{ $tituloCaptura }}</h1><p>Período {{ $periodo }} · USD</p>
            </div>
        </header>
        @include('comercial::errores')
        <form method="POST" action="{{ route($destino) }}" class="factura-distribucion" data-comercial-documento data-compras-resumen>
            @csrf
            <div class="factura-cuerpo">
                <section class="factura-seccion">
                    <h2><i class="bi bi-receipt" aria-hidden="true"></i> {{ $solicitud ? 'Presupuesto de compra' : 'Proveedor y orden de compra' }}</h2>
                    <div class="row g-3">
                        @if ($solicitud)
                            <input type="hidden" name="id_presupuesto" value="{{ $presupuesto['id'] }}">
                            <div class="col-md-7"><label for="captura-centro" class="form-label">Centro de costo</label><input id="captura-centro" class="form-control" value="{{ $presupuesto['centro'] }}" readonly></div>
                        @else
                            <div class="col-md-7"><label for="captura-proveedor" class="form-label">Proveedor</label><select id="captura-proveedor" name="id_tercero" class="form-select" data-select2-url="{{ route('compras.ordenes-compra.opciones', 'terceros') }}" data-select2-min="0" data-select2-placeholder="Busca por nombre o identificación" required><option value=""></option></select></div>
                        @endif
                        <div class="col-md-5"><label for="captura-fecha" class="form-label">Fecha de {{ $solicitud ? 'solicitud' : 'emisión' }}</label><input id="captura-fecha" name="fecha" type="date" class="form-control" value="{{ old('fecha', $fecha) }}" min="{{ $periodo }}-01-01" max="{{ $periodo }}-12-31" required></div>
                        @unless ($solicitud)
                            <div class="col-md-6"><label for="captura-numero" class="form-label">Número de orden</label><input id="captura-numero" name="numero" class="form-control" maxlength="60" value="{{ old('numero') }}" required></div>
                        @endunless
                    </div>
                </section>
                <section class="factura-seccion factura-detalle">
                    <div class="factura-seccion-barra mb-3"><h2><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2><button type="button" class="btn btn-sm btn-outline-primary" data-comercial-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar línea</button></div>
                    <div class="d-grid gap-2" data-comercial-lineas>
                        @foreach ($lineasCaptura as $indice => $linea)
                            @php($fila = is_array($linea) ? $linea : [])
                            @include('comercial::linea', ['ruta' => 'compras.ordenes-compra', 'vinculado' => false, 'retencion' => false, 'indice' => $indice, 'linea' => $fila, 'productoSeleccionado' => ($productos ?? collect())->get((int) ($fila['id_producto'] ?? 0))])
                        @endforeach
                    </div>
                    <template data-comercial-plantilla>@include('comercial::linea', ['ruta' => 'compras.ordenes-compra', 'vinculado' => false, 'retencion' => false, 'indice' => '__INDICE__', 'linea' => [], 'productoSeleccionado' => null])</template>
                </section>
                <section class="factura-seccion"><label for="captura-motivo" class="form-label">{{ $solicitud ? 'Motivo de la solicitud' : 'Observación' }}</label><textarea id="captura-motivo" name="{{ $solicitud ? 'motivo' : 'observacion' }}" class="form-control" rows="2" maxlength="500" @required($solicitud)>{{ old($solicitud ? 'motivo' : 'observacion') }}</textarea></section>
            </div>
            <aside class="factura-resumen">
                <section class="factura-seccion"><h2><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de {{ $solicitud ? 'la solicitud' : 'la orden' }}</h2>
                    <dl class="factura-totales" aria-live="polite"><div><dt>Subtotal sin impuestos</dt><dd data-compras-subtotal>$0,00</dd></div><div><dt>Impuesto</dt><dd data-compras-impuesto>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-compras-total>$0,00</dd></div></dl>
                    @if ($solicitud)<p class="small">Disponible USD {{ $presupuesto['disponible'] }}. El presupuesto se reserva al aprobar.</p>@endif
                    <button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>{{ $solicitud ? 'Enviar a revisión' : 'Guardar orden' }}</button>
                </section>
            </aside>
        </form>
    </div>
</main>
