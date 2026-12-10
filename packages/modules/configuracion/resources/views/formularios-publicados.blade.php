@extends('layouts.adminlte')
@section('title', 'Formularios publicados')
@section('content')
<div class="container-fluid py-3">
    <h1 class="h4 mb-3">Formularios publicados</h1>
    @if (session('estado'))
        <div class="alert alert-success" role="status">{{ session('estado') }}</div>
    @endif
    <div class="card">
        <ul class="list-group list-group-flush">
            @forelse ($versiones as $version)
                <li class="list-group-item d-flex flex-wrap align-items-center justify-content-between gap-2">
                    <div>{{ $version->titulo }} <span class="small text-body-secondary">· Versión {{ $version->revision }}</span></div>
                    <div class="d-flex flex-wrap gap-2">
                        <a class="btn btn-outline-primary btn-sm" href="{{ route('formularios-dinamicos.abrir', $version->id_formulario) }}">Abrir formulario</a>
                        @can('permiso', ['formularios-dinamicos.index', 'actualizar'])
                            <a class="btn btn-outline-secondary btn-sm" href="{{ route('formularios-dinamicos.respuestas', $version->id_formulario) }}">Ver respuestas</a>
                        @endcan
                    </div>
                </li>
            @empty
                <li class="list-group-item text-body-secondary">Aún no hay formularios publicados.</li>
            @endforelse
        </ul>
    </div>
    {{ $versiones->links() }}
</div>
@endsection
