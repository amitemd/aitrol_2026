<?php

namespace Aitrol\Ambulatorio\Application;

use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use App\Models\Persona;
use App\Models\User;
use App\Services\Accesos;
use App\Services\EmpresaActiva;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Arr;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use stdClass;

final class AtencionAmbulatoria
{
    public function __construct(private EmpresaActiva $empresa, private Accesos $accesos) {}

    public function turnos(): Builder
    {
        return DB::table('amb_turnos as t')->where('t.id_empresa', $this->empresa->id());
    }

    public function agenda(): Builder
    {
        return $this->turnos()
            ->join('amb_pacientes as pa', function ($join): void {
                $join->on('pa.id', '=', 't.id_paciente')->on('pa.id_empresa', '=', 't.id_empresa');
            })
            ->join('personas as p', 'p.id', '=', 'pa.id_persona')
            ->join('users as u', 'u.id', '=', 't.id_profesional')
            ->select('t.*', 'p.identificacion', 'p.nombre', 'p.apellido', 'p.fecha_nacimiento', 'u.name as profesional');
    }

    public function profesionales(): Collection
    {
        return User::query()->where('id_empresa', $this->empresa->id())->where('activo', true)
            ->orderBy('name')->get(['id', 'name', 'id_empresa', 'is_admin'])
            ->filter(fn (User $usuario): bool => $this->esClinico($usuario));
    }

    public function persona(int $tipo, string $documento): ?Persona
    {
        return Persona::query()->where('id_tipo_identificacion', $tipo)->where('identificacion', $documento)->first();
    }

    public function agendar(array $datos, User $usuario): void
    {
        $this->empresa->transaccion(function () use ($datos, $usuario): void {
            $idEmpresa = $this->empresa->id();
            $profesional = User::query()->where('id_empresa', $idEmpresa)->where('activo', true)->find($datos['id_profesional']);
            if ($profesional === null || ! $this->esClinico($profesional)) {
                throw ValidationException::withMessages(['id_profesional' => 'Selecciona un profesional activo con permiso clínico.']);
            }

            $documento = ['id_tipo_identificacion' => $datos['tipo_documento'], 'identificacion' => $datos['amb_documento']];
            $persona = $this->persona($datos['tipo_documento'], $datos['amb_documento']);
            if ($persona === null) {
                if (blank($datos['amb_nombre'] ?? null)) {
                    throw ValidationException::withMessages(['amb_nombre' => 'Ingresa el nombre del paciente nuevo.']);
                }
                $persona = Persona::buscarOCrearConBloqueo($documento, [
                    'nombre' => $datos['amb_nombre'], 'apellido' => $datos['amb_apellido'] ?? null,
                    'fecha_nacimiento' => $datos['amb_nacimiento'] ?? null,
                ]);
            }

            $paciente = DB::table('amb_pacientes')->where('id_empresa', $idEmpresa)->where('id_persona', $persona->id)->value('id');
            $paciente ??= DB::table('amb_pacientes')->insertGetId([
                'id_empresa' => $idEmpresa, 'id_persona' => $persona->id,
                'created_at' => now(), 'updated_at' => now(),
            ]);

            $cruce = $this->turnos()->whereNotIn('t.estado', ['cancelado', 'ausente'])
                ->where('t.inicio', '<', $datos['fin'])->where('t.fin', '>', $datos['inicio'])
                ->where(function (Builder $query) use ($datos, $paciente): void {
                    $query->where('t.id_profesional', $datos['id_profesional'])->orWhere('t.id_paciente', $paciente);
                    if (filled($datos['consultorio'] ?? null)) {
                        $query->orWhere('t.consultorio', $datos['consultorio']);
                    }
                })->exists();
            if ($cruce) {
                throw ValidationException::withMessages(['inicio' => 'El paciente, el profesional o el consultorio ya tiene un turno en ese horario.']);
            }

            $turno = DB::table('amb_turnos')->insertGetId(Arr::only($datos, ['id_profesional', 'inicio', 'fin', 'tipo', 'consultorio', 'especialidad', 'seguro']) + [
                'id_empresa' => $idEmpresa, 'id_creador' => $usuario->id, 'id_paciente' => $paciente,
                'estado' => 'agendado', 'created_at' => now(), 'updated_at' => now(),
            ]);
            $this->bitacora($turno, $usuario->id, 'agendado');
        });
    }

    public function transicion(int $id, string $estado, User $usuario, bool $clinica): void
    {
        DB::transaction(function () use ($id, $estado, $usuario, $clinica): void {
            $turno = $this->turnos()->where('t.id', $id)->lockForUpdate()->first();
            abort_if($turno === null, 404);
            if ($clinica) {
                abort_unless($this->responsable($usuario, $turno), 403);
            }
            if ($turno->estado === $estado) {
                return;
            }

            $pasos = $clinica ? FlujoAmbulatorio::ATENCION : FlujoAmbulatorio::RECEPCION;
            if (! isset($pasos[$turno->estado][$estado])) {
                throw ValidationException::withMessages(['estado' => 'El estado del turno cambió. Revisa la acción disponible.']);
            }

            if ($estado === 'atendido' && ! DB::table('amb_registros')->where('id_turno', $id)
                ->where('tipo', $turno->tipo)->exists()) {
                throw ValidationException::withMessages(['estado' => 'Registra la nota de consulta o el informe del procedimiento antes de cerrar.']);
            }

            DB::table('amb_turnos')->where('id', $id)->update(['estado' => $estado, 'updated_at' => now()]);
            $this->bitacora($id, $usuario->id, $estado);
        }, 3);
    }

    public function responsable(User $usuario, stdClass $turno): bool
    {
        return $usuario->is_admin || (int) $turno->id_profesional === (int) $usuario->id;
    }

    public function historico(int $paciente): Builder
    {
        return $this->turnos()->where('t.id_paciente', $paciente)
            ->join('amb_registros as r', 'r.id_turno', '=', 't.id');
    }

    public function registrar(int $id, User $usuario, string $tipo, array $contenido, ?int $orden, string $clave): void
    {
        DB::transaction(function () use ($id, $usuario, $tipo, $contenido, $orden, $clave): void {
            $turno = $this->turnos()->where('t.id', $id)->lockForUpdate()->first();
            abort_if($turno === null, 404);
            abort_unless($this->responsable($usuario, $turno), 403);

            $registros = DB::table('amb_registros')->where('id_turno', $id);
            if ((clone $registros)->where('clave', $clave)->where('id_usuario', $usuario->id)->exists()) {
                return;
            }

            if (! FlujoAmbulatorio::permiteRegistro($turno->estado, $tipo)) {
                throw ValidationException::withMessages(['tipo_registro' => 'El estado actual del turno no permite agregar este registro.']);
            }

            if ($orden !== null) {
                $registro = (clone $registros)->where('id', $orden)->where('tipo', FlujoAmbulatorio::RESULTADOS[$tipo])->exists();
                if (! $registro || (clone $registros)->where('id_orden', $orden)->exists()) {
                    throw ValidationException::withMessages(['id_orden' => 'Selecciona una orden pendiente de esta atención.']);
                }
            }

            DB::table('amb_registros')->insert([
                'id_turno' => $id, 'id_usuario' => $usuario->id, 'tipo' => $tipo, 'id_orden' => $orden,
                'clave' => $clave, 'contenido' => Crypt::encrypt($contenido), 'created_at' => now(),
            ]);
        }, 3);
    }

    private function esClinico(User $usuario): bool
    {
        return $this->accesos->permite($usuario, 'ambulatorio.index', 'leer')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'leer')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'escribir')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'actualizar');
    }

    private function bitacora(int $turno, int $usuario, string $estado): void
    {
        DB::table('amb_transiciones')->insert([
            'id_turno' => $turno, 'id_usuario' => $usuario, 'estado' => $estado, 'created_at' => now(),
        ]);
    }
}
