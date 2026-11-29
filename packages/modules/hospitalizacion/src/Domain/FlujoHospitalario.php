<?php

namespace Aitrol\Hospitalizacion\Domain;

final class FlujoHospitalario
{
    public const AREAS = [
        'emergencia' => ['Emergencia', 'Triaje y observación', 'activity', 'rojo', 'Motivo de atención', 'Valoración o disposición'],
        'cirugia' => ['Cirugía', 'Programación y seguimiento quirúrgico', 'shield-plus', 'azul', 'Procedimiento solicitado', 'Procedimiento realizado y resultado'],
        'laboratorio' => ['Laboratorio', 'Solicitudes, muestras y resultados', 'droplet', 'morado', 'Examen y muestra requerida', 'Resultado del laboratorio'],
        'farmacia' => ['Farmacia', 'Solicitudes y dispensación', 'capsule', 'verde', 'Medicamento solicitado', 'Detalle de la dispensación'],
        'imagenes' => ['Imágenes', 'Solicitudes e informes', 'image', 'azul', 'Estudio solicitado', 'Informe del estudio'],
        'ucin' => ['UCIN', 'Cuidados intensivos neonatales', 'activity', 'morado', 'Motivo del seguimiento', 'Evolución neonatal'],
        'uci' => ['UCI', 'Cuidados intensivos', 'activity', 'naranja', 'Motivo del seguimiento', 'Evolución en cuidados intensivos'],
        'hospitalizacion' => ['Hospitalización', 'Censo y evolución de pacientes', 'clipboard2-pulse', 'verde', 'Motivo del seguimiento', 'Evolución médica'],
        'ordenes' => ['Órdenes y resultados', 'Seguimiento de solicitudes clínicas', 'clipboard2-plus', 'azul', null, null],
        'interconsultas' => ['Interconsultas', 'Solicitudes y respuestas de especialistas', 'users', 'morado', 'Especialidad solicitada', 'Respuesta de la especialidad'],
        'banco-sangre' => ['Banco de sangre', 'Seguimiento de solicitudes transfusionales', 'droplet', 'rojo', 'Hemocomponente solicitado', 'Respuesta del banco de sangre'],
        'oncologia' => ['Interconsultas oncológicas', 'Evaluación y respuesta de oncología', 'contact', 'verde', 'Motivo de interconsulta', 'Respuesta de oncología'],
        'enfermeria' => ['Enfermería', 'Cuidados y entregas de turno', 'file-earmark-medical', 'azul', 'Cuidado o actividad', 'Registro del cuidado'],
        'nutricion' => ['Nutrición y dietas', 'Valoración y seguimiento nutricional', 'clipboard2-plus', 'naranja', 'Dieta o valoración solicitada', 'Respuesta de nutrición'],
        'alta' => ['Altas', 'Epicrisis y egreso hospitalario', 'login', 'verde', null, null],
        'odontologia' => ['Odontología', 'Valoración bucodental y procedimientos', 'tooth', 'morado', 'Motivo o procedimiento odontológico', 'Hallazgos, tratamiento realizado y seguimiento'],
    ];

    public const UNIDADES = [
        'emergencia' => 'Emergencia',
        'hospitalizacion' => 'Hospitalización',
        'uci' => 'UCI',
        'ucin' => 'UCIN',
        'cirugia' => 'Recuperación quirúrgica',
    ];

    public const SERVICIOS_DE_UNIDAD = ['emergencia', 'hospitalizacion', 'uci', 'ucin'];

    public const CAMAS = ['disponible' => 'Disponible', 'limpieza' => 'En limpieza', 'bloqueada' => 'Bloqueada'];

    public const TAREAS = ['pendiente' => 'Pendiente', 'en_atencion' => 'En atención', 'completada' => 'Completada', 'cancelada' => 'Cancelada'];

    public const TRANSICIONES = [
        'pendiente' => ['en_atencion', 'cancelada'],
        'en_atencion' => ['completada', 'cancelada'],
        'completada' => [],
        'cancelada' => [],
    ];

    public const PRIORIDADES = ['normal' => 'Normal', 'prioritaria' => 'Prioritaria', 'urgente' => 'Urgente'];

    public const CAMPOS_SERVICIO = [
        'emergencia' => [
            'triaje' => ['Clasificación de triaje registrada', 'text'],
            'signos' => ['Signos vitales y hora de toma', 'text'],
        ],
        'cirugia' => [
            'programacion' => ['Fecha y hora programadas', 'datetime-local'],
            'quirofano' => ['Quirófano previsto', 'text'],
            'equipo' => ['Equipo responsable', 'text'],
        ],
        'laboratorio' => [
            'muestra' => ['Tipo de muestra', 'text'],
            'referencia' => ['Código de muestra o solicitud', 'text'],
        ],
        'farmacia' => [
            'pauta' => ['Dosis, vía y frecuencia indicadas', 'text'],
            'cantidad' => ['Cantidad y unidad solicitadas', 'text'],
        ],
        'imagenes' => [
            'modalidad' => ['Modalidad y región anatómica', 'text'],
            'referencia' => ['Código del estudio', 'text'],
        ],
        'ucin' => [
            'peso' => ['Peso registrado y unidad', 'text'],
            'soporte' => ['Soporte y monitorización registrados', 'text'],
        ],
        'uci' => [
            'signos' => ['Signos vitales y hora de toma', 'text'],
            'soporte' => ['Soporte y monitorización registrados', 'text'],
        ],
        'hospitalizacion' => [
            'diagnostico' => ['Diagnóstico o problema activo', 'text'],
        ],
        'interconsultas' => [
            'pregunta' => ['Pregunta clínica', 'text'],
        ],
        'banco-sangre' => [
            'cantidad' => ['Cantidad solicitada', 'text'],
            'referencia' => ['Referencia de la solicitud o muestra', 'text'],
        ],
        'oncologia' => [
            'diagnostico' => ['Diagnóstico o sospecha registrada', 'text'],
            'pregunta' => ['Pregunta clínica', 'text'],
        ],
        'enfermeria' => [
            'turno' => ['Turno de enfermería', 'text'],
            'pendientes' => ['Pendientes del siguiente turno', 'text'],
        ],
        'nutricion' => [
            'restricciones' => ['Restricciones registradas', 'text'],
        ],
        'odontologia' => [
            'pieza' => ['Pieza o región dental', 'text'],
            'hallazgo' => ['Hallazgo bucodental', 'text'],
        ],
    ];

    public const EGRESOS = ['alta' => 'Alta médica', 'traslado' => 'Traslado externo', 'voluntaria' => 'Alta voluntaria', 'defuncion' => 'Defunción'];

    public const DOCUMENTOS = [1 => 'Cédula', 3 => 'Pasaporte'];

    public const SEXOS = ['F' => 'Femenino', 'M' => 'Masculino', 'I' => 'Indeterminado', 'O' => 'Otro registro'];

    public const SANGRE = ['A+', 'A-', 'B+', 'B-', 'AB+', 'AB-', 'O+', 'O-'];

    public static function permiso(string $area): string
    {
        return 'hospitalizacion.servicios.'.$area;
    }
}
