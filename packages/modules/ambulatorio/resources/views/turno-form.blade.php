<form method="post" action="{{ route('ambulatorio.turnos.store') }}" class="amb-form" data-identificar="{{ route('ambulatorio.identificar') }}" data-preserve>
    @csrf
    <input type="hidden" name="clave_reserva" value="{{ old('clave_reserva', (string) \Illuminate\Support\Str::uuid()) }}">
    <label>Tipo de identificación<select name="tipo_documento">
        <option value="1">Cédula</option>
        <option value="3" @selected(old('tipo_documento') == 3)>Pasaporte</option>
    </select></label>
    <div class="amb-turno-identificacion">
        <label>Identificación<input required name="amb_documento" maxlength="30" autocomplete="off"></label>
        <button type="button" class="amb-btn amb-small" aria-label="Buscar en Personas" data-buscar-persona>@include('ambulatorio::icono', ['icono' => 'search']) Buscar</button>
    </div>
    <label>Nombres<input name="amb_nombre" maxlength="255" autocomplete="off" data-persona="nombre"></label>
    <label>Apellidos<input name="amb_apellido" maxlength="100" autocomplete="off" data-persona="apellido"></label>
    <label>Fecha de nacimiento<input type="date" name="amb_nacimiento" max="{{ $hoy }}" autocomplete="off" data-persona="fecha_nacimiento"></label>
    <label>Correo electrónico<input name="amb_email" type="email" maxlength="500" autocomplete="off" data-persona="email"></label>
    <label>Teléfono<input name="amb_telefono" type="tel" maxlength="100" autocomplete="off" data-persona="telefono"></label>
    <label>Celular<input name="amb_celular" type="tel" maxlength="100" autocomplete="off" data-persona="celular"></label>
    <label class="amb-turno-direccion">Dirección<input name="amb_direccion" maxlength="255" autocomplete="off" data-persona="direccion"></label>
    <p class="amb-inline-status amb-turno-estado" role="status" data-estado-busqueda></p>
    <div class="amb-turno-opciones">
        <label class="amb-editar-persona" data-editar-persona-control hidden>
            <input type="checkbox" name="editar_persona" value="1" aria-describedby="amb-editar-persona-ayuda" disabled>
            <span>Permitir editar</span>
        </label>
        <span id="amb-editar-persona-ayuda" class="amb-editar-persona-ayuda" hidden>Los cambios se guardan en Personas junto con el turno.</span>
        <details class="amb-turno-filiacion">
            <summary><span>@include('ambulatorio::icono', ['icono' => 'contact']) Más datos del domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary>
            <div class="amb-turno-filiacion-grid">
                <label data-persona-ciudad hidden>Ciudad<input readonly data-persona="ciudad"></label>
                <label>Urbanización<input name="amb_urbanizacion" maxlength="100" autocomplete="off" data-persona="urbanizacion"></label>
                <label>Etapa<input name="amb_etapa" maxlength="100" autocomplete="off" data-persona="etapa"></label>
                <label>Manzana<input name="amb_manzana" maxlength="100" autocomplete="off" data-persona="manzana"></label>
                <label>Villa<input name="amb_villa" maxlength="100" autocomplete="off" data-persona="villa"></label>
                <label>Referencia<input name="amb_referencia" maxlength="1000" autocomplete="off" data-persona="referencia"></label>
            </div>
        </details>
    </div>
    <label>Profesional<select name="id_profesional" data-especialidad-profesional required>
        <option value="">Selecciona un profesional</option>
        @foreach($profesionales as $persona)<option value="{{ $persona->id }}" data-especialidad="{{ $persona->especialidad_ambulatoria }}" @selected(old('id_profesional') == $persona->id)>{{ $persona->name }}</option>@endforeach
    </select></label>
    <label>Fecha y hora<input type="datetime-local" name="inicio" value="{{ old('inicio') }}" required></label>
    <div class="amb-form-pair">
        <label>Duración (min)<input name="duracion" type="number" min="5" max="480" value="{{ old('duracion', 30) }}" required></label>
        <label>Tipo<select name="tipo">@foreach($tipos as $id => $nombre)<option value="{{ $id }}" @selected(old('tipo') === $id)>{{ $nombre }}</option>@endforeach</select></label>
    </div>
    @include('ambulatorio::catalogo-select', ['campo' => 'consultorio', 'etiqueta' => 'Consultorio o quirófano', 'seleccion' => old('consultorio'), 'crear' => true])
    @include('ambulatorio::catalogo-select', ['campo' => 'especialidad', 'etiqueta' => 'Especialidad', 'seleccion' => old('especialidad'), 'crear' => true])
    @include('ambulatorio::catalogo-select', ['campo' => 'seguro', 'etiqueta' => 'Seguro o convenio', 'seleccion' => old('seguro'), 'crear' => true])
    <label class="amb-checkbox"><input name="cortesia" type="checkbox" value="1" @checked(old('cortesia'))> Cortesía</label>
    <button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'save']) Guardar turno</button>
    <p class="amb-inline-status amb-turno-estado" role="alert" data-form-error hidden></p>
</form>
