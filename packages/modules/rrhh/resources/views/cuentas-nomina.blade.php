@can('permiso', ['contabilidad.asientos.index', 'escribir'])
    @if ($esPago)
        @include('rrhh::cuenta', ['campo' => 'banco', 'tituloCuenta' => 'Caja o banco', 'clase' => 'activo'])
        <label class="form-label">Fecha del pago<input type="date" class="form-control" name="fecha_pago" required></label>
    @else
        <fieldset class="row g-2 my-2">
            <legend class="fs-6">Contabilidad del rol</legend>
            @foreach ([['gasto', 'Gasto de remuneraciones', 'gasto'], ['sueldos', 'Sueldos por pagar', 'pasivo'], ['otros', 'Otras deducciones por pagar, si aplican', 'pasivo'], ['intereses', 'Ingreso por intereses, si aplica', 'ingreso']] as [$campo, $tituloCuenta, $clase])
                <div class="col-md-6">@include('rrhh::cuenta')</div>
            @endforeach
        </fieldset>
    @endif
@endcan
