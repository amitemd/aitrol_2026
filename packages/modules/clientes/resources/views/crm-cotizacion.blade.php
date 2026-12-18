@extends('layouts.adminlte')

@section('title', 'Nueva cotización comercial')

@section('content')
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
    <header class="factura-cabecera"><div><a href="{{ route('clientes.crm.show', $oportunidad->id) }}"><i class="bi bi-arrow-left"></i> {{ $oportunidad->titulo }}</a><h1>Nueva cotización comercial</h1><p>Período {{ $periodo }} · USD</p></div></header>
    @include('comercial::errores')
    <form method="POST" action="{{ route('clientes.crm.cotizaciones.store', $oportunidad->id) }}" class="factura-distribucion" data-comercial-documento data-compras-resumen>
        @csrf
        <input type="hidden" name="clave_operacion" value="{{ old('clave_operacion', $clave) }}">
        <div class="factura-cuerpo">
            <section class="factura-seccion"><h2><i class="bi bi-person"></i> Cliente y vigencia</h2>
                <div class="row g-3"><div class="col-md-6"><label for="cot-cliente" class="form-label">Cliente</label><input id="cot-cliente" class="form-control" value="{{ $oportunidad->cliente }}" readonly></div>
                <div class="col-md-3"><label for="cot-fecha" class="form-label">Fecha de emisión</label><input id="cot-fecha" name="fecha" type="date" class="form-control" value="{{ old('fecha', $fecha) }}" min="{{ $periodo }}-01-01" max="{{ $periodo }}-12-31" required></div>
                <div class="col-md-3"><label for="cot-vigencia" class="form-label">Vigente hasta</label><input id="cot-vigencia" name="valida_hasta" type="date" class="form-control" value="{{ old('valida_hasta', $vigencia) }}" required></div></div>
            </section>
            <section class="factura-seccion factura-detalle"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-box-seam"></i> Productos y servicios</h2><button type="button" class="btn btn-sm btn-outline-primary" data-comercial-agregar><i class="bi bi-plus-lg"></i> Agregar línea</button></div>
                <div class="d-grid gap-2" data-comercial-lineas>
                    @foreach (old('lineas', [[]]) as $indice => $linea)
                        @include('comercial::linea', ['ruta' => 'ventas.cotizaciones', 'vinculado' => false, 'retencion' => false, 'indice' => $indice, 'linea' => $linea, 'productoSeleccionado' => $productos->get((int) ($linea['id_producto'] ?? 0))])
                    @endforeach
                </div>
                <template data-comercial-plantilla>@include('comercial::linea', ['ruta' => 'ventas.cotizaciones', 'vinculado' => false, 'retencion' => false, 'indice' => '__INDICE__', 'linea' => [], 'productoSeleccionado' => null])</template>
            </section>
            <section class="factura-seccion"><label for="cot-observacion" class="form-label">Condiciones y observaciones</label><textarea id="cot-observacion" name="observacion" class="form-control" rows="3" maxlength="500">{{ old('observacion') }}</textarea></section>
        </div>
        <aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator"></i> Resumen de cotización</h2><dl class="factura-totales" aria-live="polite"><div><dt>Subtotal</dt><dd data-compras-subtotal>$0,00</dd></div><div><dt>Impuesto</dt><dd data-compras-impuesto>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-compras-total>$0,00</dd></div></dl><button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle"></i> Registrar cotización</button></section></aside>
    </form>
</div></main>
@endsection
