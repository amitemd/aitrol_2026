<?php

namespace Aitrol\Hospitalizacion\Domain;

interface RepositorioEmergencia
{
    public function ingreso(int $empresa, int $estancia): object;

    public function ultimoEvento(int $movimiento): ?object;

    public function envioRegistrado(int $movimiento, int $usuario, string $clave): ?object;

    /** @param array{clave: string, tipo: string, fase: string, nivel: int|null, contenido: array} $datos */
    public function registrar(int $movimiento, int $usuario, array $datos): int;

    public function editarEnvio(int $evento, ?int $nivel, array $contenido): void;
}
