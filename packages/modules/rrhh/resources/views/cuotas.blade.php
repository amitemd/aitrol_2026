@extends('layouts.adminlte')
@php
    use Aitrol\Rrhh\Application\DatosRrhh;
    $dinero = static fn ($n) => DatosRrhh::importe((int) $n);
@endphp
@section('title', 'Plan de cuotas')
@section('content')
<link rel="stylesheet" href="{{ asset('factura-venta.css') }}">
<main class="app-content factura-venta py-3 py-lg-4">
    <div class="container-fluid">
        <header class="factura-cabecera">
            <div>
                <a href="{{ route('rrhh.prestamos.index') }}" data-workspace-link="rrhh.prestamos.index" data-workspace-label="Préstamos y anticipos" data-workspace-forward><i class="bi bi-arrow-left"></i> Préstamos y anticipos</a>
                <h1>Plan de cuotas · #{{ $prestamo->id }}</h1>
                <p>{{ $empleado->nombre }} · {{ $prestamo->titulo }} · {{ $prestamo->estado }}</p>
            </div>
        </header>
        @if ($errors->any())
            <p class="alert alert-danger" role="alert">{{ $errors->first() }}</p>
        @endif
        <div class="factura-distribucion">
            <div class="factura-cuerpo">
                @if ($prestamo->estado === 'aprobado')
                    <section class="factura-seccion">
                        <h2>Desembolso</h2>
                        @if ($asiento)
                            @include('rrhh::asiento')
                            <p class="small mt-2">Fecha contable del desembolso: {{ $asiento->fecha }}</p>
                            @if ($cuotas->whereNotNull('id_nomina')->isEmpty() && $cuotas->where('seccion', 'cobros')->isEmpty() && Gate::allows('permiso', ['rrhh.prestamos.index', 'actualizar']) && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir']))
                                <details class="mt-2" @if(old('asiento_original')) open @endif>
                                    <summary>Rectificar fecha del desembolso</summary>
                                    <form method="post" action="{{ route('rrhh.prestamos.rectificar-desembolso', $prestamo->id) }}" class="mt-3">
                                        @csrf
                                        <input type="hidden" name="asiento_original" value="{{ $asiento->id }}">
                                        <label class="form-label d-block">Fecha real del desembolso<input class="form-control" type="date" name="fecha_desembolso" max="{{ now('America/Guayaquil')->toDateString() }}" value="{{ old('fecha_desembolso', now('America/Guayaquil')->toDateString()) }}" required></label>
                                        <label class="form-label d-block">Motivo de la rectificación<input class="form-control" name="motivo" maxlength="120" value="{{ old('motivo') }}" required></label>
                                        <p class="small">Se conservará el comprobante original, se registrará su reversión y se generará el asiento con la fecha correcta.</p>
                                        <button class="btn btn-primary">Confirmar rectificación contable</button>
                                    </form>
                                </details>
                            @endif
                        @else
                            <p>Sin asiento vinculado. Confirma la entrega efectiva de USD {{ $dinero($prestamo->importe) }} (fecha prevista: {{ $prestamo->inicio }}) y revisa el diario para evitar duplicados. Esta acción registra el asiento.</p>
                            @if ($saldo > 0 && $prestamo->tipo === 'prestamo')
                                <p class="small">Para registrar un pago externo del empleado, primero contabiliza el desembolso.</p>
                            @endif
                            @if (Gate::allows('permiso', ['rrhh.prestamos.index', 'actualizar']) && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir']))
                                <details @if(old('referencia')) open @endif>
                                    <summary>Contabilizar desembolso</summary>
                                    <form method="post" action="{{ route('rrhh.prestamos.desembolso', $prestamo->id) }}" class="mt-3">
                                        @csrf
                                        <label class="form-label d-block">Fecha real del desembolso<input class="form-control" type="date" name="fecha_desembolso" max="{{ now('America/Guayaquil')->toDateString() }}" value="{{ old('fecha_desembolso', now('America/Guayaquil')->toDateString()) }}" required></label>
                                        @include('rrhh::cuenta', ['campo' => 'cartera', 'tituloCuenta' => 'Cuenta por cobrar al empleado', 'clase' => 'activo'])
                                        @include('rrhh::cuenta', ['campo' => 'banco', 'tituloCuenta' => 'Caja o banco de origen', 'clase' => 'activo'])
                                        <label class="form-label d-block">Referencia de la entrega efectuada<input class="form-control" name="referencia" maxlength="80" value="{{ old('referencia') }}" required></label>
                                        <button class="btn btn-primary">Confirmar asiento de desembolso</button>
                                    </form>
                                </details>
                            @endif
                        @endif
                    </section>
                    @if ($asiento && $saldo > 0 && $prestamo->tipo === 'prestamo' && Gate::allows('permiso', ['rrhh.prestamos.index', 'actualizar']) && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir']))
                        <section class="factura-seccion">
                            <h2>Pago externo del empleado</h2>
                            <p class="small">Registra solo dinero ya recibido. El abono reduce el capital de inmediato y ajusta las cuotas automáticas pendientes. No se descuenta por nómina.</p>
                            <form class="row g-3" method="post" action="{{ route('rrhh.prestamos.cobros', $prestamo->id) }}">
                                @csrf
                                <div class="col-md-6"><label class="form-label d-block">Fecha de cobro<input class="form-control" type="date" name="fecha_cobro" min="{{ $asiento->fecha }}" max="{{ now('America/Guayaquil')->toDateString() }}" value="{{ old('fecha_cobro') }}" required></label></div>
                                <div class="col-md-6"><label class="form-label d-block">Abono a capital (USD)<input class="form-control" name="importe" type="number" min="0.01" max="{{ $dinero($saldo) }}" step="0.01" value="{{ old('importe') }}" required></label></div>
                                <div class="col-md-6">@include('rrhh::cuenta', ['campo' => 'banco', 'tituloCuenta' => 'Caja o banco receptor', 'clase' => 'activo'])</div>
                                <div class="col-md-6"><label class="form-label d-block">Recibo o referencia de transferencia<input class="form-control" name="referencia_cobro" maxlength="80" value="{{ old('referencia_cobro') }}" required></label></div>
                                <div class="col-12"><button class="btn btn-primary">Confirmar pago y contabilizar</button></div>
                            </form>
                        </section>
                    @endif
                    @if ($saldo > 0 && !$programado && Gate::allows('permiso', ['rrhh.novedades.index', 'escribir']))
                        <section class="factura-seccion">
                            <h2>Programar saldo disponible</h2>
                            <form method="post" action="{{ route('rrhh.prestamos.programar', $prestamo->id) }}" class="row g-3" data-plan-prestamo="{{ $saldo }}">
                                @csrf
                                <div class="col-md-6"><label class="form-label d-block">Primera cuota<input name="inicio" type="date" min="{{ max($prestamo->inicio, $asiento?->fecha ?? $prestamo->inicio) }}" value="{{ old('inicio') }}" class="form-control" required></label></div>
                                <div class="col-md-6"><label class="form-label d-block">Interés nominal anual (%)<input class="form-control" name="tasa" type="number" min="0" max="100" step="0.01" value="{{ $prestamo->tipo === 'anticipo' ? 0 : old('tasa', 0) }}" @readonly($prestamo->tipo === 'anticipo')></label></div>
                                <div class="col-12 small text-body-secondary">0 % sin interés. Solo para préstamos con tasa pactada y verificada. Se calcula sobre el saldo de cada mes. Los anticipos no generan intereses.</div>
                                <input type="hidden" name="calcular_por" value="{{ old('calcular_por') }}">
                                <div class="col-md-6"><label class="form-label d-block">Número de meses <small class="text-primary" data-auto-meses></small><input name="cuotas" type="number" min="1" max="60" value="{{ old('cuotas') }}" class="form-control" placeholder="Ej. 20"></label></div>
                                <div class="col-md-6"><label class="form-label d-block">Cuota mensual (USD) <small class="text-primary" data-auto-cuota></small><input name="cuota_maxima" type="number" min="0.01" step="0.01" max="9999999.99" value="{{ old('cuota_maxima') }}" class="form-control" placeholder="Ej. 250.00"></label></div>
                                <div class="col-12"><output class="d-block alert alert-info mb-0" aria-live="polite">Indica los meses o el máximo que puede pagar cada mes, incluido el interés.</output></div>
                                <div class="col-12"><label class="form-label d-block">Referencia de la autorización de descuento del empleado<input name="autorizacion" class="form-control" maxlength="120" value="{{ old('autorizacion') }}" required></label></div>
                                <div class="col-12">Cada cuota debe aprobarse en Novedades de nómina antes de cerrar el rol.</div>
                                <div class="col-12"><button class="btn btn-primary">Programar cuotas</button></div>
                            </form>
                            <script nonce="{{ request()->attributes->get('csp_nonce') }}" defer src="{{ asset('rrhh-prestamos.js') }}?v=20261218-plan"></script>
                        </section>
                    @endif
                @endif
                @isset($beneficios)
                    <section class="factura-seccion">
                        <h2>Cruce con beneficios</h2>
                            <p class="small">Puedes aplicar décimos, utilidades, vacaciones ya reconocidas en dinero u otro beneficio. Los días de descanso se conservan.</p>
                        @if ($beneficios->isEmpty())
                            <p>Registra y aprueba el importe en Décimos y beneficios antes de cerrar la nómina.</p>
                        @else
                            <form method="post" action="{{ route('rrhh.prestamos.abonos', $prestamo->id) }}" class="row g-3">
                                @csrf
                                <div class="col-md-8"><label class="form-label d-block">Beneficio aprobado
                                    <select name="id_beneficio" class="form-select" required>
                                        <option value="">Selecciona el beneficio</option>
                                        @foreach ($beneficios as $b)
                                            <option value="{{ $b->id }}" @selected(old('id_beneficio') == $b->id)>{{ config('rrhh.procesos.decimos.tipos.'.$b->tipo) }} #{{ $b->id }} · {{ $b->inicio }} · USD {{ $dinero($b->importe) }}</option>
                                        @endforeach
                                    </select>
                                </label></div>
                                <div class="col-md-4"><label class="form-label d-block">Abono a capital (USD)<input class="form-control" type="number" min="0.01" max="{{ $dinero($saldo) }}" step="0.01" name="abono" value="{{ old('abono') }}" required></label></div>
                                <div class="col-12"><label class="form-label d-block">Referencia de la autorización expresa del empleado<input class="form-control" name="autorizacion_abono" maxlength="120" value="{{ old('autorizacion_abono') }}" required></label></div>
                                <div class="col-12 small">Verifica la autorización y la procedencia legal. El abono se suma a la cuota del mes. Apruébalo en Novedades de nómina. Al cerrar se ajustan las cuotas futuras pendientes.</div>
                                <div class="col-12"><button type="submit" class="btn btn-primary">Solicitar abono</button></div>
                            </form>
                        @endif
                    </section>
                @endisset
                <section class="factura-seccion">
                    <h2>Historial de cuotas</h2>
                    <div class="table-responsive"><table class="table align-middle">
                        <thead><tr><th>Fecha</th><th class="text-end">Capital</th><th class="text-end">Interés</th><th class="text-end">Total USD</th><th>Estado</th><th>Documento</th></tr></thead>
                        <tbody>
                        @forelse ($cuotas as $cuota)
                            <tr>
                                <td>{{ $cuota->inicio }}<small class="d-block text-body-secondary">{{ $cuota->autorizacion_descuento }}</small></td>
                                <td class="text-end">{{ $dinero($cuota->importe) }}</td>
                                <td class="text-end">{{ $dinero($cuota->interes_cuota) }}<small class="d-block">{{ $dinero($cuota->tasa_anual_pb) }} % anual</small></td>
                                <td class="text-end fw-semibold">{{ $dinero($cuota->importe + $cuota->interes_cuota) }}</td>
                                <td>{{ $cuota->referencia_cobro ? 'Cobrado' : ($cuota->id_nomina ? 'Aplicada' : ['aprobado' => 'Aprobada', 'rechazado' => 'Rechazada', 'pendiente' => 'Pendiente'][$cuota->estado]) }}</td>
                                <td>
                                    @if ($cuota->id_beneficio)
                                        {{ $cuota->titulo }}<br>
                                    @endif
                                    @if ($cuota->referencia_cobro)
                                                Pago externo · {{ $cuota->referencia_cobro }}<br>
                                                @include('rrhh::asiento', ['asiento' => (object) ['id' => $cuota->asiento_id, 'numero' => $cuota->asiento_numero]])
                                            @elseif ($cuota->id_nomina)
                                        Nómina #{{ $cuota->id_nomina }}
                                        @if ($cuota->rol && Gate::allows('permiso', ['rrhh.roles.index', 'leer']))
                                            · <a href="{{ route('rrhh.roles.show', $cuota->rol) }}" data-workspace-link="rrhh.roles.{{ $cuota->rol }}" data-workspace-forward data-workspace-label="Rol de pago">Rol #{{ $cuota->rol }}</a>
                                        @endif
                                    @elseif (Gate::allows('permiso', ['rrhh.novedades.index', 'leer']))
                                        <a href="{{ route('rrhh.novedades.show', $cuota->id) }}" data-workspace-link="rrhh.novedades.{{ $cuota->id }}" data-workspace-forward data-workspace-label="Cuota de préstamo">Ver cuota #{{ $cuota->id }}</a>
                                    @else
                                        Cuota #{{ $cuota->id }}
                                    @endif
                                </td>
                            </tr>
                        @empty
                            <tr><td colspan="6">Sin cuotas registradas.</td></tr>
                        @endforelse
                        </tbody>
                    </table></div>
                </section>
            </div>
            <aside class="factura-resumen">
                <section class="factura-seccion">
                    <h2>Saldo del préstamo</h2>
                    <dl class="factura-totales">
                        <div><dt>Importe original</dt><dd>USD {{ $dinero($prestamo->importe) }}</dd></div>
                        <div><dt>Capital pagado</dt><dd>USD {{ $dinero($prestamo->importe - $saldo) }}</dd></div>
                        <div><dt>Interés pagado</dt><dd>USD {{ $dinero($interesPagado) }}</dd></div>
                        <div><dt>Total pagado</dt><dd>USD {{ $dinero($prestamo->importe - $saldo + $interesPagado) }}</dd></div>
                        <div class="factura-total"><dt>Saldo a la fecha</dt><dd>USD {{ $dinero($saldo) }}</dd></div>
                        <div><dt>Capital programado</dt><dd>USD {{ $dinero($programado) }}</dd></div>
                        <div><dt>Por programar</dt><dd>USD {{ $dinero($saldo - $programado) }}</dd></div>
                        <div><dt>Interés del plan</dt><dd>USD {{ $dinero($cuotas->where('estado', '!=', 'rechazado')->sum('interes_cuota')) }}</dd></div>
                    </dl>
                    <p class="small">El saldo baja al cerrar la nómina o confirmar un pago externo.</p>
                </section>
            </aside>
        </div>
    </div>
</main>
@endsection
