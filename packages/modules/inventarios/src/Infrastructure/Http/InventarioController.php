<?php

namespace Aitrol\Inventarios\Infrastructure\Http;

use Aitrol\Contabilidad\Infrastructure\Persistence\DatosContables;
use Aitrol\Inventarios\Application\Inventario;
use Aitrol\Inventarios\Application\RepositorioInventario;
use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use Aitrol\Inventarios\Infrastructure\Persistence\GaleriaProducto;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use App\Services\FacturaVenta;
use App\Services\GuiaRemisionElectronica;
use App\Services\PdfFacturaAutorizada;
use Illuminate\Contracts\View\View;
use Illuminate\Database\Query\JoinClause;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use stdClass;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

final readonly class InventarioController
{
    public function __construct(
        private RepositorioInventario $repositorio,
        private Inventario $inventario,
        private GaleriaProducto $galeria,
    ) {}

    public function index(Request $request): View|JsonResponse
    {
        $seccion = $request->route('seccion');
        $filtros = $this->filtros($request, $seccion);
        $esApi = $request->routeIs('api.*');
        $fragmento = $request->header('X-Aitrol-Fragmento');
        if ($seccion === 'productos' && ! $esApi && $fragmento === 'listado-productos') {
            $registros = $this->repositorio->listarProductosWeb($filtros)->through($this->presentar(...));

            return view('inventarios::listado-registros', compact('seccion', 'registros', 'filtros'));
        }

        $cargaProgresiva = $seccion === 'productos' && ! $esApi && $fragmento === null
            && $request->query('carga') === 'progresiva';
        $registros = $cargaProgresiva ? null : ($seccion === 'productos' && ! $esApi
            ? $this->repositorio->listarProductosWeb($filtros)
            : $this->repositorio->listar($seccion, $filtros))->through($this->presentar(...));

        if ($esApi) {
            return response()->json($registros);
        }

        $opciones = [];
        foreach (['id_producto' => 'productos', 'id_bodega' => 'bodegas'] as $campo => $catalogo) {
            if (isset($filtros[$campo])) {
                $opciones[$campo] = in_array($seccion, ['movimientos', 'transferencias'], true) && $campo === 'id_bodega'
                    ? $this->repositorio->bodegaEmpresa((int) $filtros[$campo])
                    : $this->repositorio->catalogo($catalogo, (int) $filtros[$campo]);
            }
        }

        return view('inventarios::index', compact('seccion', 'registros', 'filtros', 'opciones', 'cargaProgresiva'));
    }

    public function show(Request $request, DatosContables $contabilidad)
    {
        $seccion = $request->route('seccion');
        $id = (int) $request->route('registro');
        $registro = in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true)
            ? $this->repositorio->catalogo($seccion, $id)
            : $this->repositorio->operacion($id);

        if ($seccion === 'ajustes') {
            abort_unless(str_starts_with($registro->tipo, 'ajuste_'), 404);
        }

        $fila = $this->presentar($registro);
        if ($seccion === 'productos') {
            $fila += $this->repositorio->cuentasProducto($registro);
            if ($medicamento = $this->repositorio->fichaMedicamento($registro)) {
                $fila['vademecum'] = $medicamento;
            }
        }
        if ($request->routeIs('api.*')) {
            return response()->json(['data' => $fila]);
        }

        $ficha = in_array($seccion, ['productos', 'plantillas-contables'], true)
            ? $this->repositorio->opcionesFicha() : [];
        $cuentas = isset($ficha['cuentas']) ? $ficha['cuentas']->keyBy('id') : collect();
        $categoriasPlantilla = $seccion === 'plantillas-contables'
            ? $ficha['categorias']->where('id_plantilla_contable', $id) : collect();

        $galeria = $seccion === 'productos' ? $this->galeria->ficha($id) : null;
        $retornos = collect();
        $asientosTraslado = collect();
        $porRevertir = null;
        $puedeRecibir = false;
        if ($seccion === 'movimientos' && $registro->tipo === 'transferencia') {
            $retornos = $this->repositorio->reversiones($id);
            $idsAsientos = $retornos->pluck('id_asiento')->push($registro->id_asiento)->filter()->unique();
            if ($idsAsientos->isNotEmpty()) {
                $asientosTraslado = $contabilidad->tabla('co_asientos')->whereIn('id', $idsAsientos)
                    ->get(['id', 'fecha', 'created_at'])->keyBy('id');
            }
            $cantidadPendiente = (int) $registro->cantidad - (int) $retornos->sum('cantidad');
            $porRevertir = $registro->id_traslado_original === null ? Cantidad::decimal($cantidadPendiente, 3) : null;
            $puedeRecibir = $cantidadPendiente > 0 && ! $registro->recibido_at
                && (int) $registro->sucursal_destino === (int) app(ContextoOperativo::class)->sucursal()->id;
        }

        return view('inventarios::detalle', compact('seccion', 'fila', 'cuentas', 'categoriasPlantilla', 'galeria', 'retornos', 'asientosTraslado', 'porRevertir', 'puedeRecibir'));
    }

    public function recibirTraslado(Request $request, ContextoOperativo $contexto, int $registro): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'estado_recepcion' => ['required', Rule::in(['conforme', 'con_novedades'])],
            'observacion_recepcion' => ['nullable', 'required_if:estado_recepcion,con_novedades', 'string', 'max:250'],
        ]);
        $this->inventario->recibirTraslado($registro, (int) $contexto->sucursal()->id, $datos['estado_recepcion'], $datos['observacion_recepcion'] ?? null);

        return $this->respuestaTrazabilidad($request, $registro, 'Recepción registrada.');
    }

    public function revertirTraslado(Request $request, int $registro): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'alcance' => ['required', Rule::in(['total', 'parcial'])],
            'cantidad' => ['exclude_unless:alcance,parcial', 'required', 'numeric', 'gt:0', 'decimal:0,3', 'max:'.Cantidad::decimal(Cantidad::MAXIMO, 3)],
            'motivo' => ['required', 'string', 'max:250'],
            'clave_operacion' => ['required', 'uuid'],
        ]);
        $this->inventario->revertirTraslado($registro, isset($datos['cantidad']) ? (string) $datos['cantidad'] : null, $datos['motivo'], $datos['clave_operacion']);

        return $this->respuestaTrazabilidad($request, $registro, 'Reversión registrada en inventario.');
    }

    private function respuestaTrazabilidad(Request $request, int $registro, string $mensaje): JsonResponse|RedirectResponse
    {
        $url = route('inventarios.movimientos.show', $registro);

        return $request->expectsJson()
            ? response()->json(['message' => $mensaje, 'modalUrl' => $url, 'actualizarListado' => true])
            : redirect($url)->with('status', $mensaje);
    }

    public function guiaRemision(Request $request, EmpresaActiva $empresa, int $registro): View
    {
        $traslado = $this->transferenciaParaGuia($registro);
        $guia = DB::table('inv_guias_remision')->where('id_empresa', $empresa->id())->where('id_operacion', $registro)
            ->select(['numero_sri', 'clave_acceso', 'estado_sri', 'mensajes_sri', 'direccion_origen', 'direccion_destino',
                'transportista', 'identificacion_transportista', 'placa', 'ruta', 'fecha_inicio', 'fecha_fin'])
            ->selectRaw('CASE WHEN xml_firmado IS NULL THEN 0 ELSE 1 END AS tiene_xml_firmado')
            ->selectRaw('CASE WHEN xml_autorizado IS NULL THEN 0 ELSE 1 END AS tiene_xml_autorizado')
            ->first();
        $imprimir = $request->boolean('imprimir');
        $editar = ! $imprimir && ($guia === null || $request->boolean('editar'));
        abort_if($imprimir && $guia === null, 404);
        if ($editar) {
            Gate::authorize('permiso', ['inventarios.movimientos.index', 'escribir']);
            abort_if(filled($guia?->numero_sri), 409, 'La guía ya tiene un XML generado.');
        }
        $direcciones = $editar && $guia === null
            ? DB::table('erp_sucursales')->where('id_empresa', $empresa->id())
                ->whereIn('id', [$traslado['sucursal_origen'], $traslado['sucursal_destino']])->pluck('direccion', 'id')
            : collect();
        $emisor = $request->user()->empresa;

        return view($imprimir ? 'inventarios::guia-remision-impresion' : 'inventarios::guia-remision',
            compact('traslado', 'guia', 'editar', 'direcciones', 'emisor'));
    }

    public function guardarGuiaRemision(Request $request, GuiaRemisionElectronica $guias, int $registro): JsonResponse|RedirectResponse
    {
        $traslado = $this->transferenciaParaGuia($registro);
        $reglasTransporte = [
            'direccion_origen' => ['required', 'string', 'max:255'],
            'direccion_destino' => ['required', 'string', 'max:255'],
            'transportista' => ['required', 'string', 'max:160'],
            'identificacion_transportista' => ['required', 'string', 'max:13'],
            'placa' => ['required', 'string', 'max:20'],
            'fecha_inicio' => ['required', 'date_format:Y-m-d'],
            'fecha_fin' => ['required', 'date_format:Y-m-d', 'after_or_equal:fecha_inicio'],
            'ruta' => ['required', 'string', 'max:255'],
        ];
        $reglasFiscales = [
            'tipo_transportista' => ['required', Rule::in(['04', '05', '06'])],
            'obligado_contabilidad' => ['nullable', Rule::in(['SI', 'NO'])],
            'contribuyente_especial' => ['nullable', 'string', 'alpha_num:ascii', 'min:3', 'max:13'],
        ];
        $datos = $request->validate($reglasTransporte + $reglasFiscales);
        $transporte = array_intersect_key($datos, $reglasTransporte);
        $transporte['placa'] = Str::upper($transporte['placa']);
        $guias->generar($traslado, $transporte, array_intersect_key($datos, $reglasFiscales), (int) $request->user()->id);
        $mensaje = 'Guía electrónica generada. El XML y el PDF están disponibles.';

        return $request->expectsJson() ? response()->json([
            'message' => $mensaje, 'modalUrl' => route('inventarios.movimientos.guia', $registro), 'actualizarListado' => true,
        ])
            : to_route('inventarios.movimientos.guia', $registro)->with('status', $mensaje);
    }

    public function procesarGuiaRemision(Request $request, GuiaRemisionElectronica $guias, int $registro, string $accion): JsonResponse|RedirectResponse
    {
        $this->transferenciaParaGuia($registro);
        $mensaje = $guias->procesar($registro, $accion === 'enviar');

        return $request->expectsJson() ? response()->json([
            'message' => $mensaje, 'modalUrl' => route('inventarios.movimientos.guia', $registro), 'actualizarListado' => true,
        ])
            : to_route('inventarios.movimientos.guia', $registro)->with('status', $mensaje);
    }

    public function archivoGuiaRemision(Request $request, GuiaRemisionElectronica $guias, PdfFacturaAutorizada $pdf, int $registro, string $archivo): Response
    {
        $this->transferenciaParaGuia($registro);
        $esPdf = $archivo === 'pdf';
        $columna = match ($archivo) {
            'pdf', 'xml' => 'xml_generado',
            'firmado' => 'xml_firmado',
            'autorizado' => 'xml_autorizado',
        };
        $campos = ['numero_sri', $columna];
        if ($esPdf) {
            array_push($campos, 'estado_sri', 'xml_autorizado');
        }
        $guia = $guias->guias()->where('id_operacion', $registro)->firstOrFail($campos);
        $contenido = $guia->{$columna};
        abort_unless(filled($contenido), 404);
        $nombre = 'guia-'.$guia->numero_sri.'-'.$archivo.($esPdf ? '.pdf' : '.xml');
        $vistaXml = ! $esPdf && $request->boolean('vista');
        $disposicion = $vistaXml || ($esPdf && ! $request->boolean('descargar')) ? 'inline' : 'attachment';
        $tipo = $esPdf ? 'application/pdf' : ($vistaXml ? 'text/plain; charset=UTF-8' : 'application/xml; charset=UTF-8');

        return response($esPdf ? $pdf->guia($contenido, $guia->xml_autorizado, $guia->estado_sri) : $contenido, 200, [
            'Content-Type' => $tipo,
            'Content-Disposition' => $disposicion.'; filename="'.$nombre.'"',
            'Cache-Control' => 'private, no-store',
            'X-Content-Type-Options' => 'nosniff',
        ]);
    }

    private function transferenciaParaGuia(int $registro): array
    {
        $movimiento = $this->repositorio->operacion($registro);
        abort_unless($movimiento->tipo === 'transferencia' && $movimiento->id_bodega_destino !== null, 404);

        return $this->presentar($movimiento);
    }

    public function formulario(Request $request, DatosContables $contabilidad)
    {
        $seccion = $request->route('seccion');
        $id = $request->route('registro');
        if ($seccion === 'categorias' && $id === null && ! $request->ajax()) {
            return to_route('inventarios.categorias.index', ['nueva' => 1]);
        }

        $registro = $id ? $this->presentar($this->repositorio->catalogo($seccion, (int) $id)) : null;
        $tipos = $this->tipos($seccion);
        $selecciones = [];
        if (in_array($seccion, ['movimientos', 'ajustes'], true)) {
            foreach (['id_producto' => 'productos', 'id_bodega' => 'bodegas', 'id_bodega_destino' => 'bodegas'] as $campo => $catalogo) {
                $valor = filter_var($request->old($campo), FILTER_VALIDATE_INT, ['options' => ['min_range' => 1]]);
                if ($valor !== false) {
                    try {
                        $selecciones[$campo] = $campo === 'id_bodega_destino'
                            ? $this->repositorio->bodegaEmpresa($valor)
                            : $this->repositorio->catalogo($catalogo, $valor);
                    } catch (NotFoundHttpException) {
                        // El registro ya no está disponible para esta empresa.
                    }
                }
            }
        }

        $ficha = in_array($seccion, ['productos', 'categorias', 'plantillas-contables'], true)
            ? $this->repositorio->opcionesFicha() : [];
        $galeria = $seccion === 'productos' ? $this->galeria->ficha($id ? (int) $id : null) : null;
        $codigoSugerido = $seccion === 'productos' && $id === null ? $this->repositorio->sugerirCodigoProducto() : null;

        $cuentasTraslado = $seccion === 'movimientos' && Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir'])
            ? $contabilidad->tabla('co_cuentas')->where('activo', true)->where('auxiliar', true)->where('clase', 'activo')
                ->where('efectivo', false)->orderBy('codigo')->get(['id', 'codigo', 'nombre'])
            : null;

        return view('inventarios::formulario', compact('seccion', 'registro', 'tipos', 'selecciones', 'ficha', 'galeria', 'codigoSugerido', 'cuentasTraslado'));
    }

    public function imagen(int $producto, int $imagen)
    {
        return $this->galeria->imagen($producto, $imagen);
    }

    public function historialProducto(int $producto, ContextoOperativo $contexto): View
    {
        $ficha = $this->repositorio->catalogo('productos', $producto);
        $consulta = DB::table('com_lineas as linea')
            ->join('com_documentos as documento', function (JoinClause $join): void {
                $join->on('documento.id', '=', 'linea.id_documento')->on('documento.id_empresa', '=', 'linea.id_empresa');
            })
            ->where('linea.id_empresa', $ficha->id_empresa)->where('linea.id_producto', $producto)
            ->where('documento.id_sucursal', $contexto->sucursal()->id)->where('documento.tipo', 'documentos');
        $contexto->aplicarPeriodo($consulta, 'documento.fecha');
        $movimientos = $consulta->orderByDesc('documento.fecha')->orderByDesc('linea.id')->paginate(25, [
            'documento.id', 'documento.modulo', 'documento.numero', 'documento.fecha', 'documento.anulado_at', 'linea.cantidad',
        ]);
        $kardex = Gate::allows('permiso', ['inventarios.kardex.index', 'leer'])
            ? $this->repositorio->listar('kardex', ['id_producto' => $producto, 'page' => 1, 'per_page' => 10])->through($this->presentar(...))
            : null;
        $periodo = $contexto->periodo();

        return view('inventarios::historial-producto', compact('ficha', 'movimientos', 'kardex', 'periodo'));
    }

    public function verificarProducto(Request $request, ContextoOperativo $contexto): View
    {
        $datos = $request->validate(['producto' => ['nullable', 'integer', 'min:1']]);
        $producto = isset($datos['producto']) ? $this->repositorio->catalogo('productos', (int) $datos['producto']) : null;
        $existencias = $producto?->tipo_producto === 'producto' ? $this->repositorio->existenciasPorSucursal($producto->id) : collect();
        $sucursal = $contexto->sucursal()->id;
        $total = Cantidad::decimal((int) $existencias->sum('cantidad'), 3);
        $plantilla = $request->header('X-Aitrol-Fragmento') === 'existencias-producto'
            ? 'inventarios::existencias-producto'
            : 'inventarios::verificar-producto';

        return view($plantilla, compact('producto', 'existencias', 'sucursal', 'total'));
    }

    public function store(Request $request)
    {
        $seccion = $request->route('seccion');
        if (in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true)) {
            return $this->guardarCatalogo($request, $seccion, null);
        }

        $reglas = [
            'tipo' => ['required', Rule::in(array_keys($this->tipos($seccion)))],
            'id_producto' => ['required', 'integer', 'min:1'],
            'id_bodega' => ['required', 'integer', 'min:1'],
            'id_bodega_destino' => ['exclude_unless:tipo,transferencia', 'required', 'integer', 'min:1', 'different:id_bodega'],
            'cantidad' => ['required', 'numeric', 'decimal:0,3', 'min:0.001', 'max:1000000'],
            'costo_unitario' => ['exclude_unless:tipo,entrada,ajuste_entrada', 'required_if:tipo,entrada', 'nullable', 'numeric', 'decimal:0,4', 'min:0', 'max:100000'],
            'motivo' => ['required', 'string', 'max:250'],
            'referencia' => ['nullable', 'string', 'max:120'],
            'clave_operacion' => ['nullable', 'uuid'],
        ];
        if ($seccion === 'movimientos' && ! $request->routeIs('api.*')) {
            $reglas['cuenta_origen'] = ['exclude_unless:tipo,transferencia', 'nullable', 'required_with:cuenta_destino', 'integer', 'min:1'];
            $reglas['cuenta_destino'] = ['exclude_unless:tipo,transferencia', 'nullable', 'required_with:cuenta_origen', 'integer', 'min:1', 'different:cuenta_origen'];
        }
        $datos = $request->validate($reglas);
        $cuentasTraslado = null;
        if (isset($datos['cuenta_origen'], $datos['cuenta_destino'])) {
            Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
            $cuentasTraslado = ['origen' => (int) $datos['cuenta_origen'], 'destino' => (int) $datos['cuenta_destino']];
        }
        $resultado = $this->inventario->registrar($datos, cuentasTraslado: $cuentasTraslado);

        return $this->respuesta($request, $seccion, $resultado['operacion'], $resultado['repetida'] ? 200 : 201,
            $resultado['repetida'] ? 'La operación ya estaba registrada.'
                : ($cuentasTraslado === null ? 'Operación registrada en Kardex.' : 'Transferencia y asiento registrados.'));
    }

    public function update(Request $request)
    {
        return $this->guardarCatalogo($request, $request->route('seccion'), (int) $request->route('registro'));
    }

    public function estado(Request $request): JsonResponse|RedirectResponse
    {
        $request->validate(['activo' => ['required', 'boolean']]);
        $seccion = $request->route('seccion');
        $activo = $request->boolean('activo');
        $registro = $this->repositorio->cambiarEstadoCatalogo($seccion, (int) $request->route('registro'), $activo);

        return $this->respuesta($request, $seccion, $registro, 200, $activo ? 'Registro activado.' : 'Registro desactivado.');
    }

    public function opciones(Request $request)
    {
        $seccion = $request->route('seccion');
        $permiso = 'inventarios.'.$seccion.'.index';
        abort_unless(Gate::allows('permiso', [$permiso, 'leer']) || (
            in_array($seccion, ['movimientos', 'ajustes'], true) && Gate::allows('permiso', [$permiso, 'escribir'])
        ), 403);

        $filtros = $request->validate(['q' => ['nullable', 'string', 'max:120'], 'page' => ['nullable', 'integer', 'min:1', 'max:100000'], 'activo' => ['nullable', 'boolean']]);
        $catalogo = $request->route('catalogo');
        if ($catalogo === 'bodegas' && $seccion === 'movimientos' && $request->boolean('toda_empresa')) {
            $filtros['toda_empresa'] = true;
        }
        if ($catalogo === 'productos' && in_array($seccion, ['movimientos', 'ajustes'], true)) {
            $filtros['solo_inventariables'] = true;
        }
        $resultados = $this->repositorio->listar($catalogo, $filtros);

        return response()->json([
            'results' => $resultados->getCollection()->map(fn (stdClass $fila) => ['id' => $fila->id, 'text' => $fila->codigo.' · '.$fila->nombre]),
            'pagination' => ['more' => $resultados->hasMorePages()],
        ]);
    }

    public function exportar(Request $request)
    {
        $filtros = $this->filtros($request, 'reportes');

        return response()->streamDownload(function () use ($filtros): void {
            $salida = fopen('php://output', 'w');
            fwrite($salida, "\xEF\xBB\xBF");
            fputcsv($salida, ['Código', 'Producto', 'Bodega', 'Unidad', 'Existencia', 'Stock mínimo', 'Costo promedio', 'Valor de existencia'], ';', '"', '');
            foreach ($this->repositorio->reporte($filtros) as $registro) {
                $fila = $this->presentar($registro);
                fputcsv($salida, [
                    $this->celdaCsv($fila['codigo_producto']), $this->celdaCsv($fila['producto']),
                    $this->celdaCsv($fila['bodega']), $this->celdaCsv($fila['unidad']),
                    $fila['cantidad'], $fila['stock_minimo'], $fila['costo_promedio'], $fila['valor_existencia'],
                ], ';', '"', '');
            }
            fclose($salida);
        }, 'inventario-existencias.csv', ['Content-Type' => 'text/csv; charset=UTF-8']);
    }

    private function guardarCatalogo(Request $request, string $seccion, ?int $id)
    {
        $reglas = [
            'codigo' => ['required', 'string', 'max:60'],
            'nombre' => ['required', 'string', 'max:'.match ($seccion) {
                'unidades' => 30,
                'categorias', 'marcas' => 100,
                'productos' => 255,
                default => 160,
            }],
            'descripcion' => ['nullable', 'string', 'max:500'],
            'activo' => [$id ? 'required' : 'sometimes', 'boolean'],
        ];
        if ($seccion === 'productos') {
            if ($id !== null) {
                array_unshift($reglas['codigo'], 'sometimes');
            }
            $reglas += [
                'unidad' => ['required_without:id_unidad', 'nullable', 'string', 'max:30'],
                'id_unidad' => ['sometimes', 'nullable', 'integer', 'min:1'],
                'categoria' => ['nullable', 'string', 'max:100'],
                'id_categoria' => ['sometimes', 'nullable', 'integer', 'min:1'],
                'codigo_barras' => ['nullable', 'string', 'max:80'],
                'stock_minimo' => ['nullable', 'numeric', 'decimal:0,3', 'min:0', 'max:1000000'],
                'tipo_producto' => ['sometimes', 'required', Rule::in(array_keys(config('inventarios.tipos_producto')))],
                'iva_codigo' => ['sometimes', 'nullable', Rule::in(array_keys(FacturaVenta::IVA))],
                'marca' => ['nullable', 'string', 'max:100'],
                'id_marca' => ['sometimes', 'nullable', 'integer', 'min:1'],
                'modelo' => ['nullable', 'string', 'max:100'],
                'ficha_tecnica_url' => ['nullable', 'url:https', 'max:500'],
                'version_fotos' => ['required_with:orden_fotos,fotos_nuevas', 'string', 'size:64'],
                'orden_fotos' => ['required_with:version_fotos,fotos_nuevas', 'string', 'json', 'max:300'],
                'fotos_nuevas' => ['sometimes', 'array', 'max:'.GaleriaProducto::MAXIMO],
                'fotos_nuevas.*' => ['required', 'image', 'mimes:jpg,jpeg,png,webp', 'max:3072'],
            ];
            $reglas += config('inventarios.reglas_trazabilidad_producto');
            foreach (config('inventarios.valores_producto') as $campo => [, $maximo, $decimales]) {
                $reglas[$campo] = ['nullable', 'numeric', 'decimal:0,'.$decimales, 'min:0', 'max:'.$maximo];
            }
        }
        if ($seccion === 'categorias') {
            $reglas['id_plantilla_contable'] = ['sometimes', 'nullable', 'integer', 'min:1'];
        }
        if ($seccion === 'bodegas') {
            $reglas['es_principal'] = ['sometimes', 'boolean'];
        }
        if ($seccion === 'plantillas-contables' && ! $request->routeIs('api.*')) {
            $reglas['id_categorias'] = ['sometimes', 'array', 'list'];
            $reglas['id_categorias.*'] = ['nullable', 'integer', 'min:1', 'distinct'];
        }
        if (in_array($seccion, ['productos', 'plantillas-contables'], true)) {
            $reglas['cuentas'] = [$seccion === 'plantillas-contables' ? 'required' : 'sometimes',
                'array:'.implode(',', array_keys(config('inventarios.cuentas_producto')))];
            $reglas['cuentas.*'] = ['nullable', 'integer', 'min:1'];
        }
        $datos = $request->validate($reglas);
        if (array_key_exists('id_categorias', $datos)) {
            Gate::authorize('permiso', ['inventarios.categorias.index', 'actualizar']);
            $datos['id_categorias'] = array_values(array_filter($datos['id_categorias'], fn ($idCategoria) => $idCategoria !== null));
        }
        if (isset($datos['codigo'])) {
            $datos['codigo'] = Str::upper($datos['codigo']);
            if (Str::length($datos['codigo']) > 60) {
                throw ValidationException::withMessages(['codigo' => 'El código debe tener hasta 60 caracteres en mayúsculas.']);
            }
        }
        $datos['activo'] ??= true;
        if ($seccion === 'productos' && ($id === null || array_key_exists('stock_minimo', $datos))) {
            $datos['stock_minimo'] = Cantidad::unidades($datos['stock_minimo'] ?? 0, 3);
        }
        $galeria = array_intersect_key($datos, array_flip(['version_fotos', 'orden_fotos', 'fotos_nuevas']));
        $campos = array_diff_key($datos, $galeria);
        $guardar = fn () => $this->repositorio->guardarCatalogo($seccion, $id, $campos);
        if (isset($galeria['orden_fotos'])) {
            $orden = json_decode($galeria['orden_fotos'], true);
            if (! is_array($orden) || ! array_is_list($orden)
                || array_filter($orden, fn ($clave) => ! is_string($clave) || ! preg_match('/^[en]:[0-9]{1,19}$/D', $clave))) {
                throw ValidationException::withMessages(['orden_fotos' => 'El orden de las imágenes no es válido.']);
            }
            $registro = $this->galeria->guardar($guardar, $id, $galeria['version_fotos'], $orden, $galeria['fotos_nuevas'] ?? []);
        } else {
            $registro = $guardar();
        }

        return $this->respuesta($request, $seccion, $registro, $id ? 200 : 201, 'Registro guardado.');
    }

    private function filtros(Request $request, string $seccion): array
    {
        $reglas = [
            'q' => ['nullable', 'string', $seccion === 'productos' ? 'max:1024' : 'max:120'],
            'page' => ['nullable', 'integer', 'min:1', 'max:100000'],
            'per_page' => ['nullable', 'integer', 'between:1,100'],
        ];
        if (in_array($seccion, config('inventarios.catalogos', ['productos', 'bodegas']), true)) {
            $reglas['activo'] = ['nullable', 'boolean'];
        } else {
            $reglas['id_producto'] = $reglas['id_bodega'] = ['nullable', 'integer', 'min:1'];
        }
        if ($seccion === 'productos') {
            $reglas['vencimiento_hasta'] = ['nullable', 'date_format:Y-m-d', 'after_or_equal:1900-01-01'];
        }
        if (in_array($seccion, ['existencias', 'reportes'], true)) {
            $reglas['bajo_minimo'] = ['nullable', 'boolean'];
        }
        if (in_array($seccion, ['movimientos', 'transferencias', 'ajustes', 'kardex'], true)) {
            $reglas['desde'] = ['nullable', 'date_format:Y-m-d'];
            $reglas['hasta'] = ['nullable', 'date_format:Y-m-d'];
            if ($request->filled('desde')) {
                $reglas['hasta'][] = 'after_or_equal:desde';
            }
        }

        if ($seccion === 'transferencias') {
            $reglas['estado_guia'] = ['nullable', Rule::in(array_keys(GuiaRemisionElectronica::ESTADOS_LISTADO))];
        }

        return array_filter($request->validate($reglas), fn ($valor) => $valor !== null);
    }

    private function tipos(string $seccion): array
    {
        return array_filter(config('inventarios.tipos'), fn ($tipo) => str_starts_with($tipo, 'ajuste_') === ($seccion === 'ajustes'), ARRAY_FILTER_USE_KEY);
    }

    private function presentar(stdClass $registro): array
    {
        $datos = (array) $registro;
        unset($datos['huella']);
        if (array_key_exists('bodega_destino', $datos)) {
            $entrada = in_array($datos['tipo'], ['entrada', 'ajuste_entrada'], true);
            $datos['origen_movimiento'] = $entrada ? null : $datos['bodega'];
            $datos['destino_movimiento'] = $entrada ? $datos['bodega'] : $datos['bodega_destino'];
            if ($datos['tipo'] === 'transferencia' && isset($datos['lineas'])) {
                $datos['valor_trasladado'] = Cantidad::decimal(intdiv($datos['cantidad'] * $datos['costo_unitario'] + 50000, 100000), 2);
            }
        }
        if (isset($datos['cuentas'])) {
            $datos['cuentas'] = json_decode($datos['cuentas'], true, flags: JSON_THROW_ON_ERROR);
        }
        if (isset($datos['activo'])) {
            $datos['activo'] = (bool) $datos['activo'];
        }
        if (array_key_exists('es_principal', $datos)) {
            $datos['es_principal'] = (bool) $datos['es_principal'];
        }
        if (isset($datos['stock_minimo'], $datos['cantidad'])) {
            $datos['bajo_minimo'] = $datos['cantidad'] <= $datos['stock_minimo'];
            $datos['valor_existencia'] = Cantidad::decimal($datos['cantidad'] * $datos['costo_promedio'], 7);
        }
        foreach (['cantidad' => 3, 'cantidad_sucursal' => 3, 'stock_minimo' => 3, 'variacion' => 3, 'saldo_anterior' => 3, 'saldo' => 3, 'costo_unitario' => 4, 'costo_promedio' => 4] as $campo => $escala) {
            if (isset($datos[$campo])) {
                $datos[$campo] = Cantidad::decimal((int) $datos[$campo], $escala);
            }
        }
        if (isset($datos['lineas'])) {
            $datos['lineas'] = $datos['lineas']->map($this->presentar(...));
        }

        return $datos;
    }

    private function respuesta(Request $request, string $seccion, stdClass $registro, int $estado, string $mensaje)
    {
        if ($request->routeIs('api.*')) {
            $cabeceras = $estado === 201 ? ['Location' => route('api.v1.inventarios.'.$seccion.'.show', $registro->id)] : [];

            $datos = $this->presentar($registro);
            if ($seccion === 'productos') {
                $datos += $this->repositorio->cuentasProducto($registro);
            }

            return response()->json(['data' => $datos], $estado, $cabeceras);
        }
        if ($request->expectsJson()) {
            $respuesta = ['message' => $mensaje];
            if ($seccion === 'productos' && $estado === 201) {
                $respuesta['data'] = ['id' => $registro->id, 'codigo' => $registro->codigo, 'nombre' => $registro->nombre,
                    'tipo_producto' => $registro->tipo_producto];
            }

            return response()->json($respuesta, $estado);
        }

        return redirect()->route('inventarios.'.$seccion.'.index')->with('status', $mensaje);
    }

    private function celdaCsv(string $valor): string
    {
        return preg_match('/^[\x00-\x20]*[=+@\-]|^[\t\r\n]/', $valor) ? "'".$valor : $valor;
    }
}
