<?php

namespace Aitrol\Ambulatorio\Infrastructure\Http;

use Aitrol\Ambulatorio\Infrastructure\Persistence\CatalogosAgendaSql;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

final class CatalogosAgendaController
{
    public function __construct(private EmpresaActiva $empresa, private CatalogosAgendaSql $catalogos) {}

    public function index(Request $request): View
    {
        $campo = $request->string('campo', 'consultorio')->toString();
        abort_unless(isset(CatalogosAgendaSql::CAMPOS[$campo]), 404);

        return view('ambulatorio::catalogos-agenda', [
            'campo' => $campo, 'campos' => CatalogosAgendaSql::CAMPOS, 'quirofano' => $request->boolean('quirofano'),
            'opciones' => $this->catalogos->consulta($this->empresa->id())->where('campo', $campo)
                ->orderBy('nombre')->orderBy('id')->simplePaginate(25)->appends(['campo' => $campo]),
        ]);
    }

    public function store(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'campo' => ['required', Rule::in(array_keys(CatalogosAgendaSql::CAMPOS))],
            'nombre' => ['required', 'string', 'max:'.($request->input('campo') === 'consultorio' ? 80 : 100)],
            'es_quirofano' => ['sometimes', 'boolean'],
        ]);
        if (! $this->catalogos->crear($this->empresa->id(), $datos['campo'], $datos['nombre'], $request->boolean('es_quirofano'))) {
            throw ValidationException::withMessages(['nombre' => 'Ese nombre ya está registrado en este catálogo.']);
        }

        return to_route('configuracion.catalogos-ambulatorio.index', ['campo' => $datos['campo']])->with('estado_ok', 'Opción creada.');
    }
}
