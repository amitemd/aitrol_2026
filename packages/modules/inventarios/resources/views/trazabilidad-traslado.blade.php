@php
    $puedeGestionarRecepcion = $puedeRecibir && Gate::allows('permiso', ['inventarios.movimientos.index', 'actualizar']);
    $puedeGestionarReversion = (float) $porRevertir > 0 && Gate::allows('permiso', ['inventarios.movimientos.index', 'eliminar']);
@endphp

@if ($puedeGestionarRecepcion || $puedeGestionarReversion || session('status') || $errors->any())
<section class="border rounded-3 p-3 mt-3">
    @if (session('status'))
        <p class="alert alert-success py-2" role="status">{{ session('status') }}</p>
    @endif
    @if ($errors->any())
        <ul class="alert alert-danger ps-4" role="alert">
        @foreach ($errors->all() as $error)<li>{{ $error }}</li>@endforeach
        </ul>
    @endif
    @if ($puedeGestionarRecepcion)
        <details class="mt-3">
            <summary class="fw-semibold">Confirmar recepción</summary>
            <form method="POST" action="{{ route('inventarios.movimientos.recepcion', $fila['id']) }}" class="row g-2 align-items-end mt-1" data-ajax-form>
                @csrf
                <div class="col-md-4">
                    <label for="traslado-recepcion" class="form-label">Estado de ingreso</label>
                    <select id="traslado-recepcion" name="estado_recepcion" class="form-select" required>
                        <option value="">Seleccionar</option><option value="conforme">Conforme</option><option value="con_novedades">Con novedades</option>
                    </select>
                </div>
                <div class="col-md">
                    <label for="traslado-observacion" class="form-label">Observaciones</label>
                    <input id="traslado-observacion" name="observacion_recepcion" class="form-control" maxlength="250" placeholder="Indica daños, diferencias u otras novedades">
                </div>
                <div class="col-auto"><button class="btn btn-primary" type="submit">Confirmar</button></div>
            </form>
        </details>
    @endif
    @if ($puedeGestionarReversion)
        <details class="border-top pt-3 mt-3" @if (request()->boolean('anular')) open @endif>
            <summary class="fw-semibold text-danger">Anular o revertir traslado</summary>
            <p class="small text-body-secondary mt-2 mb-1">Saldo por revertir {{ $porRevertir }}. La reversión retira existencias de {{ $fila['destino_movimiento'] }} y las devuelve a {{ $fila['origen_movimiento'] }}.</p>
            @if ($fila['estado_guia'] === 'AUTORIZADO')
                <p class="small text-body-secondary mb-1">Si corresponde anular la guía autorizada, tramítalo en el portal del SRI.</p>
            @endif
            <form method="POST" action="{{ route('inventarios.movimientos.reversion', $fila['id']) }}" class="row g-2 align-items-end" data-ajax-form>
                @csrf
                <input type="hidden" name="clave_operacion" value="{{ old('clave_operacion', (string) Str::uuid()) }}">
                <div class="col-md-4">
                    <label for="traslado-alcance" class="form-label">Alcance</label>
                    <select id="traslado-alcance" name="alcance" class="form-select">
                        <option value="total">Todo el saldo</option><option value="parcial">Cantidad parcial</option>
                    </select>
                </div>
                <div class="col-md-4">
                    <label for="traslado-cantidad" class="form-label">Cantidad parcial</label>
                    <input id="traslado-cantidad" name="cantidad" type="number" step="0.001" min="0.001" max="{{ $porRevertir }}" class="form-control">
                </div>
                <div class="col-12">
                    <label for="traslado-motivo" class="form-label">Motivo</label>
                    <input id="traslado-motivo" name="motivo" class="form-control" maxlength="250" required>
                </div>
                <div class="col-auto"><button class="btn btn-outline-danger" type="submit">Registrar reversión</button></div>
            </form>
        </details>
    @endif
</section>
@endif
