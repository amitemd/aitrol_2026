<?php

namespace Aitrol\Comercial\Infrastructure\Http;

use Aitrol\Clientes\Application\DTOs\DatosCliente;
use Aitrol\Clientes\Application\UseCases\ClientesService;
use Aitrol\Clientes\Domain\ValueObjects\IdentificacionFiscal;
use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use Aitrol\Clientes\Infrastructure\Http\ClienteResource;
use Aitrol\Clientes\Infrastructure\Http\GuardarClienteRequest;
use Aitrol\Comercial\Application\CotejoRecepcionesCompra;
use Aitrol\Comercial\Application\DocumentosComerciales;
use Aitrol\Comercial\Application\FirmaLocalFactura;
use Aitrol\Contabilidad\Infrastructure\ContabilizacionOperativa;
use Aitrol\Inventarios\Application\RepositorioInventario;
use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use Aitrol\Proveedores\Infrastructure\Http\ProveedorResource;
use Aitrol\Proveedores\Infrastructure\Persistence\CarteraProveedores;
use Aitrol\Proveedores\Infrastructure\Persistence\EloquentProveedorRepository;
use Aitrol\Proveedores\Infrastructure\Persistence\ProveedorModel;
use App\Models\Persona;
use App\Services\AutorizacionSri;
use App\Services\CatalogoRetenciones;
use App\Services\CobroFacturaVenta;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use App\Services\FacturaVenta;
use App\Services\FirmaSri;
use App\Services\PdfFacturaAutorizada;
use App\Services\RetencionElectronica;
use App\Services\XmlCompra;
use Carbon\CarbonImmutable;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use InvalidArgumentException;
use stdClass;
use Symfony\Component\HttpFoundation\StreamedResponse;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Throwable;

final readonly class ComercialController
{
    public const SECCIONES_ARCHIVO = [
        'facturas' => 'documentos',
        'notas-de-credito' => 'notas-credito',
        'notas-de-debito' => 'notas-debito',
        'retenciones' => 'retenciones',
    ];

    public function __construct(private DocumentosComerciales $documentos) {}

    public function index(Request $request, CobroFacturaVenta $cobros, CarteraProveedores $proveedores)
    {
        [$modulo, $seccion] = $this->seccion($request);
        $filtros = $this->filtros($request, conPaginacion: $seccion !== 'reportes');
        if ($seccion === 'reportes') {
            $reporte = $this->reporte($modulo, $filtros);

            return $request->routeIs('api.*') ? response()->json(['data' => $reporte])
                : view('comercial::index', compact('modulo', 'seccion', 'filtros', 'reporte'));
        }

        $api = $request->routeIs('api.*');
        $listaCompras = $modulo === 'compras' && $seccion === 'documentos';
        $registros = $this->documentos->listar($modulo, $seccion, $filtros, incluirSri: ! $api);
        $cartera = ! $api && $modulo === 'ventas' && $seccion === 'documentos' ? $cobros->resumenes($registros->getCollection()) : collect();
        $pagosCompra = ! $api && $listaCompras && Gate::allows('permiso', ['proveedores.reportes.cuentas-por-pagar', 'leer'])
            ? $proveedores->resumenes($registros->getCollection()) : null;
        $registros->through($api ? $this->decimales(...) : fn (stdClass $registro): array => $this->detalleDocumento($registro, datosRespaldo: $listaCompras));

        return $api ? response()->json($registros)
            : view('comercial::index', compact('modulo', 'seccion', 'filtros', 'registros', 'cartera', 'pagosCompra'));
    }

    public function exportar(Request $request)
    {
        $modulo = $request->route('modulo');
        $reporte = $this->reporte($modulo, $this->filtros($request));

        return response()->streamDownload(function () use ($modulo, $reporte): void {
            $archivo = fopen('php://output', 'w');
            fwrite($archivo, "\xEF\xBB\xBF");
            fputcsv($archivo, ['Tipo', 'Estado', 'Cantidad', 'Subtotal', 'Impuesto', 'Total'], ';', '"', '');
            foreach ($reporte['filas'] as $fila) {
                fputcsv($archivo, [
                    config('comercial.'.$modulo.'.secciones.'.$fila['tipo'].'.0'),
                    $fila['anulado'] ? 'Anulado' : 'Vigente',
                    $fila['cantidad'], $fila['subtotal'], $fila['impuesto'], $fila['total'],
                ], ';', '"', '');
            }
            fputcsv($archivo, []);
            foreach (['neto' => 'Importe neto', 'retenciones' => 'Retenciones vigentes', 'neto_menos_retenciones' => 'Neto menos retenciones'] as $campo => $etiqueta) {
                fputcsv($archivo, [$etiqueta, '', '', '', '', $reporte[$campo]], ';', '"', '');
            }
            fclose($archivo);
        }, 'reporte-'.$modulo.'.csv', ['Content-Type' => 'text/csv; charset=UTF-8']);
    }

    public function crear(Request $request, ContextoOperativo $contexto, FacturaVenta $facturas, EmpresaActiva $empresa, RepositorioInventario $inventario)
    {
        [$modulo, $seccion] = $this->seccion($request);

        $periodo = $contexto->periodo();
        $fecha = $periodo === $contexto->anioActual() ? now('America/Guayaquil')->toDateString() : $periodo.'-01-01';

        if ($modulo === 'ventas' && $seccion === 'documentos') {
            $borrador = $request->filled('borrador')
                ? ($facturas->pendientes()->where('p.id', $request->integer('borrador'))->first(['p.id', 'p.fecha', 'r.datos']) ?? abort(404))
                : null;
            $datos = $borrador ? json_decode($borrador->datos, true, flags: JSON_THROW_ON_ERROR) : [];
            $fecha = $borrador && (int) substr($borrador->fecha, 0, 4) === $periodo ? $borrador->fecha : $fecha;
            $cliente = $facturas->cliente((int) $request->old('id_tercero', $datos['id_tercero'] ?? 0));
            $lineas = array_values((array) $request->old('lineas', $datos['lineas'] ?? [[]]));
            $productos = DB::table('inv_productos')->where('id_empresa', $empresa->id())->where('activo', true)
                ->whereIn('id', array_filter(array_column($lineas, 'id_producto')))->get(['id', 'nombre', 'tipo_producto', 'iva_codigo'])->keyBy('id');
            $bodegas = DB::table('inv_bodegas')->where('id_empresa', $empresa->id())->where('id_sucursal', $contexto->sucursal()->id)
                ->where('activo', true)->orderBy('nombre')->pluck('nombre', 'id');

            return view('comercial::factura', compact('periodo', 'fecha', 'borrador', 'datos', 'cliente', 'lineas', 'productos', 'bodegas'));
        }

        if ($modulo === 'compras' && $seccion === 'documentos') {
            $bodegaPrincipal = $inventario->bodegaPrincipal();
            $token = $request->old('importacion_compra', $request->query('importacion'));
            $importacion = $this->importacionCompra($request, $token);
            $proveedor = DB::table('erp_proveedores as proveedor')->join('personas as persona', 'persona.id', '=', 'proveedor.id_persona')
                ->where('proveedor.id_empresa', $empresa->id())->where('proveedor.activo', true)
                ->whereNull('proveedor.deleted_at')->when($importacion !== null,
                    fn ($q) => $q->where('proveedor.identificacion', $importacion['ruc_emisor'])->where('proveedor.tipo_identificacion', 'ruc'),
                    fn ($q) => $q->where('proveedor.id', (int) $request->old('id_tercero')))
                ->select('proveedor.id', 'proveedor.identificacion', 'proveedor.nombre')
                ->selectRaw('COALESCE(persona.direccion, proveedor.direccion) as direccion, COALESCE(persona.email, proveedor.email) as email, COALESCE(persona.telefono, proveedor.telefono) as telefono, persona.celular')
                ->first();
            $lineas = array_map(fn ($linea): array => is_array($linea) ? array_filter($linea, 'is_scalar') : [],
                array_values((array) $request->old('lineas', $importacion['lineas'] ?? []))) ?: [[]];
            if ($importacion !== null) {
                foreach ($importacion['lineas'] as $indice => $linea) {
                    $lineas[$indice] = $linea + ['id_producto' => $lineas[$indice]['id_producto'] ?? null];
                }
                $lineas = array_slice($lineas, 0, count($importacion['lineas']));
            }
            $productos = DB::table('inv_productos')->where('id_empresa', $empresa->id())->where('activo', true)
                ->whereIn('id', array_filter(array_column($lineas, 'id_producto'), 'is_scalar'))->get(['id', 'codigo', 'nombre', 'tipo_producto', 'iva_codigo'])->keyBy('id');

            $puedeCrearProducto = $importacion !== null && Gate::allows('permiso', ['inventarios.productos.index', 'escribir']);
            $unidadesProducto = $categoriasProducto = collect();
            if ($puedeCrearProducto) {
                $unidadesProducto = DB::table('inv_unidades')->where('id_empresa', $empresa->id())->where('activo', true)
                    ->orderBy('nombre')->get(['id', 'codigo', 'nombre']);
                $categoriasProducto = DB::table('inv_categorias')->where('id_empresa', $empresa->id())->where('activo', true)
                    ->orderBy('nombre')->pluck('nombre', 'id');
            }

            return view('comercial::compra', compact('periodo', 'fecha', 'bodegaPrincipal', 'proveedor', 'lineas', 'productos', 'importacion', 'token',
                'puedeCrearProducto', 'unidadesProducto', 'categoriasProducto'));
        }

        $idOrigen = $request->validate(['origen' => ['nullable', 'integer', 'min:1']])['origen'] ?? null;
        $origen = $idOrigen && in_array($seccion, DocumentosComerciales::VINCULADOS, true)
            ? $this->documentos->consultar($modulo, 'documentos', (int) $idOrigen) : null;
        $creditoTotal = $origen !== null && $modulo === 'ventas' && $seccion === 'notas-credito' && $request->boolean('total');
        if ($creditoTotal) {
            Gate::authorize('permiso', ['ventas.documentos.index', 'actualizar']);
        }
        abort_if($origen?->anulado_at !== null, 409, 'La factura de origen ya está anulada.');

        return view('comercial::formulario', compact('modulo', 'seccion', 'periodo', 'fecha', 'origen', 'creditoTotal'));
    }

    public function formularioRetencionRecibida(Request $request): View
    {
        $datos = $request->validate(['origen' => ['nullable', 'integer', 'min:1']]);
        $origen = isset($datos['origen']) ? $this->documentos->consultar('ventas', 'documentos', (int) $datos['origen']) : null;
        abort_if($origen?->anulado_at !== null, 409, 'La factura de origen ya está anulada.');

        return view('comercial::retencion-recibida', compact('origen'));
    }

    public function catalogoRetenciones(Request $request, CatalogoRetenciones $catalogo): JsonResponse
    {
        $filtros = $request->validate([
            'tipo' => ['required', 'in:renta,iva,otra'], 'fecha' => ['required', 'date_format:Y-m-d'],
            'q' => ['nullable', 'string', 'max:80'], 'page' => ['nullable', 'integer', 'min:1'],
        ]);
        $termino = trim($filtros['q'] ?? '');
        $registros = $catalogo->vigentes($filtros['tipo'], $filtros['fecha'])
            ->when($termino !== '', fn ($consulta) => $consulta
                ->where(fn ($q) => $q->whereLike('codigo', $termino.'%')->orWhereLike('descripcion', '%'.$termino.'%')))
            ->orderBy('codigo')->simplePaginate(15);

        return response()->json([
            'results' => $registros->getCollection()->map(function (stdClass $fila): array {
                $tasa = $fila->porcentaje === null ? null : (string) (float) $fila->porcentaje;

                return [
                    'id' => $fila->codigo,
                    'descripcion' => $fila->descripcion,
                    'text' => $fila->codigo.' · '.$fila->descripcion.' · '.($tasa === null ? 'Tarifa variable' : $tasa.' %'),
                    'porcentaje' => $tasa,
                ];
            }),
            'pagination' => ['more' => $registros->hasMorePages()],
        ]);
    }

    public function importarRetencion(Request $request, AutorizacionSri $sri, RetencionElectronica $retenciones): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'id_documento_origen' => ['nullable', 'integer', 'min:1'],
            'clave_acceso' => ['nullable', 'required_without:xml_retencion', 'prohibits:xml_retencion', 'regex:/\A[0-9]{8}07[0-9]{39}\z/'],
            'xml_retencion' => ['nullable', 'required_without:clave_acceso', 'file', 'extensions:xml', 'max:1900'],
        ], ['clave_acceso.regex' => 'Ingresa los 49 dígitos de la clave de una retención.']);
        $clave = $datos['clave_acceso'] ?? null;
        if ($clave !== null) {
            $resultado = $sri->buscar($clave);
            if ($resultado['estado'] !== 'AUTORIZADO' || empty($resultado['xml'])) {
                throw ValidationException::withMessages(['clave_acceso' => $resultado['mensajes'] ?: ['El SRI aún no devuelve una retención autorizada.']]);
            }
            $contenido = $resultado['xml'];
        } else {
            $contenido = $datos['xml_retencion']->get();
        }
        $retenciones->importar($contenido, isset($datos['id_documento_origen']) ? (int) $datos['id_documento_origen'] : null, $clave);

        return $request->expectsJson() ? response()->json(['message' => 'Retención recibida y vinculada a la venta.'])
            : to_route('ventas.retenciones.index')->with('status', 'Retención recibida y vinculada a la venta.');
    }

    public function descargarRetencion(Request $request, int $registro, AutorizacionSri $sri): StreamedResponse
    {
        $retencion = $this->documentos->consultar($request->route('modulo'), 'retenciones', $registro);
        $fiscal = json_decode($retencion->datos_factura ?? '{}', true, flags: JSON_THROW_ON_ERROR);
        $xml = $sri->autorizado($registro)?->xml_autorizado ?? $fiscal['xml_firmado'] ?? $fiscal['xml_retencion'] ?? abort(404);

        return response()->streamDownload(fn () => print ($xml), 'retencion-'.$retencion->numero.'.xml', ['Content-Type' => 'application/xml']);
    }

    public function emitirRetencion(Request $request, int $registro, RetencionElectronica $retenciones, FirmaSri $firma, AutorizacionSri $sri): JsonResponse|RedirectResponse
    {
        $mensaje = $retenciones->emitir($registro, $firma, $sri);

        return $request->expectsJson() ? response()->json(['message' => $mensaje])
            : to_route('compras.retenciones.show', $registro)->with('status', $mensaje);
    }

    public function importarCompra(Request $request, EmpresaActiva $empresa, AutorizacionSri $sri, XmlCompra $lector, EloquentProveedorRepository $proveedores): RedirectResponse
    {
        $datos = $request->validate([
            'xml_compra' => ['required_without:clave_compra', 'prohibits:clave_compra', 'nullable', 'file', 'max:1024'],
            'clave_compra' => ['required_without:xml_compra', 'nullable', 'string', 'regex:/\A[0-9]{49}\z/'],
        ]);
        $desdeSri = isset($datos['clave_compra']);
        if ($desdeSri) {
            $clave = $datos['clave_compra'];
            $numero = substr($clave, 24, 3).'-'.substr($clave, 27, 3).'-'.substr($clave, 30, 9);
            if (substr($clave, 8, 2) === '01' && $this->documentos->compraRegistrada(substr($clave, 10, 13), $numero)) {
                return $this->compraDuplicada($numero);
            }
            $resultado = $sri->buscar($clave);
            if ($resultado['estado'] !== 'AUTORIZADO' || empty($resultado['xml'])) {
                throw ValidationException::withMessages([
                    'clave_compra' => 'No se obtuvo un XML autorizado del SRI. '.implode(' ', array_slice(
                        $resultado['mensajes'] ?: [AutorizacionSri::ESTADOS[$resultado['estado']].'.'], 0, 2,
                    )),
                ]);
            }
            $xml = $resultado['xml'];
        } else {
            $xml = $datos['xml_compra']->get();
        }
        $ruc = DB::table('erp_empresas')->where('id', $empresa->id())->value('ruc');
        $importacion = $lector->leer($xml, (string) $ruc);
        if ($this->documentos->compraRegistrada($importacion['ruc_emisor'], $importacion['numero'])) {
            return $this->compraDuplicada($importacion['numero']);
        }
        $proveedores->registrarDesdeFactura($importacion['ruc_emisor'], $importacion['proveedor'], $importacion['direccion_proveedor']);
        $importacion['fiscal']['fuente_compra'] = $desdeSri ? 'sri' : 'archivo';
        $token = (string) Str::uuid();
        $request->session()->put('xml_compra', [
            'token' => $token, 'empresa' => $empresa->id(), 'usuario' => $request->user()->id, 'vence' => now()->addMinutes(30)->timestamp,
            'datos' => $importacion,
        ]);

        return to_route('compras.documentos.create', ['importacion' => $token]);
    }

    private function compraDuplicada(string $numero): RedirectResponse
    {
        return to_route('compras.documentos.create')->withErrors([
            'compra_duplicada' => 'El comprobante '.$numero.' ya está registrado como compra de este proveedor.',
        ]);
    }

    public function descargarXmlCompra(int $registro): StreamedResponse
    {
        abort_unless(Gate::allows('permiso', ['compras.documentos.index', 'leer'])
            || Gate::allows('permiso', ['proveedores.documentos.facturas', 'leer']), 403);
        $compra = $this->documentos->consultar('compras', 'documentos', $registro);
        $fiscal = json_decode($compra->datos_factura ?? '{}', true, flags: JSON_THROW_ON_ERROR);
        $xml = $fiscal['xml_recibido'] ?? abort(404, 'Esta compra no tiene un XML adjunto.');

        return response()->streamDownload(fn () => print ($xml), 'compra-'.$compra->id.'.xml', ['Content-Type' => 'application/xml']);
    }

    public function formularioRespaldoCompra(int $registro): View
    {
        $compra = $this->documentos->consultar('compras', 'documentos', $registro);
        $documento = $this->detalleDocumento($compra, datosRespaldo: true);
        abort_if($documento['tiene_respaldo'], 409, 'Esta compra ya tiene un archivo de respaldo.');

        return view('comercial::respaldo-compra', compact('documento'));
    }

    public function guardarRespaldoCompra(Request $request, int $registro, EmpresaActiva $empresa): JsonResponse|RedirectResponse
    {
        $this->documentos->consultar('compras', 'documentos', $registro);
        $archivo = $request->validate([
            'archivo' => ['required', 'file', 'mimetypes:application/pdf,image/jpeg,image/png,image/webp', 'max:10240'],
        ], [
            'archivo.mimetypes' => 'Elige un archivo PDF, JPG, PNG o WebP.',
            'archivo.max' => 'El archivo puede pesar hasta 10 MB.',
        ])['archivo'];
        $ruta = $archivo->store('compras/respaldo/'.$empresa->id(), 'local');
        abort_if($ruta === false, 500, 'No se pudo guardar el archivo de respaldo.');
        try {
            $this->documentos->adjuntarRespaldoCompra($registro, [
                'ruta' => $ruta, 'mime' => $archivo->getMimeType(),
            ]);
        } catch (Throwable $error) {
            Storage::disk('local')->delete($ruta);
            throw $error;
        }

        $mensaje = 'Archivo de respaldo guardado.';

        return $request->expectsJson() ? response()->json(['message' => $mensaje])
            : to_route('compras.documentos.index')->with('status', $mensaje);
    }

    public function archivoRespaldoCompra(Request $request, int $registro): StreamedResponse
    {
        $compra = $this->documentos->consultar('compras', 'documentos', $registro);
        $datos = json_decode($compra->datos_factura ?? '{}', true, flags: JSON_THROW_ON_ERROR);
        $respaldo = $datos['respaldo_compra'] ?? abort(404);
        $disco = Storage::disk('local');
        abort_unless($disco->exists($respaldo['ruta']), 404, 'El archivo de respaldo no está disponible.');
        $nombre = 'compra-'.$registro.'.'.pathinfo($respaldo['ruta'], PATHINFO_EXTENSION);

        return $disco->response($respaldo['ruta'], $nombre, ['Content-Type' => $respaldo['mime']], $request->boolean('descargar') ? 'attachment' : 'inline');
    }

    private function importacionCompra(Request $request, mixed $token): ?array
    {
        $guardada = $request->session()->get('xml_compra');
        if (! is_string($token) || $guardada === null || $guardada['token'] !== $token
            || $guardada['empresa'] !== (int) $request->user()->id_empresa || $guardada['usuario'] !== $request->user()->id
            || $guardada['vence'] < now()->timestamp) {
            return null;
        }

        return $guardada['datos'];
    }

    public function show(Request $request, ContextoOperativo $contexto, CobroFacturaVenta $cobros, CotejoRecepcionesCompra $cotejos, CarteraProveedores $proveedores)
    {
        [$modulo, $seccion] = $this->seccion($request);
        $registro = $this->documentos->consultar($modulo, $seccion, (int) $request->route('registro'));
        if ($request->routeIs('api.*')) {
            $detalle = $this->detalleDocumento($registro);
            if ($modulo === 'compras' && $seccion === 'documentos' && ($cotejo = $cotejos->detalleFactura($registro)) !== null) {
                $detalle['cotejo'] = $cotejo;
            }

            return response()->json(['data' => $detalle]);
        }
        $visorFactura = $seccion === 'documentos';
        $documento = $this->detalleDocumento($registro, $visorFactura, $visorFactura && $modulo === 'compras');
        $datosVisor = $visorFactura ? $this->datosVisorFacturas($modulo, $contexto->sucursal(), collect([$registro])) : [];
        if ($visorFactura && $modulo === 'ventas' && ! empty($documento['clave_acceso'])) {
            $documento['estado_sri'] = DB::table('com_sri_consultas')->where('id_empresa', $registro->id_empresa)
                ->where('id_documento', $registro->id)->latest('id')->value('estado');
        }
        if ($visorFactura && $modulo === 'ventas') {
            $documento['cartera'] = $cobros->resumenes(collect([$registro]))->get($registro->id);
        }
        if ($visorFactura && $modulo === 'compras' && Gate::allows('permiso', ['proveedores.reportes.cuentas-por-pagar', 'leer'])) {
            $documento['pago_compra'] = $proveedores->resumenes(collect([$registro]))->get($registro->id);
        }
        $verRespaldo = $visorFactura && $modulo === 'compras' && $request->boolean('respaldo');
        abort_if($verRespaldo && ! $documento['tiene_respaldo'], 404, 'Esta compra todavía no tiene un PDF o una imagen de respaldo.');

        $oportunidadCrm = null;
        if ($modulo === 'ventas' && $seccion === 'cotizaciones' && Gate::allows('permiso', ['clientes.crm', 'leer'])) {
            $oportunidadCrm = DB::table('crm_cotizaciones as c')->join('crm_oportunidades as o', fn ($q) => $q->on('o.id_empresa', '=', 'c.id_empresa')->on('o.id_sucursal', '=', 'c.id_sucursal')->on('o.id', '=', 'c.id_oportunidad'))
                ->where('c.id_empresa', $registro->id_empresa)->where('c.id_sucursal', $contexto->sucursal()->id)->where('c.id_documento', $registro->id)
                ->first(['o.id', 'o.titulo', 'c.valida_hasta', 'c.revision']);
        }
        $acuerdoCompra = null;
        $reposicion = null;
        if ($modulo === 'compras' && $seccion === 'ordenes-compra') {
            $acuerdoCompra = DB::table('com_ordenes_acuerdo_compra as v')->join('com_acuerdos_compra as a', fn ($q) => $q->on('a.id_empresa', '=', 'v.id_empresa')->on('a.id_sucursal', '=', 'v.id_sucursal')->on('a.id', '=', 'v.id_acuerdo'))
                ->where('v.id_empresa', $registro->id_empresa)->where('v.id_sucursal', $contexto->sucursal()->id)->where('v.id_orden', $registro->id)->first(['a.id', 'a.numero']);
            if (Gate::allows('permiso', ['inventarios.reportes.index', 'leer']) && Gate::allows('permiso', ['compras.reportes.index', 'leer'])) {
                $reposicion = DB::table('inv_ordenes_reposicion as o')->join('inv_reglas_reposicion as r', fn ($q) => $q->on('r.id_empresa', '=', 'o.id_empresa')->on('r.id_sucursal', '=', 'o.id_sucursal')->on('r.id', '=', 'o.id_regla'))
                    ->join('inv_productos as p', fn ($q) => $q->on('p.id_empresa', '=', 'r.id_empresa')->on('p.id', '=', 'r.id_producto'))
                    ->where('o.id_empresa', $registro->id_empresa)->where('o.id_sucursal', $contexto->sucursal()->id)->where('o.id_orden', $registro->id)->first(['p.codigo', 'p.nombre', 'o.dias_historial', 'o.cantidad_sugerida']);
            }
        }

        return view('comercial::detalle', compact('modulo', 'seccion', 'documento', 'visorFactura', 'verRespaldo', 'oportunidadCrm', 'acuerdoCompra', 'reposicion') + $datosVisor);
    }

    public function formularioCobro(int $registro, CobroFacturaVenta $cobros): View
    {
        $factura = $this->documentos->facturaParaCobro($registro);
        abort_if($factura->anulado_at !== null, 409, 'La factura está anulada.');
        $saldo = $cobros->saldo($factura);

        return view('comercial::cobro-factura', compact('factura', 'saldo'));
    }

    public function registrarCobro(Request $request, int $registro, CobroFacturaVenta $cobros): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'id_cuenta' => ['required', 'integer', 'min:1'],
            'fecha' => ['required', 'date_format:Y-m-d', 'before_or_equal:'.now('America/Guayaquil')->toDateString()],
            'importe' => ['required', 'numeric', 'decimal:0,2', 'min:0.01', 'max:100000000'],
            'referencia' => ['required', 'string', 'max:120'], 'clave_operacion' => ['required', 'uuid'],
        ]);
        $cobros->registrar($registro, $datos);
        $mensaje = 'Cobro registrado en Caja y bancos.';

        return ($request->routeIs('api.*') || $request->expectsJson()) ? response()->json(['message' => $mensaje])
            : to_route('ventas.documentos.index')->with('status', $mensaje);
    }

    public function archivo(Request $request, ContextoOperativo $contexto): View|RedirectResponse
    {
        $sucursal = $contexto->resolverSucursalWeb();
        if ($sucursal === null) {
            return to_route('configuracion.contexto.index');
        }
        [$modulo, $seccion] = $this->seccion($request);
        $ruta = $request->route()->getName();
        [$directorio] = explode('.', $ruta);
        $titulo = config($directorio.'.secciones')[$ruta];
        $tipoDocumento = match ($seccion) {
            'documentos' => $modulo === 'ventas' ? 'Factura' : 'Factura de compra',
            'notas-credito' => 'Nota de crédito',
            'notas-debito' => 'Nota de débito',
            'retenciones' => 'Retención',
        };
        $filtros = $this->filtros($request, conPaginacion: true);
        $documentos = $this->documentos->listarConDetalle($modulo, $seccion, $filtros);
        $visorFactura = $seccion === 'documentos';
        $datosVisor = $visorFactura ? $this->datosVisorFacturas($modulo, $sucursal, $documentos->getCollection()) : [];
        $documentos->through(fn (stdClass $registro): array => $this->detalleDocumento($registro, $visorFactura, $visorFactura && $modulo === 'compras'));

        return view('comercial::archivo-documentos', compact(
            'documentos', 'modulo', 'directorio', 'ruta', 'titulo', 'tipoDocumento', 'filtros', 'visorFactura',
        ) + $datosVisor);
    }

    private function datosVisorFacturas(string $modulo, stdClass $sucursal, Collection $registros): array
    {
        $empresaFactura = null;
        $logoFactura = null;
        $codigosProductos = collect();
        $proveedoresFactura = collect();
        if ($registros->isNotEmpty()) {
            $empresaId = $sucursal->id_empresa;
            $empresaFactura = DB::table('erp_empresas as empresa')
                ->leftJoin('erp_identidad_empresas as identidad', 'identidad.id_empresa', '=', 'empresa.id')
                ->where('empresa.id', $empresaId)
                ->first(['empresa.razon_social', 'empresa.ruc', 'empresa.direccion', 'empresa.telefono', 'identidad.logo_mime', 'identidad.logo']);
            if ($modulo === 'ventas' && $empresaFactura?->logo && in_array($empresaFactura->logo_mime, ['image/jpeg', 'image/png', 'image/webp'], true)) {
                $logoFactura = 'data:'.$empresaFactura->logo_mime.';base64,'.$empresaFactura->logo;
            }
            $idsProductos = $registros->flatMap(fn (stdClass $factura) => $factura->lineas->pluck('id_producto'))
                ->filter()->unique();
            if ($idsProductos->isNotEmpty()) {
                $codigosProductos = DB::table('inv_productos')->where('id_empresa', $empresaId)
                    ->whereIn('id', $idsProductos)->pluck('codigo', 'id');
            }
            if ($modulo === 'compras') {
                $proveedoresFactura = DB::table('erp_proveedores')->where('id_empresa', $empresaId)
                    ->whereIn('id', $registros->pluck('emisor')->filter()->unique())
                    ->get(['id', 'identificacion', 'nombre', 'direccion', 'telefono'])->keyBy('id');
            }
        }

        return compact('empresaFactura', 'sucursal', 'logoFactura', 'codigosProductos', 'proveedoresFactura');
    }

    private function detalleDocumento(stdClass $registro, bool $visorFactura = false, bool $datosRespaldo = false): array
    {
        $fiscal = json_decode($registro->datos_factura ?? '{}', true, flags: JSON_THROW_ON_ERROR);

        $campos = [
            'clave_acceso' => true, 'ambiente' => true, 'forma_pago' => true, 'plazo_dias' => true, 'informacion_adicional' => true,
            'pagos' => true, 'fuente_compra' => true, 'estado_retencion' => true, 'recibida_sri' => true,
        ];
        if ($visorFactura) {
            $campos += ['emisor' => true, 'cliente' => true];
        }

        $documento = $this->decimales($registro) + array_intersect_key($fiscal, $campos);
        if ($datosRespaldo) {
            if (preg_match('/\A[0-9]{49}\z/', $registro->numero) === 1) {
                $documento['clave_acceso'] ??= $registro->numero;
                $documento['numero'] = XmlCompra::numeroDesdeClave($registro->numero) ?? 'Serie sin registrar';
            }
            $documento['tiene_xml'] = ! empty($fiscal['xml_recibido']);
            $documento['tiene_respaldo'] = ! empty($fiscal['respaldo_compra']);
            $documento['mime_respaldo'] = $fiscal['respaldo_compra']['mime'] ?? null;
            if ($visorFactura) {
                $documento['id_proveedor'] = $registro->emisor;
                if ($documento['tiene_xml']) {
                    $xml = AutorizacionSri::leerXml($fiscal['xml_recibido']);
                    if ($xml?->getName() === 'autorizacion') {
                        $xml = AutorizacionSri::leerXml((string) $xml->comprobante);
                    }
                    if ($xml?->getName() === 'factura') {
                        $emisor = $xml->infoTributaria;
                        $documento['emisor'] = [
                            'razon_social' => (string) $emisor->razonSocial,
                            'ruc' => (string) $emisor->ruc,
                            'direccion' => (string) $emisor->dirMatriz,
                            'sucursal' => (string) $xml->infoFactura->dirEstablecimiento,
                        ];
                        foreach ($xml->infoAdicional->campoAdicional ?? [] as $campo) {
                            $documento['informacion_adicional'][] = [
                                'nombre' => (string) $campo['nombre'], 'valor' => (string) $campo,
                            ];
                        }
                    }
                }
            }
        }

        return $documento;
    }

    public function logSri(int $registro, AutorizacionSri $sri, FirmaLocalFactura $firmas): View
    {
        $factura = $this->facturaSri($registro);
        $identidad = $sri->identidad($factura->datos_factura) ?? abort(404);
        $consultas = $sri->consultas($registro)->latest('id')->paginate(20, ['estado', 'mensajes', 'created_at']);
        $estado = $consultas->currentPage() === 1 ? $consultas->first()?->estado : $sri->consultas($registro)->latest('id')->value('estado');

        $firmaLocal = Gate::allows('permiso', ['ventas.documentos.index', 'leer']) ? $firmas->estado($registro) : null;

        return view('comercial::log-sri', compact('factura', 'identidad', 'consultas', 'estado', 'firmaLocal'));
    }

    public function consultarSri(int $registro, AutorizacionSri $sri): RedirectResponse
    {
        $factura = $this->facturaSri($registro);
        $identidad = $sri->identidad($factura->datos_factura) ?? abort(404);
        $estado = $sri->consultar($registro, $identidad['clave']);

        return to_route('ventas.documentos.sri.log', $registro)->with('status', AutorizacionSri::ESTADOS[$estado]);
    }

    public function descargarSri(int $registro, string $formato, AutorizacionSri $sri, PdfFacturaAutorizada $pdf): StreamedResponse
    {
        $factura = $this->facturaSri($registro);
        $identidad = $sri->identidad($factura->datos_factura) ?? abort(404);
        $autorizacion = $sri->autorizado($registro) ?? abort(404, 'El comprobante aún no tiene autorización confirmada.');
        $contenido = $formato === 'pdf' ? $pdf->generar($autorizacion->xml_autorizado) : $autorizacion->xml_autorizado;

        return response()->streamDownload(fn () => print ($contenido), 'factura-'.$identidad['clave'].'.'.$formato, [
            'Content-Type' => $formato === 'pdf' ? 'application/pdf' : 'application/xml',
        ]);
    }

    private function facturaSri(int $id): stdClass
    {
        abort_unless(Gate::allows('permiso', ['ventas.documentos.index', 'leer'])
            || Gate::allows('permiso', ['clientes.documentos.facturas', 'leer']), 403);

        return $this->documentos->consultar('ventas', 'documentos', $id);
    }

    public function contactoFactura(int $cliente, FacturaVenta $facturas): JsonResponse
    {
        $registro = $facturas->cliente($cliente) ?? abort(404);

        return response()->json([
            'direccion' => $registro->direccion, 'telefono' => $registro->telefono, 'email' => $registro->email,
        ])->header('Cache-Control', 'no-store');
    }

    public function actualizarContactoFactura(Request $request, int $cliente, FacturaVenta $facturas): JsonResponse
    {
        $contacto = $request->validate([
            'direccion' => ['present', 'nullable', 'string', 'max:255'],
            'telefono' => ['present', 'nullable', 'string', 'max:30'],
            'email' => ['present', 'nullable', 'string', 'email:filter', 'max:254'],
        ], ['email.email' => 'Escribe un correo electrónico válido.']);
        $facturas->actualizarContacto($cliente, $contacto);

        return response()->json(['message' => 'Datos de contacto actualizados.']);
    }

    public function recurrentes(FacturaVenta $facturas): View
    {
        $pendientes = $facturas->pendientes()->orderBy('p.fecha')
            ->paginate(20, ['p.id', 'p.fecha', 'r.frecuencia'], 'borradores');
        $recurrencias = $facturas->recurrencias()
            ->join('com_documentos as origen', 'origen.id', '=', 'com_recurrencias.id_documento')
            ->orderByDesc('com_recurrencias.activa')->orderBy('com_recurrencias.proxima_fecha')
            ->paginate(20, ['com_recurrencias.*', 'origen.numero'], 'series');

        return view('comercial::recurrentes', compact('pendientes', 'recurrencias'));
    }

    public function estadoRecurrencia(Request $request, FacturaVenta $facturas, int $recurrencia): RedirectResponse
    {
        $request->validate(['activa' => ['required', 'boolean']]);
        $serie = $facturas->recurrencias()->where('id', $recurrencia);
        abort_unless((clone $serie)->exists(), 404);
        $serie->update(['activa' => $request->boolean('activa'), 'updated_at' => now()]);

        return to_route('ventas.facturas-recurrentes.index')->with('status', 'Recurrencia actualizada.');
    }

    public function opciones(Request $request)
    {
        $datos = $request->validate(['q' => ['nullable', 'string', 'max:120'], 'page' => ['nullable', 'integer', 'between:1,100000'], 'factura' => ['nullable', 'boolean']]);
        $ivaCompra = ! $request->routeIs('api.*') && $request->route('modulo') === 'compras' && $request->route('seccion') === 'documentos';
        $opciones = $this->documentos->opciones($request->route('modulo'), $request->route('catalogo'), $datos['q'] ?? null,
            factura: (bool) ($datos['factura'] ?? false), basesRetencion: $request->route('seccion') === 'retenciones', ivaCompra: $ivaCompra);

        return response()->json([
            'results' => $opciones->getCollection()->map(fn (stdClass $fila) => ['id' => $fila->id, 'text' => $fila->codigo.' · '.$fila->texto]
                + (isset($fila->tipo_producto) ? ['tipo_producto' => $fila->tipo_producto] : [])
                + (isset($fila->subtotal, $fila->impuesto) ? [
                    'base_renta' => Cantidad::decimal((int) $fila->subtotal, 2),
                    'base_iva' => Cantidad::decimal((int) $fila->impuesto, 2),
                ] : [])
                + (property_exists($fila, 'precio_venta') ? [
                    'precio' => $fila->precio_venta === null ? null : (string) $fila->precio_venta,
                    'iva_codigo' => $fila->iva_codigo,
                ] : [])
                + ($ivaCompra && property_exists($fila, 'iva_codigo') ? ['tasa_compra' => FacturaVenta::IVA[$fila->iva_codigo ?? ''] ?? null] : [])),
            'pagination' => ['more' => $opciones->hasMorePages()],
        ]);
    }

    public function buscarClienteFactura(Request $request): JsonResponse
    {
        $filtros = $request->validate(['q' => ['nullable', 'string', 'max:120'], 'page' => ['nullable', 'integer', 'between:1,100000']]);
        $termino = trim($filtros['q'] ?? '');
        $clientes = $this->documentos->opciones('ventas', 'terceros', $termino);
        $cabeceras = ['Cache-Control' => 'private, no-store'];
        $puedeVincular = Gate::allows('permiso', ['clientes.lista', 'escribir'])
            && (! $request->routeIs('api.*') || $request->user()->tokenCan('clientes:escribir'));
        if ($clientes->isNotEmpty() || ! $puedeVincular || ($filtros['page'] ?? 1) > 1
            || mb_strlen($termino) < 3 || strpbrk($termino, '%_\\') !== false) {
            return response()->json([
                'results' => $clientes->getCollection()->map(fn (stdClass $fila): array => ['id' => $fila->id, 'text' => $fila->codigo.' · '.$fila->texto]),
                'pagination' => ['more' => $clientes->hasMorePages()],
            ], 200, $cabeceras);
        }

        $etiquetaPersona = $request->routeIs('api.*') ? ' (Registrar como cliente)' : ' (Personas)';
        $resultados = $this->personasParaSeleccion($termino)->map(fn (Persona $persona): array => [
            'id' => 'persona:'.$persona->id, 'origen' => 'persona',
            'text' => $persona->identificacion.' · '.$persona->nombreCompleto().$etiquetaPersona,
            'nombre' => $persona->nombreCompleto(), 'identificacion' => $persona->identificacion,
            'tipo_identificacion' => TipoIdentificacion::desdeCatalogo((int) $persona->id_tipo_identificacion)->value,
        ]);
        if ($resultados->isEmpty() && ! $request->routeIs('api.*')) {
            $resultados->push(['id' => 'nuevo', 'origen' => 'nuevo', 'text' => 'No encontramos coincidencias. Registrar cliente', 'termino' => $termino]);
        }

        return response()->json(['results' => $resultados, 'pagination' => ['more' => false]], 200, $cabeceras);
    }

    public function vincularClienteFactura(GuardarClienteRequest $request, ClientesService $clientes): ClienteResource
    {
        return new ClienteResource($clientes->vincularParaFactura($request->datos()));
    }

    public function vincularPersonaCliente(Request $request, ClientesService $clientes): ClienteResource
    {
        [$persona, $identificacion] = $this->personaSeleccionada($request);

        return new ClienteResource($clientes->vincularParaFactura(new DatosCliente(
            $identificacion, mb_substr($persona->nombreCompleto(), 0, 160), null, null, null, true,
        )));
    }

    public function vincularPersonaProveedor(Request $request, EloquentProveedorRepository $proveedores): ProveedorResource
    {
        [$persona, $identificacion] = $this->personaSeleccionada($request);
        $token = $request->validate(['importacion_compra' => ['nullable', 'uuid']])['importacion_compra'] ?? null;
        if ($token !== null) {
            $importacion = $this->importacionCompra($request, $token);
            if ($importacion === null || $identificacion->tipo !== TipoIdentificacion::Ruc || $identificacion->numero !== $importacion['ruc_emisor']) {
                throw ValidationException::withMessages(['persona' => 'Selecciona al proveedor con el RUC del comprobante importado.']);
            }
        }

        return new ProveedorResource($proveedores->vincularPersona($persona, $identificacion));
    }

    /** @return array{Persona, IdentificacionFiscal} */
    private function personaSeleccionada(Request $request): array
    {
        $datos = $request->validate(['persona' => ['required', 'integer', 'min:1']]);
        $persona = Persona::query()->whereIn('id_tipo_identificacion', [1, 2, 3])->find($datos['persona']);
        if ($persona === null || blank($persona->nombreCompleto())) {
            throw ValidationException::withMessages(['persona' => 'Selecciona una persona con nombre e identificación registrados.']);
        }

        try {
            $identificacion = new IdentificacionFiscal(TipoIdentificacion::desdeCatalogo((int) $persona->id_tipo_identificacion), (string) $persona->identificacion);
        } catch (InvalidArgumentException $error) {
            throw ValidationException::withMessages(['persona' => $error->getMessage()]);
        }

        return [$persona, $identificacion];
    }

    public function buscarProveedorCompra(Request $request): JsonResponse
    {
        $filtros = $request->validate(['q' => ['nullable', 'string', 'max:120'], 'page' => ['nullable', 'integer', 'between:1,100000']]);
        $termino = trim($filtros['q'] ?? '');
        $cabeceras = ['Cache-Control' => 'private, no-store'];
        if (strpbrk($termino, '%_\\') !== false) {
            return response()->json(['results' => [], 'pagination' => ['more' => false]], 200, $cabeceras);
        }

        $puedeEditar = Gate::allows('permiso', ['proveedores.lista', 'actualizar']);
        $proveedores = ProveedorModel::query()
            ->when($termino === '', fn ($consulta) => $consulta->where('activo', true))
            ->when($termino !== '', fn ($consulta) => $consulta->where(fn ($coincidencias) => $coincidencias
                ->whereLike('identificacion', $termino.'%')->orWhereLike('nombre', '%'.$termino.'%')))
            ->orderByDesc('activo')->orderBy('nombre')->orderBy('id')
            ->simplePaginate(20, ['id', 'identificacion', 'nombre', 'activo'], 'page', $filtros['page'] ?? 1);
        if ($proveedores->isNotEmpty() || ($filtros['page'] ?? 1) > 1 || mb_strlen($termino) < 3
            || ! Gate::allows('permiso', ['proveedores.lista', 'escribir'])) {
            $resultados = $proveedores->getCollection()->map(fn (ProveedorModel $proveedor): array => [
                'id' => $proveedor->id,
                'text' => $proveedor->identificacion.' · '.$proveedor->nombre.($proveedor->activo ? '' : ' (Inactivo)'),
                'activo' => $proveedor->activo,
                'disabled' => ! $proveedor->activo && ! $puedeEditar,
            ]);

            return response()->json(['results' => $resultados, 'pagination' => ['more' => $proveedores->hasMorePages()]], 200, $cabeceras);
        }

        $resultados = $this->personasParaSeleccion($termino)->map(fn (Persona $persona): array => [
            'id' => 'persona:'.$persona->id,
            'origen' => 'persona',
            'text' => $persona->identificacion.' · '.$persona->nombreCompleto().' (Personas)',
            'identificacion' => $persona->identificacion,
            'tipo_identificacion' => TipoIdentificacion::desdeCatalogo((int) $persona->id_tipo_identificacion)->value,
        ]);
        if ($resultados->isEmpty()) {
            $resultados->push(['id' => 'nuevo', 'origen' => 'nuevo', 'text' => 'Sin coincidencias. Registrar proveedor', 'termino' => $termino]);
        }

        return response()->json(['results' => $resultados, 'pagination' => ['more' => false]], 200, $cabeceras);
    }

    /** @return \Illuminate\Database\Eloquent\Collection<int, Persona> */
    private function personasParaSeleccion(string $termino): \Illuminate\Database\Eloquent\Collection
    {
        return Persona::query()->whereIn('id_tipo_identificacion', [1, 2, 3])->whereNotNull('identificacion')
            ->where(fn ($consulta) => $consulta->whereLike('identificacion', Str::upper($termino).'%')
                ->orWhereLike('apellido', $termino.'%')
                ->orWhereRaw("LOWER(CONCAT(nombre, ' ', COALESCE(apellido, ''))) LIKE LOWER(?)", [$termino.'%']))
            ->orderBy('nombre')->orderBy('apellido')->orderBy('id')->limit(20)
            ->get(['id', 'nombre', 'apellido', 'identificacion', 'id_tipo_identificacion']);
    }

    public function store(Request $request, FacturaVenta $facturas, RetencionElectronica $retenciones, CatalogoRetenciones $catalogo)
    {
        [$modulo, $seccion] = $this->seccion($request);
        $vinculado = in_array($seccion, DocumentosComerciales::VINCULADOS, true);
        $retencion = $seccion === 'retenciones';
        $retencionElectronica = $retencion && $modulo === 'compras' && ! $request->routeIs('api.*');
        $compra = $modulo === 'compras' && $seccion === 'documentos';
        $compraWeb = $compra && ! $request->routeIs('api.*');
        $tokenCompra = $compraWeb ? $request->input('importacion_compra') : null;
        $importacion = $compraWeb ? $this->importacionCompra($request, $tokenCompra) : null;
        if ($tokenCompra !== null && $importacion === null) {
            throw ValidationException::withMessages(['importacion_compra' => 'La importación venció. Vuelve a cargar el XML o consulta el SRI.']);
        }
        $creditoTotal = $modulo === 'ventas' && $seccion === 'notas-credito' && ! $request->routeIs('api.*') && $request->boolean('credito_total');
        if ($creditoTotal) {
            Gate::authorize('permiso', ['ventas.documentos.index', 'actualizar']);
        }
        $reglas = [
            'numero' => ['required', 'string', 'max:60'],
            'fecha' => ['required', 'date_format:Y-m-d'],
            'observacion' => ['nullable', 'string', 'max:500'],
            'lineas' => ['required', 'list', 'min:1', 'max:100'],
            'lineas.*' => ['required', 'array:id_producto,descripcion,cantidad,precio,tasa'],
            'lineas.*.cantidad' => ['required', 'numeric', 'decimal:0,3', 'min:0.001', 'max:1000000'],
            'lineas.*.precio' => ['required', 'numeric', 'decimal:0,4', 'min:0.0001', 'max:100000'],
            'lineas.*.tasa' => ['nullable', 'numeric', 'decimal:0,2', 'min:0', 'max:100'],
            'lineas.*.descripcion' => ['nullable', 'string', 'max:255'],
        ];
        if ($vinculado) {
            $reglas['id_documento_origen'] = ['required', 'integer', 'min:1'];
            $reglas['lineas.*.id_producto'] = ['prohibited'];
        } else {
            $reglas['id_tercero'] = ['required', 'integer', 'min:1'];
            $reglas['lineas.*.id_producto'] = ['nullable', 'integer', 'min:1'];
        }
        if ($seccion === 'documentos') {
            $reglas['id_bodega'] = ['nullable', 'integer', 'min:1'];
        }
        if ($compra) {
            $reglas['forma_pago'] = [$compraWeb && empty($importacion['fiscal']['pagos']) ? 'required' : 'nullable', Rule::in(array_keys(FacturaVenta::PAGOS))];
            $reglas['plazo_dias'] = ['nullable', 'integer', 'between:0,3650'];
            $reglas['lineas.*'] = ['required', 'array:id_producto,descripcion,cantidad,precio,tasa,descuento'];
            $reglas['lineas.*.descuento'] = ['nullable', 'numeric', 'decimal:0,2', 'between:0,100000000000'];
        }
        if ($compraWeb && $importacion === null && ($request->hasAny(['establecimiento', 'punto_emision', 'secuencial', 'clave_acceso']) || ! $request->filled('numero'))) {
            unset($reglas['numero']);
            $reglas['establecimiento'] = ['required', 'string', 'regex:/\A(?!000)[0-9]{3}\z/'];
            $reglas['punto_emision'] = ['required', 'string', 'regex:/\A(?!000)[0-9]{3}\z/'];
            $reglas['secuencial'] = ['required', 'string', 'regex:/\A(?!0+\z)[0-9]{1,9}\z/'];
            $reglas['clave_acceso'] = ['nullable', 'string', 'regex:/\A[0-9]{49}\z/'];
        }
        if ($retencion) {
            $reglas = array_replace(array_diff_key($reglas, array_flip(['lineas.*.cantidad', 'lineas.*.precio', 'lineas.*.tasa', 'lineas.*.id_producto'])), [
                'lineas.*' => ['required', 'array:descripcion,tipo_retencion,codigo_retencion,base_retencion,porcentaje_retencion'],
                'lineas.*.descripcion' => ['required', 'string', 'max:255'],
                'lineas.*.tipo_retencion' => ['required', 'in:renta,iva'],
                'lineas.*.codigo_retencion' => ['required', 'string', 'max:32'],
                'lineas.*.base_retencion' => ['exclude'],
                'lineas.*.porcentaje_retencion' => ['required', 'numeric', 'decimal:0,2', 'min:0.01', 'max:100'],
            ]);
        }
        if ($retencionElectronica) {
            unset($reglas['numero'], $reglas['lineas.*.descripcion']);
            $reglas['fecha'][] = 'before_or_equal:'.now('America/Guayaquil')->toDateString();
            $reglas['lineas.*'] = ['required', 'array:tipo_retencion,codigo_retencion,base_retencion,porcentaje_retencion'];
            $reglas['lineas.*.codigo_retencion'] = ['required', 'regex:/\A[0-9A-Z]{1,5}\z/'];
            $reglas['lineas.*.porcentaje_retencion'] = ['required', 'numeric', 'decimal:0,2', 'min:0', 'max:100'];
            $reglas['codigo_sustento'] = ['required', Rule::in(array_keys(RetencionElectronica::SUSTENTOS))];
            $reglas['parte_relacionada'] = ['required', 'in:SI,NO'];
            $reglas['iva_cero'] = ['nullable', 'in:0,6,7'];
            $reglas['forma_pago'] = ['nullable', Rule::in(array_keys(FacturaVenta::PAGOS))];
        }

        $factura = $modulo === 'ventas' && $seccion === 'documentos' && ! $request->routeIs('api.*');
        if ($factura) {
            unset($reglas['numero'], $reglas['lineas.*.tasa']);
            $reglas = array_replace($reglas, [
                'fecha' => ['required', 'date_format:Y-m-d', 'before_or_equal:'.now('America/Guayaquil')->toDateString()],
                'id_bodega' => ['prohibited'],
                'lineas.*' => ['required', 'array:id_producto,id_bodega,descripcion,cantidad,precio,iva_codigo,descuento'],
                'lineas.*.id_bodega' => ['nullable', 'integer', 'min:1'],
                'lineas.*.iva_codigo' => ['nullable', 'required_without:lineas.*.id_producto', Rule::in(array_keys(FacturaVenta::IVA))],
                'lineas.*.descuento' => ['nullable', 'numeric', 'decimal:0,2', 'between:0,100000000000'],
                'forma_pago' => ['required', Rule::in(array_keys(FacturaVenta::PAGOS))],
                'plazo_dias' => ['nullable', 'integer', 'between:0,3650'],
                'aplicar_propina' => ['sometimes', 'boolean'],
                'informacion_adicional' => ['sometimes', 'list', 'max:5'],
                'informacion_adicional.*' => ['array:nombre,valor'],
                'informacion_adicional.*.nombre' => ['required_with:informacion_adicional.*.valor', 'nullable', 'string', 'max:299'],
                'informacion_adicional.*.valor' => ['required_with:informacion_adicional.*.nombre', 'nullable', 'string', 'max:299'],
                'borrador' => ['nullable', 'integer', 'min:1'],
                'frecuencia' => ['nullable', Rule::prohibitedIf($request->filled('borrador')), Rule::in(array_keys(FacturaVenta::FRECUENCIAS))],
                'primera_fecha' => ['nullable', 'required_with:frecuencia', 'exclude_without:frecuencia', 'date_format:Y-m-d', 'after:fecha', 'after_or_equal:'.now('America/Guayaquil')->toDateString()],
            ]);
        }
        if ($creditoTotal) {
            $reglas = array_filter($reglas, fn (string $campo): bool => ! str_starts_with($campo, 'lineas'), ARRAY_FILTER_USE_KEY);
            $reglas['observacion'] = ['required', 'string', 'max:500'];
            $reglas['fecha'][] = 'before_or_equal:'.now('America/Guayaquil')->toDateString();
        }

        $datos = $request->validate($reglas, [
            'forma_pago.required' => 'Selecciona una forma de pago.',
            'establecimiento.regex' => 'Ingresa los 3 dígitos del establecimiento.',
            'punto_emision.regex' => 'Ingresa los 3 dígitos del punto de emisión.',
            'secuencial.regex' => 'Ingresa un número de comprobante de 1 a 9 dígitos, mayor que cero.',
            'clave_acceso.regex' => 'Ingresa los 49 dígitos de la clave de acceso.',
            'lineas.*.iva_codigo.required' => 'Selecciona el tratamiento de IVA de cada línea.',
            'lineas.*.iva_codigo.required_without' => 'Selecciona el tratamiento de IVA del servicio manual.',
        ]);
        if ($retencionElectronica) {
            $catalogo->verificar($datos['lineas'], $datos['fecha']);
            $retenciones->generar($datos);
            $mensaje = 'Retención generada. El XML está pendiente de firma y envío al SRI.';

            return $request->expectsJson() ? response()->json(['message' => $mensaje])
                : to_route('compras.retenciones.index')->with('status', $mensaje);
        }
        if ($compra) {
            if ($importacion !== null) {
                $proveedor = DB::table('erp_proveedores')->where('id_empresa', $request->user()->id_empresa)->where('id', $datos['id_tercero'])
                    ->where('activo', true)->whereNull('deleted_at')->where('tipo_identificacion', 'ruc')
                    ->where('identificacion', $importacion['ruc_emisor'])->exists();
                if (! $proveedor) {
                    throw ValidationException::withMessages(['id_tercero' => 'Selecciona el proveedor que corresponde al RUC del XML.']);
                }
                if (count($datos['lineas']) !== count($importacion['lineas'])) {
                    throw ValidationException::withMessages(['lineas' => 'Conserva todas las líneas de la factura importada.']);
                }
                foreach ($importacion['lineas'] as $indice => $linea) {
                    $datos['lineas'][$indice] = $linea + ['id_producto' => $datos['lineas'][$indice]['id_producto'] ?? null];
                }
                $datos['numero'] = $importacion['numero'];
                $datos['fecha'] = $importacion['fecha'];
            }
            $datos['datos_compra'] = $importacion['fiscal'] ?? [];
            if ($compraWeb && $importacion === null) {
                $datos['aplicar_iva_producto'] = isset($datos['secuencial']);
                if (isset($datos['secuencial'])) {
                    $datos['numero'] = $datos['establecimiento'].'-'.$datos['punto_emision'].'-'.str_pad($datos['secuencial'], 9, '0', STR_PAD_LEFT);
                }
                if (isset($datos['clave_acceso'])) {
                    $this->validarClaveCompra($datos['clave_acceso'], $datos['numero']);
                    $datos['datos_compra']['clave_acceso'] = $datos['clave_acceso'];
                }
            }
            if (isset($datos['plazo_dias'])) {
                $datos['datos_compra']['plazo_dias'] = (int) $datos['plazo_dias'];
            }
            if (empty($datos['datos_compra']['pagos']) && isset($datos['forma_pago'])) {
                $datos['datos_compra']['forma_pago'] = (string) $datos['forma_pago'];
            }
        }
        if (isset($datos['informacion_adicional'])) {
            $datos['informacion_adicional'] = array_values(array_filter($datos['informacion_adicional'], fn (array $fila): bool => isset($fila['nombre'], $fila['valor'])));
        }
        foreach ($datos['lineas'] ?? [] as $posicion => $linea) {
            if (! isset($linea['id_producto']) && ! isset($linea['descripcion'])) {
                throw ValidationException::withMessages(['lineas.'.$posicion.'.descripcion' => 'Indica un concepto o selecciona un producto.']);
            }
        }
        try {
            $documento = $factura ? $facturas->registrar($datos) : $this->documentos->registrar($modulo, $seccion, $datos, creditoTotal: $creditoTotal);
        } catch (HttpException $error) {
            if ($error->getStatusCode() !== 409 || $importacion === null
                || ! $this->documentos->compraRegistrada($importacion['ruc_emisor'], $importacion['numero'])) {
                throw $error;
            }

            $request->session()->forget('xml_compra');

            return $this->compraDuplicada($importacion['numero']);
        }
        if ($importacion !== null) {
            $request->session()->forget('xml_compra');
        }

        if ($factura && ! $request->expectsJson()) {
            return to_route('ventas.documentos.index')->with('status', 'Factura '.$documento->numero.' registrada en Aitrol.');
        }

        $mensaje = $documento->estado_aprobacion === 'pendiente'
            ? 'Orden registrada y enviada a aprobación.' : 'Documento registrado.';

        return $this->responder($request, $modulo, $seccion, $documento, 201, $mensaje);
    }

    private function validarClaveCompra(string $clave, string $numero): void
    {
        $tipo = substr($clave, 8, 2);
        if ($tipo !== '01') {
            $mensaje = match ($tipo) {
                '04' => 'Esta clave corresponde a una nota de crédito (04). Para registrar la compra, ingresa la clave de la factura (01) emitida por el proveedor.',
                '05' => 'Esta clave corresponde a una nota de débito (05). Para registrar la compra, ingresa la clave de la factura (01) emitida por el proveedor.',
                default => 'El tipo de comprobante de esta clave es '.$tipo.'. Para registrar la compra, ingresa la clave de la factura (01) emitida por el proveedor.',
            };
            throw ValidationException::withMessages(['clave_acceso' => $mensaje]);
        }

        $numeroClave = XmlCompra::numeroDesdeClave($clave);
        if ($numeroClave === null) {
            throw ValidationException::withMessages(['clave_acceso' => 'Revisa la clave de acceso en la factura del proveedor. El código de ambiente de la clave es inválido.']);
        }
        if ($numeroClave !== $numero) {
            throw ValidationException::withMessages(['clave_acceso' => 'La clave del proveedor corresponde a la factura '.$numeroClave.'. Revisa el número de comprobante ingresado.']);
        }
    }

    public function trazabilidad(Request $request, ContextoOperativo $contexto, CobroFacturaVenta $cobros, CotejoRecepcionesCompra $cotejos, CarteraProveedores $proveedores, int $registro): View
    {
        $modulo = $request->route('modulo');
        $factura = $this->documentos->consultar($modulo, 'documentos', $registro);
        $vinculados = $this->documentos->vinculados($modulo, $registro);
        $documentosTrazables = collect([$factura])->concat($vinculados);
        $partidasInventario = $this->documentos->partidasDeInventario($documentosTrazables);
        $asientosTrazabilidad = $this->documentos->asientosTrazabilidad($documentosTrazables);
        $productosTrazabilidad = $this->documentos->tiposProductosTrazabilidad($factura->lineas);
        $periodo = $contexto->periodo();
        $movimientosCobro = $modulo === 'ventas' ? $cobros->movimientos($factura->id) : collect();
        $saldoCobro = $modulo === 'ventas' ? $cobros->saldo($factura) : null;
        $cotejo = $modulo === 'compras' ? $cotejos->detalleFactura($factura) : null;
        $pagoCompra = null;
        $movimientosPago = collect();
        if ($modulo === 'compras' && Gate::allows('permiso', ['proveedores.reportes.cuentas-por-pagar', 'leer'])) {
            $pagoCompra = $proveedores->resumenes(collect([$factura]))->get($factura->id);
            if (Gate::allows('permiso', ['proveedores.documentos.comprobantes-de-pago', 'leer'])) {
                $movimientosPago = $proveedores->abonos(CarbonImmutable::today('America/Guayaquil'), [$factura->id])->get($factura->id, collect());
            }
        }

        return view('comercial::trazabilidad-venta', compact(
            'pagoCompra', 'movimientosPago',
            'factura', 'vinculados', 'partidasInventario', 'asientosTrazabilidad', 'productosTrazabilidad', 'modulo', 'periodo', 'movimientosCobro', 'saldoCobro', 'cotejo',
        ));
    }

    public function contabilizarCompra(int $registro, ContabilizacionOperativa $contabilidad): JsonResponse|RedirectResponse
    {
        $this->documentos->contabilizarCompra($registro, $contabilidad);

        return request()->expectsJson() ? response()->json(['message' => 'Asiento de la compra registrado.'])
            : to_route('compras.documentos.index')->with('status', 'Asiento de la compra registrado.');
    }

    public function contabilizarVenta(int $registro, ContabilizacionOperativa $contabilidad): JsonResponse|RedirectResponse
    {
        $this->documentos->contabilizarVenta($registro, $contabilidad);

        return request()->expectsJson() ? response()->json(['message' => 'Asiento de la factura registrado.'])
            : to_route('ventas.documentos.index')->with('status', 'Asiento de la factura registrado.');
    }

    public function formularioAnulacion(Request $request)
    {
        [$modulo, $seccion] = $this->seccion($request);
        $documento = $this->documentos->consultar($modulo, $seccion, (int) $request->route('registro'));
        abort_if($documento->anulado_at !== null, 409, 'El documento ya está anulado.');

        return view('comercial::anular', compact('modulo', 'seccion', 'documento'));
    }

    public function anular(Request $request)
    {
        [$modulo, $seccion] = $this->seccion($request);
        $datos = $request->validate(['motivo' => ['required', 'string', 'max:250']]);
        $documento = $this->documentos->anular($modulo, $seccion, (int) $request->route('registro'), $datos['motivo']);

        return $this->responder($request, $modulo, $seccion, $documento, 200, 'Documento anulado.');
    }

    private function seccion(Request $request): array
    {
        return [$request->route('modulo'), $request->route('seccion')];
    }

    private function filtros(Request $request, bool $conPaginacion = false): array
    {
        $reglas = ['q' => ['nullable', 'string', 'max:120'], 'desde' => ['nullable', 'date_format:Y-m-d'], 'hasta' => ['nullable', 'date_format:Y-m-d']];
        if ($request->filled('desde')) {
            $reglas['hasta'][] = 'after_or_equal:desde';
        }
        if ($conPaginacion) {
            $reglas['per_page'] = ['nullable', 'integer', 'between:1,100'];
            $reglas['page'] = ['nullable', 'integer', 'between:1,100000'];
        }
        $filtros = array_filter($request->validate($reglas), fn ($valor) => $valor !== null);
        unset($filtros['page']);

        return $filtros;
    }

    private function reporte(string $modulo, array $filtros): array
    {
        $reporte = $this->documentos->reporte($modulo, $filtros);
        $reporte['filas'] = $reporte['filas']->map($this->decimales(...));
        foreach (['neto', 'retenciones', 'neto_menos_retenciones'] as $campo) {
            $reporte[$campo] = Cantidad::decimal($reporte[$campo], 2);
        }

        return $reporte;
    }

    private function decimales(stdClass $registro): array
    {
        $datos = (array) $registro;
        unset($datos['emisor'], $datos['datos_factura']);
        if (($datos['tipo'] ?? null) !== 'ordenes-compra') {
            unset($datos['estado_aprobacion'], $datos['id_solicitud_compra']);
        }
        foreach (['subtotal' => 2, 'impuesto' => 2, 'propina' => 2, 'total' => 2, 'precio' => 4, 'tasa' => 2, 'base_retencion' => 2, 'porcentaje_retencion' => 2] as $campo => $decimales) {
            if (isset($datos[$campo])) {
                $datos[$campo] = Cantidad::decimal((int) $datos[$campo], $decimales);
            }
        }
        if (isset($datos['id_documento'])) {
            $datos['cantidad'] = Cantidad::decimal((int) $datos['cantidad'], 3);
        }
        if (isset($datos['anulado'])) {
            $datos['anulado'] = (bool) $datos['anulado'];
        }
        if (isset($datos['lineas'])) {
            $datos['lineas'] = $datos['lineas']->map($this->decimales(...));
        }

        return $datos;
    }

    private function responder(Request $request, string $modulo, string $seccion, stdClass $documento, int $estado, string $mensaje)
    {
        if ($request->routeIs('api.*')) {
            $cabeceras = $estado === 201 ? ['Location' => route('api.v1.'.$modulo.'.'.$seccion.'.show', $documento->id)] : [];

            return response()->json(['data' => $this->decimales($documento)], $estado, $cabeceras);
        }
        if ($request->expectsJson()) {
            return response()->json(['message' => $mensaje], $estado);
        }

        return redirect()->route($modulo.'.'.$seccion.'.index')->with('status', $mensaje);
    }
}
