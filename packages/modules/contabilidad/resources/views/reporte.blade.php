@extends('layouts.adminlte')

@php
    [$titulo, $icono] = config('contabilidad.reportes.'.$reporte);
    $ruta = 'contabilidad.reportes.'.$reporte;
    $etiquetas = $columnas + [
        'ingresos' => 'Ingresos', 'gastos' => 'Gastos', 'resultado' => 'Resultado',
        'activos' => 'Activos', 'pasivos' => 'Pasivos', 'patrimonio' => 'Patrimonio total', 'patrimonio_registrado' => 'Patrimonio registrado',
        'resultado_acumulado' => 'Resultado acumulado pendiente de traspaso', 'pasivo_patrimonio' => 'Pasivo más patrimonio',
        'diferencia' => 'Diferencia', 'apertura' => 'Saldo inicial', 'cierre' => 'Saldo final', 'neto' => 'Variación del efectivo',
    ];
@endphp
@section('title', $titulo.' | Contabilidad')
@if ($balance !== null)
    @push('styles')
        <link rel="stylesheet" href="{{ asset('balance-financiero.css') }}?v={{ filemtime(public_path('balance-financiero.css')) }}">
    @endpush
    @push('scripts')
        <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('balance-financiero.js') }}?v={{ filemtime(public_path('balance-financiero.js')) }}" defer></script>
    @endpush
@endif
@section('content')
    @include('partials.listado-cabecera', ['titulo' => $titulo, 'subtitulo' => 'Reportes contables · USD', 'icono' => $icono])
    <div class="app-content"><div class="container-fluid">
        @include('partials.listado-modal', ['iconoModal' => $icono])
        <div @class(['card clientes-directorio', 'balance-reporte' => $balance !== null]) @if ($balance !== null) data-balance-financiero @else data-ajax-list @endif>
            <form method="GET" action="{{ route($ruta) }}" data-ajax-search class="row g-2 align-items-end m-0 p-3 border-bottom">
                @if ($reporte === 'mayorizacion')
                    <div class="col-sm-6 col-xl-3">
                        <label class="form-label" for="co-filtro-cuenta">{{ __('Cuenta') }}</label>
                        <select id="co-filtro-cuenta" name="id_cuenta" data-select2-min="0" data-select2-placeholder="Todas las cuentas"
                            data-select2-url="{{ route('contabilidad.reportes.opciones') }}" class="form-select">
                            <option value="">Todas las cuentas</option>
                            @if ($cuenta)<option value="{{ $cuenta->id }}" selected>{{ $cuenta->codigo }} · {{ $cuenta->nombre }}</option>@endif
                        </select>
                    </div>
                @endif
                @if ($filtraCentro)
                    <div class="col-sm-6 col-xl-3">
                        <label class="form-label" for="co-filtro-centro">Centro de costos</label>
                        <select id="co-filtro-centro" name="id_centro_costo" class="form-select">
                            <option value="">Todos los centros</option>
                            <option value="0" @selected((string) ($filtros['id_centro_costo'] ?? '') === '0')>Sin centro asignado</option>
                            @foreach ($centros as $centro)
                                <option value="{{ $centro->id }}" @selected((int) ($filtros['id_centro_costo'] ?? 0) === (int) $centro->id)>
                                    {{ $centro->codigo }} · {{ $centro->nombre }}{{ $centro->activo ? '' : ' (inactivo)' }}
                                </option>
                            @endforeach
                        </select>
                    </div>
                @endif
                @foreach ($reporte === 'balance-financiero' ? ['hasta' => 'Fecha de corte'] : ['desde' => 'Desde', 'hasta' => 'Hasta'] as $campo => $etiqueta)
                    <div class="col-sm-auto">
                        <label class="form-label" for="co-{{ $campo }}">{{ __($etiqueta) }}</label>
                        <input type="date" id="co-{{ $campo }}" name="{{ $campo }}" class="form-control" value="{{ $filtros[$campo] }}" required>
                    </div>
                @endforeach
                <div class="col-auto d-flex gap-2">
                    <button class="btn btn-outline-primary">Consultar</button>
                    <a href="{{ route($ruta.'.exportar', $filtros) }}" class="btn btn-outline-secondary"><i class="bi bi-download me-1" aria-hidden="true"></i>CSV</a>
                    @if ($balance !== null)
                        <button type="button" class="btn btn-outline-secondary" data-imprimir-balance><i class="bi bi-printer me-1" aria-hidden="true"></i>Imprimir</button>
                    @endif
                </div>
            </form>
            @if ($control['posteriores'] > 0)
                <div class="alert alert-info m-3 mb-0" role="status">
                    Hay {{ $control['posteriores'] }} asiento(s) con fecha posterior a este corte. El último está fechado el {{ \Illuminate\Support\Carbon::parse($control['ultima_fecha'])->format('d/m/Y') }}.
                    <a class="alert-link" href="{{ route($ruta, array_replace($filtros, ['hasta' => $control['ultima_fecha']])) }}">Consultar hasta el último asiento</a>
                </div>
            @endif
            @if ($control['inconsistentes'] > 0)
                <div class="alert alert-danger m-3 mb-0" role="alert">Se detectaron {{ $control['inconsistentes'] }} asientos con partidas incompletas o descuadradas al corte. Revisa el diario antes de emitir informes.</div>
            @endif
            @if ($control['sin_asiento'] > 0)
                <div class="alert alert-warning m-3 mb-0" role="alert">Hay {{ $control['sin_asiento'] }} operación(es) por revisar sin asiento vinculado al corte. Consulta el control de operaciones contabilizables.</div>
            @endif
            @if ($totales)
                <dl class="row g-2 m-0 px-3 py-2 border-bottom">
                    @foreach ($totales as $campo => $valor)
                        <div class="col-6 col-md-4 col-xl-3">
                            <div class="bg-body-tertiary rounded border p-2 h-100">
                                <dt class="small text-body-secondary">{{ $etiquetas[$campo] ?? $campo }}</dt><dd class="mb-0 fw-semibold">@if ($balance !== null) @include('contabilidad::balance-importe', ['importe' => $valor, 'tipoSaldo' => 'Negativo']) @else {{ $valor }} @endif</dd>
                            </div>
                        </div>
                    @endforeach
                </dl>
            @endif
                <details class="m-3 border rounded p-3">
                    <summary class="fw-semibold">Control de operaciones contabilizables</summary>
                    <p class="small text-body-secondary mt-2">Operaciones con importe hasta el corte y su vínculo con el diario. Revisa los registros sin asiento, incluidas las operaciones anteriores a la activación contable y los préstamos cuya entrega todavía está pendiente de confirmar.</p>
                    <div class="table-responsive"><table class="table table-sm align-middle mb-0">
                        <thead><tr><th>Operación</th><th class="text-end">Registros</th><th class="text-end">Sin asiento al corte</th><th>Primer registro por revisar</th></tr></thead>
                        <tbody>
                            @forelse ($control['origenes'] as $origen)
                                <tr><td>{{ $origen->grupo }}</td><td class="text-end">{{ $origen->operaciones }}</td><td class="text-end">{{ $origen->sin_asiento }}</td><td>{{ $origen->primer_pendiente ?? '—' }}</td></tr>
                            @empty
                                <tr><td colspan="4" class="text-body-secondary">Todavía no hay operaciones para revisar.</td></tr>
                            @endforelse
                        </tbody>
                    </table></div>
                </details>
            @if ($balance !== null)
                @include('contabilidad::balance-situacion')
            @else
            <div class="table-responsive">
                <table class="table table-hover align-middle mb-0">
                    <caption class="visually-hidden">{{ $titulo }}</caption>
                    <thead class="clientes-tabla-cabecera"><tr>@foreach ($columnas as $etiqueta)<th scope="col">{{ __($etiqueta) }}</th>@endforeach</tr></thead>
                    <tbody>
                        @forelse ($registros as $fila)
                            <tr>@foreach ($columnas as $campo => $etiqueta)
                                <td>@include('contabilidad::valor', ['valor' => $fila[$campo] ?? ($campo === 'centro_costo' ? 'Sin centro asignado' : null)])</td>
                            @endforeach</tr>
                        @empty
                            <tr><td colspan="{{ count($columnas) }}">@include('contabilidad::vacio', ['texto' => 'No hay movimientos para el período seleccionado'])</td></tr>
                        @endforelse
                    </tbody>
                </table>
            </div>
            @if ($registros instanceof \Illuminate\Pagination\LengthAwarePaginator)
                <div class="card-footer">{{ $registros->links('partials.paginacion-tabla') }}</div>
            @endif
            @endif
        </div>
    </div></div>
@endsection
