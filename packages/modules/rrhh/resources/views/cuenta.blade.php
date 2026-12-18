<label class="form-label d-block">{{ $tituloCuenta }}
    <select class="form-select" name="{{ $campo }}">
        <option value="">Seleccionar cuenta</option>
        @foreach ($cuentas as $cuenta)
            @if ($cuenta->clase === $clase && (bool) $cuenta->efectivo === ($campo === 'banco'))
                <option value="{{ $cuenta->id }}" @selected(old($campo) == $cuenta->id)>{{ $cuenta->codigo }} · {{ $cuenta->nombre }}</option>
            @endif
        @endforeach
    </select>
</label>
