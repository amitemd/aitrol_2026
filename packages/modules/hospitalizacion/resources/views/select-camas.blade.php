@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
<label>Sala o habitación
    <select data-hosp-location aria-label="Sala o habitación">
        <option value="">Selecciona una sala o habitación</option>
        @foreach($disponibles->groupBy(['unidad', 'habitacion']) as $unidad => $espacios)
            @foreach($espacios as $habitacion => $camasEspacio)
                <option value="{{ $unidad.'|'.$habitacion }}" data-hosp-unit="{{ $unidad }}" @selected($camasEspacio->contains(fn ($cama) => $cama->id == old('id_cama')))>
                    {{ $habitacion }} · {{ Flujo::UNIDADES[$unidad] }}
                </option>
            @endforeach
        @endforeach
    </select>
</label>
<label>{{ $etiquetaCama }}
    <select name="id_cama" data-hosp-bed @required($camaRequerida ?? false)>
        <option value="">Selecciona una cama</option>
        @foreach($disponibles as $opcionCama)
            <option value="{{ $opcionCama->id }}" data-hosp-unit="{{ $opcionCama->unidad }}" data-hosp-location="{{ $opcionCama->unidad.'|'.$opcionCama->habitacion }}" @selected(old('id_cama') == $opcionCama->id)>
                Cama {{ $opcionCama->codigo }} · {{ $opcionCama->habitacion }}
            </option>
        @endforeach
    </select>
</label>
<p class="amb-muted hosp-wide" data-hosp-bed-notice @if($disponibles->isNotEmpty()) hidden @endif aria-live="polite">No hay camas disponibles para la selección.</p>
