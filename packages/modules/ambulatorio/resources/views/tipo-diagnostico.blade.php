<label>Tipo de diagnóstico
    <select name="amb_tipo_diagnostico">
        <option value="">Sin especificar</option>
        @foreach(\Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::TIPOS_DIAGNOSTICO as $valor => $etiqueta)
            <option value="{{ $valor }}" @selected($seleccion === $valor)>{{ $etiqueta }}</option>
        @endforeach
    </select>
</label>
