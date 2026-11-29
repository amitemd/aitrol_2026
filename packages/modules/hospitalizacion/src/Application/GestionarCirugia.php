<?php

namespace Aitrol\Hospitalizacion\Application;

use Aitrol\Hospitalizacion\Domain\FlujoCirugia as Flujo;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\CirugiaSql;
use App\Services\EmpresaActiva;
use Illuminate\Support\Carbon;
use Illuminate\Validation\ValidationException;

final class GestionarCirugia
{
    public function __construct(private EmpresaActiva $empresa, private CirugiaSql $cirugia) {}

    public function crearQuirofano(string $nombre): void
    {
        $this->empresa->transaccion(function () use ($nombre): void {
            $empresa = $this->empresa->id();
            $nombre = mb_strtoupper(trim($nombre));
            if ($this->cirugia->quirofanos($empresa)->where('nombre', $nombre)->exists()) {
                throw ValidationException::withMessages(['nombre' => 'Ya existe un quirófano con ese nombre.']);
            }
            $this->cirugia->quirofanos($empresa)->insert(['id_empresa' => $empresa, 'nombre' => $nombre]);
        });
    }

    public function programar(array $datos, int $actor, ?int $id = null): int
    {
        return $this->empresa->transaccion(function () use ($datos, $actor, $id): int {
            $empresa = $this->empresa->id();
            $previo = $id === null ? null : $this->cirugia->caso($empresa, $id);
            if ($previo === null && ($envio = $this->cirugia->envio($empresa, $datos['clave'])) !== null) {
                return $envio;
            }
            if ($previo !== null && $previo->estado !== 'programada') {
                throw ValidationException::withMessages(['estado' => 'Solo puedes reprogramar una cirugía pendiente de preparación.']);
            }
            $estancia = (int) ($previo->id_estancia ?? $datos['estancia']);
            $recursos = $this->recursos($empresa, $estancia, $datos);
            $inicio = Carbon::parse($datos['inicio'], config('auditoria.zona_horaria'));
            $agenda = $recursos + $this->bloque($inicio, $datos);
            if ($this->cirugia->cruce($empresa, (object) $agenda, $id)) {
                throw ValidationException::withMessages(['inicio' => 'El quirófano, el paciente o un profesional ya tiene una cirugía en ese horario.']);
            }
            if ($id !== null) {
                $this->cirugia->actualizar($empresa, $id, $agenda);
            } else {
                $id = $this->cirugia->insertar($agenda + [
                    'id_empresa' => $empresa, 'clave' => $datos['clave'],
                    'estado' => 'programada', 'prioridad' => $datos['prioridad'],
                ], [
                    'procedimiento' => $datos['procedimiento'], 'indicacion' => $datos['indicacion'] ?? null,
                    'sitio' => $datos['sitio'] ?? null,
                ]);
            }
            $detalle = 'Procedimiento '.$inicio->format('d/m/Y H:i').' · Quirófano #'.$agenda['id_quirofano']
                .' · Preparación '.$agenda['preparacion'].' min · Cirugía '.$agenda['duracion'].' min · Limpieza '.$agenda['limpieza'].' min';
            if ($previo !== null) {
                $detalle .= ' · '.$datos['detalle'];
            }
            $this->cirugia->registrarEvento($id, $actor, $previo === null ? 'programada' : 'reprogramada', $detalle);

            return $id;
        });
    }

    public function disponibilidad(array $datos): array
    {
        $empresa = $this->empresa->id();
        $recursos = $this->recursos($empresa, (int) $datos['estancia'], $datos);
        $hora = Carbon::parse($datos['inicio'], config('auditoria.zona_horaria'));
        $opciones = [];
        for ($paso = 0; $paso < 8 && count($opciones) < 4; $paso++) {
            $bloque = $recursos + $this->bloque($hora, $datos);
            if (! $this->cirugia->cruce($empresa, (object) $bloque, null)) {
                $opciones[] = ['hora' => $hora->format('Y-m-d\TH:i'), 'etiqueta' => $hora->format('d/m/Y H:i')];
            }
            $hora->addMinutes(30);
        }

        return $opciones;
    }

    public function avanzar(int $id, int $actor, string $destino, bool $verificado, string $detalle): void
    {
        $this->empresa->transaccion(function () use ($id, $actor, $destino, $verificado, $detalle): void {
            $empresa = $this->empresa->id();
            $caso = $this->cirugia->caso($empresa, $id);
            $permitido = (Flujo::SIGUIENTE[$caso->estado] ?? null) === $destino
                || ($destino === 'cancelada' && in_array($caso->estado, ['programada', 'preparacion'], true));
            if (! $permitido) {
                throw ValidationException::withMessages(['estado' => 'El caso ya cambió de etapa. Abre la ficha actualizada.']);
            }
            if (in_array($destino, ['preparacion', 'anestesia'], true)
                && ! $this->cirugia->estancias($empresa)->where('e.id', $caso->id_estancia)->exists()) {
                throw ValidationException::withMessages(['estado' => 'La estancia está cerrada. Revisa la programación.']);
            }
            if (isset(Flujo::CONFIRMACIONES[$destino])) {
                if (! $verificado) {
                    throw ValidationException::withMessages(['verificado' => 'Registra la verificación de seguridad de esta etapa.']);
                }
                $detalle = Flujo::CONFIRMACIONES[$destino]."\n".$detalle;
            }
            if ($destino === 'anestesia' && $this->cirugia->ocupado($empresa, $caso)) {
                throw ValidationException::withMessages(['estado' => 'El quirófano, el paciente o un profesional está ocupado en otro caso.']);
            }
            $this->cirugia->actualizar($empresa, $id, ['estado' => $destino]);
            $this->cirugia->registrarEvento($id, $actor, $destino, $detalle);
        });
    }

    private function recursos(int $empresa, int $estancia, array $datos): array
    {
        if (! $this->cirugia->estancias($empresa)->where('e.id', $estancia)->exists()) {
            throw ValidationException::withMessages(['estancia' => 'Selecciona una estancia activa de la empresa.']);
        }
        if (! $this->cirugia->quirofanos($empresa)->where('id', $datos['quirofano'])->exists()) {
            throw ValidationException::withMessages(['quirofano' => 'Selecciona un quirófano de la empresa.']);
        }
        if ($this->cirugia->profesionales($empresa)->whereIn('id', [$datos['cirujano'], $datos['anestesia']])->count() !== 2) {
            throw ValidationException::withMessages(['cirujano' => 'Selecciona dos profesionales activos y distintos de la empresa.']);
        }

        return [
            'id_estancia' => $estancia, 'id_quirofano' => (int) $datos['quirofano'],
            'id_cirujano' => (int) $datos['cirujano'], 'id_anestesia' => (int) $datos['anestesia'],
        ];
    }

    private function bloque(Carbon $inicio, array $datos): array
    {
        $preparacion = (int) $datos['preparacion'];
        $duracion = (int) $datos['duracion'];
        $limpieza = (int) $datos['limpieza'];
        $zona = config('app.timezone');

        return [
            'inicio' => $inicio->copy()->subMinutes($preparacion)->timezone($zona)->toDateTimeString(),
            'fin' => $inicio->copy()->addMinutes($duracion + $limpieza)->timezone($zona)->toDateTimeString(),
            'preparacion' => $preparacion, 'duracion' => $duracion, 'limpieza' => $limpieza,
        ];
    }
}
