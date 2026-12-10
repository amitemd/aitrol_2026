<?php

namespace Aitrol\Ambulatorio\Application;

use Aitrol\Ambulatorio\Domain\AntecedentesClinicos;
use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Aitrol\Ambulatorio\Domain\ReglaAmbulatoria;
use Aitrol\Ambulatorio\Domain\RepositorioAmbulatorio;
use Aitrol\Ambulatorio\Domain\TurnoAmbulatorio;

final class AtencionAmbulatoria
{
    public function __construct(private RepositorioAmbulatorio $repositorio) {}

    public function agendar(int $empresa, int $actor, array $datos): void
    {
        $this->repositorio->transaccion(function () use ($empresa, $actor, $datos): void {
            $clave = $datos['clave_reserva'] ?? null;
            $recursos = TurnoAmbulatorio::recursos((int) $datos['id_profesional'], $datos['consultorio'] ?? null);
            $recursos[] = $this->recursoPaciente($datos);
            if ($clave !== null) {
                $recursos[] = 'reserva:'.hash('sha256', $actor.':'.$clave);
            }
            $this->repositorio->bloquearRecursos($empresa, $recursos);

            if ($clave !== null) {
                $huella = $this->huellaReserva($datos);
                $anterior = $this->repositorio->reserva($empresa, $actor, $clave);
                if ($anterior !== null) {
                    if (! hash_equals($anterior, $huella)) {
                        throw new ReglaAmbulatoria('clave_reserva', 'La solicitud de reserva ya se utilizó con otros datos. Abre un nuevo turno.');
                    }

                    return;
                }
                $datos['huella_reserva'] = $huella;
            }

            $paciente = $this->repositorio->paciente($empresa, $datos);
            if ($paciente === null) {
                throw new ReglaAmbulatoria('amb_nombre', 'Ingresa el nombre del paciente nuevo.');
            }

            $this->comprobarCruce($empresa, $paciente, $datos);
            $turno = $this->repositorio->crearTurno($empresa, $actor, $paciente, $datos);
            $this->repositorio->bitacora($turno, $actor, 'agendado');
        });
    }

    public function reprogramar(int $empresa, int $actor, int $id, int $revision, array $horario): void
    {
        $anterior = $this->obtenerTurno($empresa, $id);
        $documento = $this->repositorio->documentoPaciente($empresa, $anterior->paciente);
        $this->repositorio->transaccion(function () use ($empresa, $actor, $id, $revision, $horario, $anterior, $documento): void {
            $this->repositorio->bloquearRecursos($empresa, [
                ...TurnoAmbulatorio::recursos($anterior->profesional, $anterior->consultorio),
                ...TurnoAmbulatorio::recursos((int) $horario['id_profesional'], $horario['consultorio'] ?? null),
                $this->recursoPaciente($documento),
            ]);
            $turno = $this->obtenerTurno($empresa, $id, true);
            if ($turno->revision !== $anterior->revision || $turno->revision !== $revision || ! in_array($turno->estado, ['agendado', 'confirmado'], true)) {
                throw new ReglaAmbulatoria('revision', 'El turno cambió. Actualiza la agenda y vuelve a intentarlo.');
            }
            $this->comprobarCruce($empresa, $turno->paciente, $horario, $id);
            $this->repositorio->actualizarTurno($empresa, $turno, $horario + ['estado' => 'agendado']);
            $this->repositorio->bitacora($id, $actor, 'reprogramado', [
                'anterior' => ['inicio' => $turno->inicio, 'fin' => $turno->fin, 'id_profesional' => $turno->profesional, 'consultorio' => $turno->consultorio],
                'nuevo' => $horario,
            ]);
        });
    }

    public function transicion(int $empresa, int $id, string $estado, int $actor, bool $administrador, bool $clinica): void
    {
        $this->repositorio->transaccion(function () use ($empresa, $id, $estado, $actor, $administrador, $clinica): void {
            $turno = $this->obtenerTurno($empresa, $id, true);
            if ($clinica) {
                $this->autorizarResponsable($turno, $actor, $administrador);
            }
            if ($turno->estado === $estado) {
                return;
            }

            if (! $turno->permiteTransicion($estado, $clinica)) {
                throw new ReglaAmbulatoria('estado', 'El estado del turno cambió. Revisa la acción disponible.');
            }

            if ($estado === 'atendido' && ! $this->repositorio->tieneRegistro($id, $turno->tipo)) {
                throw new ReglaAmbulatoria('estado', 'Registra la nota de consulta o el informe del procedimiento antes de cerrar.');
            }

            $this->repositorio->actualizarTurno($empresa, $turno, ['estado' => $estado]);
            $this->repositorio->bitacora($id, $actor, $estado);
        });
    }

    public function registrar(int $empresa, int $id, int $actor, bool $administrador, string $tipo, array $contenido, ?int $orden, string $clave, ?array $adjunto, ?int $procedimiento, bool $triajeDelegado = false): void
    {
        $this->repositorio->transaccion(function () use ($empresa, $id, $actor, $administrador, $tipo, $contenido, $orden, $clave, $adjunto, $procedimiento, $triajeDelegado): void {
            $turno = $this->obtenerTurno($empresa, $id, true);
            if ($tipo !== 'triaje' || ! $triajeDelegado) {
                $this->autorizarResponsable($turno, $actor, $administrador);
            }

            $previo = $this->repositorio->registroPrevio($id, $actor, $clave);
            if ($previo !== null) {
                $huella = $adjunto === null ? null : hash('sha256', $adjunto['bytes']);
                if ($previo['tipo'] !== $tipo || $previo['orden'] !== $orden || $previo['procedimiento'] !== $procedimiento
                    || $previo['contenido'] != $contenido || $previo['adjunto'] !== $huella) {
                    throw new ReglaAmbulatoria('clave', 'El registro ya fue guardado con otros datos. Recarga la sección antes de corregirlo.');
                }

                return;
            }

            if (! $turno->permiteRegistro($tipo)) {
                throw new ReglaAmbulatoria('tipo_registro', 'El estado actual del turno no permite agregar este registro.');
            }

            if ($tipo === 'cobertura' && $this->repositorio->revisionCobertura($id) !== (int) ($contenido['amb_revision_cobertura'] ?? -1)) {
                throw new ReglaAmbulatoria('amb_revision_cobertura', 'La cobertura cambió en otra ventana. Recarga la ficha y revisa los datos antes de guardar.');
            }

            if ($tipo === 'datos_clinicos' && ! $this->repositorio->actualizarDatosClinicos($empresa, $turno->paciente, $actor, $contenido)) {
                throw new ReglaAmbulatoria('amb_revision_datos_clinicos', 'Los datos clínicos cambiaron en otra atención. Recarga la ficha antes de guardar.');
            }

            if ($orden !== null && (! isset(FlujoAmbulatorio::RESULTADOS[$tipo])
                || ! $this->repositorio->ordenPendiente($id, $orden, FlujoAmbulatorio::RESULTADOS[$tipo]))) {
                throw new ReglaAmbulatoria('id_orden', 'Selecciona una orden pendiente de esta atención.');
            }

            if (in_array($tipo, FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO, true)
                && ($procedimiento === null || ! $this->repositorio->pertenece($id, $procedimiento, 'procedimiento'))) {
                throw new ReglaAmbulatoria('id_procedimiento', 'Selecciona un procedimiento de esta atención.');
            }

            $this->repositorio->crearRegistro($id, $actor, $tipo, $contenido, $orden, $clave, $adjunto, $procedimiento);
        });
    }

    public function ultimaNota(int $turno, int $actor, string $tipo, ?string $clave = null): ?array
    {
        return $this->repositorio->ultimaNota($turno, $actor, $tipo, $clave);
    }

    public function guardarAntecedente(int $empresa, int $turno, int $actor, bool $administrador, string $categoria, int $revision, string $clave, array $contenido): void
    {
        $this->repositorio->transaccion(function () use ($empresa, $turno, $actor, $administrador, $categoria, $revision, $clave, $contenido): void {
            $cita = $this->obtenerTurno($empresa, $turno, true);
            $this->autorizarResponsable($cita, $actor, $administrador);
            if (! AntecedentesClinicos::editable($cita->estado)) {
                throw new ReglaAmbulatoria('categoria', 'El turno no permite modificar antecedentes.');
            }
            $this->repositorio->bloquearRecursos($empresa, ['antecedente:'.$cita->paciente.':'.$categoria]);
            $previo = $this->repositorio->registroPrevio($turno, $actor, $clave);
            if ($previo !== null && $previo['tipo'] === 'antecedentes' && $previo['contenido'] === $contenido) {
                return;
            }
            if ($previo !== null || $this->repositorio->revisionAntecedente($empresa, $cita->paciente, $categoria) !== $revision) {
                throw new ReglaAmbulatoria('revision', 'El antecedente cambió en otra ventana. Recarga la ficha antes de modificarlo.');
            }

            $this->repositorio->crearRegistro($turno, $actor, 'antecedentes', $contenido, null, $clave, null, null, $categoria);
        });
    }

    /** @return array{revision:int, incompleto:bool} */
    public function autoguardar(int $empresa, int $id, int $actor, bool $administrador, string $tipo, string $clave, int $revision, array $contenido): array
    {
        return $this->repositorio->transaccion(function () use ($empresa, $id, $actor, $administrador, $tipo, $clave, $revision, $contenido): array {
            $turno = $this->obtenerTurno($empresa, $id, true);
            $this->autorizarResponsable($turno, $actor, $administrador);
            if (! isset(FlujoAmbulatorio::NOTAS_AUTOGUARDADAS[$tipo]) || ! $turno->permiteRegistro($tipo)) {
                throw new ReglaAmbulatoria('tipo_registro', 'El estado del turno no permite editar esta nota.');
            }

            $anterior = $this->repositorio->ultimaNota($id, $actor, $tipo);
            if ($tipo === 'receta' && $revision > 0 && ($anterior['clave'] ?? null) !== $clave) {
                $anterior = $this->repositorio->ultimaNota($id, $actor, $tipo, $clave);
            }
            $mismaNota = $anterior !== null && $anterior['clave'] === $clave;
            $posteriorAlCierre = $turno->estado === 'atendido' && $tipo === 'evolucion';
            $anteriorEditable = $anterior !== null && (! $posteriorAlCierre || ($anterior['contenido']['posterior_al_cierre'] ?? false));
            if ($posteriorAlCierre) {
                if ($mismaNota && ! $anteriorEditable) {
                    throw new ReglaAmbulatoria('revision_nota', 'La atención está cerrada. Registra los cambios en una nueva evolución.');
                }
                $contenido['posterior_al_cierre'] = true;
            }
            $camposObligatorios = match ($tipo) {
                'consulta' => ['amb_motivo', 'amb_diagnostico', 'amb_plan'],
                'receta' => [...FlujoAmbulatorio::CAMPOS_RECETA,
                    ...(($contenido['amb_frecuencia_tipo'] ?? '') === 'personalizada' ? ['amb_frecuencia', 'amb_total_tomas'] : ['amb_intervalo_horas'])],
                default => ['amb_titulo', 'amb_detalle'],
            };
            $incompleto = array_any($camposObligatorios, fn (string $campo): bool => ($contenido[$campo] ?? '') === '');

            $entradaAnterior = $mismaNota ? $anterior['contenido'] : [];
            if ($tipo === 'receta') {
                $entradaAnterior = array_intersect_key($entradaAnterior, $contenido);
            }
            if ($tipo === 'consulta') {
                $contenido += array_intersect_key($entradaAnterior, ['amb_tipo_diagnostico' => true]);
            }
            if ($mismaNota && $anterior['revision'] === $revision + 1 && $entradaAnterior === $contenido) {
                return ['revision' => $anterior['revision'], 'incompleto' => $anterior['incompleto']];
            }
            if ($mismaNota ? $anterior['revision'] !== $revision
                : ($revision !== 0 || ($anteriorEditable && ($tipo === 'consulta' || $anterior['incompleto']))
                    || $this->repositorio->registroPrevio($id, $actor, $clave) !== null)) {
                throw new ReglaAmbulatoria('revision_nota', 'La nota cambió en otra ventana. Copia el texto pendiente antes de recargar para recuperar la versión guardada.');
            }

            if ($tipo === 'receta' && $contenido['amb_medicamento'] !== '') {
                $anteriorMedicamento = ($entradaAnterior['amb_medicamento'] ?? null) === $contenido['amb_medicamento']
                    ? ($anterior['contenido']['medicamento'] ?? null) : null;
                $contenido['medicamento'] = $anteriorMedicamento !== null && ($incompleto || $anteriorMedicamento['producto'] !== null)
                    ? $anteriorMedicamento
                    : $this->repositorio->medicamentoParaReceta($empresa, $actor, $contenido['amb_medicamento'], ! $incompleto);
                $contenido['amb_titulo'] = $contenido['medicamento']['nombre'];
            }

            $this->repositorio->guardarNota($id, $actor, $tipo, $clave, $revision + 1, $contenido, $incompleto);

            return ['revision' => $revision + 1, 'incompleto' => $incompleto];
        });
    }

    public function retirarReceta(int $empresa, int $turno, int $registro, int $actor, bool $administrador): void
    {
        $this->repositorio->transaccion(function () use ($empresa, $turno, $registro, $actor, $administrador): void {
            $cita = $this->obtenerTurno($empresa, $turno, true);
            $this->autorizarResponsable($cita, $actor, $administrador);
            if (! $cita->permiteRegistro('receta')) {
                throw new ReglaAmbulatoria('receta', 'Solo puedes eliminar medicamentos mientras la atención esté en curso.');
            }

            $this->repositorio->retirarReceta($turno, $registro, $actor, $administrador);
        });
    }

    private function obtenerTurno(int $empresa, int $id, bool $bloquear = false): TurnoAmbulatorio
    {
        $turno = $this->repositorio->turno($empresa, $id, $bloquear);
        if ($turno === null) {
            throw new ReglaAmbulatoria(ReglaAmbulatoria::NO_ENCONTRADO, 'El turno no está disponible.');
        }

        return $turno;
    }

    private function autorizarResponsable(TurnoAmbulatorio $turno, int $actor, bool $administrador): void
    {
        if (! $administrador && $turno->profesional !== $actor) {
            throw new ReglaAmbulatoria(ReglaAmbulatoria::ESCRITURA_DENEGADA, 'El turno está asignado a otro profesional.');
        }
    }

    private function comprobarCruce(int $empresa, int $paciente, array $horario, ?int $excepto = null): void
    {
        if ($this->repositorio->cruce($empresa, $paciente, $horario, $excepto)) {
            throw new ReglaAmbulatoria('inicio', 'El paciente, el profesional o el consultorio ya tiene un turno en ese horario.');
        }
    }

    private function recursoPaciente(array $datos): string
    {
        return 'paciente:'.hash('sha256', (int) $datos['tipo_documento'].':'.mb_strtoupper($datos['amb_documento']));
    }

    private function huellaReserva(array $datos): string
    {
        ksort($datos);

        return hash('sha256', json_encode($datos, JSON_THROW_ON_ERROR));
    }
}
