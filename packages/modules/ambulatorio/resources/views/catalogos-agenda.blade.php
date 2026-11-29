@extends('layouts.adminlte')
@section('title', 'Catálogos de Ambulatorio')
@section('content')
    <div class="container-fluid py-3">
        <div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mb-3">
            <h1 class="h4 mb-0">Catálogos de Ambulatorio</h1>
            @can('permiso', ['ambulatorio.index', 'leer'])
                <a class="btn btn-sm btn-outline-secondary d-inline-flex align-items-center gap-2" href="{{ route('ambulatorio.index') }}"><i class="bi bi-calendar3" aria-hidden="true"></i> Ir a la agenda</a>
            @endcan
        </div>
        <nav class="nav nav-pills gap-1 mb-3" aria-label="Catálogos de Ambulatorio">
            @foreach($campos as $valor => $etiqueta)
                <a @class(['nav-link', 'active' => $campo === $valor]) href="{{ route('configuracion.catalogos-ambulatorio.index', ['campo' => $valor]) }}"
                    @if($campo === $valor) aria-current="page" @endif>{{ $etiqueta }}</a>
            @endforeach
        </nav>

        @if(session('estado_ok'))
            <p class="alert alert-success py-2" role="status">{{ session('estado_ok') }}</p>
        @endif
        @can('permiso', ['configuracion.catalogos-ambulatorio.index', 'escribir'])
            <section class="card" id="nuevo-catalogo">
                <div class="card-body">
                    <form method="post" action="{{ route('configuracion.catalogos-ambulatorio.store') }}" class="row g-2 align-items-end">
                        @csrf
                        <input type="hidden" name="campo" value="{{ $campo }}">
                        <div class="col-md-5">
                            <label for="nombre-catalogo" class="form-label">Nombre</label>
                            <input id="nombre-catalogo" name="nombre" class="form-control" required maxlength="{{ $campo === 'consultorio' ? 80 : 100 }}" value="{{ old('nombre') }}">
                            @error('nombre')<div class="text-danger small" role="alert">{{ $message }}</div>@enderror
                        </div>
                        @if($campo === 'consultorio')
                            <div class="col-md-3">
                                <label for="tipo-espacio" class="form-label">Tipo de espacio</label>
                                <select id="tipo-espacio" name="es_quirofano" class="form-select">
                                    <option value="0">Consultorio</option>
                                    <option value="1" @selected(old('es_quirofano', $quirofano) == 1)>Quirófano</option>
                                </select>
                            </div>
                        @endif
                        <div class="col-md-auto"><button class="btn btn-primary d-inline-flex align-items-center gap-2" type="submit"><i class="bi bi-plus-lg" aria-hidden="true"></i> Crear</button></div>
                    </form>
                </div>
            </section>
        @endcan

        <section class="card">
            <div class="card-header"><h2 class="card-title">{{ $campos[$campo] }}</h2></div>
            <ul class="list-group list-group-flush">
                @forelse($opciones as $opcion)
                    <li class="list-group-item d-flex justify-content-between gap-2">
                        <span>{{ $opcion->nombre }}</span>
                        @if($campo === 'consultorio')<small>{{ $opcion->es_quirofano ? 'Quirófano' : 'Consultorio' }}</small>@endif
                    </li>
                @empty
                    <li class="list-group-item text-body-secondary">Todavía no hay registros.</li>
                @endforelse
            </ul>
            @if($opciones->hasPages())
                <div class="card-footer">{{ $opciones->links() }}</div>
            @endif
        </section>
    </div>
@endsection
