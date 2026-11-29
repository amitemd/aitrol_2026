<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Persistence;

use Aitrol\Hospitalizacion\Domain\RepositorioHospitalario;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use Illuminate\Validation\ValidationException;

final class RepositorioHospitalarioSql implements RepositorioHospitalario
{
    public function estancia(int $empresa, int $estancia): object
    {
        return DB::table('hosp_estancias')->where('id_empresa', $empresa)->where('id', $estancia)->first() ?? abort(404);
    }

    public function cama(int $empresa, int $cama): object
    {
        return DB::table('hosp_camas')->where('id_empresa', $empresa)->where('id', $cama)->first() ?? abort(404);
    }

    public function camaOcupada(int $cama): bool
    {
        return DB::table('hosp_estancias')->where('id_cama', $cama)->exists();
    }

    public function estanciaActiva(int $empresa, int $persona): bool
    {
        return DB::table('hosp_estancias')->where('id_empresa', $empresa)->where('id_persona_activa', $persona)->exists();
    }

    public function habitacion(int $empresa, int $habitacion): ?object
    {
        return DB::table('hosp_habitaciones')->where('id_empresa', $empresa)->where('id', $habitacion)->first();
    }

    public function crearHabitacion(int $empresa, string $unidad, string $nombre, string $tipo): bool
    {
        return DB::table('hosp_habitaciones')->insertOrIgnore([
            'id_empresa' => $empresa, 'unidad' => $unidad, 'nombre' => $nombre, 'tipo' => $tipo,
            'created_at' => now(), 'updated_at' => now(),
        ]) === 1;
    }

    public function crearCama(int $empresa, array $datos): bool
    {
        $clave = ['id_empresa' => $empresa, 'unidad' => $datos['unidad'], 'habitacion' => $datos['habitacion'], 'codigo' => $datos['codigo']];
        if (DB::table('hosp_camas')->where($clave)->exists()) {
            return false;
        }

        DB::table('hosp_camas')->insert($clave + ['estado' => 'disponible', 'created_at' => now(), 'updated_at' => now()]);
        if (! isset($datos['id_habitacion']) && Schema::hasTable('hosp_habitaciones')) {
            $this->crearHabitacion($empresa, $datos['unidad'], $datos['habitacion'], 'habitacion');
        }

        return true;
    }

    public function estadoCama(int $cama, string $estado): void
    {
        DB::table('hosp_camas')->where('id', $cama)->update(['estado' => $estado, 'updated_at' => now()]);
    }

    public function admitir(int $empresa, int $persona, int $actor, string $unidad, ?int $cama, array $datos): int
    {
        $ahora = now();
        $estancia = DB::table('hosp_estancias')->insertGetId([
            'id_empresa' => $empresa, 'id_persona' => $persona, 'id_persona_activa' => $persona,
            'id_cama' => $cama, 'id_ingreso' => $actor, 'id_responsable' => $datos['id_responsable'] ?? null,
            'unidad' => $unidad, 'procedencia' => $datos['procedencia'], 'sexo_registrado' => $datos['hosp_sexo'] ?? null,
            'grupo_sanguineo' => isset($datos['hosp_sangre']) ? Crypt::encrypt([$datos['hosp_sangre'], $datos['hosp_sangre_fuente']]) : null,
            'motivo' => Crypt::encryptString($datos['hosp_motivo']), 'ingreso_at' => $ahora,
            'created_at' => $ahora, 'updated_at' => $ahora,
        ]);
        $this->movimiento($estancia, $actor, 'ingreso', $unidad, null, $cama);

        return $estancia;
    }

    public function trasladar(object $estancia, object $destino, int $actor): void
    {
        DB::table('hosp_estancias')->where('id', $estancia->id)->update([
            'id_cama' => $destino->id, 'unidad' => $destino->unidad, 'updated_at' => now(),
        ]);
        if ($estancia->id_cama !== null) {
            $this->estadoCama($estancia->id_cama, 'limpieza');
        }
        $this->movimiento($estancia->id, $actor, 'traslado', $destino->unidad, $estancia->id_cama, $destino->id);
    }

    public function egresar(object $estancia, int $actor, string $tipo, string $resumen): void
    {
        DB::table('hosp_estancias')->where('id', $estancia->id)->update([
            'id_cama' => null, 'id_persona_activa' => null, 'id_egreso' => $actor, 'egreso' => $tipo,
            'resumen_alta' => Crypt::encryptString($resumen), 'egreso_at' => now(), 'updated_at' => now(),
        ]);
        if ($estancia->id_cama !== null) {
            $this->estadoCama($estancia->id_cama, 'limpieza');
        }
        $this->movimiento($estancia->id, $actor, 'egreso', $estancia->unidad, $estancia->id_cama, null);
    }

    public function crearSolicitud(int $estancia, int $actor, string $area, array $datos): int
    {
        $clave = ['id_estancia' => $estancia, 'id_usuario' => $actor, 'clave' => $datos['clave']];
        $contenido = ['titulo' => $datos['hosp_titulo'], 'detalle' => $datos['hosp_detalle']];
        $campos = array_filter($datos['hosp_campos'] ?? [], static fn (?string $valor): bool => $valor !== null);
        if ($campos !== []) {
            ksort($campos);
            $contenido['campos'] = $campos;
        }
        $existente = DB::table('hosp_solicitudes')->where($clave)->first();
        if ($existente !== null) {
            if ($existente->area !== $area || $existente->prioridad !== $datos['prioridad'] || Crypt::decrypt($existente->contenido) !== $contenido) {
                throw ValidationException::withMessages(['clave' => 'Este formulario ya se guardó con otros datos. Ábrelo nuevamente.']);
            }

            return $existente->id;
        }

        $id = DB::table('hosp_solicitudes')->insertGetId($clave + [
            'area' => $area, 'estado' => 'pendiente', 'prioridad' => $datos['prioridad'],
            'contenido' => Crypt::encrypt($contenido), 'created_at' => now(), 'updated_at' => now(),
        ]);

        DB::table('hosp_solicitud_eventos')->insert([
            'id_solicitud' => $id, 'id_usuario' => $actor, 'estado' => 'pendiente', 'created_at' => now(),
        ]);

        return $id;
    }

    public function solicitud(int $empresa, int $solicitud): object
    {
        return DB::table('hosp_solicitudes as s')->join('hosp_estancias as e', 'e.id', '=', 's.id_estancia')
            ->where('e.id_empresa', $empresa)->where('s.id', $solicitud)->first(['s.*']) ?? abort(404);
    }

    public function avanzarSolicitud(int $solicitud, string $estado, int $actor, ?string $detalle): void
    {
        DB::table('hosp_solicitudes')->where('id', $solicitud)->update(['estado' => $estado, 'updated_at' => now()]);
        DB::table('hosp_solicitud_eventos')->insert([
            'id_solicitud' => $solicitud, 'id_usuario' => $actor, 'estado' => $estado,
            'detalle' => $detalle === null ? null : Crypt::encryptString($detalle), 'created_at' => now(),
        ]);
    }

    private function movimiento(int $estancia, int $actor, string $tipo, string $unidad, ?int $anterior, ?int $destino): void
    {
        DB::table('hosp_movimientos')->insert([
            'id_estancia' => $estancia, 'id_usuario' => $actor, 'tipo' => $tipo, 'unidad' => $unidad,
            'cama_anterior' => $anterior, 'cama_destino' => $destino, 'created_at' => now(),
        ]);
    }
}
