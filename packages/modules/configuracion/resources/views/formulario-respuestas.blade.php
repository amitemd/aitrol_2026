@extends('layouts.adminlte')
@section('title', 'Respuestas del formulario')
@section('content')
<div class="container-fluid py-3">
    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
        <h1 class="h4 mb-0">Respuestas · {{ $formulario->titulo }}</h1>
        <a class="btn btn-outline-secondary" href="{{ route('formularios-dinamicos.index') }}">Volver a formularios publicados</a>
    </div>
    @forelse ($respuestas as $respuesta)
        <details class="card mb-2">
            <summary class="card-header">{{ $respuesta->created_at }} · Versión {{ $respuesta->revision }}</summary>
            <dl class="card-body mb-0">
                @foreach ($respuesta->campos as $indice => $campo)
                    <dt>{{ $campo['etiqueta'] }}</dt>
                    <dd class="text-break">{!! nl2br(e($respuesta->contenido[$indice] ?? 'Sin respuesta')) !!}</dd>
                @endforeach
            </dl>
        </details>
    @empty
        <div class="card card-body text-body-secondary">Aún no hay respuestas.</div>
    @endforelse
    {{ $respuestas->links() }}
</div>
@endsection
