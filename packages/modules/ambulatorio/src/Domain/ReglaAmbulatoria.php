<?php

namespace Aitrol\Ambulatorio\Domain;

use RuntimeException;

final class ReglaAmbulatoria extends RuntimeException
{
    public const NO_ENCONTRADO = 'turno_no_encontrado';

    public const ESCRITURA_DENEGADA = 'escritura_denegada';

    public function __construct(public readonly string $campo, string $mensaje)
    {
        parent::__construct($mensaje);
    }
}
