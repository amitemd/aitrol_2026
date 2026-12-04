<?php

namespace App\Services;

use Aitrol\Clientes\Domain\ValueObjects\IdentificacionFiscal;
use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use Closure;

final readonly class ReglaIdentificacionRust
{
    public function __construct(private MotorRust $rust) {}

    public function para(mixed $tipo): Closure
    {
        return function (string $atributo, string $numero, Closure $fallar) use ($tipo): void {
            if (! $this->rust->disponible() || ! is_string($tipo) || TipoIdentificacion::tryFrom($tipo) === null) {
                return;
            }

            $resultado = $this->rust->ejecutar('validar-identificacion', ['tipo' => $tipo, 'numero' => $numero]);

            if ($resultado->exitCode() === 2) {
                $fallar(IdentificacionFiscal::MENSAJE_FORMATO);

                return;
            }

            abort_unless($resultado->successful(), 503, 'El validador de identificación no está disponible.');
        };
    }
}
