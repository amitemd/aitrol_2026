@php
    [$titulo, $icono] = config('inventarios.secciones.'.$seccion);
    $ruta = 'inventarios.'.$seccion;
    $transferencias = $seccion === 'transferencias';
    $catalogo = in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true);
    $existencias = in_array($seccion, ['existencias', 'reportes'], true);
    $puedeVerificar = $seccion === 'productos' && Route::has('inventarios.productos.verificar');
    $alta = ['productos' => 'Nuevo producto', 'bodegas' => 'Nueva bodega', 'movimientos' => 'Nuevo movimiento',
        'ajustes' => 'Nuevo ajuste', 'categorias' => 'Nueva categoría', 'plantillas-contables' => 'Nueva plantilla contable',
        'marcas' => 'Nueva marca', 'unidades' => 'Nueva unidad'];
    $columnas = match ($seccion) {
        'productos' => ['Código', 'Producto', 'Categoría', 'Unidad', 'Stock sucursal', 'Stock mínimo', 'Vencimiento', 'Estado', 'Acciones'],
        'bodegas', 'categorias', 'plantillas-contables', 'marcas', 'unidades' => ['Código', 'Nombre', 'Descripción', 'Estado', 'Acciones'],
        'existencias' => ['Producto', 'Bodega', 'Existencia', 'Stock mínimo', 'Costo promedio', 'Estado'],
        'reportes' => ['Producto', 'Bodega', 'Existencia', 'Stock mínimo', 'Costo promedio', 'Valor de existencia'],
        'kardex' => ['Fecha', 'Producto', 'Bodega', 'Operación', 'Variación', 'Saldo anterior', 'Saldo', 'Costo promedio'],
        'transferencias' => ['Fecha / transferencia', 'Producto', 'Bodega de origen', 'Bodega de destino', 'Cantidad', 'Recepción / reversión', 'Motivo / documento', 'Guía de remisión', 'Acciones'],
        default => ['Fecha', 'Producto', 'Tipo', 'Bodega de origen', 'Bodega de destino', 'Cantidad', 'Motivo / documento', 'Acciones'],
    };
@endphp

<div data-ajax-resultados @if ($transferencias) data-workspace-resultados @endif>
    @if ($registros === null)
        @include('partials.carga-tabla', ['mensaje' => __('Cargando productos…')])
        <div class="px-3">
            <a class="btn btn-outline-secondary btn-sm" href="{{ route($ruta.'.index', $filtros) }}" data-ajax-list-link data-ajax-reintentar hidden>Reintentar</a>
            <noscript><a class="btn btn-outline-secondary btn-sm" href="{{ route($ruta.'.index', $filtros) }}">Ver listado de productos</a></noscript>
        </div>
    @else
    @if ($seccion === 'reportes')
        <div class="d-flex justify-content-end gap-2 border-bottom px-3 py-2">
            @can('permiso', ['compras.reportes.index', 'leer'])<a class="btn btn-sm btn-outline-primary" href="{{ route('inventarios.reposicion.index') }}"><i class="bi bi-graph-up-arrow me-1"></i> Reposición planificada</a>@endcan
            <a class="btn btn-sm btn-outline-primary" href="{{ route($ruta.'.exportar', array_diff_key($filtros, ['page' => true, 'per_page' => true])) }}">
                <i class="bi bi-download me-1" aria-hidden="true"></i> Exportar CSV
            </a>
        </div>
    @endif
    <div class="table-responsive">
        <table class="table table-hover align-middle mb-0">
            <caption class="visually-hidden">{{ $titulo }} de inventario</caption>
            <thead class="clientes-tabla-cabecera"><tr>
                @foreach ($columnas as $columna)
                    @if ($columna === 'Acciones') @include('partials.auditoria-cabeceras') @endif
                    <th scope="col" @class(['text-end' => $seccion === 'productos' && in_array($columna, ['Stock sucursal', 'Stock mínimo'], true)])>{{ $columna }}</th>
                @endforeach
            </tr></thead>
            <tbody>
                @forelse ($registros as $fila)
                    <tr>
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
                                <td class="text-end text-nowrap">
                                    @if ($fila['tipo_producto'] === 'producto' && $puedeVerificar)
                                        <a href="{{ route('inventarios.productos.verificar', ['producto' => $fila['id']]) }}"
                                            data-verificar-producto="{{ $fila['id'] }}" data-producto-etiqueta="{{ $fila['codigo'].' · '.$fila['nombre'] }}"
                                            class="fw-semibold" aria-label="Ver existencias totales de {{ $fila['nombre'] }}">{{ $fila['cantidad_sucursal'] ?? '0.000' }}</a>
                                    @elseif ($fila['tipo_producto'] === 'producto')
                                        {{ $fila['cantidad_sucursal'] ?? '0.000' }}
                                    @else
                                        <span class="text-body-secondary">No aplica</span>
                                    @endif
                                </td>
                                <td class="text-end">{{ $fila['stock_minimo'] }}</td>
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
                                        @if ($puedeVerificar)
                                            <a class="dropdown-item d-flex gap-2 align-items-center"
                                                href="{{ route('inventarios.productos.verificar', ['producto' => $fila['id']]) }}"
                                                data-verificar-producto="{{ $fila['id'] }}" data-producto-etiqueta="{{ $fila['codigo'].' · '.$fila['nombre'] }}">
                                                <i class="bi bi-boxes" aria-hidden="true"></i> Ver existencias totales
                                            </a>
                                        @endif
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
                            <td class="text-nowrap">
                                {{ $fila['created_at'] }}
                                @if ($transferencias)<small class="d-block text-body-secondary">N.º {{ $fila['id'] }}</small>@endif
                            </td>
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
                                @unless ($transferencias)<td>{{ config('inventarios.tipos.'.$fila['tipo']) }}</td>@endunless
                                <td>
                                    @if ($fila['tipo'] === 'transferencia') <small class="d-block text-body-secondary">{{ $fila['codigo_bodega_origen'] }}</small> @endif
                                    {{ $fila['origen_movimiento'] ?? '-' }}
                                </td>
                                <td>
                                    @if ($fila['tipo'] === 'transferencia') <small class="d-block text-body-secondary">{{ $fila['codigo_bodega_destino'] }}</small> @endif
                                    {{ $fila['destino_movimiento'] ?? '-' }}
                                </td>
                                <td>{{ $fila['cantidad'] }}</td>
                                @if ($transferencias)
                                    @php
                                        $cantidadRevertida = \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $fila['cantidad_revertida'], 3);
                                        $puedeRevertir = ! $fila['id_traslado_original'] && (float) $cantidadRevertida < (float) $fila['cantidad'];
                                    @endphp
                                    <td>
                                        {{ match ($fila['estado_recepcion']) {
                                            'conforme' => 'Conforme',
                                            'con_novedades' => 'Con novedades',
                                            default => 'Por confirmar',
                                        } }}
                                        @if ($fila['id_traslado_original'])
                                            <small class="d-block text-body-secondary">Reversión de N.º {{ $fila['id_traslado_original'] }}</small>
                                        @elseif ((float) $cantidadRevertida > 0)
                                            <small class="d-block text-body-secondary">{{ $puedeRevertir ? 'Revertido parcialmente' : 'Revertido en su totalidad' }}</small>
                                        @endif
                                    </td>
                                @endif
                                <td>{{ $fila['motivo'] }}
                                    @if ($referencia = $fila['numero_documento'] ?? $fila['referencia'])
                                        <small class="d-block text-body-secondary">{{ $referencia }}</small>
                                    @endif
                                    @include('partials.referencia-asiento', ['registroAsiento' => $fila])
                                </td>
                                @if ($transferencias)
                                    @php
                                        $estadoGuia = $fila['estado_guia'] ?? ($fila['id_guia_remision'] ? 'BORRADOR' : 'SIN_GUIA');
                                        $colorGuia = match ($estadoGuia) {
                                            'AUTORIZADO' => 'success',
                                            'ANULADA_INTERNA', 'NO_AUTORIZADO', 'RECEPCION_RECHAZADA', 'ERROR' => 'danger',
                                            'SIN_GUIA', 'BORRADOR' => 'secondary',
                                            default => 'warning',
                                        };
                                    @endphp
                                    <td>
                                        @if ($fila['numero_guia'])
                                            <a href="{{ route('inventarios.movimientos.guia', $fila['id']) }}" data-ajax-open="Guía de remisión" class="d-block text-nowrap">{{ $fila['numero_guia'] }}</a>
                                        @endif
                                        <span class="badge rounded-pill text-bg-{{ $colorGuia }}">{{ \App\Services\GuiaRemisionElectronica::ESTADOS_LISTADO[$estadoGuia] ?? $estadoGuia }}</span>
                                    </td>
                                @endif
                                @include('partials.auditoria-celdas', ['filaAuditoria' => $fila])
                                <td>
                                    @component('partials.acciones-fila', ['ver' => route($transferencias ? 'inventarios.movimientos.show' : $ruta.'.show', $fila['id']), 'tituloVer' => $fila['tipo'] === 'transferencia' ? 'Trazabilidad de transferencia' : null])
                                        @if ($fila['tipo'] === 'transferencia')
                                            @include('partials.accion-fila-enlace', [
                                                'href' => route('inventarios.movimientos.show', ['registro' => $fila['id'], 'trazabilidad' => 1]),
                                                'etiqueta' => 'Ver trazabilidad', 'titulo' => 'Trazabilidad de transferencia',
                                                'icono' => 'bi-diagram-3',
                                            ])
                                        @endif
                                        @if (($seccion === 'ajustes' || $fila['tipo'] === 'transferencia') && $fila['id_asiento'] && Gate::allows('permiso', ['contabilidad.asientos.index', 'leer']))
                                            @include('partials.accion-fila-enlace', [
                                                'href' => route('contabilidad.asientos.show', $fila['id_asiento']),
                                                'etiqueta' => 'Ver asiento', 'icono' => 'bi-journal-text',
                                            ])
                                        @endif
                                        @if ($fila['tipo'] === 'transferencia' && ($fila['id_guia_remision'] || Gate::allows('permiso', ['inventarios.movimientos.index', 'escribir'])))
                                            @include('partials.accion-fila-enlace', [
                                                'href' => route('inventarios.movimientos.guia', $fila['id']),
                                                'etiqueta' => $fila['id_guia_remision'] ? 'Ver guía de remisión' : 'Generar guía de remisión',
                                                'icono' => 'bi-truck',
                                            ])
                                        @endif
                                        @if ($transferencias && $puedeRevertir && Gate::allows('permiso', ['inventarios.movimientos.index', 'eliminar']))
                                            <hr class="dropdown-divider my-1">
                                            @include('partials.accion-fila-enlace', [
                                                'href' => route('inventarios.movimientos.show', ['registro' => $fila['id'], 'anular' => 1]),
                                                'etiqueta' => 'Anular o revertir traslado', 'icono' => 'bi-arrow-counterclockwise',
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
    <div class="card-footer">{{ $registros->onEachSide(1)->links('partials.paginacion-tabla') }}</div>
    @endif
</div>
