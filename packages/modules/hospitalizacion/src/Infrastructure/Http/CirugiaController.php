<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Http;

use Aitrol\Hospitalizacion\Application\GestionarCirugia;
use Aitrol\Hospitalizacion\Domain\FlujoCirugia as Flujo;
use Aitrol\Hospitalizacion\Domain\FlujoHospitalario;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\CirugiaSql;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Schema;
use Illuminate\Validation\Rule;

final class CirugiaController
{
    public function __construct(private EmpresaActiva $empresa, private CirugiaSql $consultas, private GestionarCirugia $gestion) {}

    public function index(Request $request): View
    {
        if (! Schema::hasTable('hosp_cirugia_eventos')) {
            return view('hospitalizacion::cirugia-pendiente');
        }
        $filtros = $request->validate([
            'fecha' => ['nullable', 'date_format:Y-m-d'], 'quirofano' => ['nullable', 'integer', 'min:1'],
            'estado' => ['nullable', Rule::in(array_keys(Flujo::ESTADOS))], 'estancia' => ['nullable', 'integer', 'min:1'],
        ]);
        $zona = config('auditoria.zona_horaria');
        $dia = Carbon::parse($filtros['fecha'] ?? now($zona)->toDateString(), $zona)->startOfDay();
        $estancia = old('estancia', $filtros['estancia'] ?? null);
        $empresa = $this->empresa->id();
        $puedeProgramar = Gate::allows('permiso', [FlujoHospitalario::permiso('cirugia'), 'escribir']);
        $seleccion = $puedeProgramar && is_numeric($estancia)
            ? $this->consultas->estancias($empresa)->where('e.id', (int) $estancia)->first(['e.id', 'p.nombre', 'p.apellido'])
            : null;

        return view('hospitalizacion::cirugia-agenda', [
            'dia' => $dia, 'filtros' => $filtros, 'seleccion' => $seleccion, 'puedeProgramar' => $puedeProgramar,
            'quirofanos' => $this->consultas->quirofanos($empresa)->orderBy('nombre')->get(),
            'profesionales' => $puedeProgramar ? $this->consultas->profesionales($empresa)->orderBy('name')->get(['id', 'name']) : collect(),
            'casos' => $this->consultas->agenda(
                $empresa, $dia->copy()->timezone(config('app.timezone'))->toDateTimeString(),
                $dia->copy()->addDay()->timezone(config('app.timezone'))->toDateTimeString(),
                $filtros['estado'] ?? null, isset($filtros['quirofano']) ? (int) $filtros['quirofano'] : null,
            ),
        ]);
    }

    public function buscar(Request $request): JsonResponse
    {
        $datos = $request->validate(['q' => ['required', 'string', 'min:2', 'max:80']]);
        $termino = $datos['q'];
        $partes = preg_split('/\s+/', $termino, 8, PREG_SPLIT_NO_EMPTY);
        $filas = $this->consultas->estancias($this->empresa->id())->where(function (Builder $query) use ($partes, $termino): void {
            $query->where(function (Builder $nombres) use ($partes): void {
                foreach ($partes as $parte) {
                    $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], $parte).'%';
                    $nombres->where(fn (Builder $palabra) => $palabra->whereRaw("p.nombre LIKE ? ESCAPE '!'", [$patron])
                        ->orWhereRaw("p.apellido LIKE ? ESCAPE '!'", [$patron]));
                }
            });
            if (ctype_digit($termino)) {
                $query->orWhere('p.identificacion', $termino)->orWhere('e.id', (int) $termino);
            }
        })->orderByDesc('e.id')->limit(20)->get(['e.id', 'e.unidad', 'p.nombre', 'p.apellido']);

        return response()->json(['results' => $filas->map(static fn (object $fila): array => [
            'id' => $fila->id,
            'text' => '#'.$fila->id.' · '.trim($fila->nombre.' '.$fila->apellido).' · '.FlujoHospitalario::UNIDADES[$fila->unidad],
        ])], headers: ['Cache-Control' => 'no-store']);
    }

    public function ficha(int $cirugia): View
    {
        $this->exigirAgenda();
        $empresa = $this->empresa->id();
        $caso = $this->consultas->ficha($empresa, $cirugia);
        $puedeActualizar = Gate::allows('permiso', [FlujoHospitalario::permiso('cirugia'), 'actualizar']);
        $reprogramable = $puedeActualizar && $caso->estado === 'programada' && $caso->egreso_at === null;

        return view('hospitalizacion::cirugia-ficha', [
            'caso' => $caso, 'puedeActualizar' => $puedeActualizar, 'reprogramable' => $reprogramable,
            'eventos' => $this->consultas->eventos($caso->id),
            'quirofanos' => $reprogramable ? $this->consultas->quirofanos($empresa)->orderBy('nombre')->get() : collect(),
            'profesionales' => $reprogramable ? $this->consultas->profesionales($empresa)->orderBy('name')->get(['id', 'name']) : collect(),
        ]);
    }

    public function quirofano(Request $request): RedirectResponse
    {
        $this->exigirAgenda();
        $datos = $request->validate(['nombre' => ['required', 'string', 'max:60']]);
        $this->gestion->crearQuirofano($datos['nombre']);

        return back()->with('estado_ok', 'Quirófano registrado.');
    }

    public function programar(Request $request): RedirectResponse
    {
        $this->exigirAgenda();
        $request->merge(['estancia' => $request->input('estancia') ?: $request->input('estancia_manual')]);
        $datos = $request->validate($this->reglasHorario() + [
            'estancia' => ['required', 'integer', 'min:1'], 'clave' => ['required', 'uuid'],
            'procedimiento' => ['required', 'string', 'max:180'], 'sitio' => ['nullable', 'string', 'max:100'],
            'indicacion' => ['nullable', 'string', 'max:4000'],
            'prioridad' => ['required', Rule::in(array_keys(FlujoHospitalario::PRIORIDADES))],
        ]);
        $id = $this->gestion->programar($datos, $request->user()->id);

        return to_route('hospitalizacion.cirugia.ficha', $id)->with('estado_ok', 'Cirugía programada.');
    }

    public function disponibilidad(Request $request): JsonResponse
    {
        $this->exigirAgenda();
        $datos = $request->validate($this->reglasHorario() + ['estancia' => ['required', 'integer', 'min:1']]);

        return response()->json(['bloques' => $this->gestion->disponibilidad($datos)], headers: ['Cache-Control' => 'no-store']);
    }

    public function reprogramar(Request $request, int $cirugia): RedirectResponse
    {
        $this->exigirAgenda();
        $datos = $request->validate($this->reglasHorario() + ['detalle' => ['required', 'string', 'max:4000']]);
        $this->gestion->programar($datos, $request->user()->id, $cirugia);

        return back()->with('estado_ok', 'Programación actualizada.');
    }

    public function avanzar(Request $request, int $cirugia): RedirectResponse
    {
        $this->exigirAgenda();
        $datos = $request->validate([
            'estado' => ['required', Rule::in(array_keys(Flujo::NOTAS))],
            'detalle' => ['required', 'string', 'max:6000'], 'verificado' => ['sometimes', 'accepted'],
        ]);
        $this->gestion->avanzar($cirugia, $request->user()->id, $datos['estado'], $request->boolean('verificado'), $datos['detalle']);

        return back()->with('estado_ok', 'Etapa y nota registradas.');
    }

    private function reglasHorario(): array
    {
        return [
            'quirofano' => ['required', 'integer', 'min:1'], 'cirujano' => ['required', 'integer', 'min:1'],
            'anestesia' => ['required', 'integer', 'min:1', 'different:cirujano'],
            'inicio' => ['required', 'date_format:Y-m-d\TH:i'],
            'preparacion' => ['required', 'integer', 'between:0,720'],
            'duracion' => ['required', 'integer', 'between:1,1440'],
            'limpieza' => ['required', 'integer', 'between:0,720'],
        ];
    }

    private function exigirAgenda(): void
    {
        abort_unless(Schema::hasTable('hosp_cirugia_eventos'), 503);
    }
}
