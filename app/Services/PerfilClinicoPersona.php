<?php

namespace App\Services;

use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

final class PerfilClinicoPersona
{
    public const SEXO_HOSPITAL = ['F' => 'femenino', 'M' => 'masculino', 'I' => 'indeterminado', 'O' => 'otro'];

    public const FUENTES_SANGRE = [
        'laboratorio' => 'Resultado de laboratorio',
        'documento' => 'Documento presentado',
        'referido' => 'Referido por el paciente',
    ];

    public const CAMPOS_AMBULATORIO = [
        'sexo' => 'amb_sexo_registrado',
        'sangre' => 'amb_grupo_sanguineo',
        'fuente' => 'amb_fuente_sangre',
    ];

    /** @return array{datos: array<string, string|null>, revision: int} */
    public function leer(int $empresa, int $persona): array
    {
        $registro = Schema::hasTable('persona_perfiles_clinicos') ? $this->perfil($empresa, $persona)->first() : null;

        return $this->resolver($registro, $empresa, $persona);
    }

    /** @param array<string, string|null> $cambios */
    public function guardar(int $empresa, int $persona, int $actor, array $cambios, ?int $revision = null): bool
    {
        // La misma fila coordina la primera escritura desde ambas áreas de atención.
        DB::table('personas')->where('id', $persona)->lockForUpdate()->first(['id']);
        $instalado = Schema::hasTable('persona_perfiles_clinicos');
        $registro = $instalado ? $this->perfil($empresa, $persona)->lockForUpdate()->first() : null;
        $actual = $this->resolver($registro, $empresa, $persona);
        if ($revision !== null && $revision !== $actual['revision']) {
            return false;
        }
        if ($instalado) {
            $ahora = now();
            DB::table('persona_perfiles_clinicos')->upsert([
                'id_empresa' => $empresa, 'id_persona' => $persona, 'id_usuario' => $actor,
                'contenido' => Crypt::encrypt(array_replace($actual['datos'], $cambios)),
                'revision' => $actual['revision'] + 1, 'created_at' => $ahora, 'updated_at' => $ahora,
            ], ['id_empresa', 'id_persona'], ['contenido', 'revision', 'id_usuario', 'updated_at']);
        }

        return true;
    }

    public function completarFichaHospitalaria(int $empresa, object $ficha): void
    {
        $datos = $this->leer($empresa, $ficha->id_persona)['datos'];
        $ficha->sexo_registrado = array_search($datos['sexo'] ?? null, self::SEXO_HOSPITAL, true) ?: null;
        $ficha->grupo_sanguineo = isset($datos['sangre'])
            ? [$datos['sangre'], self::FUENTES_SANGRE[$datos['fuente'] ?? ''] ?? ($datos['fuente'] ?? null)]
            : null;
    }

    private function resolver(?object $registro, int $empresa, int $persona): array
    {
        if ($registro !== null) {
            return ['datos' => Crypt::decrypt($registro->contenido), 'revision' => (int) $registro->revision];
        }

        $ambulatorio = Schema::hasTable('amb_pacientes')
            ? DB::table('amb_pacientes as p')->join('amb_turnos as t', 't.id_paciente', '=', 'p.id')
                ->join('amb_registros as r', 'r.id_turno', '=', 't.id')
                ->where('p.id_empresa', $empresa)->where('t.id_empresa', $empresa)->where('p.id_persona', $persona)
                ->where('r.tipo', 'datos_clinicos')->where('r.incompleto', false)->orderByDesc('r.id')
                ->first(['r.id', 'r.contenido', 'r.created_at'])
            : null;
        $datos = [];
        if ($ambulatorio !== null) {
            $contenido = Crypt::decrypt($ambulatorio->contenido);
            foreach (self::CAMPOS_AMBULATORIO as $campo => $clave) {
                if (array_key_exists($clave, $contenido)) {
                    $datos[$campo] = $contenido[$clave];
                }
            }
            if (! isset($datos['sangre'])) {
                $datos['fuente'] = null;
            }
        }

        $estancias = Schema::hasTable('hosp_estancias')
            ? DB::table('hosp_estancias')->where('id_empresa', $empresa)->where('id_persona', $persona)
                ->orderByDesc('ingreso_at')->orderByDesc('id')
            : null;
        $sexo = $estancias === null ? null : (clone $estancias)->whereNotNull('sexo_registrado')->first(['id', 'ingreso_at', 'sexo_registrado']);
        $sangre = $estancias === null ? null : (clone $estancias)->whereNotNull('grupo_sanguineo')->first(['id', 'ingreso_at', 'grupo_sanguineo']);
        if ($sexo !== null && (! array_key_exists('sexo', $datos) || $sexo->ingreso_at > $ambulatorio->created_at)) {
            $datos['sexo'] = self::SEXO_HOSPITAL[$sexo->sexo_registrado] ?? null;
        }
        if ($sangre !== null && (! array_key_exists('sangre', $datos) || $sangre->ingreso_at > $ambulatorio->created_at)) {
            [$datos['sangre'], $datos['fuente']] = Crypt::decrypt($sangre->grupo_sanguineo);
        }

        $revision = $datos === [] ? 0 : crc32(implode(':', [$ambulatorio->id ?? 0, $sexo->id ?? 0, $sangre->id ?? 0]));

        return ['datos' => $datos, 'revision' => $revision];
    }

    private function perfil(int $empresa, int $persona): Builder
    {
        return DB::table('persona_perfiles_clinicos')->where('id_empresa', $empresa)->where('id_persona', $persona);
    }
}
