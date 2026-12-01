@php
    $mapa = 'traza-traslado-'.$fila['id'];
    $fechaLocal = fn ($fecha) => \Illuminate\Support\Carbon::parse($fecha)->format('d/m/Y');
    $fechaRegistro = substr($fila['created_at'], 0, 10);
    $unidades = trim($fila['cantidad'].' '.($fila['unidad'] ?? ''));
    $esRetorno = filled($fila['id_traslado_original']);
    $estado = match (true) {
        $esRetorno => 'Reversión',
        (float) $porRevertir === 0.0 => 'Revertido en su totalidad',
        $retornos->isNotEmpty() => 'Revertido parcialmente',
        default => 'Registrado',
    };
    $recepcion = match ($fila['estado_recepcion']) {
        'conforme' => 'Recibido conforme',
        'con_novedades' => 'Recibido con novedades',
        default => 'Recepción física pendiente',
    };
    $ramas = [
        'inventario' => ['Inventario', 'bi-box-seam', []],
        'conceptos' => ['Recepción física', 'bi-box-arrow-in-down', []],
        'documentos' => ['Documentos vinculados', 'bi-link-45deg', []],
        'contabilidad' => ['Contabilidad', 'bi-journal-text', []],
    ];
    $eventos = collect([[$fechaRegistro, 'Registro del traslado', 'N.º '.$fila['id'], 'bi-arrow-left-right', $mapa.'-origen', $fila['created_at']]]);
    $relaciones = collect();
    $agregar = function (
        string $rama, string $clave, string $tipo, string $referencia, string $icono, string $color,
        array $datos, ?string $url = null, ?string $fecha = null, ?string $momento = null, bool $relacionado = false
    ) use (&$ramas, $eventos, $relaciones, $mapa): void {
        $destino = $mapa.'-'.$clave;
        $ramas[$rama][2][] = [$destino, $tipo, $referencia, $icono, $color, $datos, $url];
        if ($fecha) {
            $eventos->push([$fecha, $tipo, $referencia, $icono, $destino, $momento]);
        }
        if ($relacionado) {
            $relaciones->push([$tipo, $referencia, $icono, $destino]);
        }
    };
    foreach ($fila['lineas'] as $linea) {
        $sale = $linea['variacion'] < 0;
        $agregar('inventario', 'kardex-'.$linea['id'], $sale ? 'Salida de origen' : 'Entrada en destino',
            $linea['bodega'], $sale ? 'bi-box-arrow-up' : 'bi-box-arrow-in-down', 'inventario',
            [$fila['producto'], 'Variación '.$linea['variacion'], 'Saldo '.$linea['saldo']],
            fecha: $fechaRegistro, momento: $fila['created_at']);
    }
    $agregar('conceptos', 'recepcion', 'Recepción física', $recepcion, 'bi-clipboard-check', 'inventario',
        array_filter([$fila['destino_movimiento'], $fila['observacion_recepcion']]),
        fecha: $fila['recibido_at'] ? substr($fila['recibido_at'], 0, 10) : null, momento: $fila['recibido_at']);
    if ($fila['id_guia_remision']) {
        $agregar('documentos', 'guia', 'Guía de remisión', $fila['numero_guia'] ?? 'Borrador', 'bi-truck', 'retencion',
            [\App\Services\GuiaRemisionElectronica::ESTADOS[$fila['estado_guia'] ?? ''] ?? 'Borrador'],
            route('inventarios.movimientos.guia', $fila['id']), substr($fila['registro_guia_at'] ?? '', 0, 10), $fila['registro_guia_at'], true);
    }
    if ($esRetorno) {
        $agregar('documentos', 'original', 'Traslado original', 'N.º '.$fila['id_traslado_original'], 'bi-arrow-up-left', 'documento', [],
            route('inventarios.movimientos.show', ['registro' => $fila['id_traslado_original'], 'trazabilidad' => 1]), relacionado: true);
    }
    foreach ($retornos as $retorno) {
        $cantidad = \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $retorno->cantidad, 3);
        $agregar('documentos', 'retorno-'.$retorno->id, 'Reversión', 'N.º '.$retorno->id, 'bi-arrow-counterclockwise', 'credito',
            [$cantidad.' '.($fila['unidad'] ?? ''), $retorno->motivo],
            route('inventarios.movimientos.show', ['registro' => $retorno->id, 'trazabilidad' => 1]),
            substr($retorno->created_at, 0, 10), $retorno->created_at, true);
    }
    $puedeVerAsiento = Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']);
    foreach (collect([(object) $fila])->concat($retornos) as $movimiento) {
        if ($asiento = $asientosTraslado->get($movimiento->id_asiento)) {
            $agregar('contabilidad', 'asiento-'.$asiento->id, $movimiento->id_traslado_original ? 'Asiento de reversión' : 'Asiento contable',
                'N.º '.$movimiento->numero_asiento, 'bi-journal-text', 'asiento', [],
                $puedeVerAsiento ? route('contabilidad.asientos.show', $asiento->id) : null, $asiento->fecha, $asiento->created_at, true);
        }
    }
@endphp

<details class="trazabilidad-diagrama mt-0 mb-3" data-trazabilidad-diagrama @if (request()->boolean('trazabilidad')) open @endif>
    <summary @if (request()->boolean('trazabilidad')) autofocus @endif>
        <i class="bi bi-diagram-3 trazabilidad-diagrama__icono" aria-hidden="true"></i>
        <strong>Diagrama de trazabilidad</strong>
        <i class="bi bi-chevron-down trazabilidad-diagrama__flecha" aria-hidden="true"></i>
    </summary>
    <div class="trazabilidad-diagrama__lienzo">
        <svg class="trazabilidad-diagrama__conexiones" aria-hidden="true" focusable="false"><g></g></svg>
        <div class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--origen" id="{{ $mapa }}-origen">
            <div class="trazabilidad-diagrama__emblema" aria-hidden="true"><i class="bi bi-arrow-left-right"></i></div>
            <div class="trazabilidad-diagrama__datos">
                <span>Transferencia de inventario</span>
                <strong>N.º {{ $fila['id'] }}</strong>
                <span>{{ $fila['producto'] }}</span>
                <span>{{ $fechaLocal($fechaRegistro) }}</span>
            </div>
            <div class="trazabilidad-diagrama__pie-origen">
                <span class="trazabilidad-diagrama__estado {{ str_starts_with($estado, 'Revertido') ? 'trazabilidad-diagrama__estado--anulado' : 'trazabilidad-diagrama__estado--vigente' }}">{{ $estado }}</span>
                <strong>{{ $unidades }}</strong>
            </div>
        </div>

        @foreach ($ramas as $rama => [$titulo, $iconoRama, $fichas])
            @if ($fichas !== [])
                <section class="trazabilidad-diagrama__rama trazabilidad-diagrama__{{ $rama }}">
                    <h3><i class="bi {{ $iconoRama }}" aria-hidden="true"></i> {{ $titulo }} <span>{{ count($fichas) }}</span></h3>
                    <ul class="trazabilidad-diagrama__lista" role="list">
                        @foreach ($fichas as [$destino, $tipo, $referencia, $icono, $color, $datos, $url])
                            <li class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--{{ $color }}" id="{{ $destino }}">
                                <i class="bi {{ $icono }} trazabilidad-diagrama__icono" aria-hidden="true"></i>
                                <div class="trazabilidad-diagrama__datos">
                                    <span>{{ $tipo }}</span>
                                    @if ($url)
                                        <a href="{{ $url }}" data-ajax-modal-page>{{ $referencia }}</a>
                                    @else
                                        <strong>{{ $referencia }}</strong>
                                    @endif
                                    @foreach ($datos as $dato)<span>{{ $dato }}</span>@endforeach
                                </div>
                            </li>
                        @endforeach
                    </ul>
                </section>
            @endif
        @endforeach
        @include('partials.recorrido-trazabilidad')
    </div>
</details>
