<?php

namespace App\Services;

use Illuminate\Support\Facades\DB;

final readonly class ConfiguracionContableInicial
{
    private const CUENTAS = [
        'clientes' => '1.01.02.01',
        'proveedores' => '2.01.01.01',
        'recepciones_por_facturar' => '2.01.01.06',
        'diferencias_precio_compras' => '5.01.05',
        'ventas' => '4.01.01',
        'compras' => '5.01.03',
        'impuesto_ventas' => '2.01.03.01',
        'impuesto_compras' => '1.01.04.01',
        'propinas_por_pagar' => '2.01.01.05',
        'retencion_ventas' => '1.01.04.05',
        'retencion_compras' => '2.01.03.06',
        'inventario' => '1.01.03.01',
        'costo_ventas' => '5.01.01',
        'ajustes_inventario' => '5.01.04',
        'puente_tesoreria' => '1.01.06',
        'comisiones' => '5.04.02',
        'abonos' => '4.02.03',
        'activo_fijo' => '1.02.01.08',
        'pasivo_activo' => '2.01.01.07',
        'depreciacion' => '5.02.10',
        'depreciacion_acumulada' => '1.02.02.06',
        'baja_activo' => '5.05.01',
    ];

    private const CODIGO_CAJA = 'CAJA-GENERAL';

    public function __construct(private PlanCuentasInicial $plan) {}

    public function preparar(int $empresa, ?int $usuario = null): void
    {
        DB::transaction(function () use ($empresa, $usuario): void {
            if (! DB::table('erp_empresas')->where('id', $empresa)->whereNull('deleted_at')->lockForUpdate()->first(['id'])) {
                return;
            }

            $this->plan->copiarA($empresa, $usuario, omitirRamasIncompatibles: true);
            $hoy = now('America/Guayaquil')->toDateString();
            $datos = ['id_empresa' => $empresa, 'id_usuario_creacion' => $usuario, 'created_at' => now(), 'updated_at' => now()];
            $periodoAbierto = $this->prepararPeriodo($empresa, $hoy, $datos);
            $caja = $this->prepararOperacion($empresa, $datos);
            $cuentas = DB::table('co_cuentas')->where('id_empresa', $empresa)->where('activo', true)
                ->where('auxiliar', true)->whereIn('codigo', [...array_values(self::CUENTAS), '1.01.01.01'])
                ->get(['id', 'codigo', 'clase', 'efectivo'])->keyBy('codigo');

            $reglas = [];
            foreach (self::CUENTAS as $regla => $codigo) {
                $cuenta = $cuentas->get($codigo);
                $clase = config('contabilidad.reglas.'.$regla.'.1');
                if ($cuenta !== null && ! $cuenta->efectivo && ($clase === null || $clase === $cuenta->clase)) {
                    $reglas[$regla] = (int) $cuenta->id;
                }
            }

            $integraciones = DB::table('co_integraciones')->where('id_empresa', $empresa);
            $existente = $integraciones->lockForUpdate()->first();
            $reglasGuardadas = json_decode($existente->reglas ?? '{}', true, flags: JSON_THROW_ON_ERROR);
            $tesoreriaGuardada = json_decode($existente->tesoreria ?? '{}', true, flags: JSON_THROW_ON_ERROR);
            $tesoreria = $tesoreriaGuardada;
            if (isset($reglasGuardadas['proveedores'], $reglas['recepciones_por_facturar'])
                && (int) $reglasGuardadas['proveedores'] === $reglas['recepciones_por_facturar']) {
                unset($reglas['recepciones_por_facturar']);
            }
            if (isset($reglasGuardadas['recepciones_por_facturar'], $reglas['proveedores'])
                && (int) $reglasGuardadas['recepciones_por_facturar'] === $reglas['proveedores']) {
                unset($reglas['proveedores']);
            }
            $cuentaCaja = $cuentas->get('1.01.01.01');
            if ($caja !== null && $cuentaCaja?->efectivo && $cuentaCaja->clase === 'activo'
                && ! array_key_exists($caja, $tesoreria) && ! in_array((int) $cuentaCaja->id, $tesoreria)) {
                $tesoreria[$caja] = (int) $cuentaCaja->id;
            }
            $reglasCompletas = $reglasGuardadas + $reglas;
            $mapeos = [
                'reglas' => json_encode((object) $reglasCompletas, JSON_THROW_ON_ERROR),
                'tesoreria' => json_encode((object) $tesoreria, JSON_THROW_ON_ERROR),
            ];
            if ($existente === null) {
                $activa = $periodoAbierto && count($reglas) === count(self::CUENTAS);
                $integraciones->insert($mapeos + ['activa' => $activa, 'fecha_inicio' => $activa ? $hoy : null] + $datos);
            } elseif ($reglasCompletas !== $reglasGuardadas || $tesoreria !== $tesoreriaGuardada) {
                $integraciones->update($mapeos + ['updated_at' => now()]);
            }
        }, 3);
    }

    private function prepararPeriodo(int $empresa, string $hoy, array $datos): bool
    {
        $periodos = DB::table('co_periodos')->where('id_empresa', $empresa);
        $actual = (clone $periodos)->where('desde', '<=', $hoy)->where('hasta', '>=', $hoy)->first(['cerrado_at']);
        if ($actual !== null) {
            return $actual->cerrado_at === null;
        }

        $anio = substr($hoy, 0, 4);
        $desde = $anio.'-01-01';
        $hasta = $anio.'-12-31';
        if ($periodos->where('desde', '<=', $hasta)->where('hasta', '>=', $desde)->exists()) {
            return false;
        }

        $periodos->insert(['nombre' => 'Ejercicio '.$anio, 'desde' => $desde, 'hasta' => $hasta] + $datos);

        return true;
    }

    private function prepararOperacion(int $empresa, array $datos): ?int
    {
        $sucursales = DB::table('erp_sucursales')->where('id_empresa', $empresa);
        $ids = $sucursales->orderBy('id')->limit(2)->pluck('id');
        if ($ids->isEmpty()) {
            $sucursal = $sucursales->insertGetId(['codigo' => 'MATRIZ', 'nombre' => 'Matriz'] + $datos);
        } elseif ($ids->count() === 1) {
            $sucursal = $ids->first();
        } else {
            return null;
        }

        $datos['id_sucursal'] = $sucursal;
        $bodegas = DB::table('inv_bodegas')->where('id_empresa', $empresa);
        if (! $bodegas->exists()) {
            $bodegas->insert(['codigo' => 'PRINCIPAL', 'nombre' => 'Bodega principal', 'es_principal' => true] + $datos);
        }

        $cajas = DB::table('cb_cuentas')->where('id_empresa', $empresa);
        if (! $cajas->exists()) {
            return $cajas->insertGetId([
                'codigo' => self::CODIGO_CAJA, 'nombre' => 'Caja general', 'tipo' => 'caja', 'moneda' => 'USD',
            ] + $datos);
        }

        $caja = $cajas->where('id_sucursal', $sucursal)->where('codigo', self::CODIGO_CAJA)
            ->where('tipo', 'caja')->where('moneda', 'USD')->where('activo', true)->value('id');

        return $caja === null ? null : (int) $caja;
    }
}
