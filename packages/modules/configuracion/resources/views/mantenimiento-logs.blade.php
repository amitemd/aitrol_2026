@extends('layouts.adminlte')

@section('title', 'Historial de logs')

@section('content')
    @include('partials.listado-cabecera', [
        'titulo' => 'Historial de logs', 'subtitulo' => 'Configuración · Mantenimiento del servidor', 'icono' => 'bi-journal-text',
    ])
    <div class="app-content">
        <div class="container-fluid">
            <a class="btn btn-sm btn-outline-secondary mb-3" href="{{ route('configuracion.mantenimiento.index') }}">
                <i class="bi bi-arrow-left me-1" aria-hidden="true"></i> Volver a Mantenimiento
            </a>
            <section class="card">
                <div class="card-body">
                    <form method="get" action="{{ route('configuracion.mantenimiento.logs') }}" class="row g-2 align-items-end">
                        @foreach (['desde' => 'Desde', 'hasta' => 'Hasta'] as $campo => $etiqueta)
                            <div class="col-6 col-lg-2">
                                <label for="logs-{{ $campo }}" class="form-label">{{ $etiqueta }}</label>
                                <input id="logs-{{ $campo }}" name="{{ $campo }}" type="date" value="{{ old($campo, $filtros[$campo] ?? '') }}" class="form-control">
                            </div>
                        @endforeach
                        <div class="col-12 col-lg">
                            <label for="logs-descripcion" class="form-label">Descripción</label>
                            <input id="logs-descripcion" name="descripcion" type="search" maxlength="150"
                                value="{{ old('descripcion', $filtros['descripcion'] ?? '') }}" class="form-control">
                        </div>
                        <div class="col-auto d-flex gap-2">
                            <button class="btn btn-primary" type="submit"><i class="bi bi-search me-1" aria-hidden="true"></i> Buscar</button>
                            <a class="btn btn-outline-secondary" href="{{ route('configuracion.mantenimiento.logs') }}">Limpiar</a>
                        </div>
                    </form>
                    @if ($errors->any())
                        <p class="text-danger mt-2 mb-0" role="alert">{{ $errors->first() }}</p>
                    @endif
                </div>
                @if ($omisiones)
                    <p class="alert alert-warning mx-3 mb-2" role="status">Algún archivo de log no pudo leerse. Revisa los permisos del servidor.</p>
                @endif
                <div class="table-responsive">
                    <table class="table table-sm align-middle mb-0">
                        <thead><tr><th scope="col">Fecha y hora</th><th scope="col">Nivel</th><th scope="col">Descripción</th></tr></thead>
                        <tbody>
                            @forelse ($entradas as $entrada)
                                <tr>
                                    <td class="text-nowrap font-monospace"><time datetime="{{ str_replace(' ', 'T', $entrada['fecha']) }}">{{ $entrada['fecha'] }}</time></td>
                                    <td><span class="badge text-bg-{{ match ($entrada['nivel']) {
                                        'ERROR', 'CRITICAL', 'ALERT', 'EMERGENCY' => 'danger',
                                        'WARNING' => 'warning',
                                        default => 'secondary',
                                    } }}">{{ $entrada['nivel'] }}</span></td>
                                    <td class="text-break">{{ $entrada['descripcion'] }}</td>
                                </tr>
                            @empty
                                <tr><td colspan="3" class="py-3 text-body-secondary">
                                    {{ $siguiente ? 'Este tramo no contiene coincidencias.' : 'No se encontraron entradas para esta consulta.' }}
                                </td></tr>
                            @endforelse
                        </tbody>
                    </table>
                </div>
                @if ($cursor || $siguiente)
                    <div class="card-footer d-flex flex-wrap gap-2">
                        @if ($cursor)
                            <a class="btn btn-sm btn-outline-secondary" href="{{ route('configuracion.mantenimiento.logs', $filtros) }}">Volver al inicio</a>
                        @endif
                        @if ($siguiente)
                            <a class="btn btn-sm btn-outline-primary" href="{{ route('configuracion.mantenimiento.logs', $filtros + ['cursor' => $siguiente]) }}">
                                {{ count($entradas) < 25 ? 'Continuar búsqueda' : 'Ver más antiguas' }}
                            </a>
                        @endif
                    </div>
                @endif
            </section>
        </div>
    </div>
@endsection
