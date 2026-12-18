<?php

namespace Aitrol\Inventarios\Infrastructure\Http;

use Aitrol\Inventarios\Application\PlanificacionReposicion;
use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use App\Services\FacturaVenta;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\Rule;
use Illuminate\View\View;

final readonly class ReposicionController
{
    public function __construct(private PlanificacionReposicion $reposicion, private ContextoOperativo $contexto) {}

    public function index(Request $request): View|JsonResponse
    {
        $filtros = $request->validate(['q' => 'nullable|string|max:120', 'dias' => ['nullable', Rule::in([30, 60, 90])], 'estado' => ['nullable', Rule::in(['activas', 'inactivas'])], 'page' => 'nullable|integer|min:1|max:100000']);
        $q = trim($filtros['q'] ?? '');
        $dias = (int) ($filtros['dias'] ?? 30);
        $estado = $filtros['estado'] ?? 'activas';
        $planes = $this->reposicion->listar($q, $dias, (int) ($filtros['page'] ?? 1), $estado);

        return $request->wantsJson() ? response()->json(['data' => $planes->items(), 'total' => $planes->total(), 'dias_historial' => $dias, 'estado' => $estado]) : view('inventarios::reposicion-planificada', compact('planes', 'q', 'dias', 'estado'));
    }

    public function configurar(EmpresaActiva $empresa, ?int $producto = null): View
    {
        $producto = $producto ? $this->reposicion->producto($producto) : null;
        $regla = $producto ? $this->reposicion->regla((int) $producto->id) : null;
        $idProveedor = old('id_proveedor', $regla->id_proveedor ?? null);
        $proveedor = is_numeric($idProveedor) ? DB::table('erp_proveedores')->where('id_empresa', $empresa->id())->where('id', (int) $idProveedor)->where('activo', true)->whereNull('deleted_at')->first(['id', 'nombre', 'identificacion']) : null;
        if (! $producto && is_numeric(old('id_producto'))) {
            $producto = DB::table('inv_productos')->where('id_empresa', $empresa->id())->where('activo', true)->where('tipo_producto', 'producto')->where('id', (int) old('id_producto'))->first(['id', 'codigo', 'nombre', 'stock_minimo']);
        }

        return view('inventarios::reposicion-regla', compact('producto', 'regla', 'proveedor'));
    }

    public function guardarRegla(Request $request): JsonResponse|RedirectResponse
    {
        $datos = $request->validate(['id_producto' => 'required|integer|min:1', 'id_proveedor' => 'nullable|integer|min:1', 'activa' => 'required|boolean',
            'minimo' => 'required|numeric|decimal:0,3|between:0,1000000', 'maximo' => 'required|numeric|decimal:0,3|between:0,1000000',
            'seguridad' => 'required|numeric|decimal:0,3|between:0,1000000', 'plazo_dias' => 'required|integer|between:0,365', 'multiplo' => 'required|numeric|decimal:0,3|between:0.001,1000000']);
        $id = $this->reposicion->configurar($datos);

        return $request->wantsJson() ? response()->json(['data' => ['id' => $id]]) : to_route('inventarios.reposicion.index')->with('status', 'Regla de reposición guardada.');
    }

    public function orden(Request $request, int $producto): View|JsonResponse
    {
        $datos = $request->validate(['dias' => ['nullable', Rule::in([30, 60, 90])]]);
        $dias = (int) ($datos['dias'] ?? 30);
        $plan = $this->reposicion->plan($producto, $dias);
        abort_if($plan['sugerida'] === 0, 409, 'La planificación actual no requiere una orden adicional.');
        $producto = $this->reposicion->producto($producto);
        $proveedor = $this->reposicion->proveedor((int) $plan['id_proveedor']);
        $periodo = $this->contexto->periodo() ?? $this->contexto->anioActual();
        $hoy = now('America/Guayaquil')->toDateString();
        $fecha = (int) substr($hoy, 0, 4) === $periodo ? $hoy : $periodo.'-01-01';
        $precio = Cantidad::decimal((int) ($producto->costo_reposicion ?: $producto->costo_unitario_referencia ?: 0), 4);
        $tasa = FacturaVenta::IVA[$producto->iva_codigo ?? ''] ?? 0;

        return $request->wantsJson() ? response()->json(['data' => $plan]) : view('inventarios::reposicion-orden', compact('plan', 'producto', 'proveedor', 'dias', 'periodo', 'fecha', 'precio', 'tasa') + ['clave' => bin2hex(random_bytes(16))]);
    }

    public function generarOrden(Request $request, int $producto): JsonResponse|RedirectResponse
    {
        $datos = $request->validate(['clave_operacion' => ['required', 'regex:/\A[0-9a-f]{32}\z/'], 'dias_historial' => ['required', Rule::in([30, 60, 90])], 'fecha' => 'required|date_format:Y-m-d',
            'cantidad' => 'required|numeric|decimal:0,3|between:0.001,1000000', 'precio' => 'required|numeric|decimal:0,4|between:0.0001,100000', 'tasa' => 'nullable|numeric|decimal:0,2|between:0,100']);
        [$orden, $creada] = $this->reposicion->generarOrden($producto, $datos);

        return $request->wantsJson() ? response()->json(['data' => ['id' => $orden]], $creada ? 201 : 200) : to_route('compras.ordenes-compra.show', $orden)->with('status', 'Orden de reposición generada.');
    }

    public function opciones(Request $request, EmpresaActiva $empresa, string $catalogo): JsonResponse
    {
        $datos = $request->validate(['q' => 'nullable|string|max:120', 'page' => 'nullable|integer|min:1|max:100000']);
        $tabla = $catalogo === 'productos' ? 'inv_productos' : 'erp_proveedores';
        $campo = $catalogo === 'productos' ? 'codigo' : 'identificacion';
        $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower(trim($datos['q'] ?? ''))).'%';
        $filas = DB::table($tabla)->where('id_empresa', $empresa->id())->where('activo', true)
            ->when($catalogo === 'productos', fn ($q) => $q->where('tipo_producto', 'producto'), fn ($q) => $q->whereNull('deleted_at'))
            ->whereRaw("(lower(nombre) like ? escape '!' or lower($campo) like ? escape '!')", [$patron, $patron])->orderBy('nombre')->orderBy('id')->simplePaginate(20, ['id', 'nombre', $campo]);

        return response()->json(['results' => $filas->getCollection()->map(fn ($fila): array => ['id' => $fila->id, 'text' => $fila->$campo.' · '.$fila->nombre]), 'pagination' => ['more' => $filas->hasMorePages()]]);
    }
}
