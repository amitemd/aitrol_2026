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
        @if($grupos !== [])
            <label class="amb-antecedente-buscar">
                @include('ambulatorio::icono', ['icono' => 'search'])
                <input type="search" data-buscar-antecedente aria-label="Buscar antecedente" placeholder="Buscar antecedente">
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
                                @if($categoria === 'familiares')
                                    <fieldset>
                                        <legend>¿En qué familiar se presentó?</legend>
                                        @foreach($parentescos as $parentesco)
                                            <label><input type="checkbox" value="{{ $parentesco }}" data-parentesco
                                                @checked(in_array($parentesco, $item['parentescos'] ?? [], true))> {{ $parentesco }}</label>
                                        @endforeach
                                    </fieldset>
                                @endif
                                <label>Detalle {{ ($opcion['requiere_detalle'] ?? false) ? '(obligatorio)' : '(opcional)' }}
                                    <input type="text" data-antecedente-nota maxlength="250" placeholder="{{ $opcion['detalle'] ?? 'Año, tratamiento u otro dato relevante' }}"
                                        value="{{ $item['detalle'] ?? '' }}">
                                </label>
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
