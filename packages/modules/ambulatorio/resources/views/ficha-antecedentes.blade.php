<section class="amb-panel amb-antecedentes">
    <header class="amb-panel-head">
        <h2>Antecedentes del paciente</h2>
        <a class="amb-inline-action" data-panel-navegacion="antecedentes" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'antecedentes']) }}#panel-clinico">
            @include('ambulatorio::icono', ['icono' => 'clock']) Ver historial
        </a>
    </header>
    <div class="amb-antecedentes-grid">
        @foreach(\Aitrol\Ambulatorio\Domain\AntecedentesClinicos::CATEGORIAS as $categoria => $titulo)
            @php($detalle = $antecedentesActuales->get($categoria)['contenido']['amb_detalle'] ?? '')
            <article class="amb-antecedente">
                @if($puedeEditarAntecedentes)
                    <button class="amb-btn amb-small" type="button" data-editar-antecedente="{{ route('ambulatorio.antecedentes.editar', [$cita->id, $categoria]) }}">
                        @include('ambulatorio::icono', ['icono' => $categoria === 'familiares' ? 'users' : 'file-earmark-text'])
                        <span>{{ $titulo }}</span>
                    </button>
                @else
                    <strong>{{ $titulo }}</strong>
                @endif
                <p>{{ $detalle !== '' ? $detalle : 'Sin registro en esta categoría' }}</p>
            </article>
        @endforeach
    </div>
</section>
