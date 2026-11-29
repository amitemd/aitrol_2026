@php
    $unidades = \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::UNIDADES_RECETA;
    $personalizada = ($texto['amb_frecuencia_tipo'] ?? '') === 'personalizada';
@endphp
<fieldset class="amb-pauta-receta" data-pauta-receta>
    <legend>Pauta y dispensación</legend>
    <label>Dosis por toma
        <input type="number" name="amb_dosis" value="{{ $texto['amb_dosis'] ?? '' }}" min="0.001" max="999999" step="0.001">
    </label>
    <label>Unidad por toma
        <select name="amb_unidad_dosis"><option value="">Selecciona una unidad</option>
            @foreach($unidades as $clave => $unidad)<option value="{{ $clave }}" @selected(($texto['amb_unidad_dosis'] ?? '') === $clave)>{{ $unidad }}</option>@endforeach
        </select>
    </label>
    <label>Vía de administración
        <input name="amb_via" value="{{ $texto['amb_via'] ?? '' }}" maxlength="80" data-nota-texto>
    </label>
    <label>Frecuencia
        <select name="amb_frecuencia_tipo">
            <option value="horas" @selected(!$personalizada)>Intervalo en horas</option>
            <option value="personalizada" @selected($personalizada)>Pauta personalizada</option>
        </select>
    </label>
    <label data-frecuencia-horas @if($personalizada) hidden @endif>Cada cuántas horas
        <input type="number" name="amb_intervalo_horas" value="{{ $texto['amb_intervalo_horas'] ?? '' }}" min="1" max="8760" step="1" @disabled($personalizada)>
    </label>
    <label data-frecuencia-texto @unless($personalizada) hidden @endunless>Especifica la frecuencia
        <input name="amb_frecuencia" value="{{ $texto['amb_frecuencia'] ?? '' }}" maxlength="200" data-nota-texto @disabled(!$personalizada)>
    </label>
    <label>Duración en días
        <input type="number" name="amb_duracion_dias" value="{{ $texto['amb_duracion_dias'] ?? '' }}" min="1" max="3650" step="1">
    </label>
    <label>Cantidad total a dispensar
        <input type="number" name="amb_cantidad" value="{{ $texto['amb_cantidad'] ?? '' }}" min="0.001" max="999999" step="0.001">
    </label>
    <label>Unidad a dispensar
        <select name="amb_unidad_cantidad"><option value="">Selecciona una unidad</option>
            @foreach($unidades as $clave => $unidad)<option value="{{ $clave }}" @selected(($texto['amb_unidad_cantidad'] ?? '') === $clave)>{{ $unidad }}</option>@endforeach
        </select>
    </label>
    @if(class_exists(\NumberFormatter::class))
        <div class="amb-pauta-total"><span>Cantidad en letras</span> <output data-cantidad-letras>{{ $texto['amb_cantidad_letras'] ?? '—' }}</output></div>
    @else
        <label>Cantidad en letras<input name="amb_cantidad_letras" value="{{ $texto['amb_cantidad_letras'] ?? '' }}" maxlength="180" data-nota-texto></label>
    @endif
    <div class="amb-pauta-calculo" data-pauta-calculo hidden>
        <span role="status" data-pauta-sugerida></span>
        <button type="button" class="amb-btn amb-small" data-aplicar-cantidad>@include('ambulatorio::icono', ['icono' => 'check']) Usar cantidad sugerida</button>
    </div>
</fieldset>
