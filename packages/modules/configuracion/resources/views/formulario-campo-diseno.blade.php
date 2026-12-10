@php($tipoActual = $campo['tipo'] ?? 'texto')
<fieldset class="border rounded p-3 mb-3" data-formulario-campo>
    <legend class="visually-hidden">Configuración del campo</legend>
    <div class="row g-3 align-items-end">
        <div class="col-md-5">
            <label class="form-label" for="campo-etiqueta-{{ $indice }}">Etiqueta</label>
            <input class="form-control" id="campo-etiqueta-{{ $indice }}" name="campos[{{ $indice }}][etiqueta]" required maxlength="120" value="{{ is_string($campo['etiqueta'] ?? null) ? $campo['etiqueta'] : '' }}">
        </div>
        <div class="col-md-3">
            <label class="form-label" for="campo-tipo-{{ $indice }}">Tipo</label>
            <select class="form-select" id="campo-tipo-{{ $indice }}" name="campos[{{ $indice }}][tipo]" data-formulario-tipo>
                @foreach ($tipos as $tipo => $nombre)
                    <option value="{{ $tipo }}" @selected($tipoActual === $tipo)>{{ $nombre }}</option>
                @endforeach
            </select>
        </div>
        <div class="col-md-2">
            <label class="form-check mb-2"><input class="form-check-input" type="checkbox" name="campos[{{ $indice }}][requerido]" value="1" @checked(! empty($campo['requerido']))> Obligatorio</label>
        </div>
        <div class="col-md-2 text-md-end">
            <button class="btn btn-outline-danger btn-sm" type="button" data-formulario-quitar>Quitar campo</button>
        </div>
        <div class="col-12" data-formulario-opciones @if ($tipoActual !== 'opciones') hidden @endif>
            <label class="form-label" for="campo-opciones-{{ $indice }}">Opciones, una por línea</label>
            <textarea class="form-control" id="campo-opciones-{{ $indice }}" name="campos[{{ $indice }}][opciones]" rows="3" maxlength="2000">{{ is_string($campo['opciones'] ?? null) ? $campo['opciones'] : '' }}</textarea>
        </div>
    </div>
</fieldset>
