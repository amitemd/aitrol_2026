<!doctype html>
<html lang="es">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="referrer" content="no-referrer">
    <meta name="csrf-token" content="{{ csrf_token() }}">
    <title>@yield('title') · Aitrol</title>
    @yield('ambulatorio-catalogos')
    <link rel="stylesheet" href="{{ asset('ambulatorio.css') }}?v={{ filemtime(public_path('ambulatorio.css')) }}">
    <link rel="stylesheet" href="{{ asset('tablas.css') }}?v={{ filemtime(public_path('tablas.css')) }}">
    <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/sweetalert2@11.26.25/dist/sweetalert2.min.css" crossorigin="anonymous">
    <script defer nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('ambulatorio.js') }}?v={{ filemtime(public_path('ambulatorio.js')) }}"></script>
    <script defer nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('tablas.js') }}?v={{ filemtime(public_path('tablas.js')) }}"></script>
</head>
<body>
    <template data-tabla-carga>@include('partials.carga-tabla')</template>
    <a class="amb-skip" href="#contenido">Ir al contenido</a>
    <div class="amb-shell">
        <header class="amb-top">
            <div class="amb-area">
                <span>Gestión ambulatoria</span>
                <strong>@include('ambulatorio::icono', ['icono' => 'clipboard2-pulse']) Área médica</strong>
            </div>
            <a class="amb-brand" href="{{ route('ambulatorio.index') }}">
                <img src="{{ asset('aitrol-icon.png') }}" width="32" height="32" alt="">
                <strong>Aitrol</strong>
            </a>
            <div class="amb-account">
                @if(Route::has('hospitalizacion.index') && auth()->user()->can('permiso', ['hospitalizacion.index', 'leer']))
                    <a class="amb-exit amb-inline-action" href="{{ route('hospitalizacion.index') }}">@include('ambulatorio::icono', ['icono' => 'clipboard2-pulse']) Hospitalización</a>
                @endif
                <a class="amb-exit amb-inline-action" href="{{ route('dashboard') }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Administración</a>
                <span class="amb-user">{{ auth()->user()->name }}</span>
            </div>
        </header>
        <main id="contenido" class="amb-main">
            @if(session('estado_ok'))
                <p class="amb-alert amb-success" role="status" data-aitrol-mensaje="success">{{ session('estado_ok') }}</p>
            @endif
            @if($errors->any())
                <div class="amb-alert amb-error" role="alert" id="errores">
                    <strong>Revisa los datos de la operación</strong>
                    <ul>@foreach($errors->all() as $error)<li>{{ $error }}</li>@endforeach</ul>
                </div>
            @endif
            @yield('content')
        </main>
    </div>
    @include('partials.alertas')
</body>
</html>
