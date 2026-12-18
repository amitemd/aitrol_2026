@extends('layouts.adminlte')
@section('title', $formulario ? 'Editar borrador' : 'Nuevo formulario')
@section('content')
@php
    $campos = old('campos');
    if (! is_array($campos) || $campos === []) {
        $campos = array_map(fn (array $campo) => array_replace($campo, ['opciones' => implode("\n", $campo['opciones'] ?? [])]), $formulario?->campos ?? $plantilla['campos'] ?? [[]]);
    }
@endphp
<div class="container-fluid py-3">
    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
        <h1 class="h4 mb-0">{{ $formulario ? 'Editar borrador' : 'Nuevo formulario' }}</h1>
        <div class="d-flex flex-wrap gap-2">
            <a class="btn btn-outline-secondary" href="{{ route('disenador-formularios.index') }}">Volver al diseñador</a>
            @if ($formulario)
                <a class="btn btn-outline-primary" href="{{ route('disenador-formularios.sandbox', $formulario->id) }}">Abrir sandbox</a>
            @endif
        </div>
    </div>
    @if (session('estado'))
        <div class="alert alert-success" role="status">{{ session('estado') }}</div>
    @endif
    @include('configuracion::formulario-errores')
    <form class="card" data-formulario-diseno method="post" action="{{ $formulario ? route('disenador-formularios.actualizar', $formulario->id) : route('disenador-formularios.guardar') }}">
        @csrf
        @if ($formulario)
            @method('PUT')
            <input type="hidden" name="revision" value="{{ is_scalar(old('revision')) ? old('revision') : $formulario->revision }}">
        @endif
        <div class="card-body">
            <div class="mb-3">
                <label class="form-label" for="formulario-titulo">Nombre del formulario</label>
                <input class="form-control" id="formulario-titulo" name="titulo" required maxlength="120" value="{{ is_string(old('titulo')) ? old('titulo') : ($formulario?->titulo ?? $plantilla['titulo'] ?? '') }}">
            </div>
            <h2 class="h6">Campos</h2>
            <div data-formulario-campos>
                @foreach (array_values(array_slice($campos, 0, 30)) as $indice => $campo)
                    @include('configuracion::formulario-campo-diseno', ['indice' => $indice, 'campo' => is_array($campo) ? $campo : []])
                @endforeach
            </div>
            <template data-formulario-plantilla>
                @include('configuracion::formulario-campo-diseno', ['indice' => '__IDX__', 'campo' => []])
            </template>
            <button class="btn btn-outline-primary" type="button" data-formulario-agregar>Añadir campo</button>
        </div>
        <div class="card-footer text-end">
            <button class="btn btn-primary" type="submit">Guardar borrador</button>
        </div>
    </form>
</div>
<script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('formularios-dinamicos.js') }}" defer></script>
@endsection
