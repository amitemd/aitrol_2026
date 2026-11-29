@php
    $opciones = $catalogosAgenda->get($campo, collect());
    $grupos = $campo === 'consultorio'
        ? ['Consultorios' => $opciones->where('es_quirofano', false), 'Quirófanos' => $opciones->where('es_quirofano', true)]
        : ['' => $opciones];
@endphp
<div class="amb-catalog-field">
    <label>{{ $etiqueta }}
        <select name="{{ $campo }}" data-amb-catalogo="{{ $campo }}" data-placeholder="{{ $vacio ?? 'Selecciona una opción' }}">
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
    </label>
    @if($crear ?? false)
        @can('permiso', ['configuracion.catalogos-ambulatorio.index', 'leer'])
            @can('permiso', ['configuracion.catalogos-ambulatorio.index', 'escribir'])
                <div class="amb-catalog-links">
                    @if($campo !== 'consultorio')
                        <a data-catalogo-crear="{{ $campo }}" @if($opciones->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => $campo]) }}#nuevo-catalogo" target="_blank" rel="noopener">
                            {{ $campo === 'seguro' ? 'Crear seguro' : 'Crear especialidad' }}
                        </a>
                    @else
                        <a data-catalogo-crear="consultorio" @if($grupos['Consultorios']->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => 'consultorio']) }}#nuevo-catalogo" target="_blank" rel="noopener">Crear consultorio</a>
                        <a data-catalogo-crear="quirofano" @if($grupos['Quirófanos']->isNotEmpty()) hidden @endif
                            href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => 'consultorio', 'quirofano' => 1]) }}#nuevo-catalogo" target="_blank" rel="noopener">Crear quirófano</a>
                    @endif
                </div>
            @endcan
        @endcan
    @endif
</div>
