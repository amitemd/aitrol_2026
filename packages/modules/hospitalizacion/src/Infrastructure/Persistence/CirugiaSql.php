<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Persistence;

use App\Models\User;
use Illuminate\Database\Query\Builder;
use Illuminate\Pagination\Paginator;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;

final class CirugiaSql
{
    public function agenda(int $empresa, string $desde, string $hasta, ?string $estado, ?int $quirofano): Paginator
    {
        return $this->fichas($empresa)->where('c.inicio', '<', $hasta)->where('c.fin', '>', $desde)
            ->when($estado, fn (Builder $q) => $q->where('c.estado', $estado))
            ->when($quirofano, fn (Builder $q) => $q->where('c.id_quirofano', $quirofano))
            ->orderBy('c.inicio')->orderBy('c.id')->simplePaginate(30)->withQueryString()
            ->through($this->descifrar(...));
    }

    public function ficha(int $empresa, int $id): object
    {
        return $this->descifrar($this->fichas($empresa)->where('c.id', $id)->first() ?? abort(404));
    }

    public function estancias(int $empresa): Builder
    {
        return DB::table('hosp_estancias as e')->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->where('e.id_empresa', $empresa)->whereNull('e.egreso_at');
    }

    public function profesionales(int $empresa): Builder
    {
        return DB::table((new User)->getTable())->where('id_empresa', $empresa)->where('activo', true);
    }

    public function quirofanos(int $empresa): Builder
    {
        return DB::table('hosp_quirofanos')->where('id_empresa', $empresa);
    }

    public function caso(int $empresa, int $id): object
    {
        return $this->casos($empresa)->where('id', $id)->first() ?? abort(404);
    }

    public function envio(int $empresa, string $clave): ?int
    {
        return $this->casos($empresa)->where('clave', $clave)->value('id');
    }

    public function ocupado(int $empresa, object $caso): bool
    {
        return $this->casos($empresa)->whereIn('estado', ['anestesia', 'cirugia'])->where('id', '!=', $caso->id)
            ->where(fn (Builder $query) => $this->recursosEnUso($query, $caso))->exists();
    }

    public function cruce(int $empresa, object $caso, ?int $excluir): bool
    {
        return $this->casos($empresa)->where('estado', '!=', 'cancelada')
            ->where('inicio', '<', $caso->fin)->where('fin', '>', $caso->inicio)
            ->when($excluir, fn (Builder $q) => $q->where('id', '!=', $excluir))
            ->where(fn (Builder $query) => $this->recursosEnUso($query, $caso))->exists();
    }

    public function insertar(array $campos, array $contenido): int
    {
        return DB::table('hosp_cirugias')->insertGetId($campos + ['contenido' => Crypt::encrypt($contenido)]);
    }

    public function actualizar(int $empresa, int $id, array $campos): void
    {
        $this->casos($empresa)->where('id', $id)->update($campos);
    }

    public function registrarEvento(int $id, int $actor, string $tipo, string $detalle): void
    {
        DB::table('hosp_cirugia_eventos')->insert([
            'id_cirugia' => $id, 'id_usuario' => $actor, 'tipo' => $tipo,
            'detalle' => Crypt::encryptString($detalle), 'created_at' => now(),
        ]);
    }

    public function eventos(int $id): Collection
    {
        return DB::table('hosp_cirugia_eventos as v')->join('users as u', 'u.id', '=', 'v.id_usuario')
            ->where('v.id_cirugia', $id)->latest('v.id')->get(['v.*', 'u.name'])->each(function (object $evento): void {
                $evento->detalle = Crypt::decryptString($evento->detalle);
            });
    }

    private function casos(int $empresa): Builder
    {
        return DB::table('hosp_cirugias')->where('id_empresa', $empresa);
    }

    private function recursosEnUso(Builder $query, object $caso): Builder
    {
        $equipo = [$caso->id_cirujano, $caso->id_anestesia];

        return $query->where('id_quirofano', $caso->id_quirofano)
            ->orWhere('id_estancia', $caso->id_estancia)
            ->orWhereIn('id_cirujano', $equipo)
            ->orWhereIn('id_anestesia', $equipo);
    }

    private function fichas(int $empresa): Builder
    {
        return DB::table('hosp_cirugias as c')->join('hosp_estancias as e', 'e.id', '=', 'c.id_estancia')
            ->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->join('hosp_quirofanos as q', 'q.id', '=', 'c.id_quirofano')
            ->join('users as s', 's.id', '=', 'c.id_cirujano')->join('users as a', 'a.id', '=', 'c.id_anestesia')
            ->where('c.id_empresa', $empresa)
            ->select('c.*', 'p.nombre', 'p.apellido', 'e.egreso_at', 'q.nombre as quirofano', 's.name as cirujano', 'a.name as anestesia');
    }

    private function descifrar(object $caso): object
    {
        $caso->contenido = Crypt::decrypt($caso->contenido);

        return $caso;
    }
}
