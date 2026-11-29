<?php

namespace App\Http\Controllers;

use App\Services\MenuLateral;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

final class PreferenciasMenuController extends Controller
{
    public function __invoke(Request $request, MenuLateral $menu): JsonResponse
    {
        $usuario = $request->user();
        abort_unless($menu->personalizable($usuario), 503);

        $principal = array_column($menu->navegacion($usuario)[0] ?? [], 'id');
        $datos = $request->validate([
            'orden' => ['present', 'array', 'list', 'max:'.count($principal)],
            'orden.*' => ['required', 'integer', 'distinct', Rule::in($principal)],
        ]);
        $orden = array_map(intval(...), $datos['orden']);
        if ($orden !== [] && count($orden) !== count($principal)) {
            throw ValidationException::withMessages(['orden' => 'El menú cambió. Vuelve a abrir el editor de orden.']);
        }

        $menu->guardar($usuario, $orden);

        return response()->json(['orden' => $orden === [] ? $principal : $orden]);
    }
}
