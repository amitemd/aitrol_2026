@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
<label>{{ $etiquetaCama }}
    <select name="id_cama" @required($camaRequerida ?? false)>
        <option value="">Selecciona</option>
        @foreach($disponibles->groupBy('unidad') as $unidad => $camasUnidad)
            <optgroup label="{{ Flujo::UNIDADES[$unidad] }}" data-hosp-unit="{{ $unidad }}">
                @foreach($camasUnidad as $opcionCama)
                    <option value="{{ $opcionCama->id }}" @selected(old('id_cama') == $opcionCama->id)>Habitación {{ $opcionCama->habitacion }} · Cama {{ $opcionCama->codigo }}</option>
                @endforeach
            </optgroup>
        @endforeach
    </select>
</label>
