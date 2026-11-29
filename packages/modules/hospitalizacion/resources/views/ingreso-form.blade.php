@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
<form class="amb-form hosp-form-grid" action="{{ route('hospitalizacion.estancias.store') }}" method="post" data-hosp-admit="{{ route('hospitalizacion.identificar') }}">
    @csrf
    <label>Tipo de identificación<select name="tipo_documento">@foreach(Flujo::DOCUMENTOS as $id => $tipo)<option value="{{ $id }}" @selected(old('tipo_documento') == $id)>{{ $tipo }}</option>@endforeach</select></label>
    <label>Identificación<input name="hosp_documento" required maxlength="30" autocomplete="off"></label>
    <div class="hosp-actions hosp-field-action"><button class="amb-btn" type="button" data-hosp-lookup>@include('ambulatorio::icono', ['icono' => 'search']) Buscar persona</button></div>
    <p class="amb-muted hosp-wide" data-hosp-message aria-live="polite"></p>
    <label>Nombres<input name="hosp_nombre" maxlength="100" autocomplete="off"></label>
    <label>Apellidos<input name="hosp_apellido" maxlength="100" autocomplete="off"></label>
    <label>Fecha de nacimiento<input name="hosp_nacimiento" type="date" max="{{ now(config('auditoria.zona_horaria'))->toDateString() }}"></label>
    <label>Sexo registrado<select name="hosp_sexo"><option value="">Sin registrar</option>@foreach(Flujo::SEXOS as $id => $sexo)<option value="{{ $id }}">{{ $sexo }}</option>@endforeach</select></label>
    <label>Grupo sanguíneo<select name="hosp_sangre"><option value="">Sin registrar</option>@foreach(Flujo::SANGRE as $sangre)<option>{{ $sangre }}</option>@endforeach</select></label>
    <label>Fuente del grupo sanguíneo<input name="hosp_sangre_fuente" maxlength="200" placeholder="Ej. informe de laboratorio"></label>
    <label>Procedencia<select name="procedencia" required>
        <option value="">Selecciona</option>
        @foreach(['emergencia' => 'Emergencia', 'programado' => 'Ingreso programado', 'referencia' => 'Referencia externa', 'ambulatorio' => 'Atención ambulatoria'] as $id => $procedencia)
            <option value="{{ $id }}" @selected(old('procedencia') === $id)>{{ $procedencia }}</option>
        @endforeach
    </select></label>
    <label>Unidad de ingreso<select name="unidad" required><option value="">Selecciona</option>@foreach(Flujo::UNIDADES as $id => $unidad)<option value="{{ $id }}" @selected(old('unidad') === $id)>{{ $unidad }}</option>@endforeach</select></label>
    @include('hospitalizacion::select-camas', ['etiquetaCama' => 'Cama (puede quedar pendiente en Emergencia)'])
    <label>Responsable asignado<select name="id_responsable"><option value="">Por asignar</option>@foreach($responsables as $responsable)<option value="{{ $responsable->id }}" @selected(old('id_responsable') == $responsable->id)>{{ $responsable->name }}</option>@endforeach</select></label>
    <label class="hosp-wide">Motivo de ingreso<textarea name="hosp_motivo" maxlength="4000" required rows="3"></textarea></label>
    <div class="hosp-wide"><button class="amb-btn amb-primary" type="submit">Registrar ingreso</button></div>
</form>
