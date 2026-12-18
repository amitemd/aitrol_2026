@extends('layouts.adminlte')
@section('title', $formulario->titulo)
@section('content')
<div class="container-fluid py-3">
    <div class="card">
        <div class="card-header d-flex align-items-center gap-2">
            <h1 class="h5 mb-0">{{ $formulario->titulo }}</h1>
            <span class="badge text-bg-secondary">Revisión {{ $formulario->revision }}</span>
        </div>
        <div class="card-body">
            <p class="alert alert-warning" role="status">Solo lectura. El editor de Aitrol Rust no está disponible en este servidor. Se conserva el diseño original.</p>
            @if(request()->routeIs('disenador-formularios.*'))
                <p>Verifica el binario de Aitrol Rust, el permiso de ejecución de PHP y la conexión local a la base de datos.</p>
                <ul>
                    @foreach($formulario->campos as $campo)
                        @if(is_string($campo['etiqueta'] ?? null))
                            <li>{{ $campo['etiqueta'] }}</li>
                        @endif
                    @endforeach
                </ul>
                <a href="{{ route('disenador-formularios.index') }}" class="btn btn-outline-primary">Volver al diseñador</a>
            @else
                <a href="{{ route('formularios-dinamicos.index') }}" class="btn btn-outline-primary">Volver a los publicados</a>
            @endif
        </div>
    </div>
</div>
@endsection
