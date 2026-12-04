<?php

namespace App\Services;

use Illuminate\Contracts\Process\ProcessResult;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Process;
use RuntimeException;
use SensitiveParameter;

final class MotorRust
{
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
