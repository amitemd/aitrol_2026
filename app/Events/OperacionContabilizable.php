<?php

namespace App\Events;

final readonly class OperacionContabilizable
{
    public function __construct(
        public string $origen,
        public int $id,
        public bool $contabilizacionObligatoria = false,
        public ?int $cuentaApertura = null,
        public ?array $cuentasTraslado = null,
    ) {}
}
