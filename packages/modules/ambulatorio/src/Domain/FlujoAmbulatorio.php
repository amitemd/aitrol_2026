<?php

namespace Aitrol\Ambulatorio\Domain;

use DateInterval;
use DateTimeImmutable;

final class FlujoAmbulatorio
{
    public const ESTADOS = [
        'agendado' => 'Agendado',
        'confirmado' => 'Confirmado',
        'espera' => 'En espera',
        'atencion' => 'En atención',
        'atendido' => 'Atendido',
        'cancelado' => 'Cancelado',
        'ausente' => 'No asistió',
    ];

    public const RECEPCION = [
        'agendado' => ['confirmado' => 'Confirmar turno', 'espera' => 'Registrar llegada', 'cancelado' => 'Cancelar turno', 'ausente' => 'Marcar inasistencia'],
        'confirmado' => ['espera' => 'Registrar llegada', 'cancelado' => 'Cancelar turno', 'ausente' => 'Marcar inasistencia'],
        'espera' => ['cancelado' => 'Cancelar turno'],
    ];

    public const ATENCION = [
        'espera' => ['atencion' => 'Iniciar atención'],
        'atencion' => ['atendido' => 'Cerrar atención'],
    ];

    public const TIPOS = ['consulta' => 'Consulta', 'procedimiento' => 'Procedimiento'];

    public const SUBTIPOS_PROCEDIMIENTO = [
        'endoscopico' => 'Endoscópico',
        'funcional' => 'Funcional',
        'ecografia' => 'Ecografía',
        'otro' => 'Otro procedimiento',
    ];

    public const TARJETAS = [
        'triaje' => ['Triaje', 'activity', ['triaje']],
        'consulta' => ['Consultas y evoluciones', 'clipboard2-pulse', ['consulta', 'evolucion']],
        'recetas' => ['Recetas', 'capsule', ['receta']],
        'ordenes' => ['Órdenes e interconsultas', 'clipboard2-plus', ['orden_lab', 'orden_imagen', 'orden_proc', 'interconsulta']],
        'laboratorio' => ['Laboratorio', 'droplet', ['orden_lab', 'resultado_lab']],
        'imagenes' => ['Imágenes y estudios', 'image', ['resultado_imagen']],
        'procedimientos' => ['Procedimientos', 'activity', ['procedimiento', 'evolucion_proc']],
        'biopsias' => ['Biopsias', 'file-earmark-medical', ['orden_biopsia', 'biopsia']],
        'banco-imagenes' => ['Banco de imágenes', 'image', ['imagen_clinica']],
        'estudios' => ['Armar y visualizar estudios', 'folder2-open', ['estudio']],
        'externos' => ['Resultados externos', 'folder2-open', ['resultado_externo']],
        'documentos' => ['Epicrisis y protocolos', 'file-earmark-text', ['epicrisis', 'protocolo']],
        'antecedentes' => ['Antecedentes y alergias', 'shield-plus', ['antecedentes', 'alergias', 'datos_clinicos']],
        'cobertura' => ['Cobertura y respaldo', 'file-earmark-text', ['cobertura', 'respaldo_cobertura']],
    ];

    public const REGISTROS = [
        'triaje' => 'Toma de triaje',
        'consulta' => 'Nota de consulta',
        'evolucion' => 'Evolución',
        'receta' => 'Receta',
        'orden_lab' => 'Orden de laboratorio',
        'orden_imagen' => 'Orden de imágenes',
        'orden_proc' => 'Orden de procedimiento',
        'interconsulta' => 'Solicitud de interconsulta',
        'resultado_lab' => 'Resultado de laboratorio',
        'resultado_imagen' => 'Resultado de imágenes',
        'procedimiento' => 'Informe de procedimiento',
        'evolucion_proc' => 'Evolución del procedimiento',
        'orden_biopsia' => 'Orden de biopsia por frasco',
        'biopsia' => 'Resultado de biopsia',
        'imagen_clinica' => 'Imagen clínica',
        'estudio' => 'Estudio clínico',
        'resultado_externo' => 'Resultado externo',
        'epicrisis' => 'Epicrisis',
        'protocolo' => 'Protocolo quirúrgico',
        'antecedentes' => 'Antecedentes',
        'alergias' => 'Alergias',
        'datos_clinicos' => 'Datos clínicos del paciente',
        'cobertura' => 'Datos de cobertura',
        'respaldo_cobertura' => 'Documento de respaldo',
    ];

    public const RESULTADOS = [
        'resultado_lab' => 'orden_lab',
        'resultado_imagen' => 'orden_imagen',
        'procedimiento' => 'orden_proc',
        'biopsia' => 'orden_biopsia',
    ];

    public const ADJUNTOS = ['resultado_lab', 'resultado_imagen', 'procedimiento', 'biopsia', 'resultado_externo', 'epicrisis', 'protocolo', 'imagen_clinica', 'estudio', 'respaldo_cobertura'];

    public const CAMPOS_COBERTURA = [
        'amb_entidad_derivadora' => 'Entidad derivadora',
        'amb_referencia_derivacion' => 'Referencia / derivación (053, si aplica)',
        'amb_codigo_validacion' => 'Código de validación IESS / RPIS',
        'amb_poliza' => 'Póliza o contrato',
        'amb_autorizacion' => 'Autorización o preautorización',
        'amb_factura' => 'Factura o comprobante',
        'amb_reclamo' => 'Número de reclamo o trámite',
    ];

    public const DOCUMENTOS_COBERTURA = [
        'derivacion' => 'Referencia o derivación',
        'validacion' => 'Validación o constancia de cobertura',
        'autorizacion' => 'Autorización o preautorización',
        'reembolso' => 'Formulario de reembolso',
        'factura' => 'Factura, RIDE o desglose',
        'informe' => 'Informe o resultado de respaldo',
        'otro' => 'Otro respaldo',
    ];

    public const SEXOS_REGISTRADOS = ['femenino' => 'Femenino', 'masculino' => 'Masculino', 'indeterminado' => 'Indeterminado', 'otro' => 'Otro registro'];

    public const GRUPOS_SANGUINEOS = ['A+', 'A-', 'B+', 'B-', 'AB+', 'AB-', 'O+', 'O-'];

    public const FUENTES_SANGRE = ['laboratorio' => 'Resultado de laboratorio', 'documento' => 'Documento presentado', 'referido' => 'Referido por el paciente'];

    public static function edadEnLaVisita(?string $nacimiento, string $inicio): ?DateInterval
    {
        if ($nacimiento !== null && str_ends_with($nacimiento, ' 00:00:00')) {
            $nacimiento = substr($nacimiento, 0, -9);
        }

        $fechaNacimiento = DateTimeImmutable::createFromFormat('!Y-m-d', $nacimiento ?? '');
        $fechaVisita = DateTimeImmutable::createFromFormat('!Y-m-d', substr($inicio, 0, 10));
        if ($fechaNacimiento === false || $fechaVisita === false || $fechaNacimiento->format('Y-m-d') !== $nacimiento || $fechaNacimiento > $fechaVisita) {
            return null;
        }

        return $fechaNacimiento->diff($fechaVisita);
    }

    public const VINCULADOS_A_PROCEDIMIENTO = ['evolucion_proc', 'orden_biopsia', 'imagen_clinica', 'estudio'];

    public const TIPOS_DIAGNOSTICO = ['presuntivo' => 'Presuntivo', 'definitivo' => 'Definitivo'];

    public const NOTAS_AUTOGUARDADAS = [
        'consulta' => ['amb_motivo' => 4000, 'amb_enfermedad_actual' => 10000, 'amb_revision_sistemas' => 6000,
            'amb_examen' => 10000, 'amb_signos' => 1500, 'amb_diagnostico' => 4000, 'amb_plan' => 10000,
            'amb_control' => 4000, 'amb_signos_alarma' => 4000],
        'evolucion' => ['amb_titulo' => 180, 'amb_detalle' => 16000],
        'receta' => ['amb_detalle' => 16000],
    ];

    public const UNIDADES_RECETA = [
        'tabletas' => 'Tabletas', 'capsulas' => 'Cápsulas', 'mililitros' => 'Mililitros', 'miligramos' => 'Miligramos',
        'gramos' => 'Gramos', 'gotas' => 'Gotas', 'inhalaciones' => 'Inhalaciones', 'unidades' => 'Unidades',
        'sobres' => 'Sobres', 'ampollas' => 'Ampollas', 'frascos' => 'Frascos', 'cajas' => 'Cajas', 'parches' => 'Parches',
    ];

    public const CAMPOS_RECETA = ['amb_medicamento', 'amb_dosis', 'amb_unidad_dosis', 'amb_via', 'amb_duracion_dias',
        'amb_cantidad', 'amb_unidad_cantidad'];

    public const RECETA_ELIMINADA = 'receta_eliminada';

    public static function cantidadReceta(array $pauta): string
    {
        $dosis = (float) ($pauta['amb_dosis'] ?? 0);
        $dias = (int) ($pauta['amb_duracion_dias'] ?? 0);
        if ($dosis <= 0 || $dias <= 0 || ! isset(self::UNIDADES_RECETA[$pauta['amb_unidad_dosis'] ?? ''])) {
            return '';
        }

        if (($pauta['amb_frecuencia_tipo'] ?? 'horas') === 'personalizada') {
            $tomas = (int) ($pauta['amb_total_tomas'] ?? 0);
        } else {
            $intervalo = (int) ($pauta['amb_intervalo_horas'] ?? 0);
            $horas = $dias * 24;
            if ($intervalo <= 0 || $horas % $intervalo !== 0) {
                return '';
            }
            $tomas = intdiv($horas, $intervalo);
        }

        $milesimas = (int) round($dosis * 1000) * $tomas;
        if ($milesimas <= 0 || $milesimas > 999999000) {
            return '';
        }

        return rtrim(rtrim(sprintf('%d.%03d', intdiv($milesimas, 1000), $milesimas % 1000), '0'), '.');
    }

    public static function cantidadRecetaEnLetras(string $cantidad): string
    {
        if ($cantidad === '' || ! class_exists(\NumberFormatter::class)) {
            return '';
        }

        $formateador = new \NumberFormatter('es', \NumberFormatter::SPELLOUT);

        return mb_strtoupper($formateador->format((float) $cantidad) ?: '');
    }

    public const MEDICIONES_TRIAJE = [
        'amb_presion_sistolica' => ['Presión sistólica', 'mmHg'],
        'amb_presion_diastolica' => ['Presión diastólica', 'mmHg'],
        'amb_frecuencia_cardiaca' => ['Frecuencia cardíaca', 'lpm'],
        'amb_frecuencia_respiratoria' => ['Frecuencia respiratoria', 'rpm'],
        'amb_saturacion' => ['Saturación de oxígeno', '%'],
        'amb_temperatura' => ['Temperatura', '°C'],
        'amb_peso' => ['Peso', 'kg'],
        'amb_talla' => ['Talla', 'cm'],
    ];

    private const POSTERIORES = ['resultado_lab', 'resultado_imagen', 'procedimiento', 'biopsia', 'resultado_externo', 'evolucion', 'evolucion_proc', 'imagen_clinica', 'estudio'];

    public static function permiteRegistro(string $estado, string $tipo): bool
    {
        if ($tipo === 'datos_clinicos') {
            return AntecedentesClinicos::editable($estado);
        }
        if (in_array($tipo, self::TARJETAS['cobertura'][2], true)) {
            return in_array($estado, ['agendado', 'confirmado', 'espera', 'atencion', 'atendido'], true);
        }

        return $estado === 'atencion'
            || ($estado === 'espera' && $tipo === 'triaje')
            || ($estado === 'atendido' && in_array($tipo, self::POSTERIORES, true));
    }
}
