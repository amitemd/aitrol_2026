<fieldset class="amb-antecedente-familiar" data-detalle-familiar="{{ $parentesco }}">
    <legend data-detalle-familiar-titulo>{{ $parentesco }}</legend>
    <label>Parentesco específico
        <input type="text" maxlength="80" data-familiar-referencia value="{{ $familiar['referencia'] ?? '' }}"
            placeholder="Ej. tía materna o hermano mayor">
    </label>
    <label>Situación de la enfermedad
        <select data-familiar-situacion>
            <option value="">Sin registrar</option>
            @foreach(\Aitrol\Ambulatorio\Domain\AntecedentesClinicos::SITUACIONES_FAMILIARES as $valor => $etiqueta)
                <option value="{{ $valor }}" @selected(($familiar['situacion'] ?? '') === $valor)>{{ $etiqueta }}</option>
            @endforeach
        </select>
    </label>
    <label>Edad aproximada al diagnóstico (años)
        <input type="number" min="0" max="130" step="1" data-familiar-edad value="{{ $familiar['edad_diagnostico'] ?? '' }}">
    </label>
    <label>Información relevante
        <textarea rows="2" maxlength="300" data-familiar-nota placeholder="Tratamiento, complicaciones o desenlace">{{ $familiar['nota'] ?? '' }}</textarea>
    </label>
</fieldset>
