<?php

namespace Aitrol\Inventarios\Application;

use Closure;
use Illuminate\Pagination\LengthAwarePaginator;
use Illuminate\Support\Collection;
use stdClass;

interface RepositorioInventario
{
    public function opcionesFicha(): array;

    public function sugerirCodigoProducto(): string;

    public function cuentasProducto(stdClass $producto): array;

    public function fichaMedicamento(stdClass $producto): ?stdClass;

    public function listar(string $seccion, array $filtros): LengthAwarePaginator;

    public function listarProductosWeb(array $filtros): LengthAwarePaginator;

    /** @return Collection<int, stdClass> */
    public function existenciasPorSucursal(int $producto): Collection;

    public function reporte(array $filtros): iterable;

    public function catalogo(string $seccion, int $id, bool $bloquear = false): stdClass;

    public function guardarCatalogo(string $seccion, ?int $id, array $datos): stdClass;

    public function cambiarEstadoCatalogo(string $seccion, int $id, bool $activo): stdClass;

    public function bodegaPrincipal(): ?stdClass;

    public function bodegaEmpresa(int $id, bool $bloquear = false): stdClass;

    public function operacion(int $id, bool $todaEmpresa = false): stdClass;

    public function reversiones(int $id): Collection;

    public function registrarRecepcion(int $id, string $estado, ?string $observacion): void;

    public function invalidarGuiaSinEmitir(int $id): void;

    public function porClave(string $clave): ?stdClass;

    public function saldo(int $producto, int $bodega): stdClass;

    public function registrar(array $operacion, array $lineas): stdClass;

    public function transaccion(Closure $proceso): mixed;
}
