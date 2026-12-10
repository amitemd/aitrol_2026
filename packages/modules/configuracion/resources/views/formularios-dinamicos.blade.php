@extends('layouts.adminlte')
@section('title', 'Diseñador de formularios')
@section('content')
<div class="container-fluid py-3">
    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
        <h1 class="h4 mb-0">Diseñador de formularios</h1>
        @can('permiso', ['disenador-formularios.index', 'escribir'])
            <a class="btn btn-primary" href="{{ route('disenador-formularios.crear') }}">Nuevo formulario</a>
        @endcan
    </div>
    @if (session('estado'))
        <div class="alert alert-success" role="status">{{ session('estado') }}</div>
    @endif
    <div class="card">
        <div class="table-responsive">
            <table class="table align-middle mb-0">
                <thead><tr><th scope="col">Formulario</th><th scope="col">Revisión actual</th><th scope="col">Versión publicada</th><th scope="col">Acciones</th></tr></thead>
                <tbody>
                @forelse ($formularios as $formulario)
                    <tr>
                        <th scope="row">{{ $formulario->titulo }}</th>
                        <td>
                            {{ $formulario->revision }} ·
                            @if ((int) $formulario->publicada === (int) $formulario->revision)
                                Publicada
                            @elseif ((int) $formulario->revision_probada === (int) $formulario->revision)
                                Lista para publicar
                            @else
                                Borrador
                            @endif
                        </td>
                        <td>{{ $formulario->publicada ?? 'Sin publicar' }}</td>
                        <td>
                            <div class="d-flex flex-wrap gap-2">
                                @can('permiso', ['disenador-formularios.index', 'escribir'])
                                    <a class="btn btn-outline-primary btn-sm" href="{{ route('disenador-formularios.editar', $formulario->id) }}">Editar borrador</a>
                                    <a class="btn btn-outline-secondary btn-sm" href="{{ route('disenador-formularios.sandbox', $formulario->id) }}">Sandbox</a>
                                @endcan
                                @can('permiso', ['disenador-formularios.index', 'actualizar'])
                                    @if ((int) $formulario->revision_probada === (int) $formulario->revision && (int) $formulario->publicada !== (int) $formulario->revision)
                                        <form method="post" action="{{ route('disenador-formularios.publicar', $formulario->id) }}">
                                            @csrf
                                            <input type="hidden" name="revision" value="{{ $formulario->revision }}">
                                            <button class="btn btn-primary btn-sm" type="submit">Publicar revisión {{ $formulario->revision }}</button>
                                        </form>
                                    @endif
                                @endcan
                            </div>
                        </td>
                    </tr>
                @empty
                    <tr><td colspan="4" class="text-body-secondary">Aún no hay formularios en esta empresa.</td></tr>
                @endforelse
                </tbody>
            </table>
        </div>
    </div>
    {{ $formularios->links() }}
</div>
@endsection
