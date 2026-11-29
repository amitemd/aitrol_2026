<?php

namespace Aitrol\Hospitalizacion\Domain;

interface RepositorioHospitalario
{
    public function estancia(int $empresa, int $estancia): object;

    public function cama(int $empresa, int $cama): object;

    public function camaOcupada(int $cama): bool;

    public function estanciaActiva(int $empresa, int $persona): bool;

    public function habitacion(int $empresa, int $habitacion): ?object;

    public function crearHabitacion(int $empresa, string $unidad, string $nombre, string $tipo): bool;

    /** @param array{unidad: string, habitacion: string, codigo: string} $datos */
    public function crearCama(int $empresa, array $datos): bool;

    public function estadoCama(int $cama, string $estado): void;

    public function admitir(int $empresa, int $persona, int $actor, string $unidad, ?int $cama, array $datos): int;

    public function trasladar(object $estancia, object $destino, int $actor): void;

    public function egresar(object $estancia, int $actor, string $tipo, string $resumen): void;

    public function crearSolicitud(int $estancia, int $actor, string $area, array $datos): int;

    public function solicitud(int $empresa, int $solicitud): object;

    public function avanzarSolicitud(int $solicitud, string $estado, int $actor, ?string $detalle): void;
}
