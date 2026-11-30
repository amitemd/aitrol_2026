@if($categoria === 'familiares')
    <fieldset>
        <legend>¿Quién tiene o tuvo esta enfermedad?</legend>
        @php($registrados = $item['parentescos'] ?? [])
        @foreach([...$parentescos, ...array_intersect(\Aitrol\Ambulatorio\Domain\AntecedentesClinicos::PARENTESCOS_ANTERIORES, $registrados)] as $parentesco)
            <label><input type="checkbox" value="{{ $parentesco }}" data-parentesco @checked(in_array($parentesco, $registrados, true))> {{ $parentesco }}</label>
        @endforeach
    </fieldset>
@endif
<label>Detalle {{ ($opcion['requiere_detalle'] ?? false) ? '(obligatorio)' : '(opcional)' }}
    <input type="text" data-antecedente-nota maxlength="250"
        placeholder="{{ $opcion['detalle'] ?? ($categoria === 'familiares' ? 'Familiar, edad de inicio o si aún tiene la enfermedad' : 'Año, tratamiento u otro dato relevante') }}"
        value="{{ $item['detalle'] ?? '' }}">
</label>
