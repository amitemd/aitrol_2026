<details class="amb-record" @if($abierto) open @endif>
    <summary @class(['amb-receta-encabezado' => $registro->tipo === 'receta'])>
        <div>
            <strong>{{ $registro->contenido['amb_titulo'] ?? $nombresRegistro[$registro->tipo] }}</strong>
            <small>{{ $nombresRegistro[$registro->tipo] }} · {{ $registro->autor }} · {{ \Illuminate\Support\Carbon::parse($registro->created_at)->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i') }}</small>
        </div>
        @if(in_array($registro->tipo, $relaciones, true))
            @php
                $resuelta = $registro->tipo === 'orden_lab' ? $registro->resultadoLab !== null : $registro->id_resultado !== null;
            @endphp
            <span class="amb-badge {{ $resuelta ? 'amb-atendido' : 'amb-espera' }}">{{ $resuelta ? 'Con resultado' : 'Pendiente' }}</span>
        @endif
        @if($registro->tipo === 'receta')
            <span class="amb-receta-acciones">
                <span class="amb-plus" aria-hidden="true"></span>
                @if($puedeRetirarReceta)
                    <button class="amb-btn amb-small amb-receta-eliminar" type="submit" form="amb-eliminar-receta-{{ $registro->id }}"
                        aria-label="Eliminar {{ $registro->contenido['amb_titulo'] ?? 'medicamento' }} de la receta"
                        title="Eliminar medicamento" data-confirm="¿Eliminar este medicamento de la receta?">
                        @include('ambulatorio::icono', ['icono' => 'trash'])
                    </button>
                @endif
            </span>
        @else
            <span class="amb-plus" aria-hidden="true"></span>
        @endif
    </summary>
    @if($registro->tipo === 'triaje')
        @include('ambulatorio::mediciones-triaje', ['toma' => $registro])
    @else
    <dl class="amb-record-body">
        @if($registro->tipo === 'receta' && filled($registro->contenido['amb_cantidad'] ?? null))
            @php
                $receta = $registro->contenido;
                $unidadesReceta = \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::UNIDADES_RECETA;
            @endphp
            <dt>Dosis por toma</dt><dd>{{ $receta['amb_dosis'] }} · {{ $unidadesReceta[$receta['amb_unidad_dosis']] ?? '' }}</dd>
            <dt>Vía de administración</dt><dd>{{ $receta['amb_via'] }}</dd>
            <dt>Frecuencia</dt><dd>{{ $receta['amb_frecuencia_tipo'] === 'personalizada' ? $receta['amb_frecuencia'] : 'Cada '.$receta['amb_intervalo_horas'].' horas' }}</dd>
            <dt>Duración</dt><dd>{{ $receta['amb_duracion_dias'] }} {{ $receta['amb_duracion_dias'] === '1' ? 'día' : 'días' }}</dd>
            <dt>Cantidad a dispensar</dt><dd>{{ $receta['amb_cantidad'] }} {{ mb_strtolower($unidadesReceta[$receta['amb_unidad_cantidad']] ?? '') }}@if(filled($receta['amb_cantidad_letras'] ?? null)) ({{ $receta['amb_cantidad_letras'] }})@endif</dd>
        @endif
        @if(isset($registro->contenido['medicamento']['presentacion']))
            @foreach(['generico' => 'Nombre genérico', 'comercial' => 'Nombre comercial', 'composicion' => 'Composición',
                'concentracion' => 'Concentración', 'presentacion' => 'Presentación', 'forma' => 'Forma farmacéutica',
                'via' => 'Vía del producto', 'laboratorio' => 'Laboratorio', 'atc' => 'ATC', 'referencia' => 'Fuente y referencia'] as $campo => $etiqueta)
                @if(filled($registro->contenido['medicamento'][$campo] ?? null))
                    <dt>{{ $etiqueta }}</dt><dd>{{ $registro->contenido['medicamento'][$campo] }}</dd>
                @endif
            @endforeach
        @endif
        @foreach(['amb_motivo' => 'Motivo', 'amb_enfermedad_actual' => 'Enfermedad actual', 'amb_revision_sistemas' => 'Revisión de órganos y sistemas',
            'amb_examen' => 'Examen y hallazgos', 'amb_signos' => 'Signos vitales', 'amb_diagnostico' => 'Diagnóstico',
            'amb_tipo_diagnostico' => 'Tipo de diagnóstico', 'amb_cie10' => 'CIE-10',
            'amb_plan' => 'Plan y seguimiento', 'amb_control' => 'Próximo control e indicaciones', 'amb_signos_alarma' => 'Signos de alarma registrados', 'amb_detalle' => 'Detalle'] as $campo => $etiqueta)
            @if(filled($registro->contenido[$campo] ?? null))
                @php
                    $valor = $registro->contenido[$campo];
                @endphp
                <dt>{{ $etiqueta }}</dt><dd>{{ match ($campo) {
                    'amb_tipo_diagnostico' => \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::TIPOS_DIAGNOSTICO[$valor] ?? 'Sin especificar',
                    default => is_array($valor) ? implode(', ', $valor) : $valor,
                } }}</dd>
            @endif
        @endforeach
        @if($registro->tipo === 'cobertura')
            @foreach(\Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::CAMPOS_COBERTURA as $campo => $etiqueta)
                @if(filled($registro->contenido[$campo] ?? null))
                    <dt>{{ $etiqueta }}</dt><dd>{{ $registro->contenido[$campo] }}</dd>
                @endif
            @endforeach
        @endif
        @if($registro->tipo === 'datos_clinicos')
            @php
                $perfil = $registro->contenido;
            @endphp
            <dt>Sexo registrado</dt><dd>{{ \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::SEXOS_REGISTRADOS[$perfil['amb_sexo_registrado'] ?? ''] ?? 'Sin registrar' }}</dd>
            <dt>Grupo sanguíneo</dt><dd>{{ $perfil['amb_grupo_sanguineo'] ?? 'Sin registrar' }}</dd>
            @if(isset($perfil['amb_fuente_sangre']))
                <dt>Fuente</dt><dd>{{ \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::FUENTES_SANGRE[$perfil['amb_fuente_sangre']] ?? $perfil['amb_fuente_sangre'] }}</dd>
            @endif
        @endif
    </dl>
    @endif
    @if(isset($registro->contenido['subtipo_procedimiento']))
        <p>{{ $subtiposProcedimiento[$registro->contenido['subtipo_procedimiento']] }}</p>
    @endif
    @if($registro->procedimiento)
        <p><strong>Procedimiento:</strong> {{ $registro->procedimiento }}</p>
    @endif
    @if($registro->resultadoLab !== null)
        <details class="amb-record">
            <summary>Ver resultado de laboratorio</summary>
            <p><strong>{{ $registro->resultadoLab['amb_titulo'] ?? 'Resultado de laboratorio' }}</strong></p>
            <p class="amb-triaje-nota">{{ $registro->resultadoLab['amb_detalle'] ?? '' }}</p>
            @if($registro->id_adjunto_resultado)
                <a class="amb-inline-action" href="{{ route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id_resultado]) }}">Descargar resultado</a>
            @endif
        </details>
    @endif
    @if($puedeRetirarReceta && $registro->revision_nota !== null && (int) $registro->id_usuario === (int) auth()->id())
        <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'recetas', 'editar_receta' => $registro->clave]) }}#panel-clinico">
            Editar medicamento
        </a>
    @endif
    @if($registro->id_adjunto)
        @if((in_array($panel, ['banco-imagenes', 'estudios'], true) || (($vistaDividida ?? false) && $panel === 'imagenes'))
            && in_array($registro->adjunto_mime, ['image/jpeg', 'image/png'], true))
            @if($panel === 'banco-imagenes')
                <p>{{ trim($cita->nombre.' '.$cita->apellido) }} · Atención del {{ \Illuminate\Support\Carbon::parse($registro->inicio_turno)->format('d/m/Y H:i') }}</p>
            @endif
            @php
                $vistaArchivo = route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id, 'vista' => 1]);
            @endphp
            <a href="{{ $vistaArchivo }}" target="_blank" rel="noopener" aria-label="Abrir imagen clínica">
                <img class="amb-estudio-img" src="{{ $vistaArchivo }}" alt="{{ $registro->contenido['amb_titulo'] ?? 'Imagen del estudio' }}" loading="lazy">
            </a>
        @endif
        <a class="amb-inline-action" href="{{ route('ambulatorio.adjunto', ['turno' => $registro->id_turno, 'registro' => $registro->id]) }}">@include('ambulatorio::icono', ['icono' => 'download']) Descargar adjunto</a>
    @endif
    @if($registro->id_turno !== $cita->id)
        <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $registro->id_turno, 'panel' => $panel]) }}">@include('ambulatorio::icono', ['icono' => 'arrow-right']) Ir al turno de origen</a>
    @endif
</details>
@if($puedeRetirarReceta)
    <form id="amb-eliminar-receta-{{ $registro->id }}" method="post" data-eliminar-receta hidden
        action="{{ route('ambulatorio.recetas.destroy', ['turno' => $cita->id, 'registro' => $registro->id]) }}">
        @csrf
        @method('DELETE')
    </form>
@endif
