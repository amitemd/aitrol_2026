<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Persistence;

use Aitrol\Hospitalizacion\Domain\RepositorioEmergencia;
use App\Services\PerfilClinicoPersona;
use Illuminate\Contracts\Pagination\Paginator;
use Illuminate\Database\Query\Builder;
use Illuminate\Database\Query\JoinClause;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;

final class EmergenciaSql implements RepositorioEmergencia
{
    public function __construct(private PerfilClinicoPersona $perfilClinico) {}

    public function conteos(int $empresa): Collection
    {
        return $this->activos($empresa)->selectRaw("COALESCE(ev.fase, 'sin_triaje') as fase, COUNT(*) as cantidad")
            ->groupBy('fase')->pluck('cantidad', 'fase');
    }

    public function cola(int $empresa, ?string $fase): Paginator
    {
        $consulta = $this->activos($empresa)
            ->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->leftJoin('hosp_camas as c', 'c.id', '=', 'e.id_cama')
            ->when($fase !== null, fn (Builder $q) => $q->whereRaw("COALESCE(ev.fase, 'sin_triaje') = ?", [$fase]))
            ->select(['e.id', 'p.nombre', 'p.apellido', 'm.created_at as llegada', 'c.habitacion', 'c.codigo', 'ev.nivel'])
            ->selectRaw("COALESCE(ev.fase, 'sin_triaje') as fase")
            ->orderByRaw('COALESCE(ev.nivel, 6)')->orderBy('m.created_at')->orderBy('e.id');

        return $consulta->simplePaginate(25)->withQueryString();
    }

    public function ingreso(int $empresa, int $estancia): object
    {
        return $this->ingresos($empresa)->where('e.id', $estancia)
            ->first(['e.unidad', 'e.egreso_at', 'm.id as movimiento']) ?? abort(404);
    }

    public function salidasRecientes(int $empresa): Paginator
    {
        return $this->ingresos($empresa)
            ->where(fn (Builder $q) => $q->where('e.unidad', '<>', 'emergencia')->orWhereNotNull('e.egreso_at'))
            ->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->join('hosp_movimientos as salida', fn (JoinClause $join) => $join->where('salida.id', '=', DB::table('hosp_movimientos as destino')
                ->select('destino.id')->whereColumn('destino.id_estancia', 'e.id')->whereColumn('destino.id', '>', 'm.id')
                ->where(fn (Builder $q) => $q->where('destino.tipo', 'egreso')->orWhere('destino.unidad', '<>', 'emergencia'))
                ->orderBy('destino.id')->limit(1)))
            ->where('salida.created_at', '>=', now()->subDays(7))
            ->orderByDesc('salida.id')
            ->simplePaginate(25, ['e.id', 'p.nombre', 'p.apellido', 'salida.unidad', 'salida.tipo', 'salida.created_at'])
            ->withQueryString();
    }

    public function paciente(int $empresa, int $estancia): object
    {
        $paciente = $this->ingresos($empresa)->where('e.id', $estancia)
            ->join('personas as p', 'p.id', '=', 'e.id_persona')
            ->leftJoin('hosp_camas as c', 'c.id', '=', 'e.id_cama')
            ->leftJoin('users as u', 'u.id', '=', 'e.id_responsable')
            ->first([
                'e.id', 'e.unidad', 'e.egreso_at', 'e.procedencia', 'e.motivo', 'e.id_persona',
                'p.nombre', 'p.apellido', 'p.fecha_nacimiento', 'm.id as movimiento', 'm.created_at as llegada',
                'm.tipo as tipo_ingreso', 'c.habitacion', 'c.codigo', 'u.name as responsable',
            ]) ?? abort(404);
        $paciente->motivo = Crypt::decryptString($paciente->motivo);
        $this->perfilClinico->completarFichaHospitalaria($empresa, $paciente);

        return $paciente;
    }

    public function ultimoEvento(int $movimiento): ?object
    {
        return $this->eventos($movimiento)->orderByDesc('id')->first(['id', 'fase', 'nivel', 'tipo', 'id_usuario', 'clave']);
    }

    public function cronologia(int $movimiento, ?string $tipo = null): Paginator
    {
        return $this->eventos($movimiento)->join('users', 'users.id', '=', 'hosp_emergencia_eventos.id_usuario')
            ->when($tipo !== null, fn (Builder $consulta) => $consulta->where('hosp_emergencia_eventos.tipo', $tipo))
            ->orderByDesc('hosp_emergencia_eventos.id')
            ->simplePaginate(15, ['hosp_emergencia_eventos.*', 'users.name as autor'], 'registros')->withQueryString()
            ->through(function (object $evento): object {
                $evento->contenido = Crypt::decrypt($evento->contenido);

                return $evento;
            });
    }

    public function envioRegistrado(int $movimiento, int $usuario, string $clave): ?object
    {
        $evento = $this->eventos($movimiento)->where('id_usuario', $usuario)->where('clave', $clave)->first();
        if ($evento !== null) {
            $evento->contenido = Crypt::decrypt($evento->contenido);
        }

        return $evento;
    }

    public function registrar(int $movimiento, int $usuario, array $datos): int
    {
        return DB::table('hosp_emergencia_eventos')->insertGetId([
            ...$datos, 'id_movimiento' => $movimiento, 'id_usuario' => $usuario,
            'contenido' => Crypt::encrypt($datos['contenido']), 'created_at' => now(),
        ]);
    }

    public function editarEnvio(int $evento, ?int $nivel, array $contenido): void
    {
        DB::table('hosp_emergencia_eventos')->where('id', $evento)->update([
            'nivel' => $nivel, 'contenido' => Crypt::encrypt($contenido),
        ]);
    }

    private function ingresos(int $empresa): Builder
    {
        return DB::table('hosp_estancias as e')->where('e.id_empresa', $empresa)
            ->join('hosp_movimientos as m', fn (JoinClause $join) => $join->where('m.id', '=', DB::table('hosp_movimientos as entrada')
                ->select('entrada.id')->whereColumn('entrada.id_estancia', 'e.id')
                ->where('entrada.unidad', 'emergencia')
                ->where(fn (Builder $movimiento) => $movimiento->where('entrada.tipo', 'ingreso')
                    ->orWhere(fn (Builder $traslado) => $traslado->where('entrada.tipo', 'traslado')
                        ->where(DB::table('hosp_movimientos as anterior')->select('anterior.unidad')
                            ->whereColumn('anterior.id_estancia', 'entrada.id_estancia')
                            ->whereColumn('anterior.id', '<', 'entrada.id')->orderByDesc('anterior.id')->limit(1), '<>', 'emergencia')))
                ->orderByDesc('entrada.id')->limit(1)));
    }

    private function activos(int $empresa): Builder
    {
        return $this->ingresos($empresa)->where('e.unidad', 'emergencia')->whereNull('e.egreso_at')
            ->leftJoin('hosp_emergencia_eventos as ev', fn (JoinClause $join) => $join->where('ev.id', '=', DB::table('hosp_emergencia_eventos as ultimo')
                ->select('ultimo.id')->whereColumn('ultimo.id_movimiento', 'm.id')->orderByDesc('ultimo.id')->limit(1)));
    }

    private function eventos(int $movimiento): Builder
    {
        return DB::table('hosp_emergencia_eventos')->where('id_movimiento', $movimiento);
    }
}
