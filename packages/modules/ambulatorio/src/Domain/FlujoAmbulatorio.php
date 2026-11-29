<?php

namespace Aitrol\Ambulatorio\Domain;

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
        'laboratorio' => ['Laboratorio', 'droplet', ['resultado_lab']],
        'imagenes' => ['Imágenes y estudios', 'image', ['resultado_imagen']],
        'procedimientos' => ['Procedimientos', 'activity', ['procedimiento', 'evolucion_proc']],
        'biopsias' => ['Biopsias', 'file-earmark-medical', ['orden_biopsia', 'biopsia']],
        'banco-imagenes' => ['Banco de imágenes', 'image', ['imagen_clinica']],
        'estudios' => ['Armar y visualizar estudios', 'folder2-open', ['estudio']],
        'externos' => ['Resultados externos', 'folder2-open', ['resultado_externo']],
        'documentos' => ['Epicrisis y protocolos', 'file-earmark-text', ['epicrisis', 'protocolo']],
        'antecedentes' => ['Antecedentes y alergias', 'shield-plus', ['antecedentes', 'alergias']],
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
    ];

    public const RESULTADOS = [
        'resultado_lab' => 'orden_lab',
        'resultado_imagen' => 'orden_imagen',
        'procedimiento' => 'orden_proc',
        'biopsia' => 'orden_biopsia',
    ];

    public const ADJUNTOS = ['resultado_lab', 'resultado_imagen', 'procedimiento', 'biopsia', 'resultado_externo', 'epicrisis', 'protocolo', 'imagen_clinica', 'estudio'];

    public const VINCULADOS_A_PROCEDIMIENTO = ['evolucion_proc', 'orden_biopsia', 'imagen_clinica', 'estudio'];

    public const NOTAS_AUTOGUARDADAS = [
        'consulta' => ['amb_motivo' => 4000, 'amb_examen' => 10000, 'amb_signos' => 1500, 'amb_diagnostico' => 4000, 'amb_plan' => 10000],
        'evolucion' => ['amb_titulo' => 180, 'amb_detalle' => 16000],
        'receta' => ['amb_detalle' => 16000],
    ];

    public const UNIDADES_RECETA = [
        'tabletas' => 'Tabletas', 'capsulas' => 'Cápsulas', 'mililitros' => 'Mililitros', 'miligramos' => 'Miligramos',
        'gramos' => 'Gramos', 'gotas' => 'Gotas', 'inhalaciones' => 'Inhalaciones', 'unidades' => 'Unidades',
        'sobres' => 'Sobres', 'ampollas' => 'Ampollas', 'frascos' => 'Frascos', 'cajas' => 'Cajas', 'parches' => 'Parches',
    ];

    public const CAMPOS_RECETA = ['amb_medicamento', 'amb_dosis', 'amb_unidad_dosis', 'amb_via', 'amb_duracion_dias',
        'amb_cantidad', 'amb_unidad_cantidad', 'amb_cantidad_letras'];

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
        return $estado === 'atencion'
            || ($estado === 'espera' && $tipo === 'triaje')
            || ($estado === 'atendido' && in_array($tipo, self::POSTERIORES, true));
    }
}
