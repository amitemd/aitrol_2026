<?php

namespace Aitrol\Ambulatorio\Domain;

final class FlujoAmbulatorio
{
    public const ESTADOS = [
        'agendado' => 'Agendado',
        'espera' => 'En espera',
        'atencion' => 'En atención',
        'atendido' => 'Atendido',
        'cancelado' => 'Cancelado',
        'ausente' => 'No asistió',
    ];

    public const RECEPCION = [
        'agendado' => ['espera' => 'Registrar llegada', 'cancelado' => 'Cancelar turno', 'ausente' => 'Marcar inasistencia'],
        'espera' => ['cancelado' => 'Cancelar turno'],
    ];

    public const ATENCION = [
        'espera' => ['atencion' => 'Iniciar atención'],
        'atencion' => ['atendido' => 'Cerrar atención'],
    ];

    public const TIPOS = ['consulta' => 'Consulta', 'procedimiento' => 'Procedimiento'];

    public const TARJETAS = [
        'consulta' => ['Consultas y evoluciones', 'clipboard2-pulse', ['consulta', 'evolucion']],
        'recetas' => ['Recetas', 'capsule', ['receta']],
        'ordenes' => ['Órdenes', 'clipboard2-plus', ['orden_lab', 'orden_imagen', 'orden_proc']],
        'laboratorio' => ['Laboratorio', 'droplet', ['resultado_lab']],
        'imagenes' => ['Imágenes y estudios', 'image', ['resultado_imagen']],
        'procedimientos' => ['Procedimientos', 'activity', ['procedimiento']],
        'biopsias' => ['Biopsias', 'file-earmark-medical', ['biopsia']],
        'externos' => ['Resultados externos', 'folder2-open', ['resultado_externo']],
        'documentos' => ['Epicrisis y protocolos', 'file-earmark-text', ['epicrisis', 'protocolo']],
        'antecedentes' => ['Antecedentes y alergias', 'shield-plus', ['antecedentes', 'alergias']],
    ];

    public const REGISTROS = [
        'consulta' => 'Nota de consulta',
        'evolucion' => 'Evolución',
        'receta' => 'Receta',
        'orden_lab' => 'Orden de laboratorio',
        'orden_imagen' => 'Orden de imágenes',
        'orden_proc' => 'Orden de procedimiento',
        'resultado_lab' => 'Resultado de laboratorio',
        'resultado_imagen' => 'Resultado de imágenes',
        'procedimiento' => 'Informe de procedimiento',
        'biopsia' => 'Resultado de biopsia',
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
    ];

    private const POSTERIORES = ['resultado_lab', 'resultado_imagen', 'procedimiento', 'biopsia', 'resultado_externo', 'evolucion'];

    public static function permiteRegistro(string $estado, string $tipo): bool
    {
        return $estado === 'atencion' || ($estado === 'atendido' && in_array($tipo, self::POSTERIORES, true));
    }
}
