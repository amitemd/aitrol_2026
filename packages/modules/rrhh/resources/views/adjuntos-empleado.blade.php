@php
    $archivos = collect(json_decode($registro?->documentos ?? '[]', true) ?? [])->filter(fn ($archivo) => isset($categorias[$archivo['categoria']]));
    $formacion = isset($categorias['titulo']);
@endphp
<div @class(['mt-3 pt-3 border-top' => $formacion])>
    <h3 class="h6 mb-2">{{ $formacion ? 'Evidencias de formación' : 'Expediente personal' }}</h3>
    <p class="small text-body-secondary mb-3">Adjunta hasta cinco documentos por guardado entre Formación y Documentos. PDF, JPG o PNG de hasta 8 MB cada uno.</p>
    <div class="row g-3 rrhh-adjuntos">
        @foreach ($categorias as $categoria => $etiqueta)
            <div class="col-md-6 col-xl-4">
                @include('partials.campo-adjunto', [
                    'campo' => 'adjuntos_'.$categoria, 'nombre' => 'adjuntos_'.$categoria.'[]', 'titulo' => $etiqueta,
                    'iconoAdjunto' => $formacion ? 'bi-mortarboard' : 'bi-file-earmark-person',
                    'formatos' => 'application/pdf,image/jpeg,image/png', 'ayuda' => 'PDF, JPG o PNG',
                    'accion' => 'Seleccionar archivos', 'multiple' => true, 'vistaPrevia' => false,
                ])
            </div>
        @endforeach
    </div>
    @error('adjuntos')<div class="text-danger small">{{ $message }}</div>@enderror
    <h3 class="fs-6 fw-semibold mt-4">{{ $formacion ? 'Archivos de formación' : 'Documentos personales' }} <span class="badge rounded-pill text-bg-light">{{ $archivos->count() }}</span></h3>
    <ul class="list-group list-group-flush">
        @forelse ($archivos as $archivo)
            <li class="list-group-item px-0">
                <a class="ficha-archivo-guardado" href="{{ route('rrhh.empleados.documento', [$registro->id, $archivo['id']]) }}" aria-label="Descargar {{ $archivo['nombre'] }}" title="Descargar {{ $archivo['nombre'] }}">
                    <i class="bi {{ Str::endsWith(Str::lower($archivo['nombre']), '.pdf') ? 'bi-file-earmark-pdf' : 'bi-file-earmark-image' }}" aria-hidden="true"></i>
                    <span><strong class="d-block fw-semibold">{{ $archivo['nombre'] }}</strong><small class="text-body-secondary">{{ $categorias[$archivo['categoria']] }} @if (!empty($archivo['fecha'])) · {{ $archivo['fecha'] }} @endif</small></span>
                    <i class="bi bi-download ms-auto" aria-hidden="true"></i>
                </a>
            </li>
        @empty
            <li class="list-group-item px-0 text-body-secondary">Todavía no hay archivos adjuntos.</li>
        @endforelse
    </ul>
</div>
