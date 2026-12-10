@php
    $consulta = $tipoRegistro === 'consulta';
    $receta = $tipoRegistro === 'receta';
    $editandoReceta = $receta && isset($edicionReceta);
    $texto = $nota['contenido'] ?? [];
    $etiquetas = $consulta ? [
        'amb_motivo' => ['Motivo', 2], 'amb_enfermedad_actual' => ['Enfermedad actual', 3],
        'amb_revision_sistemas' => ['Revisión de órganos y sistemas', 3], 'amb_examen' => ['Examen y hallazgos', 3], 'amb_signos' => ['Signos vitales', 2],
        'amb_diagnostico' => ['Diagnóstico', 2], 'amb_plan' => ['Plan y seguimiento', 3],
        'amb_control' => ['Próximo control e indicaciones', 2], 'amb_signos_alarma' => ['Signos de alarma registrados', 2],
    ] : ($receta ? ['amb_detalle' => ['Indicaciones adicionales', 3]]
        : ['amb_titulo' => ['Motivo del seguimiento', 1], 'amb_detalle' => ['Evolución clínica', 5]]);
@endphp
<details class="amb-create" @if($nota || $receta) open @endif>
    <summary><span>@include('ambulatorio::icono', ['icono' => $consulta ? 'clipboard2-pulse' : ($receta ? 'capsule' : 'activity')]) {{ $consulta ? 'Nota de consulta' : ($receta ? ($editandoReceta ? 'Editar medicamento' : 'Nueva receta') : 'Evolución clínica') }}</span><span class="amb-plus" aria-hidden="true"></span></summary>
    <form method="post" action="{{ route('ambulatorio.notas.autoguardar', $cita->id) }}" class="amb-form amb-nota-form"
        data-autoguardar data-siguiente="{{ \Illuminate\Support\Str::uuid() }}">
        @csrf
        <input type="hidden" name="tipo_registro" value="{{ $tipoRegistro }}">
        <input type="hidden" name="clave" value="{{ $nota['clave'] ?? \Illuminate\Support\Str::uuid() }}">
        <input type="hidden" name="revision" value="{{ $nota['revision'] ?? 0 }}">
        @if($receta)
            <div class="amb-cie10">
                <label for="amb-medicamento">Medicamento</label>
                <select id="amb-medicamento" name="amb_medicamento" data-medicamentos="{{ route('ambulatorio.catalogos.medicamentos') }}">
                    <option value=""></option>
                    @if(filled($texto['amb_medicamento'] ?? null))
                        <option value="{{ $texto['amb_medicamento'] }}" selected>{{ implode(' · ', array_filter([
                            $texto['amb_titulo'] ?? '', $texto['medicamento']['presentacion'] ?? '', $texto['medicamento']['referencia'] ?? '',
                        ])) }}</option>
                    @endif
                </select>
            </div>
            @include('ambulatorio::pauta-receta')
        @endif
        @foreach($etiquetas as $campo => [$etiqueta, $filas])
            @if($campo === 'amb_plan')
                <div class="amb-cie10">
                    <label for="amb-diagnosticos">Diagnósticos CIE-10</label>
                    <select id="amb-diagnosticos" name="amb_cie10[]" multiple data-cie10="{{ route('ambulatorio.catalogos.cie10') }}">
                        @foreach($texto['amb_cie10'] ?? [] as $codigo)
                            <option value="{{ $codigo }}" selected>{{ $codigo }} · {{ $diagnosticosSeleccionados[$codigo] ?? '' }}</option>
                        @endforeach
                    </select>
                </div>
            @endif
            <label>{{ $etiqueta }}
                @if($filas === 1)
                    <input name="{{ $campo }}" value="{{ $texto[$campo] ?? '' }}" data-nota-texto maxlength="{{ \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::NOTAS_AUTOGUARDADAS[$tipoRegistro][$campo] }}">
                @else
                    <textarea name="{{ $campo }}" rows="{{ $filas }}" data-nota-texto maxlength="{{ \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::NOTAS_AUTOGUARDADAS[$tipoRegistro][$campo] }}"
                        @if($campo === 'amb_detalle' && !$receta) placeholder="CÓMO CAMBIÓ EL PACIENTE, HALLAZGOS NUEVOS Y AJUSTES AL PLAN" @endif>{{ $texto[$campo] ?? '' }}</textarea>
                @endif
            </label>
            @if($campo === 'amb_diagnostico')
                @include('ambulatorio::tipo-diagnostico', ['seleccion' => $texto['amb_tipo_diagnostico'] ?? null])
            @endif
        @endforeach
        <div class="amb-nota-pie">
            <span role="status" data-nota-estado>{{ $nota ? ($nota['incompleto'] ? 'Borrador guardado' : 'Guardado') : 'Autoguardado activo' }}</span>
            <button class="amb-btn amb-small" type="button" data-nota-reintentar hidden>@include('ambulatorio::icono', ['icono' => 'save']) Reintentar</button>
            @if($editandoReceta)
                <a class="amb-inline-action" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'recetas']) }}#panel-clinico">Volver a la receta</a>
            @elseif(!$consulta)
                <button class="amb-btn amb-small" type="button" data-nota-nueva @if(!$nota || $nota['incompleto']) hidden @endif>@include('ambulatorio::icono', ['icono' => 'plus']) {{ $receta ? 'Nuevo medicamento' : 'Nueva evolución' }}</button>
            @endif
        </div>
        <noscript>Activa JavaScript para que la nota se guarde mientras escribes.</noscript>
    </form>
</details>
