<?php

namespace App\Services;

use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;
use stdClass;

final readonly class EstadoConfiguracionInicial
{
    public function __construct(private ContextoOperativo $contexto) {}

    public static function permiteRuta(string $ruta): bool
    {
        return Str::is([
            'dashboard', 'configuracion.*', 'personas.formularios.buscar', 'auditoria.navegacion',
            'clientes.index', 'clientes.create', 'clientes.store', 'clientes.show', 'clientes.edit', 'clientes.update', 'clientes.destroy', 'clientes.foto', 'clientes.documento',
            'proveedores.index', 'proveedores.create', 'proveedores.store', 'proveedores.show', 'proveedores.edit', 'proveedores.update', 'proveedores.destroy', 'proveedores.foto', 'proveedores.documento',
            'usuarios.*', 'personas.consultar', 'inventarios.productos.*', 'inventarios.bodegas.*', 'inventarios.unidades.*',
            'inventarios.marcas.*', 'inventarios.categorias.*', 'inventarios.plantillas-contables.*', 'caja-bancos.cuentas.*',
            'contabilidad.cuentas.*', 'contabilidad.integraciones.*', 'contabilidad.periodos.*',
        ], Str::after($ruta, 'api.v1.'));
    }

    /** @return array{pasos: list<array{string, bool, string, string}>, productos: int, personas: ?bool, totalPendiente: int} */
    public function consultar(int $empresa): array
    {
        $sucursal = $this->contexto->resolverSucursalWeb();
        $sucursales = $this->contexto->opciones()->count();
        $rutaSucursal = $sucursales === 0 ? 'configuracion.sucursales.index' : 'configuracion.contexto.index';
        $hoy = now('America/Guayaquil')->toDateString();
        $productos = DB::table('inv_productos')->where('id_empresa', $empresa)->where('activo', true)->count();
        $personas = Gate::allows('administrar-personas') ? DB::table('personas')->whereNotNull('identificacion')->exists() : null;
        $bodegas = $sucursal === null ? 0 : DB::table('inv_bodegas')->where('id_empresa', $empresa)
            ->where('id_sucursal', $sucursal->id)->where('activo', true)->count();
        $clientes = DB::table('erp_clientes')->where('id_empresa', $empresa)->where('activo', true)->whereNull('deleted_at')->count();
        $proveedores = DB::table('erp_proveedores')->where('id_empresa', $empresa)->where('activo', true)->whereNull('deleted_at')->count();
        $periodo = DB::table('co_periodos')->where('id_empresa', $empresa)->whereNull('cerrado_at')
            ->where('desde', '<=', $hoy)->where('hasta', '>=', $hoy)->exists();

        $categorias = DB::table('inv_categorias as categoria')
            ->leftJoin('inv_plantillas_contables as plantilla', fn ($union) => $union
                ->on('plantilla.id', '=', 'categoria.id_plantilla_contable')->on('plantilla.id_empresa', '=', 'categoria.id_empresa')
                ->where('plantilla.activo', true))
            ->where('categoria.id_empresa', $empresa)->where('categoria.activo', true)
            ->selectRaw('COUNT(*) as total, COUNT(CASE WHEN plantilla.id IS NULL THEN 1 END) as sin_plantilla')->first();
        $totalCategorias = (int) $categorias->total;
        $sinPlantilla = (int) $categorias->sin_plantilla;
        $rutaCategorias = match (true) {
            $sucursal === null => $rutaSucursal,
            $totalCategorias === 0 => 'inventarios.categorias.create',
            default => 'inventarios.categorias.index',
        };

        $integracion = DB::table('co_integraciones')->where('id_empresa', $empresa)->first();
        $reglas = $this->contarReglasValidas($empresa, $integracion);
        $totalReglas = count(config('contabilidad.reglas'));
        $integracionActiva = ($integracion?->activa ?? false) && filled($integracion->fecha_inicio)
            && $integracion->fecha_inicio <= $hoy && $reglas === $totalReglas;
        $detalleIntegracion = match (true) {
            ! ($integracion?->activa ?? false) => 'Activa la contabilización automática y vincula las cuentas.',
            blank($integracion->fecha_inicio) || $integracion->fecha_inicio > $hoy => 'Indica una fecha de inicio vigente para contabilizar las operaciones.',
            default => "$reglas de $totalReglas reglas con cuenta válida.",
        };
        [$hayCaja, $cajaVinculada] = $this->estadoTesoreria($empresa, $sucursal, $integracion);

        $pasos = [
            ['Sucursales', $sucursal !== null, match (true) {
                $sucursales === 0 => 'Registra la matriz o tu primer establecimiento.',
                $sucursal === null => 'Selecciona la sucursal con la que vas a iniciar.',
                default => trans_choice(':count sucursal registrada.|:count sucursales registradas.', $sucursales),
            }, $sucursal === null ? $rutaSucursal : 'configuracion.sucursales.index'],
            ['Bodegas', $bodegas > 0, $sucursal === null ? 'Selecciona una sucursal para revisar sus bodegas.'
                : ($bodegas > 0 ? trans_choice(':count bodega activa en :sucursal.|:count bodegas activas en :sucursal.', $bodegas, ['sucursal' => $sucursal->nombre])
                    : 'Registra una bodega activa en '.$sucursal->nombre.'.'), $sucursal === null ? $rutaSucursal : 'inventarios.bodegas.index'],
            ['Período contable', $periodo, $periodo ? 'Hay un período abierto para operar hoy.' : 'Abre un período que incluya la fecha de hoy.', $sucursal === null ? $rutaSucursal : 'contabilidad.periodos.index'],
            ['Categorías de productos', $totalCategorias > 0, $totalCategorias > 0
                ? trans_choice(':count categoría activa.|:count categorías activas.', $totalCategorias)
                : 'Crea tu primera categoría para organizar los productos.', $rutaCategorias],
            ['Plantillas contables por categoría', $totalCategorias > 0 && $sinPlantilla === 0, match (true) {
                $totalCategorias === 0 => 'Crea una categoría antes de asignarle una plantilla.',
                $sinPlantilla > 0 => trans_choice(':count categoría activa necesita una plantilla.|:count categorías activas necesitan una plantilla.', $sinPlantilla),
                default => 'Todas las categorías activas tienen una plantilla activa.',
            }, $totalCategorias === 0 || $sucursal === null ? $rutaCategorias : 'inventarios.plantillas-contables.index'],
            ['Productos y servicios', $productos > 0, $productos > 0 ? 'El catálogo tiene registros activos.'
                : 'Registra tu primer producto o servicio, o impórtalo desde Excel.', $sucursal === null ? $rutaSucursal : 'inventarios.productos.index'],
            ['Clientes', $clientes > 0, $clientes > 0 ? trans_choice(':count cliente activo.|:count clientes activos.', $clientes) : 'Vincula tu primer cliente con una persona.', 'clientes.index'],
            ['Proveedores', $proveedores > 0, $proveedores > 0 ? trans_choice(':count proveedor activo.|:count proveedores activos.', $proveedores) : 'Registra tu primer proveedor.', 'proveedores.index'],
            ['Integración contable', $integracionActiva, $detalleIntegracion, $sucursal === null ? $rutaSucursal : 'contabilidad.integraciones.index'],
            ['Caja o banco', $cajaVinculada, match (true) {
                $cajaVinculada => 'Hay una caja o un banco en USD con su cuenta de efectivo.',
                $hayCaja => 'Vincula una cuenta de efectivo a una caja o banco en USD.',
                default => 'Registra una caja o un banco en USD en tu sucursal.',
            }, $sucursal === null ? $rutaSucursal : ($hayCaja ? 'contabilidad.integraciones.index' : 'caja-bancos.cuentas.index')],
        ];
        $totalPendiente = count(array_filter($pasos, fn (array $paso): bool => ! $paso[1]));

        return compact('pasos', 'productos', 'personas', 'totalPendiente');
    }

    private function contarReglasValidas(int $empresa, ?stdClass $integracion): int
    {
        $reglas = json_decode($integracion->reglas ?? '{}', true, flags: JSON_THROW_ON_ERROR);
        $cuentas = DB::table('co_cuentas')->where('id_empresa', $empresa)->where('activo', true)
            ->where('auxiliar', true)->where('efectivo', false)->whereIn('id', array_values($reglas))->pluck('clase', 'id');
        $total = 0;
        foreach (config('contabilidad.reglas') as $clave => [, $clase]) {
            $claseCuenta = $cuentas->get($reglas[$clave] ?? 0);
            if ($claseCuenta !== null && ($clase === null || $claseCuenta === $clase)) {
                $total++;
            }
        }
        if (isset($reglas['proveedores'], $reglas['recepciones_por_facturar'])
            && (int) $reglas['proveedores'] === (int) $reglas['recepciones_por_facturar']
            && $cuentas->get($reglas['proveedores']) === 'pasivo') {
            $total--;
        }

        return $total;
    }

    /** @return array{bool, bool} */
    private function estadoTesoreria(int $empresa, ?stdClass $sucursal, ?stdClass $integracion): array
    {
        if ($sucursal === null) {
            return [false, false];
        }

        $cajas = DB::table('cb_cuentas')->where('id_empresa', $empresa)->where('id_sucursal', $sucursal->id)
            ->where('activo', true)->where('moneda', 'USD')->pluck('id');
        $tesoreria = json_decode($integracion->tesoreria ?? '{}', true, flags: JSON_THROW_ON_ERROR);
        $vinculos = array_intersect_key($tesoreria, array_flip($cajas->all()));
        $vinculada = DB::table('co_cuentas')->where('id_empresa', $empresa)->where('activo', true)->where('clase', 'activo')
            ->where('auxiliar', true)->where('efectivo', true)->whereIn('id', array_values($vinculos))->exists();

        return [$cajas->isNotEmpty(), $vinculada];
    }
}
