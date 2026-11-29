@php
    $idSelector = 'amb-catalogo-'.$campo.'-'.\Illuminate\Support\Str::uuid();
    $opciones = $catalogosAgenda->get($campo, collect());
    $grupos = $campo === 'consultorio'
        ? ['Consultorios' => $opciones->where('es_quirofano', false), 'Quirófanos' => $opciones->where('es_quirofano', true)]
        : ['' => $opciones];
@endphp
<div class="amb-catalog-field">
    <label for="{{ $idSelector }}">{{ $etiqueta }}</label>
    <select id="{{ $idSelector }}" name="{{ $campo }}" data-amb-catalogo="{{ $campo }}" data-placeholder="{{ $vacio ?? 'Selecciona una opción' }}">
        <option value="">{{ $vacio ?? 'Selecciona una opción' }}</option>
        @foreach($grupos as $grupo => $items)
            @if($items->isNotEmpty())
                @if($grupo !== '')<optgroup label="{{ $grupo }}">@endif
                @foreach($items as $opcion)
                    <option value="{{ $opcion->nombre }}" @selected(mb_strtolower(trim($seleccion ?? '')) === mb_strtolower($opcion->nombre))>{{ $opcion->nombre }}</option>
                @endforeach
                @if($grupo !== '')</optgroup>@endif
            @endif
        @endforeach
    </select>
    @if($crear ?? false)
        @can('permiso', ['configuracion.catalogos-ambulatorio.index', 'leer'])
            @can('permiso', ['configuracion.catalogos-ambulatorio.index', 'escribir'])
                <div class="amb-catalog-links">
                    @if($campo !== 'consultorio')
                        <a class="amb-inline-action" data-catalogo-crear="{{ $campo }}" @if($opciones->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => $campo]) }}#nuevo-catalogo" target="_blank" rel="noopener">
                            @include('ambulatorio::icono', ['icono' => 'plus']) {{ $campo === 'seguro' ? 'Crear seguro' : 'Crear especialidad' }}
                        </a>
                    @else
                        <a class="amb-inline-action" data-catalogo-crear="consultorio" @if($grupos['Consultorios']->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => 'consultorio']) }}#nuevo-catalogo" target="_blank" rel="noopener">@include('ambulatorio::icono', ['icono' => 'plus']) Crear consultorio</a>
                        <a class="amb-inline-action" data-catalogo-crear="quirofano" @if($grupos['Quirófanos']->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => 'consultorio', 'quirofano' => 1]) }}#nuevo-catalogo" target="_blank" rel="noopener">@include('ambulatorio::icono', ['icono' => 'plus']) Crear quirófano</a>
                    @endif
                </div>
            @endcan
        @endcan
    @endif
</div>
