<dl class="amb-measurements">
    @foreach($medicionesTriaje as $campo => [$etiqueta, $unidad])
        @if(filled($toma->contenido[$campo] ?? null))
            <div><dt>{{ $etiqueta }}</dt><dd>{{ $toma->contenido[$campo] }} <span>{{ $unidad }}</span></dd></div>
        @endif
    @endforeach
</dl>
@if(filled($toma->contenido['amb_detalle'] ?? null))
    <p class="amb-triaje-nota">{{ $toma->contenido['amb_detalle'] }}</p>
@endif
