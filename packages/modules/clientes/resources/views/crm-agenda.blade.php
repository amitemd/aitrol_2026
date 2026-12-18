@extends('layouts.adminlte')

@section('title', 'Agenda comercial')
@section('content')
<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center justify-content-between gap-2"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-calendar-check"></i></span><div><h1 class="fs-3 mb-0">Agenda comercial</h1><p class="text-body-secondary mb-0">Actividades de oportunidades de la sucursal</p></div></div><a href="{{ route('clientes.crm') }}" class="btn btn-outline-primary">CRM y oportunidades</a></div></div>
<div class="app-content"><div class="container-fluid"><div class="card clientes-directorio">
    <form class="row g-2 align-items-end p-3" method="get" action="{{ route('clientes.crm.agenda') }}"><div class="col-md-4"><label for="estado-agenda" class="form-label">Estado</label><select id="estado-agenda" class="form-select" name="estado">@foreach ($estados as $clave => $nombre)<option value="{{ $clave }}" @selected($estado === $clave)>{{ $nombre }}</option>@endforeach</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button></div></form>
    <div class="px-3 py-2 border-top small text-body-secondary">{{ $actividades->total() }} actividades</div>
    <div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Fecha</th><th>Actividad</th><th>Oportunidad</th><th>Cliente / prospecto</th><th>Responsable</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>
        @forelse ($actividades as $fila)
            @php $vencida = !$fila->completada_at && $fila->fecha < $hoy && !in_array($fila->etapa, ['ganada', 'perdida'], true); @endphp
            <tr><td @class(['text-danger fw-semibold' => $vencida])>{{ $fila->fecha }}</td><td><strong>{{ $tipos[$fila->tipo] }}</strong><div class="small text-body-secondary">{{ $fila->descripcion }}</div></td><td>{{ $fila->titulo }}</td><td>{{ $fila->titular }}</td><td>{{ $fila->responsable }}</td><td>{{ $fila->completada_at ? 'Completada' : ($vencida ? 'Vencida' : 'Pendiente') }}</td><td><a class="btn btn-sm btn-outline-primary" href="{{ route('clientes.crm.show', $fila->id_oportunidad) }}" title="Ver oportunidad" aria-label="Ver oportunidad"><i class="bi bi-eye"></i></a></td></tr>
        @empty <tr><td colspan="7" class="text-center text-body-secondary py-5">No hay actividades para mostrar.</td></tr> @endforelse
    </tbody></table></div><div class="card-footer">{{ $actividades->links() }}</div>
</div></div></div>
@endsection
