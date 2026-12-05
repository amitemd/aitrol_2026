<section class="amb-panel amb-visita">
    <div class="amb-panel-head">
        <h2>Visita y plan de esta atención</h2>
        <a class="amb-inline-action" data-panel-navegacion="consulta" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'consulta']) }}#panel-clinico">
            @include('ambulatorio::icono', ['icono' => 'clipboard2-pulse']) Consulta y evoluciones
        </a>
    </div>
    @if($notaVisita !== [])
        <dl class="amb-visita-datos">
            @foreach(['amb_motivo' => 'Motivo de consulta', 'amb_enfermedad_actual' => 'Enfermedad actual', 'amb_revision_sistemas' => 'Revisión de sistemas',
                'amb_examen' => 'Examen y hallazgos', 'amb_diagnostico' => 'Diagnóstico',
                'amb_tipo_diagnostico' => 'Tipo de diagnóstico', 'amb_cie10' => 'CIE-10',
                'amb_plan' => 'Plan de atención', 'amb_control' => 'Próximo control e indicaciones', 'amb_signos_alarma' => 'Signos de alarma'] as $campo => $etiqueta)
                @if(filled($notaVisita[$campo] ?? null))
                    @php($valor = $notaVisita[$campo])
                    <div><dt>{{ $etiqueta }}</dt><dd>{{ match ($campo) {
                        'amb_tipo_diagnostico' => \Aitrol\Ambulatorio\Domain\FlujoAmbulatorio::TIPOS_DIAGNOSTICO[$valor] ?? 'Sin especificar',
                        default => is_array($valor) ? implode(', ', $valor) : $valor,
                    } }}</dd></div>
                @endif
            @endforeach
        </dl>
    @else
        <p class="amb-visita-aviso amb-muted">Aún no hay una nota de consulta completa para esta visita.</p>
    @endif
    @if($proximaVisita)
        <p class="amb-visita-aviso"><strong>Próximo turno programado</strong> · {{ \Illuminate\Support\Carbon::parse($proximaVisita->inicio)->format('d/m/Y H:i') }} · {{ $proximaVisita->profesional }}</p>
    @endif
    <div class="amb-visita-enlaces">
        @foreach(['ordenes' => ['clipboard2-plus', 'Órdenes e interconsultas'], 'recetas' => ['capsule', 'Receta'], 'proximos' => ['calendar', 'Próximos turnos']] as $seccion => [$icono, $etiqueta])
            <a class="amb-inline-action" data-panel-navegacion="{{ $seccion }}" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => $seccion]) }}#panel-clinico">
                @include('ambulatorio::icono') {{ $etiqueta }}
            </a>
        @endforeach
    </div>
    @isset($respaldoVisita)
        @include('ambulatorio::ficha-respaldo')
    @endisset
</section>
