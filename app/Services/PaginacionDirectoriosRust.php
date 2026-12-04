<?php

namespace App\Services;

use Illuminate\Database\Eloquent\Builder;
use Symfony\Component\HttpKernel\Exception\HttpException;

final readonly class PaginacionDirectoriosRust
{
    public function __construct(private MotorRust $motor) {}

    /**
     * @template T of \Illuminate\Database\Eloquent\Model
     *
     * @param  Builder<T>  $modelos
     * @return array{items: list<T>, total: int}|null
     */
    public function paginar(Builder $modelos, string $directorio, ?string $busqueda, int $pagina, int $porPagina): ?array
    {
        $empresa = auth()->user()?->id_empresa;
        if ($empresa === null || ! config('app.rust_directorios') || ! $this->motor->disponible()) {
            return null;
        }

        $base = $this->motor->configuracionMysqlLocal();
        if ($base === null) {
            return null;
        }

        try {
            $resultado = $this->motor->ejecutar('paginar-directorio', [
                'base' => $base,
                'directorio' => $directorio,
                'empresa' => (int) $empresa,
                'busqueda' => $busqueda,
                'pagina' => $pagina,
                'por_pagina' => $porPagina,
            ]);
        } catch (HttpException $error) {
            if ($error->getStatusCode() !== 503) {
                throw $error;
            }

            return null;
        }

        $datos = $resultado->successful() ? json_decode($resultado->output(), true) : null;
        $total = $datos['total'] ?? null;
        $ids = $datos['ids'] ?? null;
        if (! is_int($total) || $total < 0 || ! is_array($ids) || ! array_is_list($ids)
            || count($ids) !== min($porPagina, max(0, $total - ($pagina - 1) * $porPagina))
            || array_filter($ids, fn ($id): bool => ! is_int($id) || $id < 1) !== []
            || count(array_unique($ids)) !== count($ids)) {
            return null;
        }

        $filas = $ids === [] ? collect() : $modelos->whereKey($ids)->get()->keyBy(fn ($modelo) => $modelo->getKey());
        if ($filas->count() !== count($ids)) {
            return null;
        }

        return ['items' => array_map(fn (int $id) => $filas->get($id), $ids), 'total' => $total];
    }
}
