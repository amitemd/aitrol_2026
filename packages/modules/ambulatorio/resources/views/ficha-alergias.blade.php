<div class="amb-allergy @if($alergias) amb-allergy-note @endif">
    @include('ambulatorio::icono', ['icono' => 'shield-plus'])
    <div>
        <strong>Alergias</strong>
        @if($alergias)
            <p>{{ $alergias['amb_titulo'] }} · {{ $alergias['amb_detalle'] }}</p>
        @else
            <p>Sin información registrada.</p>
        @endif
    </div>
    <a class="amb-inline-action" data-panel-navegacion="antecedentes" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'antecedentes']) }}#panel-clinico">@include('ambulatorio::icono', ['icono' => 'shield-plus']) Ver alergias e historial</a>
</div>
