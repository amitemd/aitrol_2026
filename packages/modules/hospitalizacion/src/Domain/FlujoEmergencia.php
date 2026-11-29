<?php

namespace Aitrol\Hospitalizacion\Domain;

final class FlujoEmergencia
{
    public const FASES = [
        'sin_triaje' => 'Sin triaje',
        'espera' => 'En espera',
        'atencion' => 'En atención',
        'observacion' => 'En observación',
    ];

    public const EVENTOS = [
        'triaje' => 'Triaje',
        'iniciar' => 'Inicio de atención',
        'valoracion' => 'Valoración médica',
        'evolucion' => 'Evolución o reevaluación',
        'observacion' => 'Pase a observación',
    ];

    public const NIVELES = [1 => 'Rojo', 2 => 'Naranja', 3 => 'Amarillo', 4 => 'Verde', 5 => 'Azul'];

    public const GLASGOW = [
        'ocular' => ['Apertura ocular', 'E', [4 => 'Espontánea', 3 => 'Al sonido', 2 => 'A la presión', 1 => 'Ninguna', 'NV' => 'No valorable']],
        'verbal' => ['Respuesta verbal', 'V', [5 => 'Orientada', 4 => 'Confusa', 3 => 'Palabras', 2 => 'Sonidos', 1 => 'Ninguna', 'NV' => 'No valorable']],
        'motora' => ['Respuesta motora', 'M', [6 => 'Obedece órdenes', 5 => 'Localiza', 4 => 'Flexión normal', 3 => 'Flexión anormal', 2 => 'Extensión', 1 => 'Ninguna', 'NV' => 'No valorable']],
    ];

    /** @param array<string, int|string|null> $respuestas */
    public static function puntuarGlasgow(array $respuestas): ?int
    {
        $total = 0;
        foreach (self::GLASGOW as $campo => [, , $opciones]) {
            $valor = $respuestas[$campo] ?? null;
            if (! is_numeric($valor) || ! isset($opciones[$valor])) {
                return null;
            }
            $total += (int) $valor;
        }

        return $total;
    }

    public const CAMPOS = [
        'triaje' => [
            'pa' => ['Presión arterial', 'mmHg'],
            'fc' => ['Frecuencia cardíaca', 'lpm'],
            'fr' => ['Frecuencia respiratoria', 'rpm'],
            'temp' => ['Temperatura', '°C'],
            'spo2' => ['Saturación de oxígeno', '%'],
            'toma' => ['Hora de toma', ''],
        ],
        'valoracion' => [
            'antecedentes' => ['Antecedentes y alergias relevantes', ''],
            'diagnostico' => ['Impresión diagnóstica / CIE-10', ''],
            'plan' => ['Plan e indicaciones', ''],
        ],
        'observacion' => [
            'plan' => ['Plan de observación y reevaluación', ''],
        ],
    ];

    public static function acciones(string $fase): array
    {
        return match ($fase) {
            'sin_triaje', 'espera' => ['triaje', 'iniciar', 'valoracion'],
            'atencion' => ['triaje', 'valoracion', 'evolucion', 'observacion'],
            'observacion' => ['triaje', 'valoracion', 'evolucion'],
        };
    }

    public static function faseTras(string $fase, string $accion): string
    {
        return match ($accion) {
            'triaje' => $fase === 'sin_triaje' ? 'espera' : $fase,
            'iniciar', 'valoracion' => $fase === 'observacion' ? $fase : 'atencion',
            'observacion' => 'observacion',
            default => $fase,
        };
    }
}
