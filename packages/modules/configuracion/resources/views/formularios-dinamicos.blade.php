@extends('layouts.adminlte')
@section('title', 'Diseñador de formularios')
@section('content')
<div class="container-fluid py-3">
    <div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
        <h1 class="h4 mb-0">Diseñador de formularios</h1>
        <div class="d-flex gap-2 flex-wrap">
            @can('permiso', ['formularios-dinamicos.index', 'leer'])
                <a class="btn btn-outline-primary" href="{{ route('formularios-dinamicos.index') }}">Formularios publicados</a>
            @endcan
            @can('permiso', ['disenador-formularios.index', 'escribir'])
                <a class="btn btn-primary" href="{{ route('disenador-formularios.crear') }}">Nuevo formulario</a>
            @endcan
        </div>
    </div>
    @if (session('estado'))
        <div class="alert alert-success" role="status">{{ session('estado') }}</div>
    @endif
    <div class="card">
        <form method="get" class="card-body d-flex flex-wrap gap-2 align-items-center">
            <input class="form-control flex-grow-1 w-auto" type="search" name="q" maxlength="120" aria-label="Buscar formulario" placeholder="Código, formulario o módulo" value="{{ $busqueda }}">
            <select name="estado" class="form-select w-auto" aria-label="Estado">
                <option value="">Todos los estados</option>
                <option value="publicado" @selected($publicados)>Con versión publicada</option>
            </select>
            <button class="btn btn-outline-primary" type="submit">Buscar</button>
            <a class="btn btn-outline-secondary" href="{{ route('disenador-formularios.index') }}">Limpiar</a>
        </form>
        <div class="table-responsive">
            <table class="table align-middle mb-0">
                <thead><tr><th scope="col">Formulario</th><th scope="col">Revisión actual</th><th scope="col">Versión publicada</th><th scope="col">Acciones</th></tr></thead>
                <tbody>
                @forelse ($formularios as $formulario)
                    @php($nativo = json_decode($formulario->campos, true)[0]['lienzo']['nativo'] ?? false)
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
                        <td>
                            {{ $formulario->publicada ?? 'Sin publicar' }}
                            @if ($formulario->publicada && $formulario->titulo_publicado !== $formulario->titulo)
                                <small class="d-block">{{ $formulario->titulo_publicado }}</small>
                            @endif
                        </td>
                        <td>
                            <div class="d-flex flex-wrap gap-2">
                                @can('permiso', ['disenador-formularios.index', 'escribir'])
                                    <a class="btn btn-outline-primary btn-sm" href="{{ route('disenador-formularios.editar', $formulario->id) }}">{{ $nativo ? 'Consultar diseño' : 'Editar borrador' }}</a>
                                    @unless($nativo)
                                        <a class="btn btn-outline-secondary btn-sm" href="{{ route('disenador-formularios.sandbox', $formulario->id) }}">Sandbox</a>
                                    @endunless
                                @endcan
                                @can('permiso', ['formularios-dinamicos.index', 'leer'])
                                    @if ($formulario->publicada)
                                        <a class="btn btn-outline-success btn-sm" href="{{ route('formularios-dinamicos.abrir', $formulario->id) }}">Ver publicada</a>
                                    @endif
                                @endcan
                                @can('permiso', ['disenador-formularios.index', 'actualizar'])
                                    @if (! $nativo && (int) $formulario->revision_probada === (int) $formulario->revision && (int) $formulario->publicada !== (int) $formulario->revision)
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
                    <tr><td colspan="4" class="text-body-secondary">No se encontraron formularios de la empresa para esta selección.</td></tr>
                @endforelse
                </tbody>
            </table>
        </div>
    </div>
    {{ $formularios->links() }}
    @if ($plantillas || $modelos)
        <section class="card mt-3">
            <div class="card-header">
                <h2 class="h5 mb-1">Formularios del sistema <span class="badge text-bg-secondary">{{ count($plantillas) + count($modelos) }}</span></h2>
                <p class="small text-body-secondary mb-0">Las copias guardan respuestas independientes. Los PDF clínicos se consultan sin datos del paciente.</p>
            </div>
            <div class="table-responsive" style="max-height:55vh">
                <table class="table align-middle table-hover mb-0">
                    <thead class="sticky-top table-light"><tr><th scope="col">Formulario</th><th scope="col">Tipo</th><th scope="col">Acciones</th></tr></thead>
                    <tbody>
                        @foreach ($plantillas as $p)
                            <tr>
                                <th scope="row">{{ $p['titulo'] }}</th>
                                <td>Plantilla independiente</td>
                                <td>
                                    @can('permiso', ['disenador-formularios.index', 'escribir'])
                                        <a class="btn btn-sm btn-outline-primary" href="{{ route('disenador-formularios.crear', ['plantilla' => $p['id']]) }}">Crear copia</a>
                                    @endcan
                                </td>
                            </tr>
                        @endforeach
                        @foreach ($modelos as $codigo => $nombre)
                            <tr>
                                <th scope="row">{{ $codigo }} · {{ $nombre }}{{ $codigo === '078' ? ' · Histórico 2019' : '' }}</th>
                                <td>Hospitalización</td>
                                <td><a class="btn btn-sm btn-outline-secondary" target="_blank" rel="noopener" href="{{ route('disenador-formularios.modelo-clinico', $codigo) }}">Ver PDF</a></td>
                            </tr>
                        @endforeach
                    </tbody>
                </table>
            </div>
        </section>
    @endif
</div>
@endsection
