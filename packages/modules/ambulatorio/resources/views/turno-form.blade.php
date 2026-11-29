<form method="post" action="{{ route('ambulatorio.turnos.store') }}" class="amb-form" data-identificar="{{ route('ambulatorio.identificar') }}">
    @csrf
    <input type="hidden" name="clave_reserva" value="{{ old('clave_reserva', (string) \Illuminate\Support\Str::uuid()) }}">
    <label>Tipo de identificación<select name="tipo_documento">
        <option value="1">Cédula</option>
        <option value="3" @selected(old('tipo_documento') == 3)>Pasaporte</option>
    </select></label>
    <label>Identificación<input required name="amb_documento" maxlength="30" autocomplete="off"></label>
    <button type="button" class="amb-btn amb-small" data-buscar-persona>Buscar en Personas</button>
    <p class="amb-inline-status" role="status" data-estado-busqueda></p>
    <div class="amb-form-pair">
        <label>Nombres<input name="amb_nombre" maxlength="120" autocomplete="off"></label>
        <label>Apellidos<input name="amb_apellido" maxlength="100" autocomplete="off"></label>
    </div>
    <label>Nacimiento<input type="date" name="amb_nacimiento" max="{{ $hoy }}" autocomplete="off"></label>
    <label>Profesional<select name="id_profesional" required>
        <option value="">Selecciona un profesional</option>
        @foreach($profesionales as $persona)<option value="{{ $persona->id }}" @selected(old('id_profesional') == $persona->id)>{{ $persona->name }}</option>@endforeach
    </select></label>
    <label>Fecha y hora<input type="datetime-local" name="inicio" value="{{ old('inicio') }}" required></label>
    <div class="amb-form-pair">
        <label>Duración (min)<input name="duracion" type="number" min="5" max="480" value="{{ old('duracion', 30) }}" required></label>
        <label>Tipo<select name="tipo">@foreach($tipos as $id => $nombre)<option value="{{ $id }}" @selected(old('tipo') === $id)>{{ $nombre }}</option>@endforeach</select></label>
    </div>
    <label>Consultorio<input name="consultorio" maxlength="80" value="{{ old('consultorio') }}"></label>
    <label>Especialidad<input name="especialidad" maxlength="100" value="{{ old('especialidad') }}"></label>
    <label>Seguro o convenio<input name="seguro" maxlength="100" value="{{ old('seguro') }}"></label>
    <label class="amb-checkbox"><input name="cortesia" type="checkbox" value="1" @checked(old('cortesia'))> Cortesía</label>
    <button class="amb-btn amb-primary">Guardar turno</button>
</form>
