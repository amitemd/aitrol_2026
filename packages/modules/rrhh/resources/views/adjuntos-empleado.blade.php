@php($archivos = collect(json_decode($registro?->documentos ?? '[]', true) ?? []))
<div class="mt-3 pt-3 border-top">
    <h3 class="h6 mb-2">{{ isset($categorias['titulo']) ? 'Evidencias de formación' : 'Expediente personal' }}</h3>
    <p class="small text-body-secondary">PDF, JPG o PNG de hasta 8 MB. Puedes añadir hasta cinco archivos por guardado.</p>
    <div class="row g-3">
        @foreach ($categorias as $categoria => $etiqueta)
            <div class="col-md-6">
                <label class="form-label" for="rrhh-adjuntos-{{ $categoria }}">{{ $etiqueta }}</label>
                <input class="form-control" type="file" id="rrhh-adjuntos-{{ $categoria }}" name="adjuntos_{{ $categoria }}[]" accept=".pdf,.jpg,.jpeg,.png" multiple>
                @foreach ($archivos->where('categoria', $categoria) as $archivo)
                    <a class="small d-block mt-1 text-break" href="{{ route('rrhh.empleados.documento', [$registro->id, $archivo['id']]) }}"><i class="bi bi-file-earmark-arrow-down me-1" aria-hidden="true"></i>{{ $archivo['nombre'] }}</a>
                @endforeach
                @error('adjuntos_'.$categoria)<div class="text-danger small">{{ $message }}</div>@enderror
                @error('adjuntos_'.$categoria.'.*')<div class="text-danger small">{{ $message }}</div>@enderror
            </div>
        @endforeach
    </div>
    @error('adjuntos')<div class="text-danger small">{{ $message }}</div>@enderror
</div>
