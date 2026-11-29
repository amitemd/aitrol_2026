<?php

namespace App\Services;

use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use stdClass;

final class PreparacionImportacionProductos
{
    public const VERSION = 3;

    /** @return array{categorias: array, filas_existencias: int, filas_invalidas: int, incidencias: array, version: int} */
    public function datos(stdClass $tarea): array
    {
        return json_decode($tarea->preparacion ?? '{}', true, flags: JSON_THROW_ON_ERROR)
            + ['categorias' => [], 'filas_existencias' => 0, 'filas_invalidas' => 0, 'incidencias' => [], 'version' => 1];
    }

    public function requiereRevalidar(stdClass $tarea, array $datos): bool
    {
        return (int) $tarea->procesadas === 0 && $datos['version'] < self::VERSION;
    }

    public function categorias(int $empresa, array $referencias): Collection
    {
        if ($referencias === []) {
            return collect();
        }

        $cuentasInventario = DB::table('co_cuentas')->where('id_empresa', $empresa)
            ->where('activo', true)->where('auxiliar', true)->where('efectivo', false)->where('clase', 'activo')
            ->pluck('id')->flip();
        $categorias = DB::table('inv_categorias as c')
            ->leftJoin('inv_plantillas_contables as p', fn ($join) => $join
                ->on('p.id', '=', 'c.id_plantilla_contable')->on('p.id_empresa', '=', 'c.id_empresa')->where('p.activo', true))
            ->where('c.id_empresa', $empresa)->whereIn('c.id', array_keys($referencias))
            ->orderBy('c.nombre')->get(['c.id', 'c.nombre', 'c.activo', 'c.id_plantilla_contable', 'p.nombre as plantilla', 'p.cuentas']);

        return $categorias->map(function (stdClass $categoria) use ($referencias, $cuentasInventario): stdClass {
            $categoria->requiere_inventario = (bool) $referencias[$categoria->id];
            $cuentas = json_decode($categoria->cuentas ?? '{}', true, flags: JSON_THROW_ON_ERROR);
            $categoria->lista = (bool) $categoria->activo && $categoria->plantilla !== null
                && (! $categoria->requiere_inventario || $cuentasInventario->has($cuentas['inventario'] ?? 0));
            unset($categoria->cuentas);

            return $categoria;
        });
    }

    public function verificar(int $empresa, array $datos, ?int $bodega, ?int $contrapartida): void
    {
        $categorias = $this->categorias($empresa, $datos['categorias']);
        if ($categorias->count() !== count($datos['categorias']) || $categorias->contains(fn (stdClass $categoria): bool => ! $categoria->lista)) {
            throw ValidationException::withMessages(['plantillas' => 'Completa las plantillas pendientes. Las categorías con existencias requieren una cuenta de inventario activa.']);
        }
        if ($datos['filas_existencias'] === 0) {
            return;
        }

        $hoy = now('America/Guayaquil')->toDateString();
        $integracion = DB::table('co_integraciones')->where('id_empresa', $empresa)->first(['activa', 'fecha_inicio']);
        if (! $integracion?->activa || $integracion->fecha_inicio === null || $integracion->fecha_inicio > $hoy) {
            throw ValidationException::withMessages(['contabilidad' => 'Activa la contabilización automática con una fecha de inicio vigente.']);
        }
        if (! DB::table('co_periodos')->where('id_empresa', $empresa)->whereNull('cerrado_at')
            ->where('desde', '<=', $hoy)->where('hasta', '>=', $hoy)->exists()) {
            throw ValidationException::withMessages(['contabilidad' => 'Abre un período contable que incluya la fecha de hoy.']);
        }
        if (! DB::table('inv_bodegas')->where('id_empresa', $empresa)->where('id', $bodega)->where('activo', true)->exists()) {
            throw ValidationException::withMessages(['id_bodega_apertura' => 'Selecciona una bodega activa de tu empresa.']);
        }
        if (! $this->cuentasApertura($empresa)->where('id', $contrapartida)->exists()) {
            throw ValidationException::withMessages(['id_cuenta_apertura' => 'Selecciona una cuenta auxiliar activa de patrimonio.']);
        }
    }

    public function cuentasApertura(int $empresa): Builder
    {
        return DB::table('co_cuentas')->where('id_empresa', $empresa)->where('activo', true)
            ->where('auxiliar', true)->where('efectivo', false)->where('clase', 'patrimonio');
    }
}
