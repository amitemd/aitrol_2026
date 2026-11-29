<form class="amb-form" method="post" action="{{ $recurso ? route('ambulatorio.recursos.actualizar', [$tipo, $recurso->id]) : route('ambulatorio.recursos.guardar', $tipo) }}">
    @csrf
    @if($recurso)
        @method('PUT')
        <input type="hidden" name="revision" value="{{ $recurso->revision }}">
    @endif
    @if($tipo === 'horarios')
        @php([$desde, $hasta] = $recurso ? explode('–', $recurso->detalle, 2) : ['', ''])
        <label>Día<select name="nombre" required>
            @foreach($dias as $dia)<option @selected($recurso?->nombre === $dia)>{{ $dia }}</option>@endforeach
        </select></label>
        <div class="amb-form-pair">
            <label>Desde<input name="desde" type="time" value="{{ $desde }}" required></label>
            <label>Hasta<input name="hasta" type="time" value="{{ $hasta }}" required></label>
        </div>
    @else
        <label>Nombre<input name="nombre" maxlength="160" value="{{ $recurso?->nombre }}" required></label>
        <label>Detalle<textarea name="detalle" maxlength="5000" rows="5" required>{{ $recurso?->detalle }}</textarea></label>
    @endif
    <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'save']) Guardar</button>
</form>
