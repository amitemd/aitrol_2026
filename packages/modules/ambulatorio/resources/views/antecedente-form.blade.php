@php($seleccion = $actual['contenido']['amb_seleccion'] ?? [])
<form method="post" action="{{ route('ambulatorio.antecedentes.guardar', [$cita->id, $categoria]) }}" data-antecedente-form>
    <header class="amb-panel-head">
        <h2 id="amb-antecedente-titulo">{{ $titulo }}</h2>
        <button class="amb-btn amb-small amb-btn-on-blue" type="button" data-cerrar-antecedente aria-label="Cerrar">
            @include('ambulatorio::icono', ['icono' => 'x-circle'])
        </button>
    </header>
    <input type="hidden" name="revision" value="{{ $actual['revision'] ?? 0 }}">
    <input type="hidden" name="clave" value="{{ \Illuminate\Support\Str::uuid() }}">
    <div class="amb-antecedente-contenido">
        @if($permiteCie10)
            <section class="amb-antecedente-grupo amb-antecedente-cie10">
                <label for="amb-antecedente-cie10"><strong>Agregar enfermedad del catálogo CIE-10</strong></label>
                <p class="amb-muted" id="amb-antecedente-cie10-ayuda">{{ $categoria === 'familiares' ? 'Selecciona la enfermedad e indica qué familiares la tienen o la tuvieron.' : 'Registra las enfermedades del paciente. Las de sus familiares se registran en Familiares.' }}</p>
                <select id="amb-antecedente-cie10" data-cie10="{{ route('ambulatorio.catalogos.cie10') }}" aria-describedby="amb-antecedente-cie10-ayuda">
                    <option></option>
                </select>
                <p class="amb-muted" data-antecedente-cie10-estado role="status" hidden></p>
                <div class="amb-antecedente-cie10-lista" data-antecedentes-cie10>
                    @foreach($seleccion as $item)
                        @if(isset($item['codigo']))
                            @include('ambulatorio::antecedente-cie10-item')
                        @endif
                    @endforeach
                </div>
                <template data-antecedente-cie10-plantilla>
                    @include('ambulatorio::antecedente-cie10-item', ['item' => null])
                </template>
            </section>
        @endif
        @if($grupos !== [])
            <label class="amb-antecedente-buscar">
                @include('ambulatorio::icono', ['icono' => 'search'])
                <input type="search" data-buscar-antecedente aria-label="Filtrar antecedentes frecuentes" placeholder="Filtrar antecedentes frecuentes">
            </label>
            <p class="amb-muted" data-antecedente-sin-resultados hidden>Sin coincidencias en esta categoría.</p>
        @endif
        @foreach($grupos as $grupo => $opciones)
            <section class="amb-antecedente-grupo" data-antecedente-grupo>
                <h3>{{ $grupo }}</h3>
                <div class="amb-antecedente-opciones">
                    @foreach($opciones as $opcion)
                        @php($nombre = $opcion['nombre'])
                        @php($item = $seleccion[$nombre] ?? null)
                        <div class="amb-antecedente-opcion" data-antecedente-opcion>
                            <label><input type="checkbox" value="{{ $nombre }}" data-antecedente-check @checked($item !== null)> {{ $nombre }}</label>
                            <div class="amb-antecedente-detalle" data-antecedente-detalle @unless($item) hidden @endunless>
                                @include('ambulatorio::antecedente-detalle')
                            </div>
                        </div>
                    @endforeach
                </div>
            </section>
        @endforeach
        <label class="amb-antecedente-observacion">{{ $grupos === [] ? 'Observación' : 'Información adicional u otros antecedentes' }}
            <textarea name="amb_observacion" rows="3" maxlength="4000">{{ $actual['contenido']['amb_observacion'] ?? '' }}</textarea>
        </label>
    </div>
    <footer class="amb-antecedente-pie">
        <p class="amb-inline-status" role="alert" data-antecedente-error hidden></p>
        @if($grupos !== [])
            <button class="amb-btn" type="button" data-limpiar-antecedente>@include('ambulatorio::icono', ['icono' => 'x-circle']) Limpiar selección</button>
        @endif
        <button class="amb-btn" type="button" data-cerrar-antecedente>@include('ambulatorio::icono', ['icono' => 'arrow-left']) Cancelar</button>
        <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'save']) Aplicar y guardar</button>
    </footer>
</form>
