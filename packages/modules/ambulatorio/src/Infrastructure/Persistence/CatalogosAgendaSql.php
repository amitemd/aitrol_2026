<?php

namespace Aitrol\Ambulatorio\Infrastructure\Persistence;

use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;

final class CatalogosAgendaSql
{
    public const CAMPOS = [
        'consultorio' => 'Consultorios y quirófanos',
        'seguro' => 'Seguros y convenios',
        'especialidad' => 'Especialidades',
    ];

    public function consulta(int $empresa): Builder
    {
        return DB::table('amb_catalogos_agenda')->where('id_empresa', $empresa);
    }

    public function nombre(int $empresa, string $campo, string $nombre): ?string
    {
        return $this->consulta($empresa)->where('campo', $campo)->where('clave_nombre', $this->clave($nombre))->value('nombre');
    }

    public function opciones(int $empresa): Collection
    {
        return $this->consulta($empresa)->orderBy('nombre')->orderBy('id')
            ->get(['campo', 'nombre', 'es_quirofano'])->groupBy('campo');
    }

    public function crear(int $empresa, string $campo, string $nombre, bool $quirofano): bool
    {
        return DB::table('amb_catalogos_agenda')->insertOrIgnore([
            'id_empresa' => $empresa, 'campo' => $campo, 'nombre' => $nombre, 'clave_nombre' => $this->clave($nombre),
            'es_quirofano' => $campo === 'consultorio' && $quirofano, 'created_at' => now(), 'updated_at' => now(),
        ]) === 1;
    }

    private function clave(string $nombre): string
    {
        return hash('sha256', mb_strtolower(trim($nombre)));
    }
}
