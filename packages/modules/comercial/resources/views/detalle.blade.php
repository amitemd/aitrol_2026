@extends('layouts.adminlte')

@section('title', 'Documento '.$documento['numero'])
@section('content')
    <div class="app-content py-3">
        <div class="container-fluid">
            @if ($visorFactura)
                <h1 class="visually-hidden">{{ $modulo === 'compras' ? 'Factura de compra' : 'Factura' }} {{ $documento['numero'] }}</h1>
                @include('comercial::visor-factura', ['logoEnFicha' => $logoFactura !== null, 'detalleModal' => true])
                <div class="d-flex justify-content-center mt-3">
                    <a href="{{ route($modulo.'.'.$seccion.'.index') }}" class="btn btn-outline-secondary">{{ __('Cerrar') }}</a>
                </div>
            @else
                <section class="card" data-ajax-form>
                    <h1 class="card-header fs-5">Documento {{ $documento['numero'] }}</h1>
                    <div class="card-body">
                        @if ($oportunidadCrm ?? null)
                            <div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2">
                                <div><strong>Oportunidad de origen</strong><div>{{ $oportunidadCrm->titulo }}</div><small>Revisión {{ $oportunidadCrm->revision }} · Vigente hasta {{ $oportunidadCrm->valida_hasta }}</small></div>
                                <a class="btn btn-outline-primary btn-sm" href="{{ route('clientes.crm.show', $oportunidadCrm->id) }}"><i class="bi bi-arrow-up-right-square"></i> Ver oportunidad</a>
                            </div>
                        @endif
                        @if ($acuerdoCompra ?? null)
                            <div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2"><div><strong>Acuerdo marco de origen</strong><div>{{ $acuerdoCompra->numero }}</div></div><a class="btn btn-outline-primary btn-sm" href="{{ route('compras.acuerdos.show', $acuerdoCompra->id) }}"><i class="bi bi-arrow-up-right-square"></i> Ver acuerdo</a></div>
                        @endif
                        @if ($reposicion ?? null)
                            <div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2"><div><strong>Reposición planificada de origen</strong><div>{{ $reposicion->codigo }} · {{ $reposicion->nombre }}</div><small>Historial {{ $reposicion->dias_historial }} días · Sugerencia original {{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $reposicion->cantidad_sugerida, 3) }}</small></div><a class="btn btn-outline-primary btn-sm" href="{{ route('inventarios.reposicion.index', ['q' => $reposicion->codigo, 'dias' => $reposicion->dias_historial]) }}"><i class="bi bi-arrow-up-right-square"></i> Ver planificación</a></div>
                        @endif
                        @include('comercial::contenido-documento')
                    </div>
                    <div class="card-footer text-end">
                        @if ($modulo === 'compras' && $seccion === 'ordenes-compra')
                            @if (($documento['id_solicitud_compra'] ?? null) !== null)
                                <a href="{{ route('compras.solicitudes.show', $documento['id_solicitud_compra']) }}"
                                    class="btn btn-outline-primary">Solicitud de origen</a>
                            @endif
                            @if (($documento['estado_aprobacion'] ?? null) !== null)
                                <a href="{{ route('compras.aprobaciones.show', $documento['id']) }}" class="btn btn-outline-primary"
                                    data-workspace-link="compras.aprobaciones.{{ $documento['id'] }}" data-workspace-label="Aprobación de la orden">Revisar aprobación</a>
                            @endif
                            <a href="{{ route('compras.ordenes-compra.recepciones.index', $documento['id']) }}"
                                class="btn btn-outline-primary" data-workspace-link="compras.recepciones.{{ $documento['id'] }}"
                                data-workspace-label="Recepciones de la orden">Recepciones de la orden</a>
                        @endif
                        <a href="{{ route($modulo.'.'.$seccion.'.index') }}" class="btn btn-outline-secondary"
                            @if ($modulo === 'compras' && $seccion === 'ordenes-compra') data-workspace-link="compras.ordenes-compra.index" data-workspace-label="Órdenes de compra" data-workspace-forward
                            @else data-ajax-close @endif>{{ $modulo === 'compras' && $seccion === 'ordenes-compra' ? 'Volver a órdenes' : __('Cerrar') }}</a>
                    </div>
                </section>
            @endif
        </div>
    </div>
@endsection
