<!doctype html>
<html lang="es">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Borrador de guía de remisión</title>
    <style nonce="{{ request()->attributes->get('csp_nonce') }}">
        body { font: 15px/1.45 system-ui, sans-serif; color: #222; margin: 2rem auto; padding: 0 1.25rem; max-width: 46rem; }
        h1 { font-size: 1.55rem; }
        .guia-datos { display: grid; grid-template-columns: minmax(8rem, 1fr) 2fr; gap: .5rem 1.25rem; }
        .guia-datos dt { font-weight: 600; }
        .guia-datos dd { margin: 0; overflow-wrap: anywhere; }
        @media print { #imprimir-guia { display: none; } }
    </style>
</head>
<body>
    <main>
        <button id="imprimir-guia" type="button">Imprimir</button>
        <h1>Guía de remisión</h1>
        @include('inventarios::guia-remision-datos')
    </main>
    <script nonce="{{ request()->attributes->get('csp_nonce') }}">
        document.getElementById('imprimir-guia').addEventListener('click', () => window.print());
    </script>
</body>
</html>
