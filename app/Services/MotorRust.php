<?php

namespace App\Services;

use Illuminate\Contracts\Process\ProcessResult;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Process;
use RuntimeException;
use SensitiveParameter;

final class MotorRust
{
    /** @return list<string> */
    private function binariosLocales(): array
    {
        $configurado = config('app.rust_binario');
        $candidatos = array_unique(array_filter([$configurado, '/usr/local/bin/aitrol-rust', '/usr/local/bin/aitrol']));
        $binarios = array_filter($candidatos, fn (string $archivo): bool => is_file($archivo) && is_executable($archivo));

        return $binarios === [] ? [$configurado ?: '/usr/local/bin/aitrol-rust'] : array_values($binarios);
    }

    public function estadisticasPostgresql(): ProcessResult
    {
        foreach ($this->binariosLocales() as $binario) {
            $resultado = Process::path(base_path())
                ->env(['AITROL_PROJECT_ROOT' => base_path()])
                ->timeout(840)
                ->run([$binario, 'esquema-postgresql', '--estadisticas']);
            if ($resultado->successful() || ! str_contains($resultado->errorOutput(), 'Uso: aitrol esquema-postgresql')) {
                return $resultado;
            }
        }

        return $resultado;
    }

    /** @return array<string, mixed> */
    public function consultarCatastro(string $ruc): array
    {
        $motorDesactualizado = false;
        foreach ($this->binariosLocales() as $binario) {
            try {
                $resultado = Process::path(base_path())->timeout(10)
                    ->env(['AITROL_PROJECT_ROOT' => base_path()])
                    ->input(json_encode(['ruc' => $ruc], JSON_THROW_ON_ERROR))
                    ->run([$binario, 'catastro-sri', 'consultar']);
            } catch (RuntimeException) {
                Log::warning('No se pudo iniciar el motor Rust para consultar el catastro SRI.', ['binario' => $binario]);

                continue;
            }
            if (! $resultado->successful()) {
                $motorDesactualizado = $motorDesactualizado || str_contains($resultado->errorOutput(), 'Usa: aitrol catastro-sri ayuda')
                    || str_contains($resultado->errorOutput(), 'Comando desconocido');
                Log::warning('El motor Rust no pudo consultar el catastro SRI.', ['binario' => $binario, 'codigo' => $resultado->exitCode()]);

                continue;
            }
            $datos = json_decode($resultado->output(), true);
            if (is_array($datos) && in_array($datos['estado'] ?? null, ['encontrado', 'sin_catastro', 'no_encontrado', 'catastro_incompleto'], true)) {
                return $datos;
            }
            Log::warning('El motor Rust devolvió una respuesta de catastro incompatible.', ['binario' => $binario]);
        }
        if ($motorDesactualizado) {
            return ['estado' => 'motor_desactualizado'];
        }
        abort(503, 'No pudimos consultar el catastro.');
    }

    public function disponible(): bool
    {
        $binario = config('app.rust_binario');

        return is_string($binario) && $binario !== '';
    }

    /** @return array{host: string, puerto: int, base: string, usuario: string, clave: string}|null */
    public function configuracionMysqlLocal(): ?array
    {
        $conexion = DB::connection();
        $config = $conexion->getConfig();
        $host = $config['host'] ?? null;
        if (! in_array($conexion->getDriverName(), ['mysql', 'mariadb'], true)
            || ! in_array($host, ['127.0.0.1', '::1'], true)
            || $conexion->transactionLevel() !== 0
            || ! empty($config['unix_socket'])
            || ! empty($config['prefix'])
            || ! empty($config['options'])
            || isset($config['read'])
            || isset($config['write'])) {
            return null;
        }

        return [
            'host' => $host,
            'puerto' => (int) ($config['port'] ?? 3306),
            'base' => (string) $config['database'],
            'usuario' => (string) $config['username'],
            'clave' => (string) ($config['password'] ?? ''),
        ];
    }

    /** @param array<string, mixed> $entrada */
    public function ejecutar(string $comando, #[SensitiveParameter] array $entrada): ProcessResult
    {
        abort_unless($this->disponible(), 503, 'El motor de Rust no está disponible.');

        try {
            return Process::timeout(4)
                ->input(json_encode($entrada, JSON_THROW_ON_ERROR))
                ->run([config('app.rust_binario'), $comando]);
        } catch (RuntimeException) {
            abort(503, 'El motor de Rust no está disponible.');
        }
    }
}
