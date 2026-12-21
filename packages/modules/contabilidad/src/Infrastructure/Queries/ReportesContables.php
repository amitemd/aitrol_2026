<?php

namespace Aitrol\Contabilidad\Infrastructure\Queries;

use Aitrol\Contabilidad\Infrastructure\Persistence\DatosContables;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use stdClass;

final readonly class ReportesContables
{
    private const SALDO_DEUDOR = 'cast(co_lineas.debe as decimal(30,0)) - cast(co_lineas.haber as decimal(30,0))';

    private const SALDO_ACREEDOR = 'cast(co_lineas.haber as decimal(30,0)) - cast(co_lineas.debe as decimal(30,0))';

    public function __construct(private DatosContables $datos) {}

    public function consulta(string $reporte, array $filtros, bool $mayorGeneral = false): array
    {
        $desde = $filtros['desde'];
        $hasta = $filtros['hasta'];

        return match ($reporte) {
            'libro-diario' => $this->diario($desde, $hasta),
            'mayorizacion' => $this->mayor($desde, $hasta, $filtros['id_cuenta'] ?? null, $mayorGeneral),
            'balance-comprobacion' => $this->comprobacion($desde, $hasta),
            'estado-resultados' => $this->resultados($desde, $hasta),
            'balance-financiero' => $this->situacion($hasta),
            'flujo-caja' => $this->efectivo($desde, $hasta),
            'cambios-patrimonio' => $this->patrimonio($desde, $hasta),
            'resultados-centros-costos', 'movimientos-centros-costos' => $this->porCentro(
                $desde, $hasta, isset($filtros['id_centro_costo']) ? (int) $filtros['id_centro_costo'] : null,
                $reporte === 'resultados-centros-costos',
            ),
        };
    }

    public function control(string $hasta): array
    {
        $posteriores = $this->datos->tabla('co_asientos')->where('fecha', '>', $hasta)
            ->where(fn (Builder $q) => $q->whereNull('origen')->orWhereNotIn('origen', ['rrhh.prestamo.historial', 'rrhh.prestamo.reversion']))
            ->selectRaw('count(*) as cantidad, max(fecha) as ultima_fecha')->first();
        $partidas = $this->datos->tabla('co_asientos')->where('co_asientos.fecha', '<=', $hasta)
            ->leftJoin('co_lineas', function ($join): void {
                $join->on('co_lineas.id_asiento', '=', 'co_asientos.id')->on('co_lineas.id_empresa', '=', 'co_asientos.id_empresa');
            })->groupBy('co_asientos.id', 'co_asientos.total')
            ->selectRaw('co_asientos.id, co_asientos.total, coalesce(sum(co_lineas.debe), 0) as debe, coalesce(sum(co_lineas.haber), 0) as haber, count(distinct co_lineas.id_cuenta) as cuentas');
        $inconsistentes = DB::query()->fromSub($partidas, 'partidas')
            ->whereRaw('debe <> haber or debe <> total or cuentas < 2 or debe = 0')->count();
        $gramatica = DB::connection()->getQueryGrammar();
        $motor = DB::connection()->getDriverName();
        $fechaLocal = fn (string $campo): string => match ($motor) {
            'sqlite' => "DATE($campo, '-5 hours')",
            'pgsql' => "DATE($campo - INTERVAL '5 hours')",
            default => "DATE(DATE_SUB($campo, INTERVAL 5 HOUR))",
        };
        $finMes = fn (string $campo): string => match ($motor) {
            'sqlite' => "DATE($campo, 'start of month', '+1 month', '-1 day')",
            'pgsql' => "DATE($campo + INTERVAL '1 month' - INTERVAL '1 day')",
            default => "LAST_DAY($campo)",
        };
        $datoLiquidacion = fn (string $clave): string => match ($motor) {
            'sqlite' => "CASE WHEN p.seccion='liquidaciones' AND json_valid(p.detalle) THEN json_extract(p.detalle, '$.$clave') END",
            'pgsql' => "CASE WHEN p.seccion='liquidaciones' THEN CAST(p.detalle AS JSONB)->>'$clave' END",
            default => "CASE WHEN p.seccion='liquidaciones' AND JSON_VALID(p.detalle) THEN JSON_UNQUOTE(JSON_EXTRACT(p.detalle, '$.$clave')) END",
        };
        $consulta = strtr(file_get_contents(dirname(__DIR__, 3).'/database/control-origenes.sql'), [
            '{{credito_aplicado}}' => 'COALESCE('.$gramatica->wrap('d.datos_factura->nota_credito_aplicada').", '1') = '1'",
            '{{debito_aplicado}}' => 'COALESCE('.$gramatica->wrap('d.datos_factura->nota_debito_aplicada').", '1') = '1'",
            '{{anulacion_local}}' => $fechaLocal('d.anulado_at'),
            '{{autorizacion_local}}' => $fechaLocal('s.created_at'),
            '{{inventario_local}}' => $fechaLocal('o.created_at'),
            '{{fabricacion_reversion_local}}' => $fechaLocal('l.revertido_at'),
            '{{proyecto_costo_reversion_local}}' => $fechaLocal('p.revertido_at'),
            '{{proyecto_material_reversion_local}}' => $fechaLocal('p.revertido_at'),
            '{{depreciacion_local}}' => $fechaLocal('a.created_at'),
            '{{pago_local}}' => $fechaLocal('n.pagada_at'),
            '{{fin_mes_depreciacion}}' => $finMes('a.periodo'),
            '{{fin_mes_nomina}}' => $finMes('n.periodo'),
            '{{liquidacion_bruto}}' => $datoLiquidacion('bruto'),
            '{{liquidacion_pago}}' => $datoLiquidacion('fecha_pago'),
        ]);
        $origenes = DB::select($consulta, [
            $this->datos->empresaId(), $hasta,
        ]);

        return ['posteriores' => (int) $posteriores->cantidad, 'ultima_fecha' => $posteriores->ultima_fecha,
            'inconsistentes' => $inconsistentes, 'origenes' => $origenes,
            'sin_asiento' => (int) array_sum(array_column($origenes, 'sin_asiento'))];
    }

    private function porCentro(string $desde, string $hasta, ?int $centro, bool $resumen): array
    {
        $consulta = $this->datos->lineas()->whereBetween('asiento.fecha', [$desde, $hasta]);
        if ($centro === 0) {
            $consulta->whereNull('co_lineas.id_centro_costo');
        } elseif ($centro !== null) {
            $this->datos->fila('co_centros_costos', $centro);
            $consulta->where('co_lineas.id_centro_costo', $centro);
        }

        if (! $resumen) {
            $totales = (clone $consulta)->select([])->selectRaw('coalesce(sum(co_lineas.debe),0) as debe, coalesce(sum(co_lineas.haber),0) as haber')->first();
            $consulta->orderBy('asiento.fecha')->orderBy('asiento.numero')->orderBy('co_lineas.id');

            return ['filas' => $consulta, 'totales' => (array) $totales];
        }

        $neto = self::SALDO_ACREEDOR;
        $movimientos = $consulta->whereIn('cuenta.clase', ['ingreso', 'gasto'])->select([])
            ->selectRaw("coalesce(sum(case when cuenta.clase = 'ingreso' then ($neto) else 0 end),0) as ingresos")
            ->selectRaw("coalesce(sum(case when cuenta.clase = 'gasto' then -($neto) else 0 end),0) as gastos")
            ->selectRaw("coalesce(sum($neto),0) as resultado");
        $totales = (clone $movimientos)->first();
        $filas = $movimientos->addSelect('centro.codigo as centro_codigo', 'centro.nombre as centro_costo')
            ->groupBy('co_lineas.id_centro_costo', 'centro.codigo', 'centro.nombre')
            ->orderByRaw('case when co_lineas.id_centro_costo is null then 1 else 0 end')->orderBy('centro.codigo');

        return ['filas' => $filas, 'totales' => (array) $totales];
    }

    private function diario(string $desde, string $hasta): array
    {
        $consulta = $this->datos->lineas()->whereBetween('asiento.fecha', [$desde, $hasta]);
        $totales = (clone $consulta)->select([])->selectRaw('coalesce(sum(debe),0) as debe, coalesce(sum(haber),0) as haber')->first();

        return ['filas' => $consulta->orderBy('asiento.fecha')->orderBy('asiento.numero')->orderBy('co_lineas.id'), 'totales' => (array) $totales];
    }

    private function mayor(string $desde, string $hasta, int|string|null $cuenta, bool $mayorGeneral): array
    {
        if ($cuenta === null && ! $mayorGeneral) {
            return ['filas' => null, 'totales' => []];
        }
        $movimientos = $this->acumulados($hasta);
        if ($cuenta !== null) {
            $this->datos->fila('co_cuentas', (int) $cuenta);
            $movimientos->where('co_lineas.id_cuenta', $cuenta);
        }

        $neto = self::SALDO_DEUDOR;
        $orden = (clone $movimientos)->selectRaw("sum($neto) over (
            partition by co_lineas.id_cuenta order by asiento.fecha, asiento.numero, co_lineas.id rows unbounded preceding
        ) as saldo");
        $filas = DB::query()->fromSub($orden, 'mayor')->where('fecha', '>=', $desde)
            ->orderBy('codigo')->orderBy('id_cuenta')->orderBy('fecha')->orderBy('numero')->orderBy('id');
        $saldos = $movimientos
            ->select([])->selectRaw("coalesce(sum(case when asiento.fecha < ? then $neto else 0 end),0) as apertura", [$desde])
            ->selectRaw('coalesce(sum(case when asiento.fecha >= ? then debe else 0 end),0) as debe', [$desde])
            ->selectRaw('coalesce(sum(case when asiento.fecha >= ? then haber else 0 end),0) as haber', [$desde])->first();

        return ['filas' => $filas, 'totales' => (array) $saldos + ['cierre' => $saldos->apertura + $saldos->debe - $saldos->haber]];
    }

    private function comprobacion(string $desde, string $hasta): array
    {
        $filas = $this->porCuenta($desde, $hasta)
            ->selectRaw('apertura + debe - haber as cierre')->orderBy('codigo')->orderBy('id');
        $totales = DB::query()->fromSub((clone $filas)->reorder(), 'saldos')->selectRaw(
            'coalesce(sum(apertura),0) as apertura, coalesce(sum(debe),0) as debe, coalesce(sum(haber),0) as haber, coalesce(sum(cierre),0) as cierre'
        )->first();

        return ['filas' => $filas, 'totales' => (array) $totales];
    }

    private function resultados(string $desde, string $hasta): array
    {
        $filas = $this->porCuenta($desde, $hasta)->whereIn('clase', ['ingreso', 'gasto'])
            ->whereRaw('(debe + haber) > 0')->selectRaw("case when clase = 'ingreso' then haber - debe else debe - haber end as importe")
            ->orderByDesc('clase')->orderBy('codigo')->orderBy('id');
        $totales = DB::query()->fromSub((clone $filas)->reorder(), 'resultado')
            ->selectRaw("coalesce(sum(case when clase = 'ingreso' then importe else 0 end),0) as ingresos, coalesce(sum(case when clase = 'gasto' then importe else 0 end),0) as gastos")
            ->first();

        return ['filas' => $filas, 'totales' => (array) $totales + ['resultado' => $totales->ingresos - $totales->gastos]];
    }

    private function situacion(string $hasta): array
    {
        $filas = $this->porCuenta($hasta, $hasta)->whereIn('clase', ['activo', 'pasivo', 'patrimonio'])
            ->whereRaw('apertura + debe - haber <> 0')
            ->selectRaw("case when clase = 'activo' then apertura + debe - haber else -(apertura + debe - haber) end as importe")
            ->orderBy('clase')->orderBy('codigo')->orderBy('id');
        $totales = DB::query()->fromSub((clone $filas)->reorder(), 'situacion')->selectRaw(
            "coalesce(sum(case when clase = 'activo' then importe else 0 end),0) as activos, coalesce(sum(case when clase = 'pasivo' then importe else 0 end),0) as pasivos,
            coalesce(sum(case when clase = 'patrimonio' then importe else 0 end),0) as patrimonio_registrado"
        )->first();
        $resultado = $this->resultadoAcumulado($hasta);
        $patrimonio = $totales->patrimonio_registrado + $resultado;

        return ['filas' => $filas, 'totales' => (array) $totales + [
            'resultado_acumulado' => $resultado, 'patrimonio' => $patrimonio, 'pasivo_patrimonio' => $totales->pasivos + $patrimonio,
            'diferencia' => $totales->activos - $totales->pasivos - $patrimonio,
        ]];
    }

    public function detalleSituacion(Builder $filas, array $totales): array
    {
        $cuentas = $this->datos->tabla('co_cuentas')
            ->leftJoinSub((clone $filas)->reorder(), 'saldo', 'saldo.id', '=', 'co_cuentas.id')
            ->whereIn('co_cuentas.clase', ['activo', 'pasivo', 'patrimonio'])
            ->select('co_cuentas.id', 'co_cuentas.id_padre', 'co_cuentas.codigo', 'co_cuentas.nombre', 'co_cuentas.clase')
            ->selectRaw('coalesce(saldo.importe, 0) as importe')->orderBy('co_cuentas.codigo')->get();

        $arbol = [];
        $saldos = [];
        foreach ($cuentas->groupBy('clase') as $clase => $grupo) {
            $porId = $grupo->keyBy('id');
            $hijas = $grupo->groupBy(fn (stdClass $cuenta) => $porId->has($cuenta->id_padre) ? $cuenta->id_padre : 'raiz');
            $saldos[$clase] = [];
            $arbol[$clase] = $this->ramasSituacion($hijas, 'raiz', $saldos[$clase]);
        }

        $activoCorriente = $saldos['activo']['1.01'] ?? null;
        $pasivoCorriente = $saldos['pasivo']['2.01'] ?? null;
        $inventarios = $saldos['activo']['1.01.03'] ?? null;
        $efectivo = $saldos['activo']['1.01.01'] ?? null;
        $activos = (int) $totales['activos'];
        $pasivos = (int) $totales['pasivos'];
        $patrimonio = (int) $totales['patrimonio'];
        $indicadores = [
            'liquidez_corriente' => $this->razon($activoCorriente, $pasivoCorriente),
            'prueba_acida' => $this->razon($activoCorriente !== null && $inventarios !== null ? $activoCorriente - $inventarios : null, $pasivoCorriente),
            'liquidez_inmediata' => $this->razon($efectivo, $pasivoCorriente),
            'capital_trabajo' => $activoCorriente !== null && $pasivoCorriente !== null ? $activoCorriente - $pasivoCorriente : null,
            'endeudamiento' => $this->razon($pasivos, $activos, 100),
            'endeudamiento_patrimonial' => $this->razon($pasivos, $patrimonio),
            'proporcion_patrimonio' => $this->razon($patrimonio, $activos, 100),
        ];

        return compact('arbol', 'indicadores');
    }

    private function ramasSituacion(Collection $hijas, int|string $padre, array &$saldos): array
    {
        $ramas = [];
        foreach ($hijas->get($padre, []) as $cuenta) {
            $subcuentas = $this->ramasSituacion($hijas, (int) $cuenta->id, $saldos);
            $importe = (int) $cuenta->importe + array_sum(array_column($subcuentas, 'importe'));
            $saldos[$cuenta->codigo] = $importe;
            $ramas[] = ['codigo' => $cuenta->codigo, 'nombre' => $cuenta->nombre, 'importe' => $importe, 'hijas' => $subcuentas];
        }

        return $ramas;
    }

    private function razon(?int $numerador, ?int $denominador, int $escala = 1): ?float
    {
        return $numerador !== null && $denominador !== null && $denominador > 0
            ? round($numerador / $denominador * $escala, 2) : null;
    }

    private function efectivo(string $desde, string $hasta): array
    {
        $lineas = $this->acumulados($hasta)->where('cuenta.efectivo', true);
        $neto = self::SALDO_DEUDOR;
        $saldos = (clone $lineas)->select([])
            ->selectRaw("coalesce(sum(case when asiento.fecha < ? then $neto else 0 end),0) as apertura", [$desde])
            ->selectRaw("coalesce(sum($neto),0) as cierre")->first();
        $porAsiento = $lineas->where('asiento.fecha', '>=', $desde)->whereNotNull('asiento.flujo')->where('asiento.flujo', '<>', 'traslado')
            ->where(fn (Builder $q) => $q->whereNull('asiento.origen')->orWhereNotIn('asiento.origen', ['rrhh.prestamo.historial', 'rrhh.prestamo.reversion']))
            ->select('asiento.flujo', 'asiento.id')->selectRaw("sum($neto) as neto")->groupBy('asiento.flujo', 'asiento.id');
        $agrupadas = DB::query()->fromSub($porAsiento, 'movimientos')->select('flujo')
            ->selectRaw('sum(case when neto > 0 then neto else 0 end) as ingresos, sum(case when neto < 0 then -neto else 0 end) as egresos, sum(neto) as neto')
            ->groupBy('flujo')->get()->keyBy('flujo');
        $filas = [];
        foreach (['operacion', 'inversion', 'financiacion', 'apertura'] as $clase) {
            $fila = $agrupadas->get($clase);
            $filas[] = ['flujo' => $clase, 'ingresos' => (int) ($fila->ingresos ?? 0), 'egresos' => (int) ($fila->egresos ?? 0), 'neto' => (int) ($fila->neto ?? 0)];
        }

        return ['filas' => collect($filas), 'totales' => (array) $saldos + [
            'neto' => $saldos->cierre - $saldos->apertura, 'diferencia' => $saldos->cierre - $saldos->apertura - array_sum(array_column($filas, 'neto')),
        ]];
    }

    private function patrimonio(string $desde, string $hasta): array
    {
        $neto = self::SALDO_ACREEDOR;
        $consulta = $this->acumulados($hasta)->where('cuenta.clase', 'patrimonio')->select('cuenta.codigo', 'cuenta.nombre as cuenta', 'cuenta.id')
            ->selectRaw("sum(case when asiento.fecha < ? then $neto else 0 end) as apertura", [$desde])
            ->selectRaw("sum($neto) as cierre")->groupBy('cuenta.codigo', 'cuenta.nombre', 'cuenta.id')->orderBy('cuenta.codigo');
        $movimientos = [];
        foreach (array_keys(config('contabilidad.patrimonio')) as $clasificacion) {
            $campo = $clasificacion === 'apertura' ? 'registro_inicial' : $clasificacion;
            $movimientos[] = $campo;
            $consulta->selectRaw("sum(case when asiento.fecha >= ? and movimiento_patrimonio = ? then $neto else 0 end) as $campo", [$desde, $clasificacion]);
        }
        $filas = $consulta->get()->map(fn ($fila) => (array) $fila)->all();
        $previo = $this->resultadoAcumulado($desde, estricto: true);
        $posterior = $this->resultadoAcumulado($hasta);
        $filas[] = ['codigo' => null, 'cuenta' => 'Resultado acumulado pendiente de traspaso', 'apertura' => $previo, 'resultado' => $posterior - $previo, 'cierre' => $posterior];
        $totales = [];
        foreach (['apertura', ...$movimientos, 'resultado', 'cierre'] as $campo) {
            $totales[$campo] = array_sum(array_column($filas, $campo));
        }

        return ['filas' => collect($filas), 'totales' => $totales];
    }

    private function porCuenta(string $desde, string $hasta): Builder
    {
        $agregada = $this->acumulados($hasta)->select('cuenta.id', 'cuenta.codigo', 'cuenta.nombre as cuenta', 'cuenta.clase')
            ->selectRaw('sum(case when asiento.fecha < ? then '.self::SALDO_DEUDOR.' else 0 end) as apertura', [$desde])
            ->selectRaw('sum(case when asiento.fecha >= ? then debe else 0 end) as debe', [$desde])
            ->selectRaw('sum(case when asiento.fecha >= ? then haber else 0 end) as haber', [$desde])
            ->groupBy('cuenta.id', 'cuenta.codigo', 'cuenta.nombre', 'cuenta.clase');

        return DB::query()->fromSub($agregada, 'cuentas_con_saldo')->select('cuentas_con_saldo.*');
    }

    private function acumulados(string $hasta): Builder
    {
        return $this->datos->lineas()->where('asiento.fecha', '<=', $hasta);
    }

    private function resultadoAcumulado(string $fecha, bool $estricto = false): int
    {
        return (int) $this->datos->lineas()->whereIn('cuenta.clase', ['ingreso', 'gasto'])
            ->where('asiento.fecha', $estricto ? '<' : '<=', $fecha)->select([])
            ->selectRaw('coalesce(sum('.self::SALDO_ACREEDOR.'),0) as resultado')->first()->resultado;
    }
}
