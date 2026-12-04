<?php

namespace App\Http\Controllers;

use App\Services\PanelAdministrativo;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Validation\Rule;

final class PreferenciasDashboardController extends Controller
{
    public function __invoke(Request $request, PanelAdministrativo $panel): Response
    {
        abort_unless($panel->personalizable(), 503);

        $reglas = [
            'distribucion' => ['required', 'array:indicadores,paneles'],
            'grafico' => ['required', 'string', Rule::in(array_keys(PanelAdministrativo::GRAFICOS))],
        ];
        foreach (PanelAdministrativo::ORDEN as $grupo => $ids) {
            $reglas["distribucion.$grupo"] = ['required', 'array', 'list', 'size:'.count($ids)];
            $reglas["distribucion.$grupo.*"] = ['required', 'string', 'distinct:strict', Rule::in($ids)];
        }
        $panel->guardarPreferencias($request->user()->id, $request->validate($reglas));

        return response()->noContent();
    }
}
