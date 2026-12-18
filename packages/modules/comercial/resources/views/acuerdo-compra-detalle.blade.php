@extends('layouts.adminlte')

@section('title', 'Acuerdo '.$acuerdo->numero)

@section('content')
@php
    $cantidad = static fn ($valor) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $valor, 3);
    $precio = static fn ($valor) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $valor, 4);
    $dinero = static fn ($valor) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $valor, 2);
    $vigente = $acuerdo->estado === 'activo' && $hoy >= $acuerdo->vigente_desde && $hoy <= $acuerdo->vigente_hasta;
    $liberar = $vigente && $hoy >= $periodo.'-01-01' && $hoy <= $periodo.'-12-31' && Gate::allows('permiso', ['compras.ordenes-compra.index', 'escribir']);
@endphp
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3"><div class="container-fluid">
    <header class="factura-cabecera"><div><a href="{{ route('compras.acuerdos.index') }}"><i class="bi bi-arrow-left"></i> Acuerdos marco de compra</a><h1>{{ $acuerdo->numero }}</h1><p>{{ $acuerdo->proveedor }} · {{ ucfirst($acuerdo->estado) }}</p></div></header>
    @include('comercial::errores')
    <div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Vigencia y condiciones</h2><dl class="row mb-0"><dt class="col-sm-3">Proveedor</dt><dd class="col-sm-9">{{ $acuerdo->proveedor }}</dd><dt class="col-sm-3">Vigencia</dt><dd class="col-sm-9">{{ $acuerdo->vigente_desde }} a {{ $acuerdo->vigente_hasta }}</dd><dt class="col-sm-3">Condiciones</dt><dd class="col-sm-9">{{ $acuerdo->observacion ?: '—' }}</dd>@if ($acuerdo->motivo_cierre)<dt class="col-sm-3">Motivo de cierre</dt><dd class="col-sm-9">{{ $acuerdo->motivo_cierre }}</dd>@endif</dl></section>
        <section class="factura-seccion"><h2>Cantidades contratadas y utilizadas</h2>
            @if ($liberar)<form action="{{ route('compras.acuerdos.liberar', $acuerdo->id) }}" method="post">@csrf<input type="hidden" name="clave_operacion" value="{{ old('clave_operacion', $clave) }}">@endif
            <div class="table-responsive"><table class="table align-middle"><thead><tr><th>Producto o servicio</th><th class="text-end">Precio USD</th><th class="text-end">Contratado</th><th class="text-end">Comprometido</th><th class="text-end">Disponible</th>@if ($liberar)<th style="min-width:130px">Cantidad a pedir</th>@endif</tr></thead><tbody>
                @foreach ($lineas as $linea)<tr><td>{{ $linea->descripcion }}</td><td class="text-end">{{ $precio($linea->precio) }}</td><td class="text-end">{{ $cantidad($linea->cantidad) }}</td><td class="text-end">{{ $cantidad($linea->comprometida) }}</td><td class="text-end fw-semibold">{{ $cantidad($linea->disponible) }}</td>@if ($liberar)<td><input type="number" name="cantidades[{{ $linea->id }}]" aria-label="Cantidad a pedir de {{ $linea->descripcion }}" class="form-control" min="0" max="{{ $cantidad($linea->disponible) }}" step="0.001" value="{{ old('cantidades.'.$linea->id, '0') }}"></td>@endif</tr>@endforeach
            </tbody></table></div>
            @if ($liberar)<div class="row g-2 align-items-end"><div class="col-md-4"><label class="form-label" for="ac-fecha">Fecha de orden</label><input id="ac-fecha" class="form-control" type="date" name="fecha" min="{{ max($acuerdo->vigente_desde, $periodo.'-01-01') }}" max="{{ min($acuerdo->vigente_hasta, $periodo.'-12-31') }}" value="{{ old('fecha', $hoy) }}" required></div><div class="col-auto"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Generar orden de compra</button></div></div></form>@elseif ($vigente && $periodo !== (int) substr($hoy, 0, 4))<p class="small text-body-secondary">Selecciona el período operativo actual para generar una orden.</p>@endif
        </section><section class="factura-seccion"><h2>Órdenes generadas</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Número</th><th>Fecha</th><th>Estado</th><th class="text-end">Total USD</th><th class="text-end">Acciones</th></tr></thead><tbody>
            @forelse ($ordenes as $orden)<tr><td>{{ $orden->numero }}</td><td>{{ $orden->fecha }}</td><td>{{ $orden->anulado_at ? 'Anulada' : ucfirst($orden->estado_aprobacion ?? 'Vigente') }}</td><td class="text-end">{{ $dinero($orden->total) }}</td><td class="text-end"><a class="btn btn-outline-primary btn-sm" href="{{ route('compras.ordenes-compra.show', $orden->id) }}" title="Ver orden" aria-label="Ver orden"><i class="bi bi-eye"></i></a></td></tr>@empty <tr><td colspan="5" class="text-body-secondary">Sin órdenes generadas.</td></tr>@endforelse
        </tbody></table></div></section>
    </div><aside class="factura-resumen"><section class="factura-seccion"><h2>Estado del acuerdo</h2><p class="fw-semibold">{{ $acuerdo->estado === 'activo' && !$vigente ? ($hoy > $acuerdo->vigente_hasta ? 'Vencido' : 'Vigencia futura') : ucfirst($acuerdo->estado) }}</p>
        @can('permiso', ['compras.ordenes-compra.index', 'actualizar'])
            @if ($acuerdo->estado === 'borrador' && $acuerdo->vigente_hasta >= $hoy)<form method="post" action="{{ route('compras.acuerdos.activar', $acuerdo->id) }}" class="mb-3">@csrf<button class="btn btn-primary w-100">Activar acuerdo</button></form>@endif
            @if ($acuerdo->estado !== 'cerrado')<form method="post" action="{{ route('compras.acuerdos.cerrar', $acuerdo->id) }}">@csrf<label class="form-label" for="ac-motivo">Motivo de cierre</label><textarea id="ac-motivo" class="form-control mb-2" name="motivo" maxlength="500" required></textarea><button class="btn btn-outline-danger w-100">Cerrar acuerdo</button></form>@endif
        @endcan
    </section></aside></div>
</div></main>
@endsection
