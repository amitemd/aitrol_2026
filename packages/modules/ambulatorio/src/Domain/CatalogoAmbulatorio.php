<?php

namespace Aitrol\Ambulatorio\Domain;

final class CatalogoAmbulatorio
{
    public const TIPOS = [
        'horarios' => ['Horario laborable', 'clock', true],
        'favoritos' => ['Exámenes favoritos', 'clipboard2-plus', true],
        'medicinas' => ['Medicinas', 'capsule', false],
        'plantillas' => ['Plantillas de procedimientos', 'file-earmark-text', false],
    ];

    public const DIAS = ['Lunes', 'Martes', 'Miércoles', 'Jueves', 'Viernes', 'Sábado', 'Domingo'];

    public const PARA_REGISTRO = [
        'orden_lab' => 'favoritos',
        'receta' => 'medicinas',
        'procedimiento' => 'plantillas',
        'orden_proc' => 'plantillas',
    ];
}
