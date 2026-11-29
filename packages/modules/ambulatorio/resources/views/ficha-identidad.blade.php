@php
    use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;

    $edad = FlujoAmbulatorio::edadEnLaVisita($cita->fecha_nacimiento, $cita->inicio);
    $perfil = $datosClinicos['datos'] ?? [];
    $fuente = FlujoAmbulatorio::FUENTES_SANGRE[$perfil['amb_fuente_sangre'] ?? ''] ?? ($perfil['amb_fuente_sangre'] ?? null);
@endphp
<div class="amb-identidad">
    <span class="amb-hero-label">Historia clínica</span>
    <h1 id="amb-titulo-ficha" tabindex="-1">{{ trim($cita->nombre.' '.$cita->apellido) }}</h1>
    <p>{{ $cita->identificacion }} @if($edad !== null) · Nació el {{ \Illuminate\Support\Carbon::parse($cita->fecha_nacimiento)->format('d/m/Y') }} @endif</p>
    <dl class="amb-identidad-datos">
        <div title="Edad al momento de la visita">
            <dt>Edad</dt>
            <dd>
                @if($edad === null) Sin registrar
                @elseif($edad->y > 0) {{ $edad->y }} {{ $edad->y === 1 ? 'año' : 'años' }}@if($edad->y < 5 && $edad->m > 0), {{ $edad->m }} {{ $edad->m === 1 ? 'mes' : 'meses' }}@endif
                @elseif($edad->m > 0) {{ $edad->m }} {{ $edad->m === 1 ? 'mes' : 'meses' }}
                @else {{ $edad->d }} {{ $edad->d === 1 ? 'día' : 'días' }}
                @endif
            </dd>
        </div>
        <div><dt>Sexo registrado</dt><dd>{{ FlujoAmbulatorio::SEXOS_REGISTRADOS[$perfil['amb_sexo_registrado'] ?? ''] ?? 'Sin registrar' }}</dd></div>
        <div><dt>Grupo sanguíneo</dt><dd>{{ $perfil['amb_grupo_sanguineo'] ?? 'Sin registrar' }}@if($fuente) <small>· {{ $fuente }}</small>@endif</dd></div>
    </dl>
</div>
