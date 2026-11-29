@extends('layouts.adminlte')

@section('title', 'Revisar importación de productos')

@section('content')
    @include('partials.listado-cabecera', ['titulo' => 'Revisar importación de productos', 'subtitulo' => 'Configuración · Importaciones', 'icono' => 'bi-list-check'])
    <div class="app-content">
        <div class="container-fluid">
            <a class="btn btn-outline-secondary btn-sm mb-3" href="{{ route('configuracion.importaciones.productos.index') }}">Volver a Importar productos</a>
            <form method="post" action="{{ route('configuracion.importaciones.productos.confirmar', $tarea->id) }}">
                @csrf
                <section class="card mb-3">
                    <div class="card-body">
                        <h2 class="h5">{{ $tarea->archivo }}</h2>
                        <p class="text-body-secondary mb-0">{{ $tarea->total }} filas leídas. {{ $datos['filas_existencias'] }} filas candidatas a un ingreso inicial.</p>
                        @if ($requiereRevalidar)
                            <p class="text-body-secondary mt-2 mb-0" role="status">Actualiza la revisión del archivo guardado con las reglas vigentes de cantidades y costos.</p>
                        @elseif ($datos['filas_invalidas'] > 0)
                            <p class="text-warning-emphasis mt-2 mb-0" role="status">Filas con errores de validación: {{ $datos['filas_invalidas'] }}. Si confirmas esta carga, esas filas se omitirán. Puedes corregir el Excel y subirlo de nuevo.</p>
                        @endif
                        @if ($tarea->error || $errors->any())
                            <div class="alert alert-warning mt-3 mb-0" role="alert">
                                @if ($tarea->error && ! $errors->any()) {{ $tarea->error }} @endif
                                @if ($errors->any())
                                    <ul class="mb-0 ps-3">
                                        @foreach ($errors->all() as $error) <li>{{ $error }}</li> @endforeach
                                    </ul>
                                @endif
                            </div>
                        @endif
                        @if (!$requiereRevalidar && $datos['incidencias'] !== [])
                            <details class="mt-3"><summary>Observaciones del archivo</summary>
                                <ul class="small mb-0 ps-3">
                                    @foreach ($datos['incidencias'] as $incidencia)
                                        <li>Registro {{ $incidencia['fila'] }}. {{ $incidencia['motivo'] }}</li>
                                    @endforeach
                                </ul>
                            </details>
                        @endif
                    </div>
                </section>

                @if (!$requiereRevalidar && $categorias->isNotEmpty())
                    <section class="card mb-3">
                        <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                            <h2 class="h5 mb-0">Plantillas contables por categoría</h2>
                            <a href="{{ route('inventarios.plantillas-contables.create') }}" target="_blank" rel="noopener" class="btn btn-outline-primary btn-sm">Crear plantilla</a>
                        </div>
                        <div class="list-group list-group-flush">
                            @foreach ($categorias as $categoria)
                                <div class="list-group-item">
                                    <label for="plantilla-{{ $categoria->id }}" class="form-label fw-semibold">{{ $categoria->nombre }}</label>
                                    @if ($categoria->lista)
                                        <span class="badge text-bg-success ms-2">{{ $categoria->plantilla }}</span>
                                    @elseif (! $categoria->activo)
                                        <p class="mb-0 small">Activa esta categoría desde <a href="{{ route('inventarios.categorias.index') }}" target="_blank" rel="noopener">Categorías</a>.</p>
                                    @else
                                        <select class="form-select" id="plantilla-{{ $categoria->id }}" name="plantillas[{{ $categoria->id }}]">
                                            <option value="">Seleccionar plantilla activa</option>
                                            @foreach ($plantillas as $plantilla)
                                                <option value="{{ $plantilla->id }}" @selected(old('plantillas.'.$categoria->id) == $plantilla->id)>{{ $plantilla->nombre }}</option>
                                            @endforeach
                                        </select>
                                        @if ($categoria->requiere_inventario)
                                            <small class="text-body-secondary">La plantilla debe incluir una cuenta auxiliar de inventario.</small>
                                        @endif
                                    @endif
                                </div>
                            @endforeach
                        </div>
                        <div class="card-footer">
                            <a class="btn btn-outline-secondary btn-sm" href="{{ route('configuracion.importaciones.productos.revisar', $tarea->id) }}">Actualizar plantillas</a>
                        </div>
                    </section>
                @endif

                @if (!$requiereRevalidar && $datos['filas_existencias'] > 0)
                    <section class="card mb-3">
                        <div class="card-header"><h2 class="h5 mb-0">Ingreso inicial de inventario</h2></div>
                        <div class="card-body row g-3">
                            <div class="col-12 col-md-6">
                                <label class="form-label fw-semibold" for="bodega-apertura">Bodega</label>
                                <select class="form-select" id="bodega-apertura" name="id_bodega_apertura" required>
                                    <option value="">Seleccionar bodega activa</option>
                                    @foreach ($bodegas as $bodega)
                                        <option value="{{ $bodega->id }}" @selected(old('id_bodega_apertura', $tarea->id_bodega_apertura ?? $bodegas->firstWhere('es_principal', true)?->id) == $bodega->id)>{{ $bodega->sucursal }} · {{ $bodega->nombre }}</option>
                                    @endforeach
                                </select>
                            </div>
                            <div class="col-12 col-md-6">
                                <label class="form-label fw-semibold" for="cuenta-apertura">Cuenta de contrapartida de apertura</label>
                                <select class="form-select" id="cuenta-apertura" name="id_cuenta_apertura" required>
                                    <option value="">Seleccionar cuenta de patrimonio</option>
                                    @foreach ($cuentas as $cuenta)
                                        <option value="{{ $cuenta->id }}" @selected(old('id_cuenta_apertura', $tarea->id_cuenta_apertura) == $cuenta->id)>{{ $cuenta->codigo }} · {{ $cuenta->nombre }}</option>
                                    @endforeach
                                </select>
                            </div>
                            <p class="col-12 small text-body-secondary mb-0">Cada ingreso debitará inventario y acreditará la cuenta de apertura seleccionada. Requiere <a href="{{ route('contabilidad.integraciones.index') }}">contabilización activa</a> y un <a href="{{ route('contabilidad.periodos.index') }}">período abierto</a>.</p>
                        </div>
                    </section>
                @endif

                @if ($requiereRevalidar)
                    <input type="hidden" name="revalidar" value="1">
                @endif
                <button class="btn btn-primary" type="submit">{{ $requiereRevalidar ? 'Volver a validar' : ($datos['filas_invalidas'] > 0 ? 'Confirmar e importar filas válidas' : 'Confirmar e importar') }}</button>
            </form>
        </div>
    </div>
@endsection
