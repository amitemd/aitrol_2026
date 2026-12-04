[CmdletBinding()]
param(
    [string]$Cargo = 'cargo',
    [ValidateRange(1024, 65535)][int]$Puerto = 8085,
    [Alias('ClinicaLaravel')][switch]$SoloRust,
    [string]$Configuracion
)

$ErrorActionPreference = 'Stop'
$proyecto = Split-Path -Parent $PSScriptRoot
$manifiesto = Join-Path $PSScriptRoot 'Cargo.toml'
$variables = @{
    AITROL_PROJECT_ROOT = $proyecto
    AITROL_LISTEN = "127.0.0.1:$Puerto"
    AITROL_BASE_PATH = '/'
}
$anteriores = @{}
if ($Configuracion) {
    if (-not (Test-Path -LiteralPath $Configuracion -PathType Leaf)) {
        $plantilla = Join-Path $PSScriptRoot 'postgresql.env.example'
        throw "No existe el archivo de configuracion '$Configuracion'. Para PostgreSQL, usa una copia de '$plantilla'."
    }
    $variables.AITROL_CONFIG_NATIVA = (Get-Item -LiteralPath $Configuracion).FullName
}
$cargoExe = (Get-Command $Cargo -CommandType Application).Source

try {
    foreach ($nombre in $variables.Keys) {
        $anteriores[$nombre] = [Environment]::GetEnvironmentVariable($nombre, 'Process')
        [Environment]::SetEnvironmentVariable($nombre, $variables[$nombre], 'Process')
    }

    & $cargoExe run --locked --manifest-path $manifiesto --bin aitrol -- --nativo
    if ($LASTEXITCODE -ne 0) {
        throw 'Aitrol en Rust termino con un error.'
    }
} finally {
    foreach ($nombre in $anteriores.Keys) {
        [Environment]::SetEnvironmentVariable($nombre, $anteriores[$nombre], 'Process')
    }
}
