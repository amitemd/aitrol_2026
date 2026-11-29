<?php

namespace Aitrol\Ambulatorio\Infrastructure\Http;

use Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio;
use Aitrol\Ambulatorio\Infrastructure\Persistence\RecursosClinicosSql;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

final class RecursosAmbulatoriosController
{
    public function __construct(private EmpresaActiva $empresa, private RecursosClinicosSql $recursos) {}

    public function index(Request $request, string $tipo): View
    {
        abort_unless(isset(CatalogoAmbulatorio::TIPOS[$tipo]), 404);
        Gate::authorize('permiso', ['ambulatorio.ficha', 'leer']);

        return view('ambulatorio::recursos', [
            'tipo' => $tipo,
            'titulo' => CatalogoAmbulatorio::TIPOS[$tipo][0],
            'dias' => CatalogoAmbulatorio::DIAS,
            'recursos' => $this->recursos->consulta($this->empresa->id(), (int) $request->user()->id, $tipo)
                ->orderBy('nombre')->orderBy('id')->simplePaginate(20),
        ]);
    }

    public function guardar(Request $request, string $tipo, ?int $recurso = null): RedirectResponse
    {
        abort_unless(isset(CatalogoAmbulatorio::TIPOS[$tipo]), 404);
        Gate::authorize('permiso', ['ambulatorio.ficha', 'leer']);
        Gate::authorize('permiso', ['ambulatorio.ficha', $recurso === null ? 'escribir' : 'actualizar']);

        $datos = $request->validate([
            'nombre' => $tipo === 'horarios'
                ? ['required', Rule::in(CatalogoAmbulatorio::DIAS)]
                : ['required', 'string', 'max:160'],
            'revision' => [Rule::requiredIf($recurso !== null), 'nullable', 'integer', 'min:1'],
            'detalle' => [$tipo === 'horarios' ? 'exclude' : 'required', 'string', 'max:5000'],
            'desde' => [$tipo === 'horarios' ? 'required' : 'exclude', 'date_format:H:i'],
            'hasta' => [$tipo === 'horarios' ? 'required' : 'exclude', 'date_format:H:i', 'after:desde'],
        ]);

        if ($tipo === 'horarios') {
            $datos['detalle'] = $datos['desde'].'–'.$datos['hasta'];
        }
        if (! $this->recursos->guardar($this->empresa->id(), (int) $request->user()->id, $tipo, $recurso, $datos)) {
            throw ValidationException::withMessages(['revision' => 'Otra persona actualizó el registro. Revisa la versión actual antes de guardar.']);
        }

        return to_route('ambulatorio.recursos.index', $tipo)->with('estado_ok', 'Registro guardado.');
    }
}
