<link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/css/select2.min.css">
<link rel="stylesheet" href="{{ asset('adminlte/css/adminlte-select2.min.css') }}">
<link rel="stylesheet" href="{{ asset('aitrol-select2.css') }}?v={{ filemtime(public_path('aitrol-select2.css')) }}">
<script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://code.jquery.com/jquery-3.7.1.min.js"
    integrity="sha256-/JqT3SQfawRcv/BIHPThkBvs0OEvtFFmqPF/lYI/Cxo=" crossorigin="anonymous" defer></script>
<script nonce="{{ request()->attributes->get('csp_nonce') }}" src="https://cdn.jsdelivr.net/npm/select2@4.0.13/dist/js/select2.min.js" defer></script>
<script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('selectores.js') }}?v={{ filemtime(public_path('selectores.js')) }}" data-select2-solo-etiquetas defer></script>
