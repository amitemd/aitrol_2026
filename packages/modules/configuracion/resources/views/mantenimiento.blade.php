@extends('layouts.adminlte')

@section('title', 'Mantenimiento del servidor')

@section('content')
    @include('partials.listado-cabecera', [
        'titulo' => 'Mantenimiento del servidor', 'subtitulo' => 'Configuración', 'icono' => 'bi-tools',
    ])
    @php
        $estilos = [
            'pendiente' => ['Pendiente', 'secondary'],
            'ejecutando' => ['En ejecución', 'primary'],
            'correcto' => ['Completado', 'success'],
            'fallido' => ['Fallido', 'danger'],
        ];
    @endphp
    <div class="app-content">
        <div class="container-fluid" data-mantenimiento data-estado-url="{{ route('configuracion.mantenimiento.estado') }}">
            @if (Route::has('configuracion.mantenimiento.logs'))
                <a class="btn btn-outline-primary mb-3" href="{{ route('configuracion.mantenimiento.logs') }}">
                    <i class="bi bi-journal-text me-1" aria-hidden="true"></i> Historial de logs
                </a>
            @endif
            <section class="card mb-3" aria-labelledby="mantenimiento-rust-titulo">
                <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                    <div class="d-flex flex-wrap align-items-center gap-2">
                        <h2 id="mantenimiento-rust-titulo" class="h5 mb-0"><i class="bi bi-hdd-stack me-2 text-primary" aria-hidden="true"></i>Servicio Aitrol Rust</h2>
                        <span data-rust-estado class="badge text-bg-{{ $servicioRust['color'] }}">{{ $servicioRust['estado'] }}</span>
                    </div>
                    <div class="d-flex flex-wrap gap-2">
                        <a class="btn btn-outline-primary" href="{{ route('configuracion.mantenimiento.index') }}">Actualizar estado</a>
                        <form method="POST" action="{{ route('configuracion.mantenimiento.reiniciar') }}"
                            data-confirmar-titulo="Reiniciar Aitrol Rust" data-confirmar-boton="Reiniciar servicio"
                            data-accion-confirmar="El servicio Rust se interrumpirá brevemente para todos los usuarios.">
                            @csrf
                            <button type="submit" data-reinicio-rust class="btn btn-outline-danger" @disabled($ocupado || ! $servicioRust['disponible'] || $servicioRust['pendiente'])>Reiniciar servicio</button>
                        </form>
                    </div>
                </div>
                <div class="card-body">
                    <code>{{ \App\Services\MantenimientoServidor::SERVICIO_RUST }}</code>
                    <p data-rust-nota class="text-body-secondary mb-0 mt-2">{{ $servicioRust['nota'] }}</p>
                    <p data-rust-resultado class="mb-0 mt-2" role="status">{{ $estados['reiniciar']->detalle ?? '' }}</p>
                    @if (session('reinicio_rust'))
                        <p class="text-success mb-0 mt-2" role="status">{{ session('reinicio_rust') }}</p>
                    @elseif (session('error_reinicio_rust'))
                        <p class="text-danger mb-0 mt-2" role="alert">{{ session('error_reinicio_rust') }}</p>
                    @endif
                </div>
            </section>
            @if (! $habilitado)
                <p class="alert alert-secondary">La ejecución está deshabilitada. Se habilita en el entorno del servidor mediante <code>AITROL_MANTENIMIENTO_WEB=true</code>.</p>
            @elseif (! $postgresql)
                <p class="alert alert-warning">{{ \App\Services\MantenimientoServidor::POSTGRESQL_REQUERIDO }}</p>
            @endif
            @unless ($colaDisponible)
                <p class="alert alert-warning">La cola de mantenimiento todavía no está instalada en esta base. Aplica la migración inicial desde la consola del servidor.</p>
            @endunless
            <p class="alert alert-warning" role="status" data-mantenimiento-conexion hidden></p>
            <div class="alert alert-danger" role="alert" data-mantenimiento-error hidden></div>
            <div class="row g-3">
                @foreach ($acciones as $accion => [$titulo, $descripcion, $icono])
                    @php
                        $registro = $estados[$accion] ?? null;
                        [$estado, $color] = $estilos[$registro?->estado] ?? ['Sin ejecutar', 'secondary'];
                        $disponible = $colaDisponible && in_array($accion, $disponibles, true)
                            && ($postgresql || ! in_array($accion, ['git', 'migrar', 'estadisticas'], true));
                    @endphp
                    <div class="col-12 col-md-6 col-xl-4">
                        <section class="card h-100" data-mantenimiento-accion="{{ $accion }}" data-disponible="{{ (int) $disponible }}">
                            <div class="card-body">
                                <div class="d-flex justify-content-between align-items-start gap-2 mb-2">
                                    <h2 class="h6 mb-0"><i class="bi {{ $icono }} me-2 text-primary" aria-hidden="true"></i>{{ $titulo }}</h2>
                                    <span class="badge text-bg-{{ $color }}" data-mantenimiento-estado>{{ $estado }}</span>
                                </div>
                                <p class="text-body-secondary mb-2">{{ $descripcion }}</p>
                                @if ($accion === 'git' && $habilitado && ! in_array($accion, $disponibles, true))
                                    <p class="small text-body-secondary mb-2">Git se habilita mediante <code>AITROL_MANTENIMIENTO_GIT=true</code>.</p>
                                @endif
                                <div class="small" role="status">
                                    <div data-mantenimiento-detalle>{{ $registro?->detalle ?? '' }}</div>
                                    <time class="text-body-secondary" data-mantenimiento-fecha>{{ $registro?->finalizado_at ?? $registro?->iniciado_at ?? '' }}</time>
                                </div>
                            </div>
                            <div class="card-footer">
                                <form method="POST" action="{{ route('configuracion.mantenimiento.ejecutar', $accion) }}" data-mantenimiento-form
                                    @if (in_array($accion, ['git', 'migrar', 'cache'], true)) data-accion-confirmar="{{ $descripcion }} Se aplicará al servidor que estás usando." @endif>
                                    @csrf
                                    <button type="submit" class="btn btn-sm btn-outline-primary" aria-label="{{ $titulo }}" @disabled(! $disponible || $ocupado)>Ejecutar</button>
                                </form>
                            </div>
                        </section>
                    </div>
                @endforeach
            </div>
        </div>
    </div>
@endsection

@push('scripts')
    <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('mantenimiento.js') }}?v=20261218-reinicio" defer></script>
@endpush
