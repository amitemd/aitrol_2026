@if(in_array($categoria, ['patologicos', 'familiares'], true))
    <fieldset>
        <legend>¿Quién tiene o tuvo esta enfermedad?</legend>
        @php($registrados = $item['parentescos'] ?? [])
        @if($categoria === 'patologicos')
            <label><input type="checkbox" data-antecedente-paciente @checked($item['paciente'] ?? true)> Paciente</label>
        @endif
        @foreach([...$parentescos, ...array_intersect(\Aitrol\Ambulatorio\Domain\AntecedentesClinicos::PARENTESCOS_ANTERIORES, $registrados)] as $parentesco)
            <label><input type="checkbox" value="{{ $parentesco }}" data-parentesco @checked(in_array($parentesco, $registrados, true))> {{ $parentesco }}</label>
        @endforeach
    </fieldset>
    <div class="amb-antecedentes-familiares" data-detalles-familiares>
        @foreach($registrados as $parentesco)
            @include('ambulatorio::antecedente-familiar-detalle', ['familiar' => $item['familiares'][$parentesco] ?? []])
        @endforeach
    </div>
    <template data-detalle-familiar-plantilla>
        @include('ambulatorio::antecedente-familiar-detalle', ['parentesco' => '', 'familiar' => []])
    </template>
@endif
<label>{{ $categoria === 'familiares' ? 'Detalle general de la enfermedad' : 'Detalle' }} {{ ($opcion['requiere_detalle'] ?? false) ? '(obligatorio)' : '(opcional)' }}
    <input type="text" data-antecedente-nota maxlength="250"
        placeholder="{{ $opcion['detalle'] ?? 'Año, tratamiento u otro dato relevante' }}"
        value="{{ $item['detalle'] ?? '' }}">
</label>
