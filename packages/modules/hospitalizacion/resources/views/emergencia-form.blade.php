@use('Aitrol\Hospitalizacion\Domain\FlujoEmergencia', 'Flujo')
@php
    $automatico = in_array($accion, ['triaje', 'valoracion'], true);
    $camposGuardados = $edicion->contenido['campos'] ?? [];
    $glasgow = $edicion->contenido['glasgow'] ?? [];
    $clasificacion = $edicion->contenido['clasificacion'] ?? [];
@endphp
<form class="amb-form hosp-ed-form" method="post" action="{{ route('hospitalizacion.emergencia.eventos.store', $paciente->id) }}"
    @if($automatico) data-hosp-autosave @endif>
    @include('hospitalizacion::emergencia-datos-envio', ['claveEnvio' => $edicion?->clave])
    <div class="hosp-ed-form-head">
        <h2>{{ $accion === 'triaje' ? ($edicion ? 'Triaje y signos vitales' : ($nivel ? 'Nueva toma de signos vitales' : 'Registrar triaje y signos vitales')) : Flujo::EVENTOS[$accion] }}</h2>
        @if($accion === 'triaje')
            <a class="amb-btn amb-small" href="{{ route('hospitalizacion.emergencia.index', ['estancia' => $paciente->id, 'panel' => 'triaje', 'nueva_toma' => 1]) }}"
                data-hosp-new-reading @if($edicion === null) hidden @endif>
                @include('ambulatorio::icono', ['icono' => 'plus']) Nueva toma
            </a>
        @endif
    </div>
    @if($accion === 'triaje')
        <fieldset class="hosp-ed-measurements hosp-ed-glasgow" data-hosp-glasgow>
            <legend>Escala de Glasgow estándar</legend>
            <div class="hosp-ed-glasgow-grid">
                @foreach(Flujo::GLASGOW as $componente => [$etiqueta, $sigla, $opciones])
                    <label>
                        {{ $etiqueta }} ({{ $sigla }})
                        <select name="hosp_glasgow[{{ $componente }}]" data-hosp-gcs="{{ $sigla }}">
                            <option value="">Selecciona la respuesta</option>
                            @foreach($opciones as $puntos => $respuesta)
                                <option value="{{ $puntos }}" @selected(($glasgow[$componente] ?? null) === $puntos)>{{ $puntos }} · {{ $respuesta }}</option>
                            @endforeach
                        </select>
                    </label>
                @endforeach
                <div class="hosp-ed-glasgow-score">
                    <small>Glasgow total</small>
                    <output data-hosp-gcs-total aria-live="polite">{{ isset($glasgow['total']) ? $glasgow['total'].' / 15' : '—' }}</output>
                </div>
            </div>
            <p class="amb-muted" data-hosp-gcs-detail>
                @if(in_array('NV', $glasgow, true))
                    Hay un componente no valorable. Se registran las respuestas disponibles.
                @elseif(!isset($glasgow['total']))
                    Completa los tres componentes para ver el total.
                @endif
            </p>
        </fieldset>
        <fieldset class="hosp-ed-measurements">
            <legend>Signos vitales</legend>
            <div class="hosp-ed-vitals">
                @foreach(\Illuminate\Support\Arr::except(Flujo::CAMPOS['triaje'], ['toma']) as $id => [$etiqueta, $unidad])
                    <label class="hosp-ed-vital">
                        <span class="hosp-ed-vital-head">
                            @include('ambulatorio::icono', ['icono' => match ($id) { 'pa', 'fc' => 'activity', 'spo2' => 'droplet', default => 'clipboard2-pulse' }])
                            {{ $etiqueta }}
                        </span>
                        <span class="hosp-ed-vital-reading">
                            <input name="hosp_campos[{{ $id }}]" type="{{ $id === 'pa' ? 'text' : 'number' }}" value="{{ $camposGuardados[$id] ?? '' }}"
                                data-hosp-triage-vital
                                aria-label="{{ $etiqueta }} ({{ $unidad }})"
                                @if($id === 'pa') maxlength="9" pattern="[0-9]{1,3}\s*/\s*[0-9]{1,3}" placeholder="SIS/DIA" @else step="any" inputmode="decimal" placeholder="—" @endif>
                            <small class="hosp-unit-symbol" aria-hidden="true">{{ $unidad }}</small>
                        </span>
                    </label>
                @endforeach
            </div>
            <div class="hosp-ed-time-field">
                <label>Fecha y hora de toma<input name="hosp_campos[toma]" type="datetime-local" value="{{ $camposGuardados['toma'] ?? '' }}"></label>
                <button class="amb-btn" type="button" data-hosp-set-time="{{ config('auditoria.zona_horaria') }}" hidden>
                    @include('ambulatorio::icono', ['icono' => 'clock']) Usar hora actual
                </button>
            </div>
        </fieldset>
        <fieldset class="hosp-ed-measurements" data-hosp-triage data-glasgow-umbral="{{ Flujo::GLASGOW_UMBRAL_CHOQUE }}">
            <legend>Evaluación para clasificar el triaje</legend>
            <div class="hosp-ed-triage-context">
                <label>Motivo principal
                    <select name="hosp_clasificacion[motivo]" data-hosp-triage-field="motivo">
                        <option value="">Selecciona el motivo principal</option>
                        @foreach(Flujo::MOTIVOS_TRIAJE as $id => $etiqueta)
                            <option value="{{ $id }}" @selected(($clasificacion['motivo'] ?? null) === $id)>{{ $etiqueta }}</option>
                        @endforeach
                    </select>
                </label>
                <label>Inicio o tiempo de evolución
                    <input name="hosp_clasificacion[inicio]" value="{{ $clasificacion['inicio'] ?? '' }}" maxlength="120" placeholder="Ej. hace 2 horas" data-hosp-uppercase>
                </label>
                <label>Dolor (0 a 10)
                    <input name="hosp_clasificacion[dolor]" type="number" min="0" max="10" value="{{ $clasificacion['dolor'] ?? '' }}" placeholder="Sin registrar">
                </label>
            </div>
            <div class="hosp-ed-triage-assessment">
                <label>Hallazgo de mayor urgencia
                    <select name="hosp_clasificacion[hallazgo]" data-hosp-triage-field="hallazgo">
                        <option value="">Pendiente de valorar</option>
                        @foreach(Flujo::HALLAZGOS_TRIAJE as $id => $etiqueta)
                            <option value="{{ $id }}" @selected((string) ($clasificacion['hallazgo'] ?? '') === (string) $id)>{{ $etiqueta }}</option>
                        @endforeach
                    </select>
                </label>
                <label data-hosp-triage-resources>Recursos previstos
                    <select name="hosp_clasificacion[recursos]" data-hosp-triage-field="recursos">
                        <option value="">Pendiente de valorar</option>
                        @foreach(Flujo::RECURSOS_TRIAJE as $id => $etiqueta)
                            <option value="{{ $id }}" @selected((string) ($clasificacion['recursos'] ?? '') === (string) $id)>{{ $etiqueta }}</option>
                        @endforeach
                    </select>
                </label>
            </div>
        </fieldset>
        <fieldset>
            <legend>Color de triaje asignado por el profesional</legend>
            <div class="hosp-ed-level-options">
                @foreach(Flujo::NIVELES as $id => $color)
                    <label class="hosp-ed-priority hosp-ed-level-{{ $id }}"><input type="radio" name="nivel" value="{{ $id }}" data-color="{{ $color }}" required @checked($edicion?->nivel === $id)> <strong>{{ $id }}</strong> {{ $color }}</label>
                @endforeach
            </div>
            <p class="hosp-ed-triage-review" role="status" data-hosp-gcs-review></p>
            <button class="amb-btn amb-small hosp-ed-confirm-priority" type="button" data-hosp-confirm-priority hidden>Confirmar color sugerido</button>
            <label class="hosp-ed-triage-override" data-hosp-triage-override>Motivo del cambio de prioridad
                <textarea name="hosp_clasificacion[justificacion]" maxlength="500" rows="2" data-hosp-uppercase>{{ $clasificacion['justificacion'] ?? '' }}</textarea>
            </label>
        </fieldset>
    @endif
    @foreach($accion === 'triaje' ? [] : (Flujo::CAMPOS[$accion] ?? []) as $id => [$etiqueta])
        <label>{{ $etiqueta }}<textarea name="hosp_campos[{{ $id }}]" maxlength="2000" rows="2" data-hosp-uppercase @required($accion === 'observacion')>{{ $camposGuardados[$id] ?? '' }}</textarea></label>
    @endforeach
    <label>
        {{ ['triaje' => 'Observaciones de triaje', 'valoracion' => 'Enfermedad actual y examen físico', 'evolucion' => 'Hallazgos, respuesta y conducta', 'observacion' => 'Observaciones adicionales'][$accion] }}
        <textarea name="hosp_detalle" rows="4" maxlength="6000" data-hosp-uppercase @required($accion === 'evolucion')>{{ $edicion->contenido['nota'] ?? '' }}</textarea>
    </label>
    @if($automatico)
        <div class="hosp-ed-save-bar">
            <p class="hosp-ed-save-state" role="status" aria-live="polite" data-hosp-save-state>{{ $edicion ? 'Guardado' : 'Guardado automático activo' }}</p>
            <button class="amb-btn amb-small" type="button" data-hosp-save-retry hidden>Reintentar</button>
            <noscript><button class="amb-btn amb-primary" type="submit">Guardar registro</button></noscript>
        </div>
    @else
        <div><button class="amb-btn amb-primary" type="submit">@include('ambulatorio::icono', ['icono' => 'save']) Guardar registro</button></div>
    @endif
</form>
