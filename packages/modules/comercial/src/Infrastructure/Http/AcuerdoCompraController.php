<?php

namespace Aitrol\Comercial\Infrastructure\Http;

use Aitrol\Comercial\Application\AcuerdosCompra;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\Rule;
use Illuminate\View\View;
use stdClass;

final readonly class AcuerdoCompraController
{
    public function __construct(private AcuerdosCompra $acuerdos, private ContextoOperativo $contexto) {}

    public function index(Request $request): View|JsonResponse
    {
        $filtros = $request->validate(['q' => 'nullable|string|max:120', 'estado' => ['nullable', Rule::in(['borrador', 'activo', 'cerrado'])], 'page' => 'nullable|integer|min:1|max:100000']);
        $q = trim($filtros['q'] ?? '');
        $estado = $filtros['estado'] ?? null;
        $acuerdos = $this->acuerdos->listar($q, $estado);

        return $request->wantsJson() ? response()->json(['data' => $acuerdos->getCollection()->map($this->presentar(...)), 'total' => $acuerdos->total()]) : view('comercial::acuerdos-compra', compact('acuerdos', 'q', 'estado'));
    }

    public function create(EmpresaActiva $empresa): View
    {
        $lineas = collect(old('lineas', [[]]))->filter(fn ($linea): bool => is_array($linea))->values();
        $productos = DB::table('inv_productos')->where('id_empresa', $empresa->id())->whereIn('id', $lineas->pluck('id_producto')->filter(fn ($id): bool => is_numeric($id)))
            ->get(['id', 'codigo', 'nombre'])->keyBy('id');
        $proveedor = DB::table('erp_proveedores')->where('id_empresa', $empresa->id())->where('activo', true)->whereNull('deleted_at')->where('id', is_numeric(old('id_proveedor')) ? (int) old('id_proveedor') : 0)->first(['id', 'nombre', 'identificacion']);

        return view('comercial::acuerdo-compra-formulario', compact('lineas', 'productos', 'proveedor'));
    }

    public function store(Request $request): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'numero' => 'required|string|max:60', 'id_proveedor' => 'required|integer|min:1',
            'vigente_desde' => 'required|date_format:Y-m-d', 'vigente_hasta' => 'required|date_format:Y-m-d|after_or_equal:vigente_desde',
            'observacion' => 'nullable|string|max:500', 'lineas' => 'required|list|min:1|max:100',
            'lineas.*' => 'required|array:id_producto,descripcion,cantidad,precio,tasa',
            'lineas.*.id_producto' => 'required|integer|min:1|distinct', 'lineas.*.descripcion' => 'nullable|string|max:255',
            'lineas.*.cantidad' => 'required|numeric|decimal:0,3|between:0.001,1000000',
            'lineas.*.precio' => 'required|numeric|decimal:0,4|between:0.0001,100000', 'lineas.*.tasa' => 'nullable|numeric|decimal:0,2|between:0,100',
        ]);

        return $this->respuesta($request, $this->acuerdos->crear($datos), 201);
    }

    public function show(Request $request, int $acuerdo): View|JsonResponse
    {
        $detalle = $this->acuerdos->detalle($acuerdo);
        $hoy = now('America/Guayaquil')->toDateString();
        $periodo = $this->contexto->periodo() ?? $this->contexto->anioActual();

        if ($request->wantsJson()) {
            return response()->json(['data' => ['acuerdo' => $this->presentar($detalle['acuerdo']), 'lineas' => $detalle['lineas']->map(fn (stdClass $l): array => ['id' => (int) $l->id, 'id_producto' => (int) $l->id_producto, 'descripcion' => $l->descripcion, 'cantidad' => (int) $l->cantidad, 'precio' => (int) $l->precio, 'tasa' => (int) $l->tasa, 'comprometida' => $l->comprometida, 'disponible' => $l->disponible]), 'ordenes' => $detalle['ordenes']]]);
        }

        return view('comercial::acuerdo-compra-detalle', $detalle + ['hoy' => $hoy, 'periodo' => $periodo, 'clave' => bin2hex(random_bytes(16))]);
    }

    public function activar(Request $request, int $acuerdo): JsonResponse|RedirectResponse
    {
        $this->acuerdos->activar($acuerdo);

        return $this->respuesta($request, $acuerdo);
    }

    public function cerrar(Request $request, int $acuerdo): JsonResponse|RedirectResponse
    {
        $datos = $request->validate(['motivo' => 'required|string|max:500']);
        $this->acuerdos->cerrar($acuerdo, $datos['motivo']);

        return $this->respuesta($request, $acuerdo);
    }

    public function liberar(Request $request, int $acuerdo): JsonResponse|RedirectResponse
    {
        $datos = $request->validate(['clave_operacion' => ['required', 'regex:/\A[0-9a-f]{32}\z/'], 'fecha' => 'required|date_format:Y-m-d',
            'cantidades' => 'required|array|min:1|max:100', 'cantidades.*' => 'nullable|numeric|decimal:0,3|between:0,1000000']);
        [$orden, $creada] = $this->acuerdos->liberarOrden($acuerdo, $datos);

        return $request->wantsJson() ? response()->json(['data' => ['id' => $orden, 'id_acuerdo' => $acuerdo]], $creada ? 201 : 200) : to_route('compras.acuerdos.show', $acuerdo)->with('status', 'Orden de compra generada desde el acuerdo.');
    }

    private function respuesta(Request $request, int $id, int $codigo = 200): JsonResponse|RedirectResponse
    {
        return $request->wantsJson() ? response()->json(['data' => ['id' => $id]], $codigo) : to_route('compras.acuerdos.show', $id);
    }

    private function presentar(stdClass $acuerdo): array
    {
        return array_intersect_key((array) $acuerdo, array_flip(['id', 'id_proveedor', 'numero', 'proveedor', 'vigente_desde', 'vigente_hasta', 'estado', 'observacion', 'motivo_cierre']));
    }
}
