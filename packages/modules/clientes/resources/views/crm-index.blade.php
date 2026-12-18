@extends('layouts.adminlte')

@section('title', 'CRM y oportunidades')

@section('content')
@php
    $dinero = static fn ($valor) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $valor, 2);
    $abiertas = $resumen->whereNotIn('etapa', ['ganada', 'perdida']);
    $mayor = max(1, $resumen->max('cantidad'));
@endphp
<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between align-items-center gap-2">
    <div class="d-flex gap-3 align-items-center"><span class="clientes-icono"><i class="bi bi-funnel"></i></span><div><h1 class="fs-3 mb-0">CRM y oportunidades</h1><p class="text-body-secondary mb-0">Seguimiento comercial · Sucursal activa</p></div></div>
    <div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary" href="{{ route('clientes.crm.agenda') }}" data-workspace-link="clientes.crm.agenda" data-workspace-label="Agenda comercial" data-workspace-forward><i class="bi bi-calendar-check"></i> Agenda</a>
    @can('permiso', ['clientes.crm', 'escribir'])<a class="btn btn-primary" href="{{ route('clientes.crm.crear') }}" data-workspace-link="clientes.crm.crear" data-workspace-label="Nueva oportunidad" data-workspace-forward><i class="bi bi-plus-lg"></i> Nueva oportunidad</a>@endcan</div>
</div></div>
<div class="app-content"><div class="container-fluid">
    <div class="row g-2 mb-3">
        @foreach (['Pipeline abierto' => 'USD '.$dinero($abiertas->sum('importe')), 'Previsión ponderada' => 'USD '.$dinero($abiertas->sum('ponderado')), 'Oportunidades ganadas' => $resumen->firstWhere('etapa', 'ganada')['cantidad'], 'Actividades vencidas' => $vencidas] as $nombre => $valor)
            <div class="col-6 col-lg-3"><div class="card h-100 p-3 mb-0"><small class="text-body-secondary">{{ $nombre }}</small><strong class="fs-5">{{ $valor }}</strong>@if ($nombre === 'Actividades vencidas')<a class="stretched-link" href="{{ route('clientes.crm.agenda', ['estado' => 'vencidas']) }}" aria-label="Ver actividades vencidas"></a>@endif</div></div>
        @endforeach
    </div>
    <div class="card p-3 mb-3"><h2 class="h6">Pipeline por etapa</h2><div class="row g-2">
        @foreach ($resumen as $fila)
            <div class="col-6 col-md-4 col-xl-2"><a class="d-block border rounded p-2 text-reset text-decoration-none" href="{{ route('clientes.crm', ['etapa' => $fila['etapa']]) }}"><span class="small">{{ $etapas[$fila['etapa']][0] }}</span><strong class="d-block fs-5">{{ $fila['cantidad'] }}</strong><div class="progress my-2" style="height: 5px"><div class="progress-bar" style="width: {{ intdiv($fila['cantidad'] * 100, $mayor) }}%"></div></div><small>USD {{ $dinero($fila['importe']) }}</small></a></div>
        @endforeach
    </div></div>
    <div class="card clientes-directorio">
        <form method="get" action="{{ route('clientes.crm') }}" class="row g-2 align-items-end p-3"><div class="col-md-6"><label class="form-label" for="crm-q">Buscar</label><input id="crm-q" class="form-control" name="q" value="{{ $q }}" placeholder="Oportunidad o cliente"></div><div class="col-md-3"><label class="form-label" for="crm-etapa">Etapa</label><select id="crm-etapa" class="form-select" name="etapa"><option value="">Todas</option>@foreach ($etapas as $clave => [$nombre])<option value="{{ $clave }}" @selected($etapa === $clave)>{{ $nombre }}</option>@endforeach</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button> <a class="btn btn-outline-secondary" href="{{ route('clientes.crm') }}">Limpiar</a></div></form>
        <div class="px-3 py-2 border-top small text-body-secondary">{{ $oportunidades->total() }} oportunidades</div>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Oportunidad</th><th>Cliente / prospecto</th><th>Responsable</th><th>Etapa</th><th class="text-end">Importe estimado</th><th class="text-end">Previsión</th><th>Cierre previsto</th><th>Próxima actividad</th><th>Acciones</th></tr></thead><tbody>
            @forelse ($oportunidades as $fila)
                <tr><td><strong>{{ $fila->titulo }}</strong></td><td>{{ $fila->cliente ?? $fila->prospecto }}</td><td>{{ $fila->responsable }}</td><td>{{ $etapas[$fila->etapa][0] }}</td><td class="text-end">{{ $dinero($fila->importe) }}</td><td class="text-end">{{ $dinero(intdiv($fila->importe * $fila->probabilidad + 50, 100)) }}</td><td>{{ $fila->fecha_prevista ?? '—' }}</td><td @class(['text-danger fw-semibold' => $fila->proxima && $fila->proxima < $hoy && !in_array($fila->etapa, ['ganada','perdida'], true)])>{{ $fila->proxima ?? '—' }}</td><td><a class="btn btn-sm btn-outline-primary" title="Ver oportunidad" aria-label="Ver oportunidad" href="{{ route('clientes.crm.show', $fila->id) }}"><i class="bi bi-eye"></i></a></td></tr>
            @empty <tr><td colspan="9" class="text-center text-body-secondary py-5">No hay oportunidades para mostrar.</td></tr> @endforelse
        </tbody></table></div><div class="card-footer">{{ $oportunidades->links() }}</div>
    </div>
</div></div>
@endsection
