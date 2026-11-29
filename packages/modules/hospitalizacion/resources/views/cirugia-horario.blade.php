@php
    $zona = config('auditoria.zona_horaria');
    $horaCirugia = isset($caso) ? \Illuminate\Support\Carbon::parse($caso->inicio, config('app.timezone'))
        ->timezone($zona)->addMinutes($caso->preparacion)->format('Y-m-d\TH:i') : null;
@endphp
<label>Quirófano<select name="quirofano" required><option value="">Selecciona</option>
    @foreach($quirofanos as $sala)
        <option value="{{ $sala->id }}" @selected((string) old('quirofano', $caso->id_quirofano ?? '') === (string) $sala->id)>{{ $sala->nombre }}</option>
    @endforeach
</select></label>
@foreach(['cirujano' => ['Cirujano responsable', $caso->id_cirujano ?? null], 'anestesia' => ['Responsable de anestesia', $caso->id_anestesia ?? null]] as $campo => [$etiqueta, $actual])
    <label>{{ $etiqueta }}<select name="{{ $campo }}" required><option value="">Selecciona</option>
        @foreach($profesionales as $profesional)
            <option value="{{ $profesional->id }}" @selected((string) old($campo, $actual) === (string) $profesional->id)>{{ $profesional->name }}</option>
        @endforeach
    </select></label>
@endforeach
<label>Fecha y hora de cirugía<input type="datetime-local" name="inicio" value="{{ old('inicio', $horaCirugia) }}" required></label>
@foreach(['duracion' => ['Duración de la cirugía', 120, 1, 1440], 'preparacion' => ['Preparación', 30, 0, 720], 'limpieza' => ['Limpieza y disponibilidad de sala', 30, 0, 720]] as $campo => [$etiqueta, $inicial, $minimo, $maximo])
    <label>{{ $etiqueta }} (min)<input class="hosp-numeric" type="number" name="{{ $campo }}" min="{{ $minimo }}" max="{{ $maximo }}"
        value="{{ old($campo, $caso->{$campo} ?? $inicial) }}" required></label>
@endforeach
<p class="hosp-wide amb-muted" data-hosp-surgery-block role="status">Selecciona la hora de cirugía para calcular el bloque de quirófano.</p>
