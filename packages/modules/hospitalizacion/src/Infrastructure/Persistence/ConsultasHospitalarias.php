<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Persistence;

use App\Services\PerfilClinicoPersona;
use Illuminate\Contracts\Pagination\Paginator;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;

final class ConsultasHospitalarias
{
    public function __construct(private PerfilClinicoPersona $perfilClinico) {}

    /** @return list<string> */
    public function ordenServicios(int $empresa, int $usuario): array
    {
        $orden = DB::table('hosp_servicios_preferencias')->where('id_empresa', $empresa)
            ->where('id_usuario', $usuario)->value('orden');

        return json_decode($orden ?? '[]', true, flags: JSON_THROW_ON_ERROR);
    }

    /** @param list<string> $orden */
    public function guardarOrdenServicios(int $empresa, int $usuario, array $orden): void
    {
        DB::table('hosp_servicios_preferencias')->upsert([[
            'id_empresa' => $empresa,
            'id_usuario' => $usuario,
            'orden' => json_encode($orden, JSON_THROW_ON_ERROR),
        ]], ['id_empresa', 'id_usuario'], ['orden']);
    }

    public function indicadores(int $empresa): Collection
    {
        return $this->camasDe($empresa)->selectRaw("CASE WHEN e.id IS NOT NULL THEN 'ocupada' ELSE c.estado END AS situacion, COUNT(*) AS total")
            ->groupBy('situacion')->pluck('total', 'situacion');
    }

    public function camas(int $empresa, ?string $unidad, ?string $estado): Paginator
    {
        return $this->camasDe($empresa)
            ->when($unidad, fn (Builder $q) => $q->where('c.unidad', $unidad))
            ->when($estado === 'ocupada', fn (Builder $q) => $q->whereNotNull('e.id'))
            ->when($estado !== null && $estado !== 'ocupada', fn (Builder $q) => $q->whereNull('e.id')->where('c.estado', $estado))
            ->orderBy('c.unidad')->orderBy('c.habitacion')->orderBy('c.codigo')->orderBy('c.id')
            ->simplePaginate(30, ['c.*', 'e.id as estancia'], 'camas')->withQueryString();
    }

    public function camasDisponibles(int $empresa): Collection
    {
        return $this->camasDe($empresa)->where('c.estado', 'disponible')->whereNull('e.id')
            ->orderBy('c.unidad')->orderBy('c.habitacion')->orderBy('c.codigo')->get(['c.id', 'c.unidad', 'c.habitacion', 'c.codigo']);
    }

    public function censo(int $empresa, ?string $unidad, bool $egresados = false, ?string $buscar = null): Paginator
    {
        return $this->estancias($empresa)
            ->when($unidad, fn (Builder $q) => $q->where('e.unidad', $unidad))
            ->when($egresados, fn (Builder $q) => $q->whereNotNull('e.egreso_at'), fn (Builder $q) => $q->whereNull('e.egreso_at'))
            ->when($buscar, function (Builder $q, string $buscar): void {
                $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], $buscar).'%';
                $q->where(fn (Builder $persona) => $persona->where('p.identificacion', mb_strtoupper($buscar))
                    ->orWhereRaw("LOWER(p.nombre) LIKE LOWER(?) ESCAPE '!'", [$patron])
                    ->orWhereRaw("LOWER(p.apellido) LIKE LOWER(?) ESCAPE '!'", [$patron]));
            })
            ->orderByDesc('e.id')->simplePaginate(20, [
                'e.id', 'e.unidad', 'e.ingreso_at', 'e.egreso_at', 'p.nombre', 'p.apellido', 'c.habitacion', 'c.codigo',
            ], 'estancias')->withQueryString();
    }

    public function responsables(int $empresa): Collection
    {
        return DB::table('users')->where('id_empresa', $empresa)->where('activo', true)->orderBy('name')->get(['id', 'name']);
    }

    public function habitaciones(int $empresa): Collection
    {
        return DB::table('hosp_habitaciones')->where('id_empresa', $empresa)->orderBy('unidad')->orderBy('nombre')
            ->get(['id', 'unidad', 'nombre', 'tipo']);
    }

    public function ficha(int $empresa, int $estancia): object
    {
        $ficha = $this->estancias($empresa)->leftJoin('users as u', 'u.id', '=', 'e.id_responsable')
            ->where('e.id', $estancia)->first([
                'e.*', 'p.nombre', 'p.apellido', 'p.identificacion', 'p.fecha_nacimiento', 'c.habitacion', 'c.codigo', 'u.name as responsable',
            ]) ?? abort(404);
        $ficha->motivo = Crypt::decryptString($ficha->motivo);
        $this->perfilClinico->completarFichaHospitalaria($empresa, $ficha);
        $ficha->resumen_alta = $ficha->resumen_alta === null ? null : Crypt::decryptString($ficha->resumen_alta);

        return $ficha;
    }

    /** @param list<string> $areas */
    public function estanciaParaServicio(int $empresa, int $estancia, ?string $unidad, array $areas, bool $accesoGeneral): object
    {
        return $this->estancias($empresa)->where('e.id', $estancia)
            ->when(! $accesoGeneral, function (Builder $q) use ($unidad, $areas): void {
                $q->where(function (Builder $acceso) use ($unidad, $areas): void {
                    $acceso->whereExists(fn (Builder $registro) => $registro->from('hosp_solicitudes as s')
                        ->whereColumn('s.id_estancia', 'e.id')->whereIn('s.area', $areas));
                    if ($unidad !== null) {
                        $acceso->orWhere('e.unidad', $unidad);
                    }
                });
            })->first(['e.id', 'e.unidad', 'e.egreso_at', 'p.nombre', 'p.apellido']) ?? abort(404);
    }

    public function movimientos(int $estancia): Collection
    {
        return DB::table('hosp_movimientos as m')->join('users as u', 'u.id', '=', 'm.id_usuario')
            ->leftJoin('hosp_camas as a', 'a.id', '=', 'm.cama_anterior')
            ->leftJoin('hosp_camas as b', 'b.id', '=', 'm.cama_destino')
            ->where('m.id_estancia', $estancia)->orderByDesc('m.id')
            ->get(['m.tipo', 'm.unidad', 'm.created_at', 'u.name', 'a.habitacion as habitacion_anterior', 'a.codigo as anterior', 'b.habitacion as habitacion_destino', 'b.codigo as destino']);
    }

    /** @param list<string> $areas */
    public function bandeja(int $empresa, array $areas, ?int $estancia, ?string $estado): Paginator
    {
        return DB::table('hosp_solicitudes as s')->join('hosp_estancias as e', 'e.id', '=', 's.id_estancia')
            ->join('personas as p', 'p.id', '=', 'e.id_persona')->where('e.id_empresa', $empresa)->whereIn('s.area', $areas)
            ->when($estancia, fn (Builder $q) => $q->where('e.id', $estancia))
            ->when($estado, fn (Builder $q) => $q->where('s.estado', $estado))
            ->orderByRaw("CASE WHEN s.estado IN ('pendiente', 'en_atencion') THEN 0 ELSE 1 END")
            ->orderByRaw("CASE s.prioridad WHEN 'urgente' THEN 0 WHEN 'prioritaria' THEN 1 ELSE 2 END")
            ->orderByDesc('s.id')->simplePaginate(20, ['s.*', 'p.nombre', 'p.apellido'], 'solicitudes')
            ->withQueryString()->through(function (object $registro): object {
                $registro->contenido = Crypt::decrypt($registro->contenido);

                return $registro;
            });
    }

    public function detalleSolicitud(int $empresa, string $area, int $solicitud): object
    {
        $registro = DB::table('hosp_solicitudes as s')->join('hosp_estancias as e', 'e.id', '=', 's.id_estancia')
            ->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->where('e.id_empresa', $empresa)->where('s.area', $area)->where('s.id', $solicitud)
            ->first(['s.*', 'p.nombre', 'p.apellido', 'e.unidad', 'e.egreso_at']) ?? abort(404);
        $registro->contenido = Crypt::decrypt($registro->contenido);
        $registro->eventos = DB::table('hosp_solicitud_eventos as h')->join('users as u', 'u.id', '=', 'h.id_usuario')
            ->where('h.id_solicitud', $solicitud)->orderBy('h.id')->get(['h.estado', 'h.detalle', 'h.created_at', 'u.name'])
            ->each(function (object $evento): void {
                if ($evento->detalle !== null) {
                    $detalle = Crypt::decryptString($evento->detalle);
                    $prefijo = "\0informe:";
                    if (str_starts_with($detalle, $prefijo)) {
                        $informe = json_decode(substr($detalle, strlen($prefijo)), true);
                        $lineas = array_filter([$informe['nota'] ?? null, ...array_values($informe['campos'] ?? [])], 'is_string');
                        $detalle = implode("\n", $lineas);
                    }
                    $evento->detalle = $detalle;
                }
            });

        return $registro;
    }

    private function camasDe(int $empresa): Builder
    {
        return DB::table('hosp_camas as c')->leftJoin('hosp_estancias as e', 'e.id_cama', '=', 'c.id')->where('c.id_empresa', $empresa);
    }

    private function estancias(int $empresa): Builder
    {
        return DB::table('hosp_estancias as e')->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->leftJoin('hosp_camas as c', 'c.id', '=', 'e.id_cama')->where('e.id_empresa', $empresa);
    }
}
