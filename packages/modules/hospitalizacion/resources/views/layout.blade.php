<!doctype html>
<html lang="es">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="referrer" content="no-referrer">
    <meta name="csrf-token" content="{{ csrf_token() }}">
    <title>@yield('title') · Aitrol</title>
    <link rel="stylesheet" href="{{ asset('ambulatorio.css') }}?v={{ filemtime(public_path('ambulatorio.css')) }}">
    @include('ambulatorio::select2-recursos')
    <link rel="stylesheet" href="{{ asset('hospitalizacion.css') }}?v={{ filemtime(public_path('hospitalizacion.css')) }}">
    <script defer nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('hospitalizacion.js') }}?v={{ filemtime(public_path('hospitalizacion.js')) }}"></script>
    @stack('scripts')
</head>
<body>
    <a class="amb-skip" href="#contenido">Ir al contenido</a>
    <header class="hosp-top">
        <a class="hosp-brand" href="{{ route('hospitalizacion.index') }}">
            <img src="{{ asset('aitrol-icon.png') }}" width="32" height="32" alt="">
            <strong>Hospitalización</strong>
        </a>
        <nav class="hosp-actions" aria-label="Áreas de Aitrol">
            @can('permiso', ['ambulatorio.index', 'leer'])
                <a class="amb-btn amb-small" href="{{ route('ambulatorio.index') }}">@include('ambulatorio::icono', ['icono' => 'activity']) Ambulatorio</a>
            @endcan
            <a class="amb-btn amb-small" href="{{ route('dashboard') }}">@include('ambulatorio::icono', ['icono' => 'grid']) Administración</a>
        </nav>
        <div class="hosp-account">
            <small>{{ auth()->user()->empresa?->razon_social }}</small>
            <strong>{{ auth()->user()->name }}</strong>
        </div>
    </header>
    <main id="contenido" class="amb-main hosp-main @yield('main-class')">
        @if(session('estado_ok'))
            <p class="amb-alert amb-success" role="status">{{ session('estado_ok') }}</p>
        @endif
        @if($errors->any())
            <div class="amb-alert amb-error" role="alert" id="errores">
                <strong>Revisa los datos de la operación</strong>
                <ul>@foreach($errors->all() as $error)<li>{{ $error }}</li>@endforeach</ul>
            </div>
        @endif
        @yield('content')
    </main>
</body>
</html>
