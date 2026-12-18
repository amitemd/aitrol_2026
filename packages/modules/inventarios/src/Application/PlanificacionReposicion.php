<?php

namespace Aitrol\Inventarios\Application;

use Aitrol\Comercial\Application\DocumentosComerciales;
use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Illuminate\Database\Query\Builder;
use Illuminate\Pagination\LengthAwarePaginator;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use stdClass;

final readonly class PlanificacionReposicion
{
    private const COLUMNAS = "SELECT id_producto, CONCAT(codigo,' · ',nombre,' (',unidad,')') AS producto, id_proveedor,minimo,maximo,seguridad,plazo_dias,multiplo,existencia,consumo,confirmadas,por_aprobar FROM plan";

    public function __construct(private EmpresaActiva $empresa, private ContextoOperativo $contexto, private DocumentosComerciales $documentos) {}

    private function consulta(string $q, int $dias, string $estado = 'activas'): array
    {
        $empresa = $this->empresa->id();
        $sucursal = $this->contexto->sucursal()->id;
        $hoy = now('America/Guayaquil')->startOfDay();
        $desde = $hoy->copy()->subDays($dias)->toDateTimeString();
        $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower(trim($q))).'%';

        return [file_get_contents(dirname(__DIR__, 2).'/database/reposicion-planificada.sql'), [$empresa, $sucursal, $empresa, $sucursal, $desde, $hoy->toDateTimeString(), $empresa, $sucursal, $empresa, $sucursal, $sucursal, $empresa, $estado, $estado, $patron, $patron]];
    }

    private function calcular(stdClass $fila, int $dias): array
    {
        $consumo = (int) $fila->consumo;
        $plazo = (int) $fila->plazo_dias;
        $demanda = intdiv($consumo, $dias) * $plazo + intdiv(($consumo % $dias) * $plazo + $dias - 1, $dias);
        $punto = max((int) $fila->minimo, (int) $fila->seguridad + $demanda);
        $objetivo = max((int) $fila->maximo, $punto);
        $posicion = (int) $fila->existencia + (int) $fila->confirmadas;
        $faltante = $posicion < $punto ? max(0, $objetivo - $posicion - (int) $fila->por_aprobar) : 0;
        $multiplo = max(1, (int) $fila->multiplo);
        $sugerida = intdiv($faltante + $multiplo - 1, $multiplo) * $multiplo;

        return ['id_producto' => (int) $fila->id_producto, 'producto' => $fila->producto, 'id_proveedor' => $fila->id_proveedor === null ? null : (int) $fila->id_proveedor,
            'consumo' => $consumo, 'plazo_dias' => $plazo, 'seguridad' => (int) $fila->seguridad, 'demanda_plazo' => $demanda, 'punto_pedido' => $punto,
            'objetivo' => $objetivo, 'existencia' => (int) $fila->existencia, 'confirmadas' => (int) $fila->confirmadas, 'por_aprobar' => (int) $fila->por_aprobar,
            'proyectada' => $posicion - $demanda, 'multiplo' => $multiplo, 'sugerida' => $sugerida];
    }

    public function listar(string $q, int $dias, int $pagina, string $estado): LengthAwarePaginator
    {
        [$sql, $parametros] = $this->consulta($q, $dias, $estado);
        $total = (int) DB::scalar($sql.' SELECT COUNT(*) FROM plan', $parametros);
        $filas = DB::select($sql.' '.self::COLUMNAS.' ORDER BY nombre,id_producto LIMIT 25 OFFSET '.(($pagina - 1) * 25), $parametros);

        $planes = array_map(function (stdClass $fila) use ($dias, $estado): array {
            $plan = $this->calcular($fila, $dias);
            if ($estado === 'inactivas') {
                $plan['sugerida'] = 0;
            }

            return $plan;
        }, $filas);

        return (new LengthAwarePaginator($planes, $total, 25, $pagina, ['path' => request()->url()]))->withQueryString();
    }

    public function plan(int $producto, int $dias): array
    {
        [$sql, $parametros] = $this->consulta('', $dias);
        $fila = DB::selectOne($sql.' '.self::COLUMNAS.' WHERE id_producto=?', [...$parametros, $producto]) ?? abort(404, 'Producto sin una regla de reposición activa.');

        return $this->calcular($fila, $dias);
    }

    private function reglas(): Builder
    {
        return DB::table('inv_reglas_reposicion')->where('id_empresa', $this->empresa->id())->where('id_sucursal', $this->contexto->sucursal()->id);
    }

    public function producto(int $id): stdClass
    {
        return DB::table('inv_productos')->where('id_empresa', $this->empresa->id())->where('id', $id)->where('activo', true)->where('tipo_producto', 'producto')
            ->first(['id', 'codigo', 'nombre', 'stock_minimo', 'costo_reposicion', 'costo_unitario_referencia', 'iva_codigo']) ?? abort(404, 'Producto inventariable activo no encontrado.');
    }

    public function regla(int $producto): ?stdClass
    {
        return $this->reglas()->where('id_producto', $producto)->first();
    }

    public function configurar(array $datos): int
    {
        return $this->empresa->transaccion(function () use ($datos): int {
            $producto = $this->producto((int) $datos['id_producto']);
            if (isset($datos['id_proveedor'])) {
                $this->proveedor((int) $datos['id_proveedor']);
            }
            $campos = ['id_proveedor' => $datos['id_proveedor'] ?? null, 'plazo_dias' => $datos['plazo_dias'], 'activa' => $datos['activa'], 'updated_at' => now(), 'actualizado_por' => auth()->id()];
            foreach (['minimo', 'maximo', 'seguridad', 'multiplo'] as $campo) {
                $campos[$campo] = Cantidad::unidades($datos[$campo], 3);
            }
            if ($campos['maximo'] < max($campos['minimo'], $campos['seguridad'])) {
                throw ValidationException::withMessages(['maximo' => 'El máximo debe ser igual o mayor al mínimo y al stock de seguridad.']);
            }
            $regla = $this->regla((int) $producto->id);
            if ($regla) {
                $this->reglas()->where('id', $regla->id)->update($campos);

                return (int) $regla->id;
            }

            return DB::table('inv_reglas_reposicion')->insertGetId($campos + ['id_empresa' => $this->empresa->id(), 'id_sucursal' => $this->contexto->sucursal()->id,
                'id_producto' => $producto->id, 'creado_por' => auth()->id(), 'created_at' => now()]);
        });
    }

    public function proveedor(int $id): stdClass
    {
        return DB::table('erp_proveedores')->where('id_empresa', $this->empresa->id())->where('id', $id)->where('activo', true)->whereNull('deleted_at')->first(['id', 'nombre', 'identificacion'])
            ?? throw ValidationException::withMessages(['id_proveedor' => 'Selecciona un proveedor activo de la empresa.']);
    }

    public function generarOrden(int $producto, array $datos): array
    {
        return $this->empresa->transaccion(function () use ($producto, $datos): array {
            $this->producto($producto);
            $regla = $this->regla($producto) ?? abort(404, 'Configura la regla de reposición.');
            $anterior = DB::table('inv_ordenes_reposicion')->where('id_empresa', $regla->id_empresa)->where('clave_operacion', $datos['clave_operacion'])->first();
            if ($anterior) {
                abort_unless((int) $anterior->id_regla === (int) $regla->id && (int) $anterior->id_sucursal === (int) $regla->id_sucursal, 409, 'La referencia de operación ya está en uso.');

                return [(int) $anterior->id_orden, false];
            }
            abort_unless($regla->activa, 409, 'La regla de reposición está inactiva.');
            $proveedor = $this->proveedor((int) $regla->id_proveedor);
            $plan = $this->plan($producto, (int) $datos['dias_historial']);
            $cantidad = Cantidad::unidades($datos['cantidad'], 3);
            if ($cantidad > $plan['sugerida'] || $cantidad % $plan['multiplo'] !== 0) {
                throw ValidationException::withMessages(['cantidad' => 'La cantidad debe respetar el múltiplo y la sugerencia actual. Revisa la planificación.']);
            }
            $secuencia = DB::table('inv_ordenes_reposicion')->where('id_empresa', $regla->id_empresa)->where('id_regla', $regla->id)->count() + 1;
            $documento = $this->documentos->registrar('compras', 'ordenes-compra', ['numero' => sprintf('RP-%d-%03d', $regla->id, $secuencia), 'fecha' => $datos['fecha'],
                'id_tercero' => $proveedor->id, 'observacion' => 'Reposición planificada de inventario', 'lineas' => [['id_producto' => $producto, 'cantidad' => $datos['cantidad'], 'precio' => $datos['precio'], 'tasa' => $datos['tasa'] ?? 0]]]);
            DB::table('inv_ordenes_reposicion')->insert(['id_orden' => $documento->id, 'id_empresa' => $regla->id_empresa, 'id_sucursal' => $regla->id_sucursal,
                'id_regla' => $regla->id, 'clave_operacion' => $datos['clave_operacion'], 'dias_historial' => $datos['dias_historial'], 'cantidad_sugerida' => $plan['sugerida']]);

            return [(int) $documento->id, true];
        });
    }
}
