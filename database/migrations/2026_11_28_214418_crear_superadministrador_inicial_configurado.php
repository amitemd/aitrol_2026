<?php

use Aitrol\Configuracion\Infrastructure\Persistence\EmpresaModel;
use App\Models\User;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\Hash;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        $correo = strtolower(trim((string) config('auth.superadmin.email')));
        $hash = config('auth.superadmin.password_hash');
        if (blank($hash)) {
            return;
        }

        if (! filter_var($correo, FILTER_VALIDATE_EMAIL) || strlen($correo) > 255
            || ! is_string($hash) || ! Hash::isHashed($hash) || ! Hash::verifyConfiguration($hash)) {
            throw new LogicException('Configura el correo y un hash válido para el superadministrador inicial.');
        }

        if (User::query()->where('email', $correo)->exists()) {
            return;
        }

        $usuario = new User(['email' => $correo, 'name' => 'Superadministrador Aitrol', 'password' => $hash]);
        $empresaId = config('auth.superadmin.empresa_id');
        if (filled($empresaId)) {
            $empresa = EmpresaModel::query()->where('activo', true)->find($empresaId);
            if ($empresa === null) {
                throw new LogicException('La empresa del superadministrador inicial debe existir y estar activa.');
            }
            $usuario->empresa()->associate($empresa);
        }
        $usuario->forceFill(['is_admin' => true, 'is_admin_global' => true, 'debe_cambiar_clave' => true])->save();
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        // La cuenta puede estar administrando una empresa y conserva su acceso al revertir esta migración.
    }
};
