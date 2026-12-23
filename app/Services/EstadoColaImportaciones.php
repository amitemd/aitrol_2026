<?php

namespace App\Services;

use App\Jobs\ImportarPersonas;
use App\Jobs\ImportarProductos;
use Illuminate\Database\Query\Builder;
use Illuminate\Database\QueryException;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use stdClass;

final class EstadoColaImportaciones
{
    private const SEGUNDOS_SIN_AVANCE = 120;

    /**
     * @param  Collection<int, stdClass>  $tareas
     * @return array<string, string>
     */
    public function consultar(Collection $tareas, string $claseTrabajo): array
    {
        if ($tareas->isEmpty()) {
            return [];
        }

        $configuracion = config('queue.connections.personas');
        $referencias = $tareas->pluck('id');
        $trabajos = [];
        $claseNativa = match ($claseTrabajo) {
            ImportarPersonas::class => 'personas',
            ImportarProductos::class => 'productos',
            default => null,
        };

        try {
            $coincidencias = DB::connection($configuracion['connection'])->table($configuracion['table'])
                ->whereIn('queue', [$configuracion['queue'], 'aitrol-rust-importaciones'])->where(function (Builder $consulta) use ($referencias): void {
                    foreach ($referencias as $referencia) {
                        $consulta->orWhere('payload', 'like', '%'.$referencia.'%');
                    }
                })->orderBy('id')->get(['queue', 'payload', 'reserved_at', 'available_at']);
        } catch (QueryException) {
            return $referencias->mapWithKeys(fn (string $referencia): array => [$referencia => 'consulta_fallida'])->all();
        }

        foreach ($coincidencias as $trabajo) {
            $payload = json_decode($trabajo->payload, true);
            if ($trabajo->queue === 'aitrol-rust-importaciones') {
                $referencia = $payload['importacion'] ?? null;
                if ($claseNativa !== null && ($payload['clase'] ?? null) === $claseNativa && $referencias->containsStrict($referencia)) {
                    $trabajos[$referencia] = $trabajo;
                }

                continue;
            }
            // La referencia está en el comando serializado de los trabajos ya encolados.
            if (($payload['displayName'] ?? null) === $claseTrabajo
                && preg_match('/s:11:"importacion";s:36:"([a-f0-9-]{36})";/i', $payload['data']['command'] ?? '', $partes) === 1) {
                if (($trabajos[$partes[1]]->queue ?? null) !== 'aitrol-rust-importaciones') {
                    $trabajos[$partes[1]] = $trabajo;
                }
            }
        }

        $ahora = now()->getTimestamp();

        return $tareas->mapWithKeys(fn (stdClass $tarea): array => [
            $tarea->id => $this->situacion($tarea, $trabajos[$tarea->id] ?? null, $ahora, (int) $configuracion['retry_after']),
        ])->all();
    }

    private function situacion(stdClass $tarea, ?stdClass $trabajo, int $ahora, int $vigenciaReserva): string
    {
        $demora = $ahora - strtotime($tarea->updated_at) >= self::SEGUNDOS_SIN_AVANCE;
        if ($trabajo === null) {
            // El estado de la tarea puede cambiar entre la lectura del historial y la de la cola.
            return $demora ? 'sin_trabajo' : 'verificando';
        }
        if ($trabajo->reserved_at !== null) {
            if ($trabajo->queue === 'aitrol-rust-importaciones') {
                return $demora ? 'sin_avance' : 'en_ejecucion';
            }
            if ((int) $trabajo->reserved_at + $vigenciaReserva <= $ahora) {
                return 'reserva_vencida';
            }

            return $demora ? 'sin_avance' : 'en_ejecucion';
        }
        if ((int) $trabajo->available_at > $ahora) {
            return 'reintento';
        }

        return $demora ? 'espera_prolongada' : 'en_espera';
    }
}
