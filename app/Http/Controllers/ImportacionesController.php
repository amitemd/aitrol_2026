<?php

namespace App\Http\Controllers;

use App\Services\EmpresaActiva;
use App\Services\EstadoConfiguracionInicial;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;

final class ImportacionesController extends Controller
{
    public function __invoke(Request $request, EstadoConfiguracionInicial $estado): View
    {
        $empresa = $request->user()->empresa;

        return view('configuracion::importaciones', $estado->consultar($empresa->id) + [
            'esArranque' => $empresa->configuracion_inicial_pendiente,
        ]);
    }

    public function finalizar(EmpresaActiva $empresa, EstadoConfiguracionInicial $estado): RedirectResponse
    {
        $id = $empresa->id();
        $empresa->transaccion(function () use ($id, $estado): void {
            $registro = DB::table('erp_empresas')->where('id', $id);
            if (! $registro->value('configuracion_inicial_pendiente')) {
                return;
            }

            if ($estado->consultar($id)['totalPendiente'] > 0) {
                throw ValidationException::withMessages([
                    'configuracion' => 'Todavía hay pasos pendientes. Revisa la configuración inicial.',
                ])->redirectTo(route('dashboard'));
            }

            $registro->update(['configuracion_inicial_pendiente' => false, 'updated_at' => now()]);
        });

        return to_route('dashboard')->with('status', 'Configuración inicial completada.');
    }
}
