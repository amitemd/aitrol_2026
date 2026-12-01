<p class="mb-3"><strong>Borrador · Pendiente de emisión</strong></p>
<p><strong>Transferencia N.º {{ $traslado['id'] }}</strong></p>
<dl class="guia-datos row">
    @foreach ([
        'Remitente' => $emisor->razon_social.' · '.$emisor->ruc,
        'Bodega de origen' => $traslado['codigo_bodega_origen'].' · '.$traslado['origen_movimiento'],
        'Dirección de partida' => $guia->direccion_origen,
        'Bodega de destino' => $traslado['codigo_bodega_destino'].' · '.$traslado['destino_movimiento'],
        'Dirección de destino' => $guia->direccion_destino,
        'Producto' => $traslado['codigo_producto'].' · '.$traslado['producto'],
        'Cantidad' => $traslado['cantidad'],
        'Transportista' => $guia->transportista.' · '.$guia->identificacion_transportista,
        'Placa' => $guia->placa,
        'Inicio de transporte' => $guia->fecha_inicio,
        'Fin de transporte' => $guia->fecha_fin,
        'Ruta del traslado' => $guia->ruta,
        'Motivo' => $traslado['motivo'],
        'Referencia' => $traslado['referencia'] ?? null,
    ] as $etiqueta => $valor)
        @if (filled($valor))
            <dt class="col-sm-5">{{ $etiqueta }}</dt><dd class="col-sm-7">{{ $valor }}</dd>
        @endif
    @endforeach
</dl>
