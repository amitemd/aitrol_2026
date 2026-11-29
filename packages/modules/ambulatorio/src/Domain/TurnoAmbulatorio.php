<?php

namespace Aitrol\Ambulatorio\Domain;

final readonly class TurnoAmbulatorio
{
    public function __construct(
        public int $id,
        public int $profesional,
        public int $paciente,
        public string $estado,
        public string $tipo,
        public ?string $consultorio,
        public int $revision,
        public string $inicio,
        public string $fin,
    ) {}

    public function permiteTransicion(string $estado, bool $clinica): bool
    {
        $pasos = $clinica ? FlujoAmbulatorio::ATENCION : FlujoAmbulatorio::RECEPCION;

        return isset($pasos[$this->estado][$estado]);
    }

    public function permiteRegistro(string $tipo): bool
    {
        return FlujoAmbulatorio::permiteRegistro($this->estado, $tipo);
    }

    public static function sala(?string $nombre): ?string
    {
        return $nombre === null ? null : mb_strtolower(trim($nombre));
    }

    /** @return list<string> */
    public static function recursos(int $profesional, ?string $consultorio): array
    {
        $recursos = ['medico:'.$profesional];
        if ($consultorio !== null) {
            $recursos[] = 'sala:'.hash('sha256', self::sala($consultorio));
        }

        return $recursos;
    }
}
