@extends('layouts.adminlte')

@section('title', 'Acuerdos marco de compra')

@section('content')
    <div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap align-items-center justify-content-between gap-3">
        <div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-file-earmark-check" aria-hidden="true"></i></span><div><h1 class="mb-0 fs-3 fw-semibold">Acuerdos marco de compra</h1><p class="mb-0 text-body-secondary">Compras</p></div></div>
        @can('permiso', ['compras.ordenes-compra.index', 'escribir'])<a class="btn btn-primary" href="{{ route('compras.acuerdos.create') }}"><i class="bi bi-plus-lg"></i> Nuevo acuerdo</a>@endcan
    </div></div>
    <div class="app-content"><div class="container-fluid"><div class="card clientes-directorio">
        <form action="{{ route('compras.acuerdos.index') }}" class="row g-2 align-items-end m-0 p-3 border-bottom"><div class="col-md-5"><label class="form-label" for="acuerdo-q">Buscar</label><input class="form-control" id="acuerdo-q" name="q" value="{{ $q }}" placeholder="Número o proveedor" maxlength="120"></div><div class="col-md-3"><label class="form-label" for="acuerdo-estado">Estado</label><select class="form-select" id="acuerdo-estado" name="estado"><option value="">Todos</option>@foreach (['borrador' => 'Borrador', 'activo' => 'Activo', 'cerrado' => 'Cerrado'] as $valor => $nombre)<option value="{{ $valor }}" @selected($estado === $valor)>{{ $nombre }}</option>@endforeach</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button> <a class="btn btn-outline-secondary" href="{{ route('compras.ordenes-compra.index') }}">Órdenes de compra</a></div></form>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Proveedor</th><th>Desde</th><th>Hasta</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>
            @forelse ($acuerdos as $acuerdo)<tr><td><strong>{{ $acuerdo->numero }}</strong></td><td>{{ $acuerdo->proveedor }}</td><td>{{ $acuerdo->vigente_desde }}</td><td>{{ $acuerdo->vigente_hasta }}</td><td>{{ $acuerdo->estado === 'activo' && $acuerdo->vigente_hasta < now('America/Guayaquil')->toDateString() ? 'Vencido' : ucfirst($acuerdo->estado) }}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{{ route('compras.acuerdos.show', $acuerdo->id) }}" aria-label="Ver acuerdo" title="Ver acuerdo"><i class="bi bi-eye"></i></a></td></tr>
            @empty <tr><td colspan="6" class="text-center text-body-secondary p-5">Todavía no hay acuerdos para esta consulta.</td></tr>@endforelse
        </tbody></table></div><div class="card-footer">{{ $acuerdos->links('partials.paginacion-tabla') }}</div>
    </div></div></div>
@endsection
