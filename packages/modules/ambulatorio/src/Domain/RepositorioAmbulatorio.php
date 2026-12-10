<?php

namespace Aitrol\Ambulatorio\Domain;

use Closure;

interface RepositorioAmbulatorio
{
    public function transaccion(Closure $operacion): mixed;

    /** @param list<string> $recursos */
    public function bloquearRecursos(int $empresa, array $recursos): void;

    public function paciente(int $empresa, array $datos): ?int;

    /** @return array{tipo_documento:int, amb_documento:string} */
    public function documentoPaciente(int $empresa, int $paciente): array;

    public function reserva(int $empresa, int $actor, string $clave): ?string;

    public function cruce(int $empresa, int $paciente, array $horario, ?int $excepto = null): bool;

    public function crearTurno(int $empresa, int $actor, int $paciente, array $datos): int;

    public function turno(int $empresa, int $id, bool $bloquear = false): ?TurnoAmbulatorio;

    public function actualizarTurno(int $empresa, TurnoAmbulatorio $turno, array $cambios): void;

    public function bitacora(int $turno, int $actor, string $estado, ?array $detalle = null): void;

    public function tieneRegistro(int $turno, string $tipo): bool;

    /** @return array{clave:string, revision:int, contenido:array, incompleto:bool}|null */
    public function ultimaNota(int $turno, int $actor, string $tipo, ?string $clave = null): ?array;

    public function guardarNota(int $turno, int $actor, string $tipo, string $clave, int $revision, array $contenido, bool $incompleto): void;

    public function retirarReceta(int $turno, int $registro, int $actor, bool $administrador): void;

    public function revisionCobertura(int $turno): int;

    public function actualizarDatosClinicos(int $empresa, int $paciente, int $actor, array $contenido): bool;

    /** @return array{nombre:string, referencia:string, producto:?int} */
    public function medicamentoParaReceta(int $empresa, int $actor, string $opcion, bool $vincularProducto): array;

    public function revisionAntecedente(int $empresa, int $paciente, string $categoria): int;

    /** @return array{tipo:string, orden:?int, procedimiento:?int, contenido:array, adjunto:?string}|null */
    public function registroPrevio(int $turno, int $actor, string $clave): ?array;

    public function ordenPendiente(int $turno, int $orden, string $tipo): bool;

    public function pertenece(int $turno, int $registro, string $tipo): bool;

    /** @param array{mime:string, bytes:string}|null $adjunto */
    public function crearRegistro(int $turno, int $actor, string $tipo, array $contenido, ?int $orden, string $clave, ?array $adjunto, ?int $procedimiento, ?string $categoria = null): void;
}
