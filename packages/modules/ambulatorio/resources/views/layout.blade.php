<!doctype html>
<html lang="es">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="referrer" content="no-referrer">
    <meta name="csrf-token" content="{{ csrf_token() }}">
    <title>@yield('title') · Aitrol</title>
    <link rel="stylesheet" href="{{ asset('ambulatorio.css') }}">
    <script defer nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('ambulatorio.js') }}"></script>
</head>
<body>
    <a class="amb-skip" href="#contenido">Ir al contenido</a>
    <aside class="amb-side">
        <a class="amb-brand" href="{{ route('ambulatorio.index') }}">
            <img src="{{ asset('aitrol-icon.png') }}" width="34" height="34" alt="">
            <span><strong>Aitrol</strong><small>Espacio clínico</small></span>
        </a>
        <nav aria-label="Ambulatorio">
            <a href="{{ route('ambulatorio.index') }}" @class(['amb-nav-current' => !request()->query('vista')])>@include('ambulatorio::icono', ['icono' => 'calendar']) Agenda de hoy</a>
            <a href="{{ route('ambulatorio.index', ['vista' => 'semana']) }}" @class(['amb-nav-current' => request()->query('vista') === 'semana'])>@include('ambulatorio::icono', ['icono' => 'grid']) Agenda semanal</a>
            @can('permiso', ['ambulatorio.ficha', 'leer'])
                <a href="{{ route('ambulatorio.index', ['vista' => 'laboratorio']) }}" @class(['amb-nav-current' => request()->query('vista') === 'laboratorio'])>@include('ambulatorio::icono', ['icono' => 'droplet']) Laboratorio</a>
            @endcan
        </nav>
        <a class="amb-exit" href="{{ route('dashboard') }}">← Volver a administración</a>
    </aside>
    <div class="amb-shell">
        <header class="amb-top">
            <span>Consultorios <span class="amb-separator">/</span> @yield('section')</span>
            <span class="amb-user"><span class="amb-avatar" aria-hidden="true">{{ mb_strtoupper(mb_substr(auth()->user()->name, 0, 1)) }}</span>{{ auth()->user()->name }}</span>
        </header>
        <main id="contenido" class="amb-main">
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
    </div>
</body>
</html>
