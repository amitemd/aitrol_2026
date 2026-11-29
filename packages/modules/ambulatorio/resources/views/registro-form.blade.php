@if(array_key_exists($tipoRegistro, $notas))
    @include('ambulatorio::nota-clinica-form', ['nota' => $notas[$tipoRegistro]])
@else
<details class="amb-create">
    <summary>@include('ambulatorio::icono', ['icono' => $tipoRegistro === 'receta' ? 'capsule' : 'clipboard2-plus']) {{ match($tipoRegistro) {
        'receta' => 'Nueva receta',
        'triaje' => 'Registrar triaje',
        default => 'Agregar '.mb_strtolower($nombresRegistro[$tipoRegistro]),
    } }}</summary>
    <form method="post" action="{{ route('ambulatorio.registros.store', $cita->id) }}" class="amb-form" enctype="multipart/form-data" data-preserve>
        @csrf
        <input type="hidden" name="tipo_registro" value="{{ $tipoRegistro }}">
        <input type="hidden" name="clave" value="{{ \Illuminate\Support\Str::uuid() }}">
        <p class="amb-inline-status" role="alert" data-form-error hidden></p>
        @if($tipoRegistro === 'consulta')
            <label>Motivo<textarea name="amb_motivo" rows="2" maxlength="4000" required></textarea></label>
            <label>Examen y hallazgos<textarea name="amb_examen" rows="3" maxlength="10000"></textarea></label>
            <label>Signos vitales<textarea name="amb_signos" rows="2" maxlength="1500"></textarea></label>
            <label>Diagnóstico<textarea name="amb_diagnostico" rows="2" maxlength="4000" required></textarea></label>
            <label>Códigos CIE-10 separados por coma<input name="amb_cie10" maxlength="200"></label>
            <label>Plan y seguimiento<textarea name="amb_plan" rows="3" maxlength="10000" required></textarea></label>
        @elseif($tipoRegistro === 'triaje')
            <div class="amb-triaje-form">
                @foreach($medicionesTriaje as $campo => [$etiqueta, $unidad])
                    <label>{{ $etiqueta }} ({{ $unidad }})
                        <input type="number" name="{{ $campo }}" inputmode="decimal" min="0.01" step="any"
                            @if($campo === 'amb_saturacion') max="100" @endif>
                    </label>
                @endforeach
            </div>
            <label>Observaciones<textarea name="amb_detalle" rows="3" maxlength="16000"></textarea></label>
        @else
            @if(in_array($tipoRegistro, $tiposConProcedimiento, true))
                @if($procedimientos->isEmpty())
                    <p class="amb-muted">Registra primero el informe del procedimiento.</p>
                @else
                    <label>Procedimiento<select name="id_procedimiento" required>
                        <option value="">Selecciona el procedimiento</option>
                        @foreach($procedimientos as $procedimiento)
                            <option value="{{ $procedimiento['id'] }}">{{ $procedimiento['titulo'] }}</option>
                        @endforeach
                    </select></label>
                @endif
            @endif
            @if(isset($catalogos[$tipoRegistro]))
                <div class="amb-catalog-lookup" data-catalogo="{{ route('ambulatorio.sugerencias', $catalogos[$tipoRegistro]) }}">
                    <label>Buscar en {{ mb_strtolower(\Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio::TIPOS[$catalogos[$tipoRegistro]][0]) }}
                        <input type="search" maxlength="100" autocomplete="off" data-catalogo-busqueda>
                    </label>
                    <button class="amb-btn amb-small" type="button" data-catalogo-consultar>@include('ambulatorio::icono', ['icono' => 'search']) Buscar</button>
                    <div role="status" data-catalogo-resultados></div>
                    <template data-catalogo-opcion>
                        <button class="amb-btn amb-small" type="button">@include('ambulatorio::icono', ['icono' => 'plus']) <span></span></button>
                    </template>
                </div>
            @endif
            @if(isset($relaciones[$tipoRegistro]))
                @php($disponibles = $ordenes->where('tipo', $relaciones[$tipoRegistro]))
                @if($disponibles->isEmpty() && $tipoRegistro !== 'procedimiento')
                    <p class="amb-muted">Esta atención no tiene órdenes pendientes de este tipo.</p>
                @else
                    <label>Orden relacionada<select name="id_orden" @if($tipoRegistro !== 'procedimiento') required @endif>
                        <option value="">{{ $tipoRegistro === 'procedimiento' ? 'Sin orden vinculada' : 'Selecciona una orden' }}</option>
                        @foreach($disponibles as $orden)<option value="{{ $orden->id }}">{{ $orden->titulo }}</option>@endforeach
                    </select></label>
                @endif
            @endif
            @unless((isset($disponibles) && $disponibles->isEmpty() && $tipoRegistro !== 'procedimiento') || (in_array($tipoRegistro, $tiposConProcedimiento, true) && $procedimientos->isEmpty()))
                @if($tipoRegistro === 'procedimiento')
                    <label>Tipo de procedimiento<select name="subtipo_procedimiento">
                        <option value="">Selecciona el tipo</option>
                        @foreach($subtiposProcedimiento as $valor => $etiqueta)<option value="{{ $valor }}">{{ $etiqueta }}</option>@endforeach
                    </select></label>
                @endif
                <label>{{ $tipoRegistro === 'receta' ? 'Medicamento' : 'Título' }}<input name="amb_titulo" maxlength="180" required></label>
                <label>{{ $tipoRegistro === 'receta' ? 'Dosis, vía, frecuencia, duración e indicaciones' : 'Detalle' }}<textarea name="amb_detalle" rows="5" maxlength="16000" required></textarea></label>
                @if(in_array($tipoRegistro, $tiposConAdjunto, true))
                    <label>{{ $tipoRegistro === 'imagen_clinica' ? 'Imagen (JPG o PNG, hasta 1,5 MB)' : 'Adjunto clínico (PDF, JPG o PNG, hasta 1,5 MB)' }}
                        <input type="file" name="archivo_clinico" accept="{{ $tipoRegistro === 'imagen_clinica' ? 'image/jpeg,image/png' : 'application/pdf,image/jpeg,image/png' }}" @required($tipoRegistro === 'imagen_clinica')>
                    </label>
                @endif
            @endunless
        @endif
        @unless((isset($disponibles) && $disponibles->isEmpty() && $tipoRegistro !== 'procedimiento') || (in_array($tipoRegistro, $tiposConProcedimiento, true) && $procedimientos->isEmpty()))
            <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'save']) {{ match($tipoRegistro) { 'receta' => 'Guardar receta', 'triaje' => 'Guardar triaje', default => 'Guardar registro' } }}</button>
        @endunless
    </form>
</details>
@endif
