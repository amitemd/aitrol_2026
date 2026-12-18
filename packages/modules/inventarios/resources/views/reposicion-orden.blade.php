@extends('layouts.adminlte')

@section('title', 'Orden de reposición')

@section('content')
@php
    $cantidad = static fn ($v) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $v, 3);
    $maximoOrden = intdiv(min(1000000000, $plan['sugerida']), $plan['multiplo']) * $plan['multiplo'];
@endphp
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{{ route('inventarios.reposicion.index', ['dias' => $dias]) }}"><i class="bi bi-arrow-left"></i> Reposición planificada</a><h1>Nueva orden de reposición</h1><p>Período {{ $periodo }} · USD</p></div></header>
    @include('comercial::errores')
    <form method="post" action="{{ route('inventarios.reposicion.generar', $producto->id) }}" class="factura-distribucion">@csrf<input type="hidden" name="clave_operacion" value="{{ old('clave_operacion',$clave) }}"><input type="hidden" name="dias_historial" value="{{ $dias }}">
    <div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-truck"></i> Proveedor y producto</h2><div class="row g-3"><div class="col-md-6"><label class="form-label" for="rep-proveedor">Proveedor preferido</label><input id="rep-proveedor" class="form-control" value="{{ $proveedor->nombre }}" readonly></div><div class="col-md-6"><label class="form-label" for="rep-producto">Producto</label><input id="rep-producto" class="form-control" value="{{ $producto->codigo }} · {{ $producto->nombre }}" readonly></div><div class="col-md-6"><label class="form-label" for="rep-fecha">Fecha de orden</label><input id="rep-fecha" name="fecha" type="date" class="form-control" min="{{ $periodo }}-01-01" max="{{ $periodo }}-12-31" value="{{ old('fecha',$fecha) }}" required></div></div></section>
    <section class="factura-seccion"><h2><i class="bi bi-box-seam"></i> Cantidad y precio</h2><div class="row g-3"><div class="col-md-4"><label class="form-label" for="rep-cantidad">Cantidad a pedir</label><input id="rep-cantidad" name="cantidad" type="number" class="form-control" min="{{ $cantidad($plan['multiplo']) }}" max="{{ $cantidad($maximoOrden) }}" step="{{ $cantidad($plan['multiplo']) }}" value="{{ old('cantidad',$cantidad($maximoOrden)) }}" required></div><div class="col-md-4"><label class="form-label" for="rep-precio">Precio unitario USD</label><input id="rep-precio" name="precio" type="number" class="form-control" min="0.0001" max="100000" step="0.0001" value="{{ old('precio',$precio) }}" required><small class="text-body-secondary">Verifica el precio acordado con el proveedor.</small></div><div class="col-md-4"><label class="form-label" for="rep-tasa">Impuesto (%)</label><input id="rep-tasa" name="tasa" type="number" class="form-control" min="0" max="100" step="0.01" value="{{ old('tasa',$tasa) }}"></div></div></section></div>
    <aside class="factura-resumen"><section class="factura-seccion"><h2>Plan de abastecimiento</h2><dl class="factura-totales"><div><dt>Existencia</dt><dd>{{ $cantidad($plan['existencia']) }}</dd></div><div><dt>Por recibir</dt><dd>{{ $cantidad($plan['confirmadas']) }}</dd></div><div><dt>Por aprobar</dt><dd>{{ $cantidad($plan['por_aprobar']) }}</dd></div><div><dt>Demanda durante plazo</dt><dd>{{ $cantidad($plan['demanda_plazo']) }}</dd></div><div class="factura-total"><dt>Sugerencia actual</dt><dd>{{ $cantidad($plan['sugerida']) }}</dd></div></dl><button class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> Generar orden de compra</button></section></aside></form>
</div></main>
@endsection
