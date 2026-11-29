<?php

namespace Aitrol\Ambulatorio\Infrastructure\Persistence;

use Aitrol\Ambulatorio\Domain\RepositorioAmbulatorio;
use Aitrol\Ambulatorio\Domain\TurnoAmbulatorio;
use App\Models\Persona;
use Closure;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;

final class RepositorioAmbulatorioSql implements RepositorioAmbulatorio
{
    public function transaccion(Closure $operacion): mixed
    {
        return DB::transaction($operacion, 5);
    }

    public function bloquearRecursos(int $empresa, array $recursos): void
    {
        $recursos = array_unique($recursos);
        sort($recursos, SORT_STRING);

        foreach ($recursos as $recurso) {
            $clave = ['id_empresa' => $empresa, 'recurso' => $recurso];
            // El upsert toma un bloqueo exclusivo incluso cuando la fila de coordinación ya existe.
            DB::table('amb_recursos_agenda')->upsert($clave, ['id_empresa', 'recurso'], ['recurso']);
        }
    }

    public function paciente(int $empresa, array $datos): ?int
    {
        $documento = ['id_tipo_identificacion' => $datos['tipo_documento'], 'identificacion' => $datos['amb_documento']];
        $editar = (bool) ($datos['editar_persona'] ?? false);
        $campos = [
            'amb_nombre' => 'nombre', 'amb_apellido' => 'apellido', 'amb_nacimiento' => 'fecha_nacimiento',
            'amb_telefono' => 'telefono', 'amb_celular' => 'celular', 'amb_email' => 'email',
            'amb_direccion' => 'direccion', 'amb_urbanizacion' => 'urbanizacion', 'amb_etapa' => 'etapa',
            'amb_manzana' => 'manzana', 'amb_villa' => 'villa', 'amb_referencia' => 'referencia',
        ];
        $filiacion = [];
        foreach (array_intersect_key($datos, $campos) as $campo => $valor) {
            $filiacion[$campos[$campo]] = $valor;
        }

        $persona = Persona::query()->where($documento)->when($editar, fn ($consulta) => $consulta->lockForUpdate())->first();
        if ($persona === null) {
            if (blank($filiacion['nombre'] ?? null)) {
                return null;
            }
            $persona = Persona::buscarOCrearConBloqueo($documento, $filiacion);
        } elseif ($editar) {
            $persona->fill($filiacion);
            if ($persona->isDirty()) {
                $persona->save();
            }
        }

        $vinculo = ['id_empresa' => $empresa, 'id_persona' => $persona->id];
        $paciente = DB::table('amb_pacientes')->where($vinculo)->value('id');

        return (int) ($paciente ?? DB::table('amb_pacientes')->insertGetId($vinculo + [
            'created_at' => now(), 'updated_at' => now(),
        ]));
    }

    public function documentoPaciente(int $empresa, int $paciente): array
    {
        return (array) DB::table('amb_pacientes as a')->join('personas as p', 'p.id', '=', 'a.id_persona')
            ->where('a.id_empresa', $empresa)->where('a.id', $paciente)
            ->first(['p.id_tipo_identificacion as tipo_documento', 'p.identificacion as amb_documento']);
    }

    public function reserva(int $empresa, int $actor, string $clave): ?string
    {
        return $this->turnos($empresa)->where('id_creador', $actor)->where('clave_reserva', $clave)->value('huella_reserva');
    }

    public function cruce(int $empresa, int $paciente, array $horario, ?int $excepto = null): bool
    {
        $intervalo = $this->turnos($empresa)->when($excepto !== null, fn (Builder $q) => $q->where('id', '!=', $excepto))
            ->whereNotIn('estado', ['cancelado', 'ausente'])
            ->where('inicio', '<', $horario['fin'])->where('fin', '>', $horario['inicio']);
        if ((clone $intervalo)->where('id_profesional', $horario['id_profesional'])->exists()
            || (clone $intervalo)->where('id_paciente', $paciente)->exists()) {
            return true;
        }

        $sala = TurnoAmbulatorio::sala($horario['consultorio'] ?? null);

        return $sala !== null && $intervalo->whereNotNull('consultorio')->select('id', 'consultorio')->lazyById()
            ->contains(fn (object $turno): bool => TurnoAmbulatorio::sala($turno->consultorio) === $sala);
    }

    public function crearTurno(int $empresa, int $actor, int $paciente, array $datos): int
    {
        return DB::table('amb_turnos')->insertGetId(Arr::only($datos, [
            'id_profesional', 'inicio', 'fin', 'tipo', 'consultorio', 'especialidad', 'seguro', 'clave_reserva', 'huella_reserva', 'cortesia',
        ]) + [
            'id_empresa' => $empresa, 'id_creador' => $actor, 'id_paciente' => $paciente,
            'estado' => 'agendado', 'created_at' => now(), 'updated_at' => now(),
        ]);
    }

    public function turno(int $empresa, int $id, bool $bloquear = false): ?TurnoAmbulatorio
    {
        $fila = $this->turnos($empresa)->where('id', $id)->when($bloquear, fn (Builder $q) => $q->lockForUpdate())->first();

        return $fila === null ? null : new TurnoAmbulatorio(
            (int) $fila->id, (int) $fila->id_profesional, (int) $fila->id_paciente,
            $fila->estado, $fila->tipo, $fila->consultorio, (int) $fila->revision, $fila->inicio, $fila->fin,
        );
    }

    public function actualizarTurno(int $empresa, TurnoAmbulatorio $turno, array $cambios): void
    {
        $this->turnos($empresa)->where('id', $turno->id)->update($cambios + [
            'updated_at' => now(), 'revision' => $turno->revision + 1,
        ]);
    }

    public function bitacora(int $turno, int $actor, string $estado, ?array $detalle = null): void
    {
        DB::table('amb_transiciones')->insert([
            'id_turno' => $turno, 'id_usuario' => $actor, 'estado' => $estado, 'created_at' => now(),
            'detalle' => $detalle === null ? null : Crypt::encrypt($detalle),
        ]);
    }

    public function tieneRegistro(int $turno, string $tipo): bool
    {
        return $this->registros($turno)->where('tipo', $tipo)->where('incompleto', false)->exists();
    }

    public function ultimaNota(int $turno, int $actor, string $tipo): ?array
    {
        $nota = $this->registros($turno)->where('id_usuario', $actor)->where('tipo', $tipo)
            ->whereNotNull('revision_nota')->orderByDesc('id')->first();

        return $nota === null ? null : [
            'clave' => $nota->clave,
            'revision' => (int) $nota->revision_nota,
            'contenido' => Crypt::decrypt($nota->contenido),
            'incompleto' => (bool) $nota->incompleto,
        ];
    }

    public function guardarNota(int $turno, int $actor, string $tipo, string $clave, int $revision, array $contenido, bool $incompleto): void
    {
        $datos = ['contenido' => Crypt::encrypt($contenido), 'revision_nota' => $revision, 'incompleto' => $incompleto];
        if ($revision === 1) {
            DB::table('amb_registros')->insert($datos + [
                'id_turno' => $turno, 'id_usuario' => $actor, 'tipo' => $tipo, 'clave' => $clave, 'created_at' => now(),
            ]);

            return;
        }

        $this->registros($turno)->where('id_usuario', $actor)->where('tipo', $tipo)->where('clave', $clave)->update($datos);
    }

    public function registroPrevio(int $turno, int $actor, string $clave): ?array
    {
        $registro = $this->registros($turno)->where('clave', $clave)->where('id_usuario', $actor)
            ->leftJoin('amb_adjuntos as adjunto', 'adjunto.id_registro', '=', 'amb_registros.id')
            ->first(['amb_registros.*', 'adjunto.huella']);

        return $registro === null ? null : [
            'tipo' => $registro->tipo,
            'orden' => $registro->id_orden === null ? null : (int) $registro->id_orden,
            'procedimiento' => $registro->id_procedimiento === null ? null : (int) $registro->id_procedimiento,
            'contenido' => Crypt::decrypt($registro->contenido),
            'adjunto' => $registro->huella,
        ];
    }

    public function ordenPendiente(int $turno, int $orden, string $tipo): bool
    {
        return $this->pertenece($turno, $orden, $tipo)
            && ! $this->registros($turno)->where('id_orden', $orden)->exists();
    }

    public function pertenece(int $turno, int $registro, string $tipo): bool
    {
        return $this->registros($turno)->where('id', $registro)->where('tipo', $tipo)->exists();
    }

    public function revisionAntecedente(int $empresa, int $paciente, string $categoria): int
    {
        return (int) DB::table('amb_turnos as t')->join('amb_registros as r', 'r.id_turno', '=', 't.id')
            ->where('t.id_empresa', $empresa)->where('t.id_paciente', $paciente)
            ->where('r.categoria_antecedente', $categoria)->max('r.id');
    }

    public function crearRegistro(int $turno, int $actor, string $tipo, array $contenido, ?int $orden, string $clave, ?array $adjunto, ?int $procedimiento, ?string $categoria = null): void
    {
        $registro = DB::table('amb_registros')->insertGetId([
            'id_turno' => $turno, 'id_usuario' => $actor, 'tipo' => $tipo, 'id_orden' => $orden,
            'id_procedimiento' => $procedimiento, 'categoria_antecedente' => $categoria,
            'clave' => $clave, 'contenido' => Crypt::encrypt($contenido), 'created_at' => now(),
        ]);
        if ($adjunto !== null) {
            DB::table('amb_adjuntos')->insert([
                'id_registro' => $registro, 'mime' => $adjunto['mime'],
                'huella' => hash('sha256', $adjunto['bytes']),
                'contenido' => Crypt::encryptString(base64_encode($adjunto['bytes'])),
            ]);
        }
    }

    private function turnos(int $empresa): Builder
    {
        return DB::table('amb_turnos')->where('id_empresa', $empresa);
    }

    private function registros(int $turno): Builder
    {
        return DB::table('amb_registros')->where('id_turno', $turno);
    }
}
