<?php

namespace Aitrol\Hospitalizacion\Domain;

use Illuminate\Support\Str;

final class FlujoEmergencia
{
    /** @return array{string, string} */
    public static function etiquetaHistorial(string $tipo, string $campo): array
    {
        return self::CAMPOS[$tipo][$campo] ?? [match ($campo) {
            'examen_fisico' => 'Examen físico',
            'problema' => 'Enfermedad o problema actual',
            'presuntivo' => 'Diagnóstico presuntivo / CIE-10',
            'definitivo' => 'Diagnóstico definitivo / CIE-10',
            'llegada' => 'Forma de llegada',
            'fuente' => 'Fuente de información',
            'entrega' => 'Institución o persona que entrega al paciente',
            'tel_entrega' => 'Teléfono de quien entrega',
            'contacto' => 'En caso necesario llamar a',
            'direccion_contacto' => 'Dirección del contacto',
            'tel_contacto' => 'Teléfono del contacto',
            'condicion' => 'Condición de llegada',
            'evento_fecha' => 'Fecha y hora del evento',
            'evento_lugar' => 'Lugar del evento',
            'evento_direccion' => 'Dirección del evento',
            'custodia' => 'Custodia policial',
            'notificacion' => 'Notificación',
            'intoxicacion' => 'Intoxicación u otro evento',
            'aliento' => 'Sugestivo de aliento alcohólico',
            'evento_nota' => 'Observaciones del evento',
            'peso' => 'Peso (kg)',
            'talla' => 'Talla (m)',
            'perimetro' => 'Perímetro cefálico (cm)',
            'glicemia' => 'Glicemia capilar (mg/dl)',
            'pupila_der' => 'Reacción pupila derecha',
            'pupila_izq' => 'Reacción pupila izquierda',
            'capilar' => 'Tiempo de llenado capilar',
            'trauma' => 'Hallazgos de trauma o paciente crítico',
            'cesareas' => 'Cesáreas',
            'fum' => 'Fecha de última menstruación',
            'semanas' => 'Semanas de gestación',
            'fcf' => 'Frecuencia cardiaca fetal',
            'ruptura' => 'Ruptura de membranas',
            'afu' => 'AFU',
            'presentacion' => 'Presentación',
            'dilatacion' => 'Dilatación',
            'pelvis' => 'Pelvis viable',
            'sangrado' => 'Sangrado vaginal',
            'score_mama' => 'Score MAMÁ',
            'embarazo' => 'Observaciones de embarazo y parto',
            default => Str::ucfirst(str_replace('_', ' ', $campo)),
        }, ''];
    }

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

    public const GLASGOW_UMBRAL_CHOQUE = 8;

    public const MOTIVOS_TRIAJE = [
        'respiratorio' => 'Dificultad respiratoria',
        'toracico' => 'Dolor torácico',
        'neurologico' => 'Síntomas neurológicos',
        'trauma' => 'Trauma o lesión',
        'sangrado' => 'Sangrado',
        'abdominal' => 'Dolor abdominal o síntomas digestivos',
        'fiebre' => 'Fiebre o sospecha de infección',
        'otro' => 'Otro motivo',
    ];

    public const HALLAZGOS_TRIAJE = [
        1 => 'Riesgo vital o requiere intervención inmediata',
        2 => 'Alto riesgo, requiere atención muy urgente',
        3 => 'Requiere atención urgente sin riesgo vital inmediato',
        0 => 'Evaluado, sin criterios de urgencia ni signos vitales de alarma',
    ];

    public const RECURSOS_TRIAJE = [
        4 => 'Un recurso, con cuadro estable',
        5 => 'Ninguno, puede esperar consulta externa',
    ];

    /**
     * @param  array{motivo?: string, hallazgo?: string|int, recursos?: string|int}  $evaluacion
     * @param  array<string, string>  $vitales
     */
    public static function sugerirTriaje(?int $glasgow, array $evaluacion, array $vitales): ?int
    {
        if ($glasgow !== null && $glasgow < self::GLASGOW_UMBRAL_CHOQUE) {
            return 1;
        }

        $hallazgo = (string) ($evaluacion['hallazgo'] ?? '');
        if (in_array($hallazgo, ['1', '2', '3'], true)) {
            return (int) $hallazgo;
        }

        $requiere = array_diff_key(self::CAMPOS['triaje'], ['toma' => true]);
        if ($hallazgo === '0' && isset($evaluacion['motivo'], $evaluacion['recursos'])
            && $glasgow === 15 && array_diff_key($requiere, $vitales) === []) {
            return (int) $evaluacion['recursos'];
        }

        return null;
    }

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
