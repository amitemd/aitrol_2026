@extends('layouts.adminlte')

@php
    [$titulo, $icono] = config('inventarios.secciones.'.$seccion);
    $ruta = 'inventarios.'.$seccion;
    $transferencias = $seccion === 'transferencias';
    $rutaOperativa = $transferencias ? 'inventarios.movimientos' : $ruta;
    $catalogo = in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true);
    $existencias = in_array($seccion, ['existencias', 'reportes'], true);
    $alta = ['productos' => 'Nuevo producto', 'bodegas' => 'Nueva bodega', 'movimientos' => 'Nuevo movimiento',
        'ajustes' => 'Nuevo ajuste', 'categorias' => 'Nueva categoría', 'plantillas-contables' => 'Nueva plantilla contable',
        'marcas' => 'Nueva marca', 'unidades' => 'Nueva unidad'];
@endphp

@section('title', $titulo.' | Inventarios')

@if ($cargaProgresiva)
    @push('carga-inicial')
        <script nonce="{{ request()->attributes->get('csp_nonce') }}">
            (() => {
                const controller = new AbortController();
                const response = fetch({{ Illuminate\Support\Js::from(route($ruta.'.index', $filtros, absolute: false)) }}, {
                    headers: { Accept: 'text/html', 'X-Aitrol-Fragmento': 'listado-productos' },
                    signal: controller.signal,
                }).catch(() => null);
                window.aitrolCargaInicialProductos = { controller, response };
            })();
        </script>
    @endpush
@endif

@section('content')
    @include('partials.listado-cabecera', [
        'titulo' => $titulo, 'subtitulo' => 'Inventarios', 'icono' => $icono,
        'crearUrl' => ($transferencias || isset($alta[$seccion])) && Gate::allows('permiso', [$rutaOperativa.'.index', 'escribir'])
            ? route($rutaOperativa.'.create', $transferencias ? ['tipo' => 'transferencia'] : []) : null,
        'crearTexto' => $transferencias ? 'Nueva transferencia' : ($alta[$seccion] ?? null),
        'abrirAlta' => $seccion === 'categorias' && request()->boolean('nueva'),
    ])
    <div class="app-content">
        <div class="container-fluid">
            @include('partials.listado-modal', ['iconoModal' => $icono])
            @if (session('status'))
                <p class="alert alert-success" role="status">{{ session('status') }}</p>
            @endif
            <div class="card clientes-directorio" data-ajax-list
                @if ($seccion === 'productos') data-ajax-listado-productos @endif
                @if ($cargaProgresiva) data-ajax-carga-inicial @endif>
                <form method="GET" action="{{ route($ruta.'.index') }}" class="row g-2 align-items-end p-3 m-0 border-bottom" data-ajax-search>
                    <div class="col-12 col-md-3">
                        <label class="form-label" for="inventario-q">{{ __('Buscar') }}</label>
                        <input id="inventario-q" name="q" class="form-control" value="{{ $filtros['q'] ?? '' }}"
                            placeholder="{{ $transferencias ? 'Transferencia, producto, guía o clave SRI' : ($seccion === 'productos' ? 'Nombre, código, QR o registro' : 'Código o nombre') }}"
                            @if ($seccion === 'productos') type="search" data-ajax-busqueda-en-vivo @endif
                            maxlength="{{ $seccion === 'productos' ? 1024 : 120 }}">
                    </div>
                    @if ($catalogo)
                        <div class="col-12 col-sm-5 col-md-2">
                            <label class="form-label" for="inventario-activo">{{ __('Estado') }}</label>
                            <select class="form-select" id="inventario-activo" name="activo" @if ($seccion === 'productos') data-select2-nativo @endif>
                                <option value="">Todos</option>
                                <option value="1" @selected((string) ($filtros['activo'] ?? '') === '1')>Activos</option>
                                <option value="0" @selected((string) ($filtros['activo'] ?? '') === '0')>Inactivos</option>
                            </select>
                        </div>
                    @else
                        @foreach (['id_producto' => ['Producto', 'productos'], 'id_bodega' => ['Bodega', 'bodegas']] as $campo => [$etiqueta, $origen])
                            <div class="col-12 col-sm-6 col-md-3 col-xl-2">
                                <label class="form-label" for="filtro-{{ $campo }}">{{ __($etiqueta) }}</label>
                                <select class="form-select" id="filtro-{{ $campo }}" name="{{ $campo }}"
                                    data-select2-url="{{ route($rutaOperativa.'.opciones', ['catalogo' => $origen, 'toda_empresa' => $rutaOperativa === 'inventarios.movimientos' && $campo === 'id_bodega' ? 1 : null]) }}" data-select2-min="0">
                                    <option value="">Todos</option>
                                    @isset($opciones[$campo])
                                        <option value="{{ $opciones[$campo]->id }}" selected>{{ $opciones[$campo]->codigo }} · {{ $opciones[$campo]->nombre }}</option>
                                    @endisset
                                </select>
                            </div>
                        @endforeach
                        @if ($existencias)
                            <div class="col-12 col-sm-6 col-md-auto pb-2">
                                <label class="form-check m-0"><input type="checkbox" class="form-check-input" name="bajo_minimo" value="1" @checked($filtros['bajo_minimo'] ?? false)> Stock al mínimo o por debajo</label>
                            </div>
                        @else
                            @foreach (['desde' => 'Desde', 'hasta' => 'Hasta'] as $campo => $etiqueta)
                                <div class="col-6 col-md-auto">
                                    <label class="form-label" for="filtro-{{ $campo }}">{{ __($etiqueta) }}</label>
                                    <input type="date" id="filtro-{{ $campo }}" name="{{ $campo }}" class="form-control" value="{{ $filtros[$campo] ?? '' }}">
                                </div>
                            @endforeach
                        @endif
                    @endif
                    @if ($transferencias)
                        <div class="col-12 col-sm-6 col-md-auto">
                            <label class="form-label" for="filtro-estado-guia">Estado de guía</label>
                            <select class="form-select" id="filtro-estado-guia" name="estado_guia">
                                <option value="">Todos</option>
                                @foreach (\App\Services\GuiaRemisionElectronica::ESTADOS_LISTADO as $estado => $etiqueta)
                                    <option value="{{ $estado }}" @selected(($filtros['estado_guia'] ?? null) === $estado)>{{ $etiqueta }}</option>
                                @endforeach
                            </select>
                        </div>
                    @endif
                    @if ($seccion === 'productos')
                        @isset($filtros['per_page']) <input type="hidden" name="per_page" value="{{ $filtros['per_page'] }}"> @endisset
                        <div class="col-12 col-sm-5 col-md-auto">
                            <label class="form-label" for="inventario-vencimiento">Vencimiento hasta</label>
                            <input id="inventario-vencimiento" name="vencimiento_hasta" type="date" min="1900-01-01"
                                class="form-control" value="{{ $filtros['vencimiento_hasta'] ?? '' }}">
                        </div>
                    @endif
                    <div class="col-auto d-flex gap-2">
                        <button class="btn btn-outline-primary">Filtrar</button>
                        @if ($seccion === 'productos' || array_diff_key($filtros, ['page' => true, 'per_page' => true]))
                            <a href="{{ route($ruta.'.index') }}" class="btn btn-outline-secondary" data-ajax-list-link>{{ __('Limpiar') }}</a>
                        @endif
                    </div>
                    @if ($seccion === 'productos' && Route::has('inventarios.productos.verificar'))
                        <div class="col-auto ms-md-auto">
                            <a class="btn btn-outline-primary" href="{{ route('inventarios.productos.verificar') }}" data-verificar-producto>
                                <i class="bi bi-boxes me-1" aria-hidden="true"></i> Verificar producto
                            </a>
                        </div>
                    @endif
                    @if ($seccion === 'movimientos' && Gate::allows('permiso', [$ruta.'.index', 'escribir']))
                        <div class="col-auto ms-md-auto">
                            <a href="{{ route($ruta.'.create', ['tipo' => 'transferencia']) }}" class="btn btn-outline-primary" data-ajax-open="Nueva transferencia">
                                <i class="bi bi-arrow-left-right me-1" aria-hidden="true"></i> Nueva transferencia
                            </a>
                        </div>
                    @endif
                </form>
                @include('inventarios::listado-registros')
            </div>
        </div>
    </div>
@endsection
