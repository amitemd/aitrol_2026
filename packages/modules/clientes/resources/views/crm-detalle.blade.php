@extends('layouts.adminlte')

@section('title', $oportunidad ? 'Oportunidad comercial' : 'Nueva oportunidad')

@section('content')
@php
    $dinero = static fn ($valor) => \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $valor, 2);
    $cerrada = $oportunidad && in_array($oportunidad->etapa, ['ganada', 'perdida'], true);
    $editar = !$oportunidad || (!$cerrada && Gate::allows('permiso', ['clientes.crm', 'actualizar']));
@endphp
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3"><div class="container-fluid">
    <header class="factura-cabecera"><div><a href="{{ route('clientes.crm') }}">← CRM y oportunidades</a><h1>{{ $oportunidad->titulo ?? 'Nueva oportunidad' }}</h1><p>{{ $oportunidad ? ($oportunidad->cliente ?? $oportunidad->prospecto).' · '.$etapas[$oportunidad->etapa][0] : 'Registro comercial · Sucursal activa' }}</p></div></header>
    @if ($errors->any()) <div class="alert alert-danger" role="alert">{{ $errors->first() }}</div> @endif
    <div @class(['factura-distribucion' => $oportunidad !== null])><div class="factura-cuerpo"><section class="factura-seccion"><h2>Datos de la oportunidad</h2>
        @if ($editar)
        <form method="post" action="{{ $oportunidad ? route('clientes.crm.update', $oportunidad->id) : route('clientes.crm.store') }}" class="row g-3">@csrf
            <div class="col-md-8"><label class="form-label" for="crm-titulo">Oportunidad</label><input id="crm-titulo" name="titulo" class="form-control" maxlength="120" value="{{ old('titulo', $oportunidad->titulo ?? '') }}" required></div>
            <div class="col-md-4"><label class="form-label" for="crm-responsable">Responsable</label><select id="crm-responsable" name="id_responsable" class="form-select" required>@foreach ($responsables as $responsable)<option value="{{ $responsable->id }}" @selected(old('id_responsable', $oportunidad->id_responsable ?? auth()->id()) == $responsable->id)>{{ $responsable->name }}</option>@endforeach</select></div>
            <div class="col-md-6"><label class="form-label" for="crm-cliente">Cliente vinculado</label><select id="crm-cliente" name="id_cliente" class="form-select" data-select2-url="{{ route('clientes.crm.clientes') }}" data-select2-min="0" data-select2-placeholder="Buscar cliente"><option value=""></option>@if (old('id_cliente', $oportunidad->id_cliente ?? null))<option selected value="{{ old('id_cliente', $oportunidad->id_cliente ?? null) }}">{{ $oportunidad->cliente ?? 'Cliente seleccionado' }}</option>@endif</select></div>
            <div class="col-md-6"><label class="form-label" for="crm-prospecto">Nombre del prospecto</label><input class="form-control" id="crm-prospecto" name="prospecto" maxlength="160" placeholder="Si todavía no es cliente" value="{{ old('prospecto', $oportunidad->prospecto ?? '') }}"></div>
            @foreach (['contacto' => ['Contacto', 'text', 120], 'correo' => ['Correo', 'email', 150], 'telefono' => ['Teléfono', 'text', 40]] as $campo => [$nombre, $tipo, $max])<div class="col-md-4"><label class="form-label" for="crm-{{ $campo }}">{{ $nombre }}</label><input class="form-control" id="crm-{{ $campo }}" name="{{ $campo }}" type="{{ $tipo }}" maxlength="{{ $max }}" value="{{ old($campo, $oportunidad->{$campo} ?? '') }}"></div>@endforeach
            <div class="col-md-4"><label class="form-label" for="crm-origen">Origen</label><select class="form-select" id="crm-origen" name="origen">@foreach ($origenes as $clave => $nombre)<option value="{{ $clave }}" @selected(old('origen', $oportunidad->origen ?? 'otro') === $clave)>{{ $nombre }}</option>@endforeach</select></div>
            <div class="col-md-4"><label class="form-label" for="crm-importe">Importe estimado (USD)</label><input type="number" id="crm-importe" class="form-control" name="importe" min="0" max="9999999.99" step="0.01" value="{{ old('importe', $dinero($oportunidad->importe ?? 0)) }}" required></div>
            <div class="col-md-4"><label class="form-label" for="crm-fecha">Cierre previsto</label><input type="date" id="crm-fecha" name="fecha_prevista" class="form-control" value="{{ old('fecha_prevista', $oportunidad->fecha_prevista ?? '') }}"></div>
            <div class="col-12"><label class="form-label" for="crm-notas">Notas comerciales</label><input id="crm-notas" name="notas" maxlength="500" class="form-control" value="{{ old('notas', $oportunidad->notas ?? '') }}"></div>
            <div class="col-12 d-flex gap-2 justify-content-end"><a class="btn btn-outline-secondary" href="{{ route('clientes.crm') }}">Volver</a><button class="btn btn-primary"><i class="bi bi-check-lg"></i> Guardar oportunidad</button></div>
        </form>
        @else
            <dl class="factura-totales"><div><dt>Responsable</dt><dd>{{ $oportunidad->responsable }}</dd></div><div><dt>Contacto</dt><dd>{{ $oportunidad->contacto ?? '—' }}</dd></div><div><dt>Correo</dt><dd>{{ $oportunidad->correo ?? '—' }}</dd></div><div><dt>Teléfono</dt><dd>{{ $oportunidad->telefono ?? '—' }}</dd></div><div><dt>Notas</dt><dd>{{ $oportunidad->notas ?? '—' }}</dd></div></dl>
        @endif
    </section>
    @if ($oportunidad)
    @can('permiso', ['ventas.cotizaciones.index', 'leer'])
    <section class="factura-seccion">
        <div class="factura-seccion-barra mb-3"><h2><i class="bi bi-file-earmark-text"></i> Cotizaciones vinculadas</h2>
            @if ($editar && $oportunidad->id_cliente && Gate::allows('permiso', ['ventas.cotizaciones.index', 'escribir']))
                <a class="btn btn-outline-primary btn-sm" href="{{ route('clientes.crm.cotizaciones.crear', $oportunidad->id) }}"><i class="bi bi-plus-lg"></i> Nueva cotización</a>
            @endif
        </div>
        @if (!$oportunidad->id_cliente && !$cerrada)<p class="text-body-secondary">Vincula un cliente para cotizar.</p>@endif
        @if ($cotizaciones->isEmpty())<p class="text-body-secondary mb-0">Sin cotizaciones vinculadas.</p>@else
        <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead><tr><th>Número</th><th>Emisión</th><th>Vigente hasta</th><th class="text-end">Total USD</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>
        @foreach ($cotizaciones as $cotizacion)<tr><td>{{ $cotizacion->numero }}</td><td>{{ $cotizacion->fecha }}</td><td>{{ $cotizacion->valida_hasta }}</td><td class="text-end">{{ $dinero($cotizacion->total) }}</td><td>{{ $cotizacion->anulado_at ? 'Anulada' : ($cotizacion->valida_hasta < $hoy ? 'Vencida' : 'Vigente') }}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{{ route('ventas.cotizaciones.show', $cotizacion->id) }}" aria-label="Ver cotización" title="Ver cotización"><i class="bi bi-eye"></i></a></td></tr>@endforeach
        </tbody></table></div>@endif
    </section>
    @endcan
    <section class="factura-seccion"><h2>Agenda e historial comercial</h2>
        @if ($editar)<form method="post" action="{{ route('clientes.crm.agendar', $oportunidad->id) }}" class="row g-2 mb-3 align-items-end">@csrf<div class="col-md-3"><label class="form-label" for="crm-tipo">Actividad</label><select name="tipo" id="crm-tipo" class="form-select">@foreach ($tipos as $clave => $nombre)<option value="{{ $clave }}">{{ $nombre }}</option>@endforeach</select></div><div class="col-md-3"><label class="form-label" for="crm-actividad-fecha">Fecha</label><input id="crm-actividad-fecha" class="form-control" type="date" name="fecha" value="{{ $hoy }}" required></div><div class="col-md-4"><label class="form-label" for="crm-actividad-desc">Descripción</label><input id="crm-actividad-desc" name="descripcion" class="form-control" maxlength="250" required></div><div class="col-auto"><button class="btn btn-outline-primary"><i class="bi bi-plus"></i> Agendar</button></div></form>@endif
        @forelse ($actividades as $actividad)
            <div class="border rounded p-3 mb-2"><div class="d-flex justify-content-between"><strong>{{ $tipos[$actividad->tipo] ?? 'Cambio de etapa' }} · {{ $actividad->fecha }}</strong><small class="text-body-secondary">{{ $actividad->completada_at ? 'Completada' : ($actividad->fecha < $hoy ? 'Vencida' : 'Pendiente') }}</small></div><p class="mb-1">{{ $actividad->descripcion }}</p>
                @if ($actividad->resultado)<small>{{ $actividad->resultado }}</small>@elseif (!$actividad->completada_at && Gate::allows('permiso', ['clientes.crm', 'actualizar']))<form method="post" action="{{ route('clientes.crm.completar', [$oportunidad->id, $actividad->id]) }}" class="d-flex gap-2 mt-2">@csrf<input class="form-control" name="resultado" maxlength="500" placeholder="Resultado de la actividad" aria-label="Resultado" required><button class="btn btn-outline-success">Completar</button></form>@endif
            </div>
        @empty <p class="text-body-secondary">Sin actividades.</p> @endforelse
    </section>
    @endif
    </div>
    @if ($oportunidad)<aside class="factura-seccion factura-resumen"><h2>Situación comercial</h2><dl class="factura-totales"><div><dt>Etapa</dt><dd>{{ $etapas[$oportunidad->etapa][0] }}</dd></div><div><dt>Probabilidad</dt><dd>{{ $oportunidad->probabilidad }}%</dd></div><div><dt>Importe estimado</dt><dd>USD {{ $dinero($oportunidad->importe) }}</dd></div><div><dt>Previsión ponderada</dt><dd>USD {{ $dinero(intdiv($oportunidad->importe * $oportunidad->probabilidad + 50, 100)) }}</dd></div><div><dt>Cierre previsto</dt><dd>{{ $oportunidad->fecha_prevista ?? '—' }}</dd></div></dl>
        @if ($editar)<form method="post" action="{{ route('clientes.crm.etapa', $oportunidad->id) }}">@csrf<input type="hidden" name="etapa_anterior" value="{{ $oportunidad->etapa }}"><label class="form-label" for="crm-cambio">Cambiar etapa</label><select name="etapa" class="form-select mb-2" id="crm-cambio" required><option value="">Selecciona</option>@foreach ($etapas as $clave => [$nombre])@if ($clave !== $oportunidad->etapa)<option value="{{ $clave }}">{{ $nombre }}</option>@endif @endforeach</select><label class="form-label" for="crm-motivo">Motivo (obligatorio si se pierde)</label><input id="crm-motivo" name="motivo" class="form-control mb-3" maxlength="250"><button class="btn btn-primary w-100">Actualizar etapa</button></form>@endif
        @if ($oportunidad->motivo_cierre)<p class="small">{{ $oportunidad->motivo_cierre }}</p>@endif
    </aside>@endif
    </div>
</div></main>
@endsection
