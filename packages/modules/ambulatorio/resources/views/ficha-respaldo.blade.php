@php
    $referencias = $respaldoVisita['datos'] ?? [];
    $conteosVisita = $respaldoVisita['conteos'];
    $soportes = [
        'recetas' => ['Recetas', ['receta']],
        'ordenes' => ['Órdenes e interconsultas', ['orden_lab', 'orden_imagen', 'orden_proc', 'interconsulta']],
        'cobertura' => ['Documentos adjuntos', ['respaldo_cobertura']],
        'laboratorio' => ['Resultados de laboratorio', ['resultado_lab']],
        'imagenes' => ['Informes de imágenes', ['resultado_imagen']],
        'procedimientos' => ['Informes de procedimientos', ['procedimiento']],
        'biopsias' => ['Órdenes y resultados de biopsia', ['orden_biopsia', 'biopsia']],
        'externos' => ['Resultados externos', ['resultado_externo']],
        'documentos' => ['Epicrisis y protocolos', ['epicrisis', 'protocolo']],
    ];
@endphp
<details class="amb-visita-respaldo">
    <summary><span>@include('ambulatorio::icono', ['icono' => 'file-earmark-text']) Cobertura y respaldo de esta visita</span><span class="amb-plus" aria-hidden="true"></span></summary>
    <dl class="amb-visita-datos">
        <div><dt>Seguro o convenio</dt><dd>{{ ($cita->seguro ?? '') ?: 'Sin registrar' }}</dd></div>
        <div><dt>Diagnósticos CIE-10</dt><dd>{{ filled($notaVisita['amb_cie10'] ?? null) ? implode(', ', (array) $notaVisita['amb_cie10']) : 'Sin registrar' }}</dd></div>
        @foreach(\Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::CAMPOS_COBERTURA as $campo => $etiqueta)
            @if(filled($referencias[$campo] ?? null))
                <div><dt>{{ $etiqueta }}</dt><dd>{{ $referencias[$campo] }}</dd></div>
            @endif
        @endforeach
        @foreach($soportes as $seccion => [$etiqueta, $tiposRegistro])
            @php($cantidad = $conteosVisita->only($tiposRegistro)->sum())
            @if($cantidad > 0 || in_array($seccion, ['recetas', 'ordenes', 'cobertura'], true))
                <div><dt>{{ $etiqueta }}</dt><dd><a class="amb-inline-action" data-panel-navegacion="{{ $seccion }}"
                    href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $seccion, 'solo_visita' => in_array($seccion, ['recetas', 'cobertura'], true) ? null : 1]) }}#panel-clinico">{{ $cantidad }} en esta visita</a></dd></div>
            @endif
        @endforeach
    </dl>
    <div class="amb-visita-enlaces">
        <a class="amb-inline-action" data-panel-navegacion="cobertura" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'cobertura']) }}#panel-clinico">
            @include('ambulatorio::icono', ['icono' => 'file-earmark-text']) Ver cobertura y documentos
        </a>
    </div>
</details>
