{{-- Adaptado de AdminLTE 4.10.2, licencia MIT en public/adminlte/LICENSE. --}}
@if (request()->isMethod('GET') && request()->header('X-Aitrol-Fragmento') === 'contenido')
    @yield('content')
@else
<!doctype html>
<html lang="{{ str_replace('_', '-', app()->getLocale()) }}">

<head>
  <meta http-equiv="Content-Type" content="text/html; charset=utf-8" />
  <title>@yield('title', 'Panel general') · Aitrol</title>
  @stack('carga-inicial')
  <link rel="icon" href="{{ asset('favicon.ico') }}" sizes="any">
  <script nonce="{{ request()->attributes->get('csp_nonce') }}">
    if (window.frameElement?.hasAttribute('data-workspace-frame')) {
      document.documentElement.setAttribute('data-workspace-embedded', '');
    }
  </script>

  <!--begin::Theme Init (prevents flash of incorrect theme on load, #6043)-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}">
    (() => {
      'use strict';
      const root = document.documentElement;

      // Applications with their own theming opt out of AdminLTE's color mode
      // entirely, here as well as in the bundle.
      if (root.getAttribute('data-lte-color-mode') === 'off') {
        return;
      }

      const STORAGE_KEY = 'lte-theme';
      let stored = null;
      try {
        stored = localStorage.getItem(STORAGE_KEY);
      } catch {
        // localStorage may be unavailable (private mode, sandboxed iframe).
      }
      // Mirror the precedence in color-mode.ts: the visitor's stored choice
      // wins, then a theme this page declared itself, then the OS preference.
      const authored = root.getAttribute('data-bs-theme');
      let resolved = 'light';
      if (stored === 'dark' || stored === 'light') {
        resolved = stored;
      } else if (authored === 'dark' || authored === 'light') {
        resolved = authored;
      } else if (globalThis.matchMedia('(prefers-color-scheme: dark)').matches) {
        resolved = 'dark';
      }
      root.setAttribute('data-bs-theme', resolved);
      root.style.colorScheme = resolved;
      // Flag values computed here, so the bundle does not mistake them for a
      // theme the page declared and stop following the OS preference.
      if (resolved !== authored) {
        root.setAttribute('data-lte-theme-resolved', '');
      }
    })();
  </script>
  <!--end::Theme Init-->

  <!--begin::Accessibility Meta Tags-->
  <meta name="viewport" content="width=device-width, initial-scale=1.0, user-scalable=yes" />
  <meta name="color-scheme" content="light dark" />
  <meta name="theme-color" content="#007bff" media="(prefers-color-scheme: light)" />
  <meta name="theme-color" content="#1a1a1a" media="(prefers-color-scheme: dark)" />
  <!--end::Accessibility Meta Tags-->


  <!--begin::Accessibility Features-->
  <!-- Skip links will be dynamically added by accessibility.js -->
  <meta name="supported-color-schemes" content="light dark" />
  <link rel="preload" href="{{ asset('adminlte/css/adminlte.min.css') }}" as="style" />
  <!--end::Accessibility Features-->

  <!--begin::Fonts-->
  <link
    rel="stylesheet"
    href="https://cdn.jsdelivr.net/npm/@fontsource/source-sans-3@5.3.1/index.css"
    integrity="sha256-VzMk9RVNVApO0cXfOO7il3dD8OPyu0aDyyLDd8EEGk8="
    crossorigin="anonymous" />
  <!--end::Fonts-->

  <!--begin::Third Party Plugin(OverlayScrollbars)-->
  <link
    rel="stylesheet"
    href="https://cdn.jsdelivr.net/npm/overlayscrollbars@2.17.0/styles/overlayscrollbars.min.css"
    crossorigin="anonymous" />
  <!--end::Third Party Plugin(OverlayScrollbars)-->

  <!--begin::Third Party Plugin(Bootstrap Icons)-->
  <link
    rel="stylesheet"
    href="https://cdn.jsdelivr.net/npm/bootstrap-icons@1.13.2/font/bootstrap-icons.min.css"
    crossorigin="anonymous" />
  <!--end::Third Party Plugin(Bootstrap Icons)-->

  <!--begin::Required Plugin(AdminLTE)-->
  <link rel="stylesheet" href="{{ asset('adminlte/css/adminlte.min.css') }}" />
  <!--end::Required Plugin(AdminLTE)-->

  <link rel="stylesheet" href="{{ asset('workspace.css') }}?v={{ filemtime(public_path('workspace.css')) }}" />
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('comercial.js') }}?v={{ filemtime(public_path('comercial.js')) }}" defer></script>
  <link rel="stylesheet" href="{{ asset('clientes.css') }}?v={{ filemtime(public_path('clientes.css')) }}" />
  <link rel="stylesheet" href="{{ asset('tablas.css') }}?v={{ filemtime(public_path('tablas.css')) }}" />
  <link rel="stylesheet" href="{{ asset('archivo-documentos.css') }}?v={{ filemtime(public_path('archivo-documentos.css')) }}" />
  <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/css/select2.min.css" />
  <link rel="stylesheet" href="{{ asset('adminlte/css/adminlte-select2.min.css') }}" />
  <link rel="stylesheet" href="{{ asset('aitrol-select2.css') }}?v={{ filemtime(public_path('aitrol-select2.css')) }}" />
  @stack('styles')
  <link rel="stylesheet" href="{{ asset('aitrol-brand.css') }}?v={{ filemtime(public_path('aitrol-brand.css')) }}" />
  <link rel="stylesheet" href="{{ asset('aitrol-shell.css') }}?v={{ filemtime(public_path('aitrol-shell.css')) }}" />
  <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/sweetalert2@11.26.25/dist/sweetalert2.min.css" crossorigin="anonymous">
  @auth
    <link rel="stylesheet" href="{{ asset('vicky.css').'?v='.filemtime(public_path('vicky.css')) }}" />
    <link rel="stylesheet" href="{{ asset('faustito.css') }}" />
  @endauth
</head>

<body class="aitrol-shell @yield('body-class', 'layout-fixed sidebar-expand-lg bg-body-tertiary')">
  <div class="app-wrapper">
    @include('partials.adminlte-header')
    @include('partials.adminlte-sidebar')
    <main class="app-main" data-workspace data-workspace-key="{{ request()->route()?->getName() }}"
      data-workspace-session="{{ hash_hmac('sha256', session()->getId().':'.auth()->id().':'.auth()->user()?->id_empresa, (string) config('app.key')) }}"
      data-workspace-dashboard="{{ route('dashboard') }}"
      data-workspace-audit="{{ route('auditoria.navegacion') }}" data-workspace-csrf="{{ csrf_token() }}">
      <div class="aitrol-red-fondo" aria-hidden="true"><canvas data-red-fondo></canvas></div>
      @if (session('aviso_revision_importacion'))
        <div class="alert alert-info mx-3 mt-3" role="status" data-aitrol-volver-inicio="{{ route('dashboard') }}">
          <span data-aitrol-mensaje="info">{{ session('aviso_revision_importacion') }}</span>
          <a class="alert-link ms-2" href="{{ route('dashboard') }}" target="_top">Ir al inicio</a>
        </div>
      @endif
      <div data-workspace-content>
        <div data-workspace-initial>@yield('content')</div>
      </div>
    </main>
    <footer class="app-footer d-flex align-items-center justify-content-between gap-3">
      <div><strong>Copyright &copy; {{ date('Y') }}</strong> {{ __('All rights reserved.') }}</div>
    </footer>
  </div>
  <template data-tabla-carga>@include('partials.carga-tabla')</template>
  @if (Route::has('inventarios.productos.verificar'))
    @can('permiso', ['inventarios.productos.index', 'leer'])
      @include('inventarios::modal-verificar-producto')
      <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('verificar-producto.js') }}?v={{ filemtime(public_path('verificar-producto.js')) }}" defer></script>
    @endcan
  @endif
  @auth
    @if (auth()->user()->id_empresa && ! auth()->user()->empresa?->configuracion_inicial_pendiente)
      @php(request()->attributes->set('vicky_voz', config('services.vicky.voz')))
      <template data-vicky-widget>
        @include('partials.vicky')
      </template>
      <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('vicky.js').'?v='.filemtime(public_path('vicky.js')) }}" defer></script>
    @endif
    <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('faustito.js') }}" defer></script>
  @endauth
  <!--begin::Script-->
  <!--begin::Third Party Plugin(OverlayScrollbars)-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}"
    src="https://cdn.jsdelivr.net/npm/overlayscrollbars@2.17.0/browser/overlayscrollbars.browser.es6.min.js"
    crossorigin="anonymous"></script>
  <!--end::Third Party Plugin(OverlayScrollbars)--><!--begin::Required Plugin(popperjs for Bootstrap 5)-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}"
    src="https://cdn.jsdelivr.net/npm/@popperjs/core@2.11.8/dist/umd/popper.min.js"
    crossorigin="anonymous"></script>
  <!--end::Required Plugin(popperjs for Bootstrap 5)--><!--begin::Required Plugin(Bootstrap 5)-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}"
    src="https://cdn.jsdelivr.net/npm/bootstrap@5.3.9/dist/js/bootstrap.min.js"
    crossorigin="anonymous"></script>
  <!--end::Required Plugin(Bootstrap 5)--><!--begin::Required Plugin(AdminLTE)-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('adminlte/js/adminlte.min.js') }}"></script>
  <!--end::Required Plugin(AdminLTE)-->
  <!--begin::OverlayScrollbars Configure-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}">
    const SELECTOR_SIDEBAR_WRAPPER = '.sidebar-wrapper';
    const Default = {
      scrollbarTheme: 'os-theme-light',
      scrollbarAutoHide: 'leave',
      scrollbarClickScroll: true,
    };
    document.addEventListener('DOMContentLoaded', function() {
      const sidebarWrapper = document.querySelector(SELECTOR_SIDEBAR_WRAPPER);

      // Disable OverlayScrollbars on mobile devices to prevent touch interference
      const isMobile = window.innerWidth <= 992;

      if (
        sidebarWrapper &&
        globalThis.OverlayScrollbarsGlobal?.OverlayScrollbars !== undefined &&
        !isMobile
      ) {
        OverlayScrollbarsGlobal.OverlayScrollbars(sidebarWrapper, {
          scrollbars: {
            theme: Default.scrollbarTheme,
            autoHide: Default.scrollbarAutoHide,
            clickScroll: Default.scrollbarClickScroll,
          },
        });
      }
    });
  </script>
  <!--end::OverlayScrollbars Configure-->

  <!--begin::Color Mode Toggle-->
  <!-- The light/dark/auto switcher ships in adminlte.js as the ColorMode
     module (since 4.1) — no page script needed. Only the no-flash snippet
     in <head> stays inline, because it must run before first paint. -->
  <!--end::Color Mode Toggle-->
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('tablas.js') }}?v={{ filemtime(public_path('tablas.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('workspace.js') }}?v={{ filemtime(public_path('workspace.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('menu-lateral.js') }}?v={{ filemtime(public_path('menu-lateral.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('aitrol-brand.js') }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://code.jquery.com/jquery-3.7.1.min.js" integrity="sha256-/JqT3SQfawRcv/BIHPThkBvs0OEvtFFmqPF/lYI/Cxo=" crossorigin="anonymous" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/js/select2.min.js" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('selectores.js') }}?v={{ filemtime(public_path('selectores.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('ubicacion.js') }}?v={{ filemtime(public_path('ubicacion.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('identificacion-persona.js') }}?v={{ filemtime(public_path('identificacion-persona.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('adjuntos.js') }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('acciones-fila.js') }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('red-fondo.js') }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('clientes-ficha.js') }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('usuarios-form.js') }}?v={{ filemtime(public_path('usuarios-form.js')) }}" defer></script>
  <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('producto-galeria.js') }}" defer></script>
  @include('partials.alertas')
  @stack('scripts')
</body>

</html>
@endif
