@php
    [$titulo, $icono] = config('inventarios.secciones.'.$seccion);
    $ruta = 'inventarios.'.$seccion;
    $catalogo = in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true);
    $existencias = in_array($seccion, ['existencias', 'reportes'], true);
    $alta = ['productos' => 'Nuevo producto', 'bodegas' => 'Nueva bodega', 'movimientos' => 'Nuevo movimiento',
        'ajustes' => 'Nuevo ajuste', 'categorias' => 'Nueva categoría', 'plantillas-contables' => 'Nueva plantilla contable',
        'marcas' => 'Nueva marca', 'unidades' => 'Nueva unidad'];
    $columnas = match ($seccion) {
        'productos' => ['Código', 'Producto', 'Categoría', 'Unidad', 'Stock mínimo', 'Vencimiento', 'Estado', 'Acciones'],
        'bodegas', 'categorias', 'plantillas-contables', 'marcas', 'unidades' => ['Código', 'Nombre', 'Descripción', 'Estado', 'Acciones'],
        'existencias' => ['Producto', 'Bodega', 'Existencia', 'Stock mínimo', 'Costo promedio', 'Estado'],
        'reportes' => ['Producto', 'Bodega', 'Existencia', 'Stock mínimo', 'Costo promedio', 'Valor de existencia'],
        'kardex' => ['Fecha', 'Producto', 'Bodega', 'Operación', 'Variación', 'Saldo anterior', 'Saldo', 'Costo promedio'],
        default => ['Fecha', 'Producto', 'Tipo', 'Bodega de origen', 'Bodega de destino', 'Cantidad', 'Motivo / documento', 'Acciones'],
    };
@endphp

<div data-ajax-resultados>
    @if ($registros === null)
        <div class="px-3 py-3">
            <p class="text-body-secondary small mb-3" role="status" data-ajax-carga-mensaje>Cargando productos…</p>
            <div aria-hidden="true" data-ajax-esqueleto>
                @for ($fila = 0; $fila < 4; $fila++)
                    <div class="row g-3 mb-3">
                        <div class="col-2"><span class="placeholder rounded w-75"></span></div>
                        <div class="col-5"><span class="placeholder rounded w-75"></span></div>
                        <div class="col-3"><span class="placeholder rounded w-50"></span></div>
                    </div>
                @endfor
            </div>
            <a class="btn btn-outline-secondary btn-sm" href="{{ route($ruta.'.index', $filtros) }}" data-ajax-list-link data-ajax-reintentar hidden>Reintentar</a>
            <noscript><a class="btn btn-outline-secondary btn-sm" href="{{ route($ruta.'.index', $filtros) }}">Ver listado de productos</a></noscript>
        </div>
    @else
    <div class="d-flex flex-wrap align-items-center justify-content-between gap-2 border-bottom px-3 py-2 small text-body-secondary">
        @if ($registros instanceof \Illuminate\Pagination\LengthAwarePaginator)
            <span>{{ $registros->total() }} {{ $registros->total() === 1 ? 'registro' : 'registros' }}</span>
        @else
            <span data-ajax-conteo role="status">{{ $registros->count() }} {{ $registros->count() === 1 ? 'registro cargado' : 'registros cargados' }}</span>
        @endif
        @if ($seccion === 'reportes')
            <a class="btn btn-sm btn-outline-primary" href="{{ route($ruta.'.exportar', array_diff_key($filtros, ['page' => true, 'per_page' => true])) }}">
                <i class="bi bi-download me-1" aria-hidden="true"></i> Exportar CSV
            </a>
        @endif
    </div>
    <div class="table-responsive">
        <table class="table table-hover align-middle mb-0">
            <caption class="visually-hidden">{{ $titulo }} de inventario</caption>
            <thead class="clientes-tabla-cabecera"><tr>
                @foreach ($columnas as $columna)
                    @if ($columna === 'Acciones') @include('partials.auditoria-cabeceras') @endif
                    <th scope="col">{{ $columna }}</th>
                @endforeach
            </tr></thead>
            <tbody data-ajax-filas>
                @forelse ($registros as $fila)
                    <tr @if ($seccion === 'productos') data-ajax-producto="{{ $fila['id'] }}" @endif>
                        @if ($catalogo)
                            <th scope="row" class="text-nowrap">{{ $fila['codigo'] }}</th>
                            <td>{{ $fila['nombre'] }}
                                @if ($seccion === 'bodegas' && ($fila['es_principal'] ?? false))
                                    <span class="badge text-bg-primary ms-1">Principal</span>
                                @endif
                                @if (!empty($fila['codigo_barras']))
                                    <small class="d-block text-body-secondary">{{ $fila['codigo_barras'] }}</small>
                                @endif
                            </td>
                            @if ($seccion === 'productos')
                                <td>{{ $fila['categoria'] ?? '—' }}</td>
                                <td>{{ $fila['unidad'] }}</td>
                                <td>{{ $fila['stock_minimo'] }}</td>
                                <td class="text-nowrap">{{ $fila['fecha_vencimiento'] ?? '—' }}</td>
                            @else
                                <td>{{ $fila['descripcion'] ?? '—' }}</td>
                            @endif
                            <td><span @class(['badge rounded-pill', 'text-bg-success' => $fila['activo'], 'text-bg-secondary' => !$fila['activo']])>{{ $fila['activo'] ? 'Activo' : 'Inactivo' }}</span></td>
                            @include('partials.auditoria-celdas', ['filaAuditoria' => $fila])
                            <td>
                                @component('partials.acciones-fila', [
                                    'ver' => route($ruta.'.show', $fila['id']),
                                    'editar' => Gate::allows('permiso', [$ruta.'.index', 'actualizar']) ? route($ruta.'.edit', $fila['id']) : null,
                                    'tituloEditar' => str_replace(['Nuevo ', 'Nueva '], 'Editar ', $alta[$seccion]),
                                ])
                                    @if ($seccion === 'productos')
                                        <a class="dropdown-item d-flex gap-2 align-items-center" href="{{ route('inventarios.productos.historial', $fila['id']) }}">
                                            <i class="bi bi-clock-history" aria-hidden="true"></i> Historial de movimientos
                                        </a>
                                    @endif
                                    @can('permiso', [$ruta.'.index', 'actualizar'])
                                        <form method="POST" action="{{ route($ruta.'.estado', $fila['id']) }}" data-ajax-action>
                                            @csrf @method('PATCH')
                                            <input type="hidden" name="activo" value="{{ $fila['activo'] ? 0 : 1 }}">
                                            <button type="submit" @class(['dropdown-item d-flex gap-2 align-items-center', 'accion-fila-desactivar' => $fila['activo'], 'accion-fila-activar' => !$fila['activo']])>
                                                <i class="bi {{ $fila['activo'] ? 'bi-toggle-off' : 'bi-toggle-on' }}" aria-hidden="true"></i>
                                                {{ $fila['activo'] ? 'Desactivar' : 'Activar' }}
                                            </button>
                                        </form>
                                    @endcan
                                @endcomponent
                            </td>
                        @elseif ($existencias)
                            <th scope="row">{{ $fila['producto'] }} <small class="d-block text-body-secondary">{{ $fila['codigo_producto'] }}</small></th>
                            <td>{{ $fila['bodega'] }}</td>
                            <td class="text-nowrap">{{ $fila['cantidad'] }} {{ $fila['unidad'] }}</td>
                            <td>{{ $fila['stock_minimo'] }}</td>
                            <td>{{ $fila['costo_promedio'] }}</td>
                            @if ($seccion === 'reportes')
                                <td>{{ $fila['valor_existencia'] }}</td>
                            @else
                                <td><span @class(['badge rounded-pill', 'text-bg-warning' => $fila['bajo_minimo'], 'text-bg-success' => !$fila['bajo_minimo']])>{{ $fila['bajo_minimo'] ? 'Al mínimo o por debajo' : 'Disponible' }}</span></td>
                            @endif
                        @else
                            <td class="text-nowrap">{{ $fila['created_at'] }}</td>
                            <th scope="row">{{ $fila['producto'] }} <small class="d-block text-body-secondary">{{ $fila['codigo_producto'] }}</small></th>
                            @if ($seccion === 'kardex')
                                <td>{{ $fila['bodega'] }}</td>
                                <td>{{ config('inventarios.tipos.'.$fila['tipo']) }} <small class="d-block text-body-secondary">{{ $fila['motivo'] }}</small>
                                    @include('partials.referencia-asiento', ['registroAsiento' => $fila])
                                </td>
                                <td @class(['text-nowrap', 'text-success-emphasis' => $fila['variacion'] > 0, 'text-danger-emphasis' => $fila['variacion'] < 0])>{{ $fila['variacion'] > 0 ? '+' : '' }}{{ $fila['variacion'] }}</td>
                                <td>{{ $fila['saldo_anterior'] }}</td>
                                <td>{{ $fila['saldo'] }}</td>
                                <td>{{ $fila['costo_promedio'] }}</td>
                            @else
                                <td>{{ config('inventarios.tipos.'.$fila['tipo']) }}</td>
                                <td>{{ $fila['origen_movimiento'] ?? '—' }}</td>
                                <td>{{ $fila['destino_movimiento'] ?? '—' }}</td>
                                <td>{{ $fila['cantidad'] }}</td>
                                <td>{{ $fila['motivo'] }}
                                    @if ($referencia = $fila['numero_documento'] ?? $fila['referencia'])
                                        <small class="d-block text-body-secondary">{{ $referencia }}</small>
                                    @endif
                                    @include('partials.referencia-asiento', ['registroAsiento' => $fila])
                                </td>
                                @include('partials.auditoria-celdas', ['filaAuditoria' => $fila])
                                <td>
                                    @component('partials.acciones-fila', ['ver' => route($ruta.'.show', $fila['id'])])
                                        @if ($seccion === 'ajustes' && $fila['id_asiento'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']))
                                            @include('partials.accion-fila-enlace', [
                                                'href' => route('contabilidad.asientos.show', $fila['id_asiento']),
                                                'etiqueta' => 'Ver asiento', 'icono' => 'bi-journal-text',
                                            ])
                                        @endif
                                    @endcomponent
                                </td>
                            @endif
                        @endif
                    </tr>
                @empty
                    <tr data-ajax-vacio><td colspan="{{ count($columnas) + (in_array('Acciones', $columnas, true) ? 4 : 0) }}" class="text-center clientes-vacio">
                        <span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi {{ $icono }}"></i></span>
                        <p class="fw-semibold mb-1">{{ array_diff_key($filtros, ['page' => true, 'per_page' => true]) ? 'No hay resultados con estos filtros' : 'Todavía no hay registros' }}</p>
                        @if (!$filtros && $existencias)
                            <p class="text-body-secondary mb-0">Las existencias aparecen al registrar movimientos de inventario.</p>
                        @endif
                    </td></tr>
                @endforelse
            </tbody>
        </table>
    </div>
    @if ($registros instanceof \Illuminate\Pagination\LengthAwarePaginator && $registros->hasPages())
        <div class="card-footer">{{ $registros->links('pagination::bootstrap-5') }}</div>
    @elseif ($registros->hasMorePages())
        <div class="card-footer text-center">
            <a class="btn btn-outline-secondary btn-sm" href="{{ $registros->nextPageUrl() }}" data-ajax-mas>Cargar más</a>
        </div>
    @endif
    @endif
</div>
