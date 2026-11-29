<?php

namespace Aitrol\Ambulatorio\Infrastructure\Persistence;

use Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;

final class RecursosClinicosSql
{
    public function consulta(int $empresa, int $usuario, string $tipo): Builder
    {
        return DB::table('amb_recursos_clinicos')
            ->where('id_empresa', $empresa)->where('tipo', $tipo)
            ->when(CatalogoAmbulatorio::TIPOS[$tipo][2], fn (Builder $q) => $q->where('id_usuario', $usuario));
    }

    public function guardar(int $empresa, int $usuario, string $tipo, ?int $id, array $datos): bool
    {
        if ($id === null) {
            DB::table('amb_recursos_clinicos')->insert([
                'id_empresa' => $empresa, 'id_usuario' => $usuario, 'tipo' => $tipo,
                'nombre' => $datos['nombre'], 'detalle' => $datos['detalle'],
                'created_at' => now(), 'updated_at' => now(),
            ]);

            return true;
        }

        $consulta = $this->consulta($empresa, $usuario, $tipo)->where('id', $id);
        abort_unless((clone $consulta)->exists(), 404);

        return $consulta->where('revision', $datos['revision'])->update([
            'nombre' => $datos['nombre'], 'detalle' => $datos['detalle'],
            'revision' => (int) $datos['revision'] + 1, 'updated_at' => now(),
        ]) === 1;
    }
}
