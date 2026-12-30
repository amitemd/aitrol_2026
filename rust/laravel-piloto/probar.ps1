param([switch]$SoloPreparar, [switch]$Verificar)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    if ($Verificar) {
        if ($SoloPreparar) { throw 'Elige SoloPreparar o Verificar.' }
        $base = 'http://127.0.0.1:8000/'
        $opciones = @{ UseBasicParsing = $true; TimeoutSec = 10; MaximumRedirection = 0 }
        $inicio = Invoke-WebRequest @opciones -Uri $base -SessionVariable sesion
        if ($inicio.Content -notmatch 'data-aitrol-laravel' -or $inicio.Content -notmatch '/piloto.js') {
            throw 'La pagina inicial no corresponde al piloto de Aitrol.'
        }
        $cabeceras = @{ 'X-Inertia' = 'true'; 'X-Requested-With' = 'XMLHttpRequest'; Accept = 'text/html, application/xhtml+xml' }
        $respuesta = Invoke-WebRequest @opciones -WebSession $sesion -Headers $cabeceras -Uri "${base}?q=admision&tipo=clinico"
        $pagina = $respuesta.Content | ConvertFrom-Json
        if ($respuesta.Headers['X-Inertia'] -notcontains 'true' -or $pagina.component -ne 'Formularios/Buscar' -or
            $pagina.props.q -ne 'admision' -or $pagina.props.tipo -ne 'clinico' -or
            $pagina.props.filas -notmatch '001 ' -or $pagina.props.filas -match '<form|Plantilla del sistema') {
            throw 'La respuesta Inertia no coincide con el catalogo clinico de lectura.'
        }
        Write-Host 'Piloto verificado. Pagina inicial y busqueda Inertia correctas.'
        return
    }
    $cliente = '../../resources/js/inertia'
    if (!(Test-Path "$cliente/node_modules/.bin/vite.cmd")) {
        npm.cmd --prefix $cliente ci
        if ($LASTEXITCODE -ne 0) { throw 'Fallo la instalacion del cliente.' }
    }
    npm.cmd --prefix $cliente run build -- --mode piloto --outDir ../../../rust/laravel-piloto/public
    if ($LASTEXITCODE -ne 0 -or !(Test-Path public/inertia-formularios.js)) {
        throw 'No se pudo compilar el cliente del piloto.'
    }
    if ($SoloPreparar) { return }
    if (!(Test-Path .env)) { Copy-Item .env.example .env }
    cargo test
    if ($LASTEXITCODE -ne 0) { throw 'Revisa la descarga, compilacion y pruebas de Laravel Rust.' }
    if (Select-String -Path .env -Pattern '^APP_KEY=\s*$' -Quiet) {
        cargo run -- key:generate
        if ($LASTEXITCODE -ne 0) { throw 'No se pudo crear la clave local.' }
    }
    cargo run
    if ($LASTEXITCODE -ne 0) { throw 'El piloto termino con error.' }
} finally {
    Pop-Location
}
