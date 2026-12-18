@extends('layouts.adminlte')

@php
    $config = config('comercial.'.$modulo);
    [$titulo, $icono, $alta] = $config['secciones'][$seccion];
    $ruta = $modulo.'.'.$seccion;
    $reportes = $seccion === 'reportes';
@endphp
@section('title', $titulo.' | '.$config['titulo'])
@section('content')
    @include('partials.listado-cabecera', [
        'titulo' => $titulo, 'subtitulo' => $config['titulo'], 'icono' => $icono,
        'crearUrl' => $alta && Gate::allows('permiso', [$ruta.'.index', 'escribir']) ? route($ruta.'.create') : null,
        'crearTexto' => $alta,
        'crearWorkspace' => in_array($seccion, ['documentos', 'ordenes-compra', 'retenciones', 'notas-debito'], true) ? $ruta.'.create' : null,
    ])
    <div class="app-content">
        <div class="container-fluid">
            @include('partials.listado-modal', ['iconoModal' => $icono])
            @if (session('status')) <p class="alert alert-success" role="status">{{ session('status') }}</p> @endif
            <div class="card clientes-directorio" data-ajax-list>
                <form method="GET" action="{{ route($ruta.'.index') }}" class="row g-2 align-items-end m-0 p-3 border-bottom" data-ajax-search>
                    <div class="col-12 col-sm-5 col-lg-4">
                        <label class="form-label" for="com-q">{{ __('Buscar') }}</label>
                        <input class="form-control" id="com-q" name="q" value="{{ $filtros['q'] ?? '' }}" maxlength="120"
                            placeholder="{{ $ruta === 'compras.documentos' ? 'Número, clave de acceso o proveedor' : 'Número o '.Str::lower($config['tercero']) }}">
                    </div>
                    @foreach (['desde' => 'Desde', 'hasta' => 'Hasta'] as $campo => $etiqueta)
                        <div class="col-6 col-sm-3 col-lg-auto">
                            <label class="form-label" for="com-{{ $campo }}">{{ __($etiqueta) }}</label>
                            <input type="date" id="com-{{ $campo }}" name="{{ $campo }}" class="form-control" value="{{ $filtros[$campo] ?? '' }}">
                        </div>
                    @endforeach
                    <div class="col-auto d-flex gap-2">
                        <button class="btn btn-outline-primary">Filtrar</button>
                        @isset($pagosCompra)
                            <a class="btn btn-outline-primary" href="{{ route('proveedores.reportes.cuentas-por-pagar') }}"
                                data-workspace-link="proveedores.reportes.cuentas-por-pagar" data-workspace-label="Cuentas por pagar">Cuentas por pagar</a>
                        @endisset
                        @if ($ruta === 'compras.ordenes-compra')
                            <a href="{{ route('compras.acuerdos.index') }}" class="btn btn-outline-primary" data-workspace-link="compras.acuerdos.index" data-workspace-label="Acuerdos marco de compra" data-workspace-forward>Acuerdos marco</a>
                            <a href="{{ route('compras.solicitudes.index') }}" class="btn btn-outline-primary"
                                data-workspace-link="compras.solicitudes.index" data-workspace-label="Solicitudes de compra" data-workspace-forward>Solicitudes</a>
                            <a href="{{ route('compras.presupuestos.index') }}" class="btn btn-outline-primary"
                                data-workspace-link="compras.presupuestos.index" data-workspace-label="Presupuestos de compra" data-workspace-forward>Presupuestos</a>
                            <a href="{{ route('compras.aprobaciones.index') }}" class="btn btn-outline-primary"
                                data-workspace-link="compras.aprobaciones.index" data-workspace-label="Aprobaciones de compra" data-workspace-forward>Aprobaciones</a>
                        @endif
                        @if ($ruta === 'ventas.documentos' && Gate::allows('permiso', [$ruta.'.index', 'escribir']))
                            <a href="{{ route('ventas.facturas-recurrentes.index') }}" class="btn btn-outline-primary"
                                data-workspace-link="ventas.facturas-recurrentes.index" data-workspace-label="Facturas recurrentes" data-workspace-forward>Facturas recurrentes</a>
                        @endif
                        @if ($filtros)<a class="btn btn-outline-secondary" href="{{ route($ruta.'.index') }}" data-ajax-list-link>{{ __('Limpiar') }}</a>@endif
                        @if ($reportes)
                            <a class="btn btn-outline-primary" href="{{ route($ruta.'.exportar', $filtros) }}">
                                <i class="bi bi-download me-1" aria-hidden="true"></i> Exportar CSV
                            </a>
                        @endif
                    </div>
                </form>
                <div data-workspace-resultados>
                @if ($reportes)
                    @if ($modulo === 'compras')
                        <a href="{{ route('compras.reportes.pendientes') }}" class="btn btn-outline-primary mb-3"
                            data-workspace-link="compras.reportes.pendientes" data-workspace-label="Compras pendientes">Compras pendientes</a>
                    @endif
                    <div class="row g-2 m-0 p-3 border-bottom">
                        @foreach (['neto' => 'Importe neto', 'retenciones' => 'Retenciones vigentes', 'neto_menos_retenciones' => 'Neto menos retenciones'] as $campo => $etiqueta)
                            <div class="col-sm-4">
                                <div class="rounded border bg-body-tertiary p-3 h-100">
                                    <div class="small text-body-secondary">{{ __($etiqueta) }}</div>
                                    <strong class="fs-5">{{ $reporte[$campo] }}</strong>
                                </div>
                            </div>
                        @endforeach
                    </div>
                    <div class="table-responsive">
                        <table class="table table-hover align-middle mb-0">
                            <caption class="visually-hidden">Totales por tipo de documento</caption>
                            <thead class="clientes-tabla-cabecera"><tr><th>{{ __('Tipo') }}</th><th>{{ __('Estado') }}</th><th class="text-end">{{ __('Cantidad') }}</th><th class="text-end">Subtotal</th><th class="text-end">{{ __('Impuesto') }}</th><th class="text-end">{{ __('Total') }}</th></tr></thead>
                            <tbody>
                                @forelse ($reporte['filas'] as $fila)
                                    <tr>
                                        <th scope="row">{{ $config['secciones'][$fila['tipo']][0] }}</th>
                                        <td>{{ $fila['anulado'] ? 'Anulado' : 'Vigente' }}</td>
                                        @foreach (['cantidad', 'subtotal', 'impuesto', 'total'] as $campo)<td class="text-end">{{ $fila[$campo] }}</td>@endforeach
                                    </tr>
                                @empty
                                    <tr><td colspan="6">@include('comercial::vacio')</td></tr>
                                @endforelse
                            </tbody>
                        </table>
                    </div>
                @else
                    <div class="px-3 py-2 small text-body-secondary border-bottom">{{ $registros->total() }} {{ $registros->total() === 1 ? 'documento' : 'documentos' }}</div>
                    <div class="table-responsive">
                        <table class="table table-hover align-middle mb-0">
                            <caption class="visually-hidden">{{ $titulo }}</caption>
                            <thead class="clientes-tabla-cabecera">
                                <tr><th>{{ $ruta === 'compras.documentos' ? 'Número de comprobante' : 'Número' }}</th><th>{{ __('Fecha') }}</th><th>{{ $config['tercero'] }}</th><th class="text-end">{{ __('Total') }}</th>
                                    @isset($pagosCompra)
                                        <th class="text-end">Pagado</th><th class="text-end">Saldo</th><th>Estado de pago</th>
                                    @else
                                        <th>{{ __('Estado') }}</th>
                                    @endisset
                                    @include('partials.auditoria-cabeceras')
                                    <th class="text-end">{{ __('Acciones') }}</th></tr>
                            </thead>
                            <tbody>
                                @forelse ($registros as $fila)
                                    @php
                                        $venta = $cartera->get($fila['id']);
                                        $pago = $pagosCompra?->get($fila['id']);
                                    @endphp
                                    <tr>
                                        <th scope="row">
                                            @if ($ruta === 'compras.ordenes-compra')
                                                <a href="{{ route($ruta.'.show', $fila['id']) }}" data-workspace-link="{{ $ruta.'.'.$fila['id'] }}" data-workspace-label="Orden {{ $fila['numero'] }}" data-workspace-forward>{{ $fila['numero'] }}</a>
                                            @else
                                                {{ $fila['numero'] }}
                                            @endif
                                            @if ($ruta === 'compras.documentos' && !empty($fila['clave_acceso']))
                                                <small class="d-block fw-normal text-body-secondary text-break">Clave: {{ $fila['clave_acceso'] }}</small>
                                            @endif
                                            @include('partials.referencia-asiento', ['registroAsiento' => $fila])
                                            @if ($seccion === 'anulaciones')
                                                <small class="d-block text-body-secondary">{{ $config['secciones'][$fila['tipo']][0] }}</small>
                                            @endif
                                        </th>
                                        <td class="text-nowrap">{{ $fila['fecha'] }}</td>
                                        <td>{{ $fila['tercero'] }}
                                            @isset($pago)
                                                @include('proveedores::enlace-cuenta', ['idProveedor' => $fila['id_proveedor']])
                                            @endisset
                                        </td>
                                        <td class="text-end">{{ $fila['total'] }}</td>
                                        @isset($pago)
                                            <td class="text-end">{{ $pago['pagado'] === null ? '—' : number_format($pago['pagado'] / 100, 2) }}</td>
                                            <td class="text-end text-nowrap">
                                                {{ $pago['saldo'] === null ? '—' : number_format($pago['saldo'] / 100, 2) }}
                                                @if ($pago['ajustes'])
                                                    <small class="d-block text-body-secondary">Ajustes {{ number_format($pago['ajustes'] / 100, 2) }}</small>
                                                @endif
                                            </td>
                                            <td>@include('proveedores::estado-pago')</td>
                                        @else
                                        <td>
                                            @php
                                                $aprobacion = $fila['estado_aprobacion'] ?? null;
                                                $estadoDocumento = match (true) {
                                                    $venta !== null => [$venta['estado'], $venta['clase']],
                                                    (bool) $fila['anulado_at'] => ['Anulado', 'text-bg-secondary'],
                                                    $aprobacion === 'pendiente' => ['Pendiente de aprobación', 'text-bg-warning'],
                                                    $aprobacion === 'rechazada' => ['Rechazada', 'text-bg-danger'],
                                                    $aprobacion === 'aprobada' => ['Aprobada', 'text-bg-success'],
                                                    default => ['Vigente', 'text-bg-success'],
                                                };
                                            @endphp
                                            <span class="badge rounded-pill {{ $estadoDocumento[1] }}">{{ $estadoDocumento[0] }}</span>
                                            @if ($modulo === 'ventas' && $seccion === 'documentos')
                                                @if ($venta['saldo_etiqueta'] !== null)
                                                    <small class="d-block text-body-secondary mt-1">
                                                        {{ $venta['saldo_etiqueta'] }}
                                                        @if ($venta['saldo'] !== 0) · USD {{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal(abs($venta['saldo']), 2) }} @endif
                                                    </small>
                                                @endif
                                                @foreach (['acreditado' => 'Acreditado', 'cobrado' => 'Cobrado'] as $concepto => $etiqueta)
                                                    @if ($venta[$concepto] > 0)
                                                        <small class="d-block text-body-secondary">{{ $etiqueta }} · USD {{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal($venta[$concepto], 2) }}</small>
                                                    @endif
                                                @endforeach
                                                @include('comercial::estado-sri', ['documentoSri' => $fila])
                                            @endif
                                            @if ($seccion === 'anulaciones') <small class="d-block text-body-secondary">{{ $fila['anulado_at'] }}</small> @endif
                                        </td>
                                        @endisset
                                        @include('partials.auditoria-celdas', ['filaAuditoria' => $fila])
                                        <td class="text-end">
                                            @php
                                                $tituloDetalle = match ($ruta) {
                                                    'compras.documentos' => 'Factura de compra',
                                                    'ventas.documentos' => 'Factura',
                                                    default => 'Documento',
                                                };
                                            @endphp
                                            @component('partials.acciones-fila', ['ver' => route($ruta.'.show', $fila['id']), 'tituloVer' => $tituloDetalle.' '.$fila['numero'], 'verWorkspace' => $ruta === 'compras.ordenes-compra' ? $ruta.'.'.$fila['id'] : null])
                                                @if ($ruta === 'compras.ordenes-compra')
                                                    @if ($aprobacion !== null)
                                                        @include('partials.accion-fila-enlace', [
                                                            'href' => route('compras.aprobaciones.show', $fila['id']),
                                                            'etiqueta' => 'Revisar aprobación', 'icono' => 'bi-clipboard-check', 'modal' => false,
                                                            'workspace' => 'compras.aprobaciones.'.$fila['id'],
                                                        ])
                                                    @endif
                                                    @include('partials.accion-fila-enlace', [
                                                        'href' => route('compras.ordenes-compra.recepciones.index', $fila['id']),
                                                        'etiqueta' => 'Recepciones de la orden', 'icono' => 'bi-box-arrow-in-down', 'modal' => false,
                                                        'workspace' => 'compras.recepciones.'.$fila['id'],
                                                    ])
                                                @endif
                                                @if ($modulo === 'ventas' && $seccion === 'documentos')
                                                    @if (!$fila['anulado_at'] && $fila['id_asiento'] && $venta['saldo'] > 0 && Gate::allows('permiso', ['caja-bancos.movimientos.index', 'escribir']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('ventas.documentos.cobro.create', $fila['id']), 'etiqueta' => 'Registrar cobro', 'icono' => 'bi-cash-coin'])
                                                    @endif
                                                    @if ($fila['id_asiento'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('contabilidad.asientos.show', $fila['id_asiento']), 'etiqueta' => 'Ver asiento', 'icono' => 'bi-journal-text'])
                                                    @elseif (!$fila['id_asiento'] && !$fila['anulado_at'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir']) && Gate::allows('permiso', [$ruta.'.index', 'actualizar']))
                                                        <form method="POST" action="{{ route('ventas.documentos.contabilizar', $fila['id']) }}" data-ajax-action>
                                                            @csrf
                                                            <button type="submit" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-journal-plus" aria-hidden="true"></i> Generar asiento</button>
                                                        </form>
                                                    @endif
                                                    @include('partials.accion-fila-enlace', ['href' => route('ventas.documentos.trazabilidad', $fila['id']), 'etiqueta' => 'Ver trazabilidad', 'titulo' => 'Trazabilidad de la factura', 'icono' => 'bi-diagram-3'])
                                                    @if (!$fila['anulado_at'] && !$venta['credito_total'] && Gate::allows('permiso', ['ventas.retenciones.index', 'escribir']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('ventas.retenciones.create', ['origen' => $fila['id']]), 'etiqueta' => 'Agregar retención', 'titulo' => 'Registrar retención recibida', 'icono' => 'bi-percent'])
                                                    @endif
                                                    @if (!$fila['anulado_at'] && !$venta['credito_total'] && Gate::allows('permiso', [$ruta.'.index', 'actualizar']) && Gate::allows('permiso', ['ventas.notas-credito.index', 'escribir']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('ventas.notas-credito.create', ['origen' => $fila['id'], 'total' => 1]), 'etiqueta' => 'Anular con nota de crédito', 'icono' => 'bi-file-earmark-minus'])
                                                    @endif
                                                @endif
                                                @if ($ruta === 'compras.documentos')
                                                    @if (($pago['saldo'] ?? 0) > 0 && Gate::allows('permiso', ['caja-bancos.movimientos.index', 'escribir']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('proveedores.pagos.create', $fila['id']), 'etiqueta' => 'Registrar pago', 'icono' => 'bi-cash-coin'])
                                                    @endif
                                                    @if ($fila['tiene_respaldo'])
                                                        @include('partials.accion-fila-enlace', ['href' => route('compras.documentos.show', ['registro' => $fila['id'], 'respaldo' => 1]), 'etiqueta' => 'Ver archivo', 'titulo' => 'Respaldo de compra '.$fila['numero'], 'icono' => 'bi-file-earmark-text'])
                                                    @elseif (Gate::allows('permiso', [$ruta.'.index', 'actualizar']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('compras.documentos.respaldo.create', $fila['id']), 'etiqueta' => 'Subir archivo', 'icono' => 'bi-upload'])
                                                    @endif
                                                    @if (!$fila['anulado_at'] && Gate::allows('permiso', ['compras.retenciones.index', 'escribir']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('compras.retenciones.create', ['origen' => $fila['id']]), 'etiqueta' => 'Generar retención', 'titulo' => 'Generar retención electrónica', 'icono' => 'bi-percent'])
                                                    @endif
                                                    @include('partials.accion-fila-enlace', ['href' => route('compras.documentos.trazabilidad', $fila['id']), 'etiqueta' => 'Ver trazabilidad', 'titulo' => 'Trazabilidad de la compra', 'icono' => 'bi-diagram-3'])
                                                    @if ($fila['id_asiento'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']))
                                                        @include('partials.accion-fila-enlace', ['href' => route('contabilidad.asientos.show', $fila['id_asiento']), 'etiqueta' => 'Ver asiento', 'icono' => 'bi-journal-text'])
                                                    @elseif (!$fila['id_asiento'] && !$fila['anulado_at'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir']) && Gate::allows('permiso', [$ruta.'.index', 'actualizar']))
                                                        <form method="POST" action="{{ route('compras.documentos.contabilizar', $fila['id']) }}" data-ajax-action data-accion-confirmar="¿Generar el asiento de esta compra?">
                                                            @csrf
                                                            <button type="submit" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-journal-plus" aria-hidden="true"></i>Generar asiento</button>
                                                        </form>
                                                    @endif
                                                @endif
                                                @if ($seccion === 'retenciones' && !empty($fila['estado_retencion']))
                                                    @include('partials.accion-fila-enlace', ['href' => route($ruta.'.xml', $fila['id']), 'etiqueta' => 'Descargar XML', 'icono' => 'bi-download', 'modal' => false])
                                                @endif
                                                @if (!$fila['anulado_at'] && !($venta['credito_total'] ?? false) && Gate::allows('permiso', [$ruta.'.index', 'actualizar']))
                                                    @if ($seccion === 'documentos')<hr class="dropdown-divider my-1">@endif
                                                    @include('partials.accion-fila-enlace', ['href' => route($ruta.'.confirmar', $fila['id']), 'etiqueta' => $modulo === 'ventas' && $seccion === 'documentos' ? 'Anular factura' : 'Anular', 'titulo' => 'Anular documento', 'icono' => 'bi-x-circle'])
                                                @endif
                                            @endcomponent
                                        </td>
                                    </tr>
                                @empty
                                    <tr><td colspan="{{ isset($pagosCompra) ? 12 : 10 }}">@include('comercial::vacio')</td></tr>
                                @endforelse
                            </tbody>
                        </table>
                    </div>
                    <div class="card-footer">{{ $registros->links('partials.paginacion-tabla') }}</div>
                @endif
                </div>
            </div>
        </div>
    </div>
@endsection
