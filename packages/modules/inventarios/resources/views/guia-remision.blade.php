@extends('layouts.adminlte')

@section('title', 'Guía de remisión')
@section('content')
    <div class="app-content py-3">
        <div class="container-fluid">
            @if (session('status'))<div class="alert alert-info" role="status">{{ session('status') }}</div>@endif
            @if ($errors->any())
                <ul class="alert alert-danger ps-4" role="alert">
                    @foreach ($errors->all() as $error)<li>{{ $error }}</li>@endforeach
                </ul>
            @endif
            @if ($editar)
                <form method="POST" action="{{ route('inventarios.movimientos.guia.guardar', $traslado['id']) }}" class="card" data-ajax-form>
                    @csrf
                    @if ($guia)<input type="hidden" name="editar" value="1">@endif
                    <h1 class="card-header fs-5">Preparar guía de remisión</h1>
                    <div class="card-body">
                        <p class="mb-1"><strong>Transferencia N.º {{ $traslado['id'] }}</strong> · {{ $traslado['producto'] }} · {{ $traslado['cantidad'] }}</p>
                        <p class="mb-3">{{ $traslado['origen_movimiento'] }} → {{ $traslado['destino_movimiento'] }}</p>
                        <div class="row g-3">
                            @foreach ([
                                'direccion_origen' => ['Dirección de partida', 255, 'text', $direcciones->get($traslado['sucursal_origen'])],
                                'direccion_destino' => ['Dirección de destino', 255, 'text', $direcciones->get($traslado['sucursal_destino'])],
                                'transportista' => ['Transportista', 160, 'text', null],
                                'identificacion_transportista' => ['Identificación del transportista', 30, 'text', null],
                                'placa' => ['Placa', 20, 'text', null],
                                'ruta' => ['Ruta del traslado', 255, 'text', null],
                                'fecha_inicio' => ['Inicio de transporte', null, 'date', now('America/Guayaquil')->toDateString()],
                                'fecha_fin' => ['Fin de transporte', null, 'date', now('America/Guayaquil')->toDateString()],
                            ] as $campo => [$etiqueta, $longitud, $tipo, $valor])
                                <div class="col-md-6">
                                    <label class="form-label" for="guia-{{ $campo }}">{{ $etiqueta }}</label>
                                    <input class="form-control @error($campo) is-invalid @enderror" id="guia-{{ $campo }}" name="{{ $campo }}" type="{{ $tipo }}"
                                        @if ($longitud) maxlength="{{ $longitud }}" @endif
                                        value="{{ old($campo, $guia?->{$campo} ?? $valor) }}" required>
                                    @error($campo)<div class="invalid-feedback">{{ $message }}</div>@enderror
                                </div>
                            @endforeach
                        </div>
                    </div>
                    <div class="card-footer d-flex flex-wrap justify-content-end gap-2">
                        <a href="{{ route('inventarios.movimientos.index') }}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
                        <button class="btn btn-primary" type="submit">Guardar borrador</button>
                    </div>
                </form>
            @else
                <section class="card" data-ajax-form>
                    <h1 class="card-header fs-5">Guía de remisión</h1>
                    <div class="card-body">
                        @include('inventarios::guia-remision-datos')
                        @if (! empty($guia->mensajes_sri) && $guia->mensajes_sri !== '[]')
                            <ul class="alert alert-info ps-4">
                                @foreach (json_decode($guia->mensajes_sri, true) as $mensaje)<li>{{ $mensaje }}</li>@endforeach
                            </ul>
                        @endif
                        @can('permiso', ['inventarios.movimientos.index', 'escribir'])
                            @if (empty($guia->numero_sri))
                                <form method="POST" action="{{ route('inventarios.movimientos.guia.sri', [$traslado['id'], 'generar']) }}" class="d-flex align-items-end flex-wrap gap-2" data-ajax-form>
                                    @csrf
                                    <div>
                                        <label class="form-label" for="guia-tipo-transportista">Tipo de identificación del transportista</label>
                                        <select class="form-select" id="guia-tipo-transportista" name="tipo_transportista" required>
                                            <option value="">Seleccionar</option>
                                            @foreach (['04' => 'RUC', '05' => 'Cédula', '06' => 'Pasaporte'] as $tipo => $nombre)
                                                <option value="{{ $tipo }}" @selected(old('tipo_transportista', match (strlen($guia->identificacion_transportista)) {13 => '04', 10 => '05', default => ''}) === (string) $tipo)>{{ $nombre }}</option>
                                            @endforeach
                                        </select>
                                    </div>
                                    <div>
                                        <label class="form-label" for="guia-obligado">Obligado a llevar contabilidad</label>
                                        <select class="form-select" id="guia-obligado" name="obligado_contabilidad">
                                            <option value="">Sin indicar</option>
                                            <option value="SI" @selected(old('obligado_contabilidad') === 'SI')>Sí</option>
                                            <option value="NO" @selected(old('obligado_contabilidad') === 'NO')>No</option>
                                        </select>
                                    </div>
                                    <div>
                                        <label class="form-label" for="guia-especial">Resolución de contribuyente especial</label>
                                        <input class="form-control" id="guia-especial" name="contribuyente_especial" maxlength="13" value="{{ old('contribuyente_especial') }}">
                                    </div>
                                    <button class="btn btn-primary" type="submit">Generar XML SRI</button>
                                </form>
                            @elseif (in_array($guia->estado_sri, ['PENDIENTE_FIRMA', 'FIRMADA', 'RECEPCION_RECHAZADA'], true))
                                <form method="POST" enctype="multipart/form-data" action="{{ route('inventarios.movimientos.guia.sri', [$traslado['id'], 'firmado']) }}" class="d-flex align-items-end flex-wrap gap-2" data-ajax-form>
                                    @csrf
                                    <div>
                                        <label class="form-label" for="guia-xml-firmado">XML firmado externamente</label>
                                        <input class="form-control" type="file" id="guia-xml-firmado" name="xml" accept=".xml" required>
                                    </div>
                                    <button class="btn btn-outline-primary" type="submit">Cargar XML firmado</button>
                                </form>
                            @endif
                        @endcan
                    </div>
                    <div class="card-footer d-flex flex-wrap justify-content-end gap-2">
                        @if (empty($guia->numero_sri))
                            @can('permiso', ['inventarios.movimientos.index', 'escribir'])
                                <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia', ['registro' => $traslado['id'], 'editar' => 1]) }}" data-ajax-modal-page>Editar borrador</a>
                            @endcan
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia', ['registro' => $traslado['id'], 'imprimir' => 1]) }}" target="_blank" rel="noopener">Imprimir borrador</a>
                        @else
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], 'pdf']) }}" target="_blank" rel="noopener">Ver PDF</a>
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], 'pdf', 'descargar' => 1]) }}">Descargar PDF</a>
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], $guia->tiene_xml_autorizado ? 'autorizado' : 'xml', 'vista' => 1]) }}" target="_blank" rel="noopener">Ver XML</a>
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], 'xml']) }}">Descargar XML sin firma</a>
                            @if ($guia->tiene_xml_firmado)
                                <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], 'firmado']) }}">XML firmado</a>
                            @endif
                            @if ($guia->tiene_xml_autorizado)
                                <a class="btn btn-primary" href="{{ route('inventarios.movimientos.guia.archivo', [$traslado['id'], 'autorizado']) }}">XML autorizado</a>
                            @elseif ($guia->tiene_xml_firmado)
                                @can('permiso', ['inventarios.movimientos.index', 'escribir'])
                                    <form method="POST" action="{{ route('inventarios.movimientos.guia.sri', [$traslado['id'], 'consultar']) }}" data-ajax-form>
                                        @csrf
                                        <button type="submit" class="btn btn-outline-primary">Consultar SRI</button>
                                    </form>
                                    @if ($guia->estado_sri === 'FIRMADA')
                                        <form method="POST" action="{{ route('inventarios.movimientos.guia.sri', [$traslado['id'], 'enviar']) }}" data-ajax-form>
                                            @csrf
                                            <button type="submit" class="btn btn-primary">Enviar al SRI</button>
                                        </form>
                                    @endif
                                @endcan
                            @endif
                        @endif
                    </div>
                </section>
            @endif
        </div>
    </div>
@endsection
