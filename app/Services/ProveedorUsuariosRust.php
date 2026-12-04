<?php

namespace App\Services;

use Illuminate\Auth\EloquentUserProvider;
use Illuminate\Contracts\Auth\Authenticatable;
use Illuminate\Contracts\Hashing\Hasher;
use SensitiveParameter;

final class ProveedorUsuariosRust extends EloquentUserProvider
{
    public function __construct(Hasher $hasher, string $modelo, private readonly MotorRust $rust)
    {
        parent::__construct($hasher, $modelo);
    }

    public function validateCredentials(Authenticatable $user, #[SensitiveParameter] array $credentials): bool
    {
        $clave = $credentials['password'] ?? null;
        $hash = $user->getAuthPassword();
        if (! config('app.rust_credenciales')
            || ! $this->rust->disponible()
            || config('hashing.driver', 'bcrypt') !== 'bcrypt'
            || ! is_string($clave)
            || ! is_string($hash)
            || ! str_starts_with($hash, '$2y$')) {
            return parent::validateCredentials($user, $credentials);
        }

        if (strlen($clave) > 72 || str_contains($clave, "\0")) {
            return false;
        }

        $resultado = $this->rust->ejecutar('verificar-clave', ['clave' => $clave, 'hash' => $hash]);
        if ($resultado->exitCode() === 2) {
            return false;
        }
        abort_unless($resultado->successful(), 503, 'El verificador de credenciales no está disponible.');

        return true;
    }
}
