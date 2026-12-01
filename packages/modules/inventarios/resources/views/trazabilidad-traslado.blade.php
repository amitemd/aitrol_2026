@php
    $estadoRecepcion = match ($fila['estado_recepcion'] ?? null) {
        'conforme' => 'Recibido conforme',
        'con_novedades' => 'Recibido con novedades',
        default => 'Recepción física pendiente',
    };
    $esRetorno = filled($fila['id_traslado_original']);
    $estadoTraslado = $esRetorno ? 'Reversión' : match (true) {
        (float) $porRevertir === 0.0 => 'Revertido en su totalidad',
        $retornos->isNotEmpty() => 'Revertido parcialmente',
        default => 'Registrado',
    };
@endphp

<section class="border rounded-3 p-3 mt-3" aria-labelledby="trazabilidad-traslado">
    <div class="d-flex flex-wrap justify-content-between gap-2 mb-3">
        <h2 class="h6 mb-0" id="trazabilidad-traslado"><i class="bi bi-diagram-3 me-2" aria-hidden="true"></i>Trazabilidad del traslado</h2>
        <span class="badge text-bg-secondary">{{ $estadoTraslado }}</span>
    </div>
    @if (session('status'))
        <p class="alert alert-success py-2" role="status">{{ session('status') }}</p>
    @endif
    @if ($errors->any())
        <ul class="alert alert-danger ps-4" role="alert">
            @foreach ($errors->all() as $error)<li>{{ $error }}</li>@endforeach
        </ul>
    @endif
    @if ($esRetorno)
        <p><a href="{{ route('inventarios.movimientos.show', $fila['id_traslado_original']) }}" data-ajax-modal-page>Ver traslado original N.º {{ $fila['id_traslado_original'] }}</a></p>
    @endif
    <ol class="list-group list-group-numbered">
        <li class="list-group-item"><strong>Salida · {{ $fila['origen_movimiento'] }}</strong> <span class="text-body-secondary">· {{ $fila['created_at'] }}</span></li>
        <li class="list-group-item"><strong>Entrada en Kardex · {{ $fila['destino_movimiento'] }}</strong> <span class="text-body-secondary">· {{ $fila['cantidad'] }} {{ $fila['unidad'] ?? '' }}</span></li>
        <li class="list-group-item">
            <strong>{{ $estadoRecepcion }}</strong>
            @if ($fila['recibido_at'])
                <span class="text-body-secondary">· {{ $fila['recibido_at'] }}</span>
                @if ($fila['observacion_recepcion'])<small class="d-block">{{ $fila['observacion_recepcion'] }}</small>@endif
            @endif
        </li>
        <li class="list-group-item">
            <strong>Guía electrónica</strong> ·
            @if ($fila['id_guia_remision'])
                <a href="{{ route('inventarios.movimientos.guia', $fila['id']) }}" data-ajax-modal-page>{{ $fila['numero_guia'] ?? 'Ver borrador' }}</a>
                <small class="text-body-secondary">{{ \App\Services\GuiaRemisionElectronica::ESTADOS[$fila['estado_guia'] ?? ''] ?? 'Borrador' }}</small>
            @else
                <span class="text-body-secondary">Sin guía</span>
            @endif
        </li>
        <li class="list-group-item">
            <strong>Asiento contable</strong> ·
            @if ($fila['id_asiento'])
                @can('permiso', ['contabilidad.asientos.index', 'leer'])
                    <a href="{{ route('contabilidad.asientos.show', $fila['id_asiento']) }}" data-ajax-modal-page>Ver asiento</a>
                @else
                    Registrado
                @endcan
            @else
                <span class="text-body-secondary">Sin asiento vinculado</span>
            @endif
        </li>
        @foreach ($retornos as $retorno)
            <li class="list-group-item">
                <a href="{{ route('inventarios.movimientos.show', $retorno->id) }}" data-ajax-modal-page>Reversión N.º {{ $retorno->id }}</a>
                · {{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $retorno->cantidad, 3) }} · {{ $retorno->created_at }}
                <small class="d-block">{{ $retorno->motivo }}</small>
                @if ($retorno->id_asiento)
                    @can('permiso', ['contabilidad.asientos.index', 'leer'])
                        <a href="{{ route('contabilidad.asientos.show', $retorno->id_asiento) }}" data-ajax-modal-page>Ver asiento de reversión</a>
                    @endcan
                @endif
            </li>
        @endforeach
    </ol>

    @if ($puedeRecibir)
        @can('permiso', ['inventarios.movimientos.index', 'actualizar'])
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
        @endcan
    @endif
    @if ((float) $porRevertir > 0)
        @can('permiso', ['inventarios.movimientos.index', 'eliminar'])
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
        @endcan
    @endif
</section>
