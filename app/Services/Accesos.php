<?php

namespace App\Services;

use App\Models\User;
use Illuminate\Support\Facades\DB;

final class Accesos
{
    private array $cargados = [];

    public function __construct(private MotorRust $rust) {}

    public function permite(User $usuario, string $opcion, string $accion): bool
    {
        if ($usuario->id_empresa === null) {
            return false;
        }

        if ($opcion === 'configuracion.personas.importaciones' || str_starts_with($opcion, 'configuracion.personas.importaciones.')) {
            return $usuario->can('administrar-personas');
        }

        $formulariosRestringidos = in_array($opcion, ['disenador-formularios.index', 'formularios-dinamicos.index'], true);
        if ($usuario->is_admin && (! $formulariosRestringidos || $usuario->is_admin_global)) {
            return true;
        }

        $empresa = (int) $usuario->id_empresa;
        $reglasUsuario = $this->cargados[$empresa][$usuario->id] ??= $this->reglas($usuario);
        foreach ($reglasUsuario as $reglas) {
            $nivel = $opcion;
            do {
                if (isset($reglas[$nivel][$accion])) {
                    return (bool) $reglas[$nivel][$accion];
                }

                $ultimoPunto = strrpos($nivel, '.');
                $nivel = $ultimoPunto === false ? '' : substr($nivel, 0, $ultimoPunto);
            } while ($nivel !== '');
        }

        return false;
    }

    private function reglas(User $usuario): array
    {
        [$directos, $roles] = $this->cargar($usuario);
        if (! $this->rust->disponible() || ! config('app.rust_permisos')) {
            return [$directos, $roles];
        }

        $resultado = $this->rust->ejecutar('resolver-permisos', [
            'usuario' => (int) $usuario->id,
            'empresa' => (int) $usuario->id_empresa,
            'directos' => $directos,
            'roles' => $roles,
        ]);
        $permisos = json_decode($resultado->output(), true);
        abort_unless($resultado->successful() && is_array($permisos), 503, 'No se pudieron resolver los permisos.');

        return [$permisos];
    }

    public function muestra(User $usuario, string $ruta): bool
    {
        return match ($ruta) {
            'dashboard' => true,
            'configuracion.mantenimiento.index' => $usuario->can('administrar-servidor'),
            'configuracion.personas.importaciones.index' => $usuario->can('administrar-personas'),
            'configuracion.menu.index', 'configuracion.ubicaciones.index' => $usuario->is_admin_global === true,
            'clientes.index' => $this->permite($usuario, 'clientes.lista', 'leer'),
            'clientes.create' => $this->permite($usuario, 'clientes.lista', 'escribir'),
            'clientes.crm.agenda' => $this->permite($usuario, 'clientes.crm', 'leer'),
            'clientes.crm.crear' => $this->permite($usuario, 'clientes.crm', 'escribir'),
            'compras.acuerdos.index' => $this->permite($usuario, 'compras.ordenes-compra.index', 'leer'),
            'compras.acuerdos.create' => $this->permite($usuario, 'compras.ordenes-compra.index', 'escribir') && $this->permite($usuario, 'compras.ordenes-compra.index', 'leer'),
            'inventarios.reposicion.index' => $this->permite($usuario, 'inventarios.reportes.index', 'leer') && $this->permite($usuario, 'compras.reportes.index', 'leer'),
            'proveedores.index' => $this->permite($usuario, 'proveedores.lista', 'leer'),
            'proveedores.create' => $this->permite($usuario, 'proveedores.lista', 'escribir'),
            'inventarios.transferencias.index' => $this->permite($usuario, 'inventarios.movimientos.index', 'leer'),
            'configuracion.empresas.index' => $this->permite($usuario, 'empresas', 'leer'),
            default => array_key_exists($ruta, config('accesos'))
                ? $this->permite($usuario, $ruta, 'leer')
                : $usuario->is_admin === true,
        };
    }

    private function cargar(User $usuario): array
    {
        $directos = [];
        foreach (DB::table('permiso_usuario')->join('permisos', 'permisos.id', '=', 'permiso_usuario.id_permiso')
            ->where('permiso_usuario.id_empresa', $usuario->id_empresa)->where('permisos.id_empresa', $usuario->id_empresa)
            ->where('id_usuario', $usuario->id)->get(['opcion', 'accion', 'permitido']) as $regla) {
            $directos[$regla->opcion][$regla->accion] = (bool) $regla->permitido;
        }

        $roles = [];
        foreach (DB::table('rol_usuario')->join('permiso_rol', 'permiso_rol.id_rol', '=', 'rol_usuario.id_rol')
            ->join('permisos', 'permisos.id', '=', 'permiso_rol.id_permiso')
            ->where('rol_usuario.id_empresa', $usuario->id_empresa)->where('permiso_rol.id_empresa', $usuario->id_empresa)
            ->where('permisos.id_empresa', $usuario->id_empresa)
            ->where('id_usuario', $usuario->id)->distinct()->get(['opcion', 'accion']) as $regla) {
            $roles[$regla->opcion][$regla->accion] = true;
        }

        return [$directos, $roles];
    }
}
