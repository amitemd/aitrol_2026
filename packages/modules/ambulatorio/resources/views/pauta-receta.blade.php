@php
    use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;

    $unidades = FlujoAmbulatorio::UNIDADES_RECETA;
    $personalizada = ($texto['amb_frecuencia_tipo'] ?? '') === 'personalizada';
    $cantidad = FlujoAmbulatorio::cantidadReceta($texto);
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
    <label data-frecuencia-tomas @unless($personalizada) hidden @endunless>Total de tomas del tratamiento
        <input type="number" name="amb_total_tomas" value="{{ $texto['amb_total_tomas'] ?? '' }}" min="1" max="87600" step="1" @disabled(!$personalizada)>
    </label>
    <label>Duración en días
        <input type="number" name="amb_duracion_dias" value="{{ $texto['amb_duracion_dias'] ?? '' }}" min="1" max="3650" step="1">
    </label>
    <label>Cantidad total a dispensar
        <input type="text" data-cantidad-receta value="{{ $cantidad }}" placeholder="Cálculo automático" readonly>
    </label>
    <label>Unidad a dispensar
        <input type="text" data-unidad-cantidad value="{{ $unidades[$texto['amb_unidad_dosis'] ?? ''] ?? '' }}" readonly>
    </label>
    <div class="amb-pauta-total"><span>Cantidad en letras</span> <output data-cantidad-letras>{{ FlujoAmbulatorio::cantidadRecetaEnLetras($cantidad) ?: '—' }}</output></div>
    <p class="amb-pauta-calculo" role="status" data-pauta-calculo hidden></p>
</fieldset>
