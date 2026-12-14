@extends('layouts.adminlte')

@section('title', 'Estado de cuenta del proveedor')
@section('content')
    @include('partials.listado-cabecera', ['titulo' => 'Estado de cuenta del proveedor', 'subtitulo' => 'Proveedores', 'icono' => 'bi-wallet2'])
    <div class="app-content">
        <div class="container-fluid">
            @include('partials.listado-modal', ['iconoModal' => 'bi-cash-stack'])
            <section class="card" data-ajax-list>
                <div class="card-body">
                    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
                        <div>
                            <h2 class="h5 mb-1">{{ $ficha->nombre }}</h2>
                            <span class="small text-body-secondary">{{ $ficha->identificacion->numero }} · Facturas contabilizadas de la sucursal activa</span>
                        </div>
                        <a href="{{ route('proveedores.reportes.cuentas-por-pagar', ['corte' => $corte->toDateString()]) }}"
                            class="btn btn-outline-primary" data-workspace-link="proveedores.reportes.cuentas-por-pagar"
                            data-workspace-label="Cuentas por pagar" data-workspace-forward>Cuentas por pagar</a>
                    </div>
                    <form class="row g-2 align-items-end mb-3" method="GET" action="{{ route('proveedores.estado-cuenta', $ficha->id) }}" data-ajax-search>
                        <div class="col-sm-auto">
                            <label for="cuenta-corte" class="form-label">Fecha de corte</label>
                            <input class="form-control" name="corte" type="date" id="cuenta-corte" value="{{ $corte->toDateString() }}" max="{{ now('America/Guayaquil')->toDateString() }}">
                        </div>
                        <div class="col-sm-auto">
                            <label for="cuenta-pendientes" class="form-label">Facturas</label>
                            <select id="cuenta-pendientes" name="pendientes" class="form-select">
                                <option value="0">Todas</option>
                                <option value="1" @selected($pendientes)>Solo con deuda</option>
                            </select>
                        </div>
                        <div class="col-auto"><button class="btn btn-outline-primary">Consultar</button></div>
                    </form>
                    <div class="row g-2">
                        @foreach (['pendiente' => 'Pendiente', 'vencido' => 'De lo pendiente, vencido', 'pagado' => 'Pagado', 'a_favor' => 'A favor de la empresa'] as $campo => $titulo)
                            <div class="col-sm-6 col-xl-3">
                                <div class="border rounded p-3 bg-body-tertiary h-100">
                                    <span class="small text-body-secondary">{{ $titulo }}</span>
                                    <strong @class(['d-block fs-5', 'text-danger' => $campo === 'vencido' && $totales->$campo > 0])>USD {{ number_format($totales->$campo / 100, 2) }}</strong>
                                </div>
                            </div>
                        @endforeach
                    </div>
                    @if ($sinAsiento?->cantidad > 0)
                        <p class="alert alert-warning mt-3 mb-0">Compras sin contabilizar al corte: {{ $sinAsiento->cantidad }} por USD {{ number_format($sinAsiento->total / 100, 2) }}. Se excluyen de los saldos.</p>
                    @endif
                </div>
                <div class="table-responsive">
                    <table class="table table-hover align-middle mb-0">
                        <thead class="clientes-tabla-cabecera">
                            <tr><th>Factura</th><th>Emisión</th><th>Vencimiento</th><th class="text-end">Facturado</th>
                                <th class="text-end">Ajustes y retenciones</th><th class="text-end">Pagado</th><th class="text-end">Saldo</th><th>Estado de pago</th><th class="text-end">Acciones</th></tr>
                        </thead>
                        <tbody>
                            @forelse ($filas as $fila)
                                <tr>
                                    <th scope="row" class="text-break">
                                        {{ \App\Services\XmlCompra::numeroDesdeClave($fila->numero) ?? $fila->numero }}
                                        @if ($abonos->has($fila->id))
                                            <details class="small fw-normal mt-1">
                                                <summary class="text-primary">Ver pagos ({{ $abonos[$fila->id]->count() }})</summary>
                                                @include('proveedores::movimientos-pago', ['movimientosPago' => $abonos[$fila->id], 'enModal' => false])
                                            </details>
                                        @endif
                                    </th>
                                    <td>{{ $fila->fecha }}</td><td>{{ $fila->vencimiento }}</td>
                                    @foreach (['total', 'ajustes', 'pagado', 'saldo'] as $campo)
                                        <td class="text-end">{{ number_format($fila->$campo / 100, 2) }}</td>
                                    @endforeach
                                    <td>@include('proveedores::estado-pago', ['pago' => $fila->pago])</td>
                                    <td class="text-end">
                                        @if ($puedeVerCompras && ($periodo === null || (int) substr($fila->fecha, 0, 4) === $periodo))
                                            <a class="btn btn-sm btn-outline-secondary" href="{{ route('compras.documentos.show', $fila->id) }}" data-ajax-open="Factura de compra">Ver compra</a>
                                            <a class="btn btn-sm btn-outline-secondary" href="{{ route('compras.documentos.trazabilidad', $fila->id) }}" data-ajax-open="Trazabilidad de la compra">Trazabilidad</a>
                                        @endif
                                        @if ($corte->isToday() && $fila->saldo > 0 && Gate::allows('permiso', ['caja-bancos.movimientos.index', 'escribir']))
                                            <a class="btn btn-sm btn-outline-primary" href="{{ route('proveedores.pagos.create', $fila->id) }}" data-ajax-open="Registrar pago">Registrar pago</a>
                                        @endif
                                    </td>
                                </tr>
                            @empty
                                <tr><td colspan="9" class="text-center text-body-secondary py-4">{{ $pendientes ? 'No hay deudas pendientes al corte.' : 'No hay facturas contabilizadas al corte.' }}</td></tr>
                            @endforelse
                        </tbody>
                    </table>
                </div>
                <div class="card-footer">{{ $filas->links('partials.paginacion-tabla') }}</div>
            </section>
        </div>
    </div>
@endsection
