@extends('layouts.adminlte')

@section('title', 'Nuevo acuerdo marco')

@section('content')
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
    <header class="factura-cabecera"><div><a href="{{ route('compras.acuerdos.index') }}"><i class="bi bi-arrow-left"></i> Acuerdos marco de compra</a><h1>Nuevo acuerdo marco</h1><p>Vigencia de cantidades y precios pactados · USD</p></div></header>
    @include('comercial::errores')
    <form method="POST" action="{{ route('compras.acuerdos.store') }}" class="factura-distribucion" data-comercial-documento data-compras-resumen>@csrf
        <div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-truck"></i> Proveedor y condiciones</h2><div class="row g-3">
            <div class="col-md-7"><label class="form-label" for="ac-proveedor">Proveedor</label><select class="form-select" id="ac-proveedor" name="id_proveedor" data-select2-url="{{ route('compras.ordenes-compra.opciones','terceros') }}" data-select2-min="0" data-select2-placeholder="Buscar proveedor" required><option value=""></option>@if ($proveedor)<option value="{{ $proveedor->id }}" selected>{{ $proveedor->identificacion }} · {{ $proveedor->nombre }}</option>@endif</select></div>
            <div class="col-md-5"><label class="form-label" for="ac-numero">Número o referencia del acuerdo</label><input class="form-control" id="ac-numero" name="numero" value="{{ old('numero') }}" maxlength="60" required></div>
            <div class="col-md-6"><label class="form-label" for="ac-desde">Vigente desde</label><input class="form-control" id="ac-desde" name="vigente_desde" type="date" value="{{ old('vigente_desde', now('America/Guayaquil')->toDateString()) }}" required></div>
            <div class="col-md-6"><label class="form-label" for="ac-hasta">Vigente hasta</label><input class="form-control" id="ac-hasta" name="vigente_hasta" type="date" value="{{ old('vigente_hasta', now('America/Guayaquil')->addYear()->toDateString()) }}" required></div>
        </div></section><section class="factura-seccion factura-detalle"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-box-seam"></i> Cantidades y precios contratados</h2><button type="button" class="btn btn-sm btn-outline-primary" data-comercial-agregar><i class="bi bi-plus-lg"></i> Agregar línea</button></div>
            <div class="d-grid gap-2" data-comercial-lineas>@foreach ($lineas->isEmpty() ? [[]] : $lineas as $indice => $linea) @include('comercial::linea', ['ruta' => 'compras.ordenes-compra', 'vinculado' => false, 'retencion' => false, 'productoObligatorio' => true, 'indice' => $indice, 'linea' => $linea, 'productoSeleccionado' => $productos->get((int) ($linea['id_producto'] ?? 0))]) @endforeach</div>
            <template data-comercial-plantilla>@include('comercial::linea', ['ruta' => 'compras.ordenes-compra', 'vinculado' => false, 'retencion' => false, 'productoObligatorio' => true, 'indice' => '__INDICE__', 'linea' => [], 'productoSeleccionado' => null])</template>
        </section><section class="factura-seccion"><label class="form-label" for="ac-observacion">Condiciones comerciales</label><textarea class="form-control" id="ac-observacion" name="observacion" rows="3" maxlength="500">{{ old('observacion') }}</textarea></section></div>
        <aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator"></i> Compromiso máximo estimado</h2><dl class="factura-totales" aria-live="polite"><div><dt>Subtotal</dt><dd data-compras-subtotal>$0,00</dd></div><div><dt>Impuesto</dt><dd data-compras-impuesto>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-compras-total>$0,00</dd></div></dl><p class="text-body-secondary small">Las órdenes se generarán después de activar el acuerdo.</p><button class="btn btn-primary w-100">Guardar borrador</button></section></aside>
    </form>
</div></main>
@endsection
