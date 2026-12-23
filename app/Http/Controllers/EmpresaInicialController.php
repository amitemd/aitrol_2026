<?php

namespace App\Http\Controllers;

use Aitrol\Configuracion\Infrastructure\Persistence\EmpresaModel;
use App\Models\User;
use App\Services\ConfiguracionContableInicial;
use App\Services\EmpresaActiva;
use App\Services\MotorRust;
use App\Services\UnidadesInventarioIniciales;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

final class EmpresaInicialController
{
    public function consultarRuc(Request $request, MotorRust $motor): JsonResponse
    {
        $usuario = $request->user();
        abort_unless($usuario->activo && ! $usuario->debe_cambiar_clave && $usuario->id_empresa === null, 403);

        $datos = $request->validate([
            'ruc' => ['required', 'string', 'regex:/\A[0-9]{10}(?:[0-9]{3})?\z/'],
        ]);

        $resultado = $motor->consultarCatastro($datos['ruc']);

        return response()->json($resultado, $resultado['estado'] === 'motor_desactualizado' ? 503 : 200);
    }

    public function store(Request $request, EmpresaActiva $empresaActiva, ConfiguracionContableInicial $contabilidad, UnidadesInventarioIniciales $unidades): RedirectResponse
    {
        if ($request->user()->id_empresa !== null) {
            return to_route('dashboard');
        }

        $datos = $request->validate([
            'ruc' => ['required', 'digits:13', Rule::unique('erp_empresas')],
            'razon_social' => ['required', 'string', 'max:160'],
            'nombre_comercial' => ['nullable', 'string', 'max:160'],
            'email' => ['nullable', 'email:filter', 'max:254'],
            'telefono' => ['nullable', 'string', 'max:30'],
            'direccion' => ['nullable', 'string', 'max:255'],
        ]);

        try {
            $usuario = DB::transaction(function () use ($request, $datos, $empresaActiva, $contabilidad, $unidades): User {
                $usuario = User::query()->lockForUpdate()->findOrFail($request->user()->id);
                if ($usuario->id_empresa !== null) {
                    return $usuario;
                }
                if (Schema::hasTable('saas_cuentas') || Schema::hasView('saas_cuentas')) {
                    abort_if(DB::table('saas_cuentas')->where('id_usuario', $usuario->id)->exists(), 403, 'Completa la contratación de tu empresa desde Mis empresas y planes.');
                    abort_if(DB::table('saas_empresas')->where('ruc', $datos['ruc'])->exists(), 403, 'Este RUC tiene una contratación pendiente.');
                }

                $empresa = new EmpresaModel($datos);
                $empresa->configuracion_inicial_pendiente = true;
                $empresa->save();
                $empresaActiva->prepararPermisos($empresa->id);
                $contabilidad->preparar($empresa->id, $usuario->id);
                $unidades->copiarA($empresa->id);
                $usuario->empresa()->associate($empresa);
                $usuario->is_admin = true;
                $usuario->save();

                return $usuario;
            }, 3);
        } catch (UniqueConstraintViolationException $error) {
            throw ValidationException::withMessages(['ruc' => 'Ya existe una empresa con ese RUC.']);
        }

        Auth::setUser($usuario);
        $request->session()->regenerate();

        return to_route('dashboard');
    }
}
