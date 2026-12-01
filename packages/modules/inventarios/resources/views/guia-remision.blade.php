@extends('layouts.adminlte')

@section('title', 'Guía de remisión')
@section('content')
    <div class="app-content py-3">
        <div class="container-fluid">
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
                    </div>
                    <div class="card-footer d-flex flex-wrap justify-content-end gap-2">
                        @can('permiso', ['inventarios.movimientos.index', 'escribir'])
                            <a class="btn btn-outline-secondary" href="{{ route('inventarios.movimientos.guia', ['registro' => $traslado['id'], 'editar' => 1]) }}" data-ajax-modal-page>Editar borrador</a>
                        @endcan
                        <a class="btn btn-primary" href="{{ route('inventarios.movimientos.guia', ['registro' => $traslado['id'], 'imprimir' => 1]) }}" target="_blank" rel="noopener">Abrir para imprimir</a>
                    </div>
                </section>
            @endif
        </div>
    </div>
@endsection
