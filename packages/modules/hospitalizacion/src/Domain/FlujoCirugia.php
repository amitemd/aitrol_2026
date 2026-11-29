<?php

namespace Aitrol\Hospitalizacion\Domain;

final class FlujoCirugia
{
    public const ESTADOS = [
        'programada' => 'Programada', 'preparacion' => 'Preoperatorio', 'anestesia' => 'Anestesia',
        'cirugia' => 'En cirugía', 'recuperacion' => 'Recuperación', 'finalizada' => 'Finalizada',
        'cancelada' => 'Cancelada',
    ];

    public const SIGUIENTE = [
        'programada' => 'preparacion', 'preparacion' => 'anestesia', 'anestesia' => 'cirugia',
        'cirugia' => 'recuperacion', 'recuperacion' => 'finalizada',
    ];

    public const CONFIRMACIONES = [
        'anestesia' => 'Se realizó la verificación institucional antes de la inducción anestésica.',
        'cirugia' => 'Se realizó la pausa de seguridad antes de la incisión.',
        'recuperacion' => 'Se realizó la verificación de salida antes de abandonar el quirófano.',
    ];

    public const NOTAS = [
        'preparacion' => 'Preparación y pendientes del preoperatorio',
        'anestesia' => 'Valoración anestésica y observaciones',
        'cirugia' => 'Observaciones de la pausa e inicio del procedimiento',
        'recuperacion' => 'Procedimiento realizado, hallazgos, incidencias y entrega',
        'finalizada' => 'Evolución, indicaciones y destino posoperatorio',
        'cancelada' => 'Motivo de cancelación',
    ];
}
