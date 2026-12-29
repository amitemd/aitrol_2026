param([switch]$SoloPreparar)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $cliente = '../../resources/js/inertia'
    if (!(Test-Path "$cliente/node_modules/.bin/vite.cmd")) {
        npm.cmd --prefix $cliente ci
        if ($LASTEXITCODE -ne 0) { throw 'Fallo la instalacion del cliente.' }
    }
    npm.cmd --prefix $cliente run build -- --outDir ../../../rust/laravel-piloto/public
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
