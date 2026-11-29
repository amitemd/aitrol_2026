<?php

namespace Aitrol\Hospitalizacion\Application;

use Aitrol\Hospitalizacion\Domain\FlujoHospitalario;
use Aitrol\Hospitalizacion\Domain\RepositorioHospitalario;
use App\Models\Persona;
use App\Models\User;
use App\Services\EmpresaActiva;
use App\Services\PerfilClinicoPersona;
use Illuminate\Validation\ValidationException;

final class AtencionHospitalaria
{
    public function __construct(private RepositorioHospitalario $repositorio, private EmpresaActiva $empresa, private PerfilClinicoPersona $perfilClinico) {}

    public function crearHabitacion(string $unidad, string $nombre, string $tipo): void
    {
        $this->empresa->transaccion(function () use ($unidad, $nombre, $tipo): void {
            if (! $this->repositorio->crearHabitacion($this->empresa->id(), $unidad, $nombre, $tipo)) {
                throw ValidationException::withMessages(['nombre_habitacion' => 'Ya hay una sala o habitación con ese nombre en la unidad.']);
            }
        });
    }

    /** @param array{unidad: string, habitacion?: string, id_habitacion?: int|null, codigo: string} $datos */
    public function crearCama(array $datos): void
    {
        $this->empresa->transaccion(function () use ($datos): void {
            $empresa = $this->empresa->id();
            if (isset($datos['id_habitacion'])) {
                $habitacion = $this->repositorio->habitacion($empresa, $datos['id_habitacion']);
                if ($habitacion === null || $habitacion->unidad !== $datos['unidad']) {
                    throw ValidationException::withMessages(['id_habitacion' => 'Selecciona una sala o habitación de la unidad indicada.']);
                }
                $datos['habitacion'] = $habitacion->nombre;
            }
            if (! $this->repositorio->crearCama($empresa, $datos)) {
                throw ValidationException::withMessages(['codigo' => 'Ya existe una cama con ese código en la habitación y unidad indicadas.']);
            }
        });
    }

    public function estadoCama(int $cama, string $estado): void
    {
        $this->empresa->transaccion(function () use ($cama, $estado): void {
            $this->repositorio->cama($this->empresa->id(), $cama);
            if ($this->repositorio->camaOcupada($cama)) {
                throw ValidationException::withMessages(['estado' => 'Primero traslada o egresa al paciente que ocupa la cama.']);
            }
            $this->repositorio->estadoCama($cama, $estado);
        });
    }

    /**
     * @param array{tipo_documento: int, hosp_documento: string, hosp_nombre?: string|null, hosp_apellido?: string|null,
     * hosp_nacimiento?: string|null, unidad: string, id_cama?: int|null, id_responsable?: int|null, procedencia: string,
     * hosp_motivo: string, hosp_sexo?: string|null, hosp_sangre?: string|null, hosp_sangre_fuente?: string|null} $datos
     */
    public function admitir(int $actor, array $datos): int
    {
        return $this->empresa->transaccion(function () use ($actor, $datos): int {
            $empresa = $this->empresa->id();
            $cama = isset($datos['id_cama']) ? $this->camaDisponible($empresa, $datos['id_cama']) : null;
            if ($cama !== null && $cama->unidad !== $datos['unidad']) {
                throw ValidationException::withMessages(['id_cama' => 'Selecciona una cama de la unidad de ingreso.']);
            }
            if (isset($datos['id_responsable']) && ! User::query()->whereKey($datos['id_responsable'])->where('id_empresa', $empresa)->where('activo', true)->exists()) {
                throw ValidationException::withMessages(['id_responsable' => 'Selecciona un responsable activo de la empresa.']);
            }

            $documento = ['id_tipo_identificacion' => $datos['tipo_documento'], 'identificacion' => $datos['hosp_documento']];
            $persona = Persona::query()->where($documento)->first();
            if ($persona === null) {
                if (blank($datos['hosp_nombre'] ?? null)) {
                    throw ValidationException::withMessages(['hosp_nombre' => 'Ingresa los nombres para registrar al paciente nuevo.']);
                }
                $persona = Persona::buscarOCrearConBloqueo($documento, [
                    'nombre' => $datos['hosp_nombre'],
                    'apellido' => $datos['hosp_apellido'] ?? null,
                    'fecha_nacimiento' => $datos['hosp_nacimiento'] ?? null,
                ]);
            }
            if ($this->repositorio->estanciaActiva($empresa, $persona->id)) {
                throw ValidationException::withMessages(['hosp_documento' => 'El paciente ya tiene una estancia abierta. Usa su ficha para registrar un traslado.']);
            }

            $clinicos = [];
            if (isset($datos['hosp_sexo'])) {
                $clinicos['sexo'] = PerfilClinicoPersona::SEXO_HOSPITAL[$datos['hosp_sexo']];
            }
            if (isset($datos['hosp_sangre'])) {
                $clinicos['sangre'] = $datos['hosp_sangre'];
                $clinicos['fuente'] = $datos['hosp_sangre_fuente'];
            }
            if ($clinicos !== []) {
                $this->perfilClinico->guardar($empresa, $persona->id, $actor, $clinicos);
            }

            return $this->repositorio->admitir($empresa, $persona->id, $actor, $datos['unidad'], $cama?->id, $datos);
        });
    }

    public function trasladar(int $estancia, int $cama, int $actor): void
    {
        $this->empresa->transaccion(function () use ($estancia, $cama, $actor): void {
            $empresa = $this->empresa->id();
            $actual = $this->abierta($empresa, $estancia);
            $destino = $this->camaDisponible($empresa, $cama);
            $this->repositorio->trasladar($actual, $destino, $actor);
        });
    }

    public function egresar(int $estancia, int $actor, string $tipo, string $resumen): void
    {
        $this->empresa->transaccion(function () use ($estancia, $actor, $tipo, $resumen): void {
            $this->repositorio->egresar($this->abierta($this->empresa->id(), $estancia), $actor, $tipo, $resumen);
        });
    }

    /** @param array{clave: string, prioridad: string, hosp_titulo: string, hosp_detalle: string, hosp_campos?: array<string, string|null>} $datos */
    public function solicitar(int $estancia, int $actor, string $area, array $datos): int
    {
        return $this->empresa->transaccion(function () use ($estancia, $actor, $area, $datos): int {
            $actual = $this->abierta($this->empresa->id(), $estancia);
            if (in_array($area, FlujoHospitalario::SERVICIOS_DE_UNIDAD, true) && $actual->unidad !== $area) {
                throw ValidationException::withMessages(['estancia' => 'Selecciona una estancia activa de esta unidad.']);
            }

            return $this->repositorio->crearSolicitud($estancia, $actor, $area, $datos);
        });
    }

    public function avanzar(int $solicitud, string $area, string $estado, int $actor, ?string $detalle): int
    {
        return $this->empresa->transaccion(function () use ($solicitud, $area, $estado, $actor, $detalle): int {
            $actual = $this->repositorio->solicitud($this->empresa->id(), $solicitud);
            abort_unless($actual->area === $area, 404);
            if (! in_array($estado, FlujoHospitalario::TRANSICIONES[$actual->estado], true)) {
                throw ValidationException::withMessages(['estado' => 'La solicitud cambió de estado. Revisa la ficha antes de continuar.']);
            }
            $this->repositorio->avanzarSolicitud($solicitud, $estado, $actor, $detalle);

            return $actual->id_estancia;
        });
    }

    private function abierta(int $empresa, int $estancia): object
    {
        $actual = $this->repositorio->estancia($empresa, $estancia);
        if ($actual->egreso_at !== null) {
            throw ValidationException::withMessages(['estancia' => 'La estancia ya está cerrada.']);
        }

        return $actual;
    }

    private function camaDisponible(int $empresa, int $cama): object
    {
        $destino = $this->repositorio->cama($empresa, $cama);
        if ($destino->estado !== 'disponible' || $this->repositorio->camaOcupada($cama)) {
            throw ValidationException::withMessages(['id_cama' => 'La cama ya no está disponible. Selecciona otra cama.']);
        }

        return $destino;
    }
}
