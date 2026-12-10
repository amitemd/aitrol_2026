@extends('layouts.adminlte')
@section('title', $formulario->titulo)
@section('content')
<div class="container-fluid py-3">
    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
        <div>
            <h1 class="h4 mb-1">{{ $formulario->titulo }}</h1>
            <span class="text-body-secondary">{{ $sandbox ? 'Revisión de prueba' : 'Versión publicada' }} {{ $formulario->revision }}</span>
        </div>
        <a class="btn btn-outline-secondary" href="{{ route($sandbox ? 'disenador-formularios.index' : 'formularios-dinamicos.index') }}">Volver</a>
    </div>
    @if ($sandbox)
        <div class="alert alert-warning">Sandbox. Usa datos ficticios. Las respuestas de prueba quedan fuera del historial publicado.</div>
    @endif
    @if (session('estado'))
        <div class="alert alert-success" role="status">{{ session('estado') }}</div>
    @endif
    @include('configuracion::formulario-errores')
    @php($puedeEnviar = $sandbox || Gate::allows('permiso', ['formularios-dinamicos.index', 'escribir']))
    <form class="card" method="post" action="{{ route($sandbox ? 'disenador-formularios.probar' : 'formularios-dinamicos.enviar', $sandbox ? $formulario->id : $formulario->id_formulario) }}">
        @csrf
        <input name="revision" type="hidden" value="{{ $formulario->revision }}">
        @unless ($sandbox)
            <input name="clave" type="hidden" value="{{ Str::uuid() }}">
        @endunless
        <fieldset class="card-body" @disabled(! $puedeEnviar)>
            @foreach ($formulario->campos as $indice => $campo)
                <div class="mb-3">
                    <label class="form-label" for="respuesta-{{ $indice }}">{{ $campo['etiqueta'] }} @if ($campo['requerido']) <span class="small text-body-secondary">(obligatorio)</span> @endif</label>
                    @switch($campo['tipo'])
                        @case('opciones')
                            <select class="form-select" id="respuesta-{{ $indice }}" name="respuestas[{{ $indice }}]" @required($campo['requerido'])>
                                <option value="">Selecciona una opción</option>
                                @foreach ($campo['opciones'] as $opcion)
                                    <option value="{{ $opcion }}">{{ $opcion }}</option>
                                @endforeach
                            </select>
                            @break
                        @case('parrafo')
                            <textarea class="form-control" id="respuesta-{{ $indice }}" name="respuestas[{{ $indice }}]" rows="3" maxlength="4000" @required($campo['requerido'])></textarea>
                            @break
                        @default
                            @php($tipo = match ($campo['tipo']) { 'fecha' => 'date', 'numero' => 'number', default => 'text' })
                            <input class="form-control" id="respuesta-{{ $indice }}" name="respuestas[{{ $indice }}]" type="{{ $tipo }}" @required($campo['requerido']) @if ($tipo === 'number') step="any" min="-1000000000" max="1000000000" @elseif ($tipo === 'text') maxlength="250" @endif>
                    @endswitch
                </div>
            @endforeach
        </fieldset>
        @if ($puedeEnviar)
            <div class="card-footer text-end">
                <button class="btn btn-primary" type="submit">{{ $sandbox ? 'Validar prueba' : 'Enviar respuesta' }}</button>
            </div>
        @endif
    </form>
</div>
@endsection
