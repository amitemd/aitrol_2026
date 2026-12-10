<!doctype html>
<html lang="es">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="referrer" content="no-referrer">
    <title>Receta ambulatoria · Turno {{ $cita->id }}</title>
    <link rel="stylesheet" href="{{ asset('receta-impresion.css') }}?v={{ filemtime(public_path('receta-impresion.css')) }}">
</head>
<body>
    @php
        use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
        use Illuminate\Support\Carbon;

        $zona = config('auditoria.zona_horaria');
        $paciente = trim($cita->nombre.' '.$cita->apellido);
        $edad = FlujoAmbulatorio::edadEnLaVisita($cita->fecha_nacimiento, $cita->inicio);
        $diagnosticos = (array) ($notaVisita['amb_cie10'] ?? []);
        $tipoDiagnostico = FlujoAmbulatorio::TIPOS_DIAGNOSTICO[$notaVisita['amb_tipo_diagnostico'] ?? ''] ?? null;
        $contacto = implode(' · ', array_filter([$empresa?->direccion, $empresa?->telefono, $empresa?->email]));
    @endphp
    <nav class="receta-toolbar" aria-label="Acciones de impresión">
        <a href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'recetas']) }}#panel-clinico">Volver a recetas</a>
        <button type="button" id="imprimir">Imprimir / Guardar como PDF</button>
    </nav>
    <main class="receta-hoja" aria-label="Receta ambulatoria">
        @foreach(['Rp:' => true, 'Prescripción:' => false] as $titulo => $dispensacion)
            <article class="receta-mitad">
                @if($logo)
                    <img class="receta-marca-agua" src="{{ $logo }}" alt="">
                @endif
                <header class="receta-encabezado">
                    @if($logo)
                        <img class="receta-logo" src="{{ $logo }}" alt="">
                    @endif
                    <p class="receta-empresa">{{ $empresa?->nombre_comercial ?: $empresa?->razon_social }}</p>
                </header>
                @if($cita->estado !== 'atendido')
                    <p class="receta-aviso">Vista previa · Atención en curso</p>
                @endif
                <dl class="receta-datos" aria-label="Datos del paciente">
                    <div><dt>Fecha de atención</dt><dd>{{ Carbon::parse($cita->inicio, $zona)->format('d/m/Y') }}</dd></div>
                    <div><dt>Turno</dt><dd>{{ $cita->id }}</dd></div>
                    <div><dt>Paciente</dt><dd>{{ $paciente }}</dd></div>
                    <div><dt>Identificación</dt><dd>{{ $cita->identificacion }}</dd></div>
                    <div><dt>Edad</dt><dd>{{ $edad ? $edad->y.' años'.($edad->y < 5 ? ', '.$edad->m.' meses' : '') : 'Sin registrar' }}</dd></div>
                    <div><dt>Diagnóstico</dt><dd>{{ $notaVisita['amb_diagnostico'] ?? 'Sin registrar' }}@if($diagnosticos !== []) ({{ implode(', ', $diagnosticos) }})@endif</dd></div>
                    @if($tipoDiagnostico)
                        <div><dt>Tipo de diagnóstico</dt><dd>{{ $tipoDiagnostico }}</dd></div>
                    @endif
                    <div><dt>Alergias</dt><dd>{{ $alergias ? implode(' · ', array_filter([$alergias['amb_titulo'] ?? '', $alergias['amb_detalle'] ?? ''])) : 'Sin información registrada' }}</dd></div>
                </dl>
                <h1>{{ $titulo }}</h1>
                @foreach($prescripciones as $medicamentos)
                    <section class="receta-prescripcion">
                        <h2>Prescriptor · {{ $medicamentos->first()->autor }}</h2>
                        <ol class="receta-medicamentos">
                            @foreach($medicamentos as $registro)
                                @php
                                    $pauta = $registro->contenido;
                                    $ficha = $pauta['medicamento'] ?? [];
                                    $referencia = ($ficha['generico'] ?? '') ?: ($pauta['amb_titulo'] ?? 'Medicamento');
                                    $presentacion = implode(' · ', array_filter(array_unique([$ficha['concentracion'] ?? '', $ficha['forma'] ?? '', $ficha['presentacion'] ?? ''])));
                                    $unidadDosis = FlujoAmbulatorio::UNIDADES_RECETA[$pauta['amb_unidad_dosis'] ?? ''] ?? '';
                                    $unidadCantidad = FlujoAmbulatorio::UNIDADES_RECETA[$pauta['amb_unidad_cantidad'] ?? ''] ?? '';
                                    $tieneCantidad = filled($pauta['amb_cantidad'] ?? null);
                                @endphp
                                <li>
                                    <h3>{{ $referencia }}</h3>
                                    @if($presentacion !== '')
                                        <p class="receta-presentacion">{{ $presentacion }}</p>
                                    @endif
                                    @if($dispensacion)
                                        @if($tieneCantidad)
                                            <p class="receta-cantidad"><strong>Cantidad a dispensar</strong> {{ $pauta['amb_cantidad'] }} {{ mb_strtolower($unidadCantidad) }}@if(filled($pauta['amb_cantidad_letras'] ?? null)) ({{ $pauta['amb_cantidad_letras'] }})@endif</p>
                                        @elseif(filled($pauta['amb_detalle'] ?? null))
                                            <p class="receta-indicaciones">{{ $pauta['amb_detalle'] }}</p>
                                        @endif
                                    @else
                                        @if(filled($pauta['amb_dosis'] ?? null) || filled($pauta['amb_via'] ?? null) || filled($pauta['amb_frecuencia'] ?? null) || filled($pauta['amb_intervalo_horas'] ?? null) || filled($pauta['amb_duracion_dias'] ?? null))
                                            <dl class="receta-pauta">
                                                @if(filled($pauta['amb_dosis'] ?? null))<div><dt>Dosis por toma</dt><dd>{{ $pauta['amb_dosis'] }} {{ mb_strtolower($unidadDosis) }}</dd></div>@endif
                                                @if(filled($pauta['amb_via'] ?? null))<div><dt>Vía</dt><dd>{{ $pauta['amb_via'] }}</dd></div>@endif
                                                @if(filled($pauta['amb_frecuencia'] ?? null))
                                                    <div><dt>Frecuencia</dt><dd>{{ $pauta['amb_frecuencia'] }}</dd></div>
                                                @elseif(filled($pauta['amb_intervalo_horas'] ?? null))
                                                    <div><dt>Frecuencia</dt><dd>Cada {{ $pauta['amb_intervalo_horas'] }} horas</dd></div>
                                                @endif
                                                @if(filled($pauta['amb_duracion_dias'] ?? null))<div><dt>Duración</dt><dd>{{ $pauta['amb_duracion_dias'] }} {{ (string) $pauta['amb_duracion_dias'] === '1' ? 'día' : 'días' }}</dd></div>@endif
                                            </dl>
                                        @endif
                                        @if(filled($pauta['amb_detalle'] ?? null))<p class="receta-indicaciones"><strong>Indicaciones adicionales</strong><br>{{ $pauta['amb_detalle'] }}</p>@endif
                                    @endif
                                    <small>Registrado el {{ Carbon::parse($registro->created_at)->timezone($zona)->format('d/m/Y') }}</small>
                                </li>
                            @endforeach
                        </ol>
                        <footer class="receta-firma">
                            <span>Ciudad y fecha de prescripción</span><span>Vigencia</span>
                            <span>Registro profesional ACESS</span><span>Firma y sello del prescriptor</span>
                        </footer>
                    </section>
                @endforeach
                @if($contacto !== '')
                    <footer class="receta-contacto">{{ $contacto }}</footer>
                @endif
            </article>
        @endforeach
    </main>
    <script nonce="{{ request()->attributes->get('csp_nonce') }}">
        document.getElementById('imprimir').addEventListener('click', () => window.print());
    </script>
</body>
</html>
