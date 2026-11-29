<?php

namespace Aitrol\Ambulatorio\Infrastructure\Http;

use Aitrol\Ambulatorio\Application\AtencionAmbulatoria;
use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Illuminate\Contracts\Encryption\DecryptException;
use Illuminate\Contracts\View\View;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use stdClass;

final class AmbulatorioController
{
    public function __construct(private AtencionAmbulatoria $ambulatorio) {}

    public function index(Request $request): View
    {
        $hoy = now(config('auditoria.zona_horaria'))->toDateString();
        $laboratorio = $request->query('vista') === 'laboratorio';
        if ($laboratorio) {
            Gate::authorize('permiso', ['ambulatorio.ficha', 'leer']);
        }
        $filtros = ['desde' => $hoy, 'hasta' => $hoy];
        if ($request->filled('busqueda')) {
            try {
                $busqueda = Crypt::decrypt($request->string('busqueda')->toString());
            } catch (DecryptException) {
                abort(404);
            }
            abort_unless($busqueda['usuario'] === $request->user()->id && $busqueda['hasta_epoch'] >= now()->timestamp, 404);
            $filtros = $busqueda['filtros'];
        } elseif ($request->query('vista') === 'semana') {
            $filtros['hasta'] = Carbon::parse($hoy)->addDays(6)->toDateString();
        }

        $agenda = $this->ambulatorio->agenda();
        if ($laboratorio) {
            $agenda->whereExists(fn (Builder $query) => $query->from('amb_registros as orden')
                ->leftJoin('amb_registros as resultado', 'resultado.id_orden', '=', 'orden.id')
                ->whereColumn('orden.id_turno', 't.id')->where('orden.tipo', 'orden_lab')->whereNull('resultado.id'));
        } else {
            $agenda->where('t.inicio', '>=', $filtros['desde'].' 00:00:00')
                ->where('t.inicio', '<', Carbon::parse($filtros['hasta'])->addDay()->toDateString().' 00:00:00');
        }

        foreach (['tipo', 'estado', 'id_profesional', 'especialidad', 'seguro'] as $campo) {
            if (filled($filtros[$campo] ?? null)) {
                $agenda->where('t.'.$campo, $filtros[$campo]);
            }
        }
        if (filled($filtros['amb_documento'] ?? null)) {
            $agenda->where('p.identificacion', $filtros['amb_documento']);
        }
        foreach (['amb_nombre' => 'p.nombre', 'amb_apellido' => 'p.apellido'] as $filtro => $columna) {
            if (filled($filtros[$filtro] ?? null)) {
                $agenda->whereLike($columna, '%'.$filtros[$filtro].'%');
            }
        }

        $conteos = $this->ambulatorio->turnos()
            ->where('t.inicio', '>=', $hoy.' 00:00:00')
            ->where('t.inicio', '<', Carbon::parse($hoy)->addDay()->toDateString().' 00:00:00')
            ->selectRaw('t.estado, count(*) as total')->groupBy('t.estado')->pluck('total', 'estado');
        $pendientes = Gate::allows('permiso', ['ambulatorio.ficha', 'leer'])
            ? $this->ambulatorio->turnos()->join('amb_registros as r', 'r.id_turno', '=', 't.id')
                ->leftJoin('amb_registros as resultado', 'resultado.id_orden', '=', 'r.id')
                ->where('r.tipo', 'orden_lab')->whereNull('resultado.id')->count()
            : null;

        return view('ambulatorio::agenda', [
            'turnos' => $agenda->orderBy('t.inicio')->orderBy('t.id')->simplePaginate(20)
                ->appends($request->only('busqueda', 'vista')),
            'profesionales' => $this->ambulatorio->profesionales(),
            'estados' => FlujoAmbulatorio::ESTADOS,
            'tipos' => FlujoAmbulatorio::TIPOS,
            'recepcion' => FlujoAmbulatorio::RECEPCION,
            'filtros' => $filtros, 'hoy' => $hoy, 'conteos' => $conteos, 'pendientes' => $pendientes, 'laboratorio' => $laboratorio,
        ]);
    }

    public function buscar(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'desde' => ['required', 'date_format:Y-m-d'],
            'hasta' => ['required', 'date_format:Y-m-d', 'after_or_equal:desde'],
            'tipo' => ['nullable', Rule::in(array_keys(FlujoAmbulatorio::TIPOS))],
            'estado' => ['nullable', Rule::in(array_keys(FlujoAmbulatorio::ESTADOS))],
            'id_profesional' => ['nullable', 'integer', 'min:1'],
            'especialidad' => ['nullable', 'string', 'max:100'],
            'seguro' => ['nullable', 'string', 'max:100'],
            'amb_documento' => ['nullable', 'string', 'max:30'],
            'amb_nombre' => ['nullable', 'string', 'max:80'],
            'amb_apellido' => ['nullable', 'string', 'max:80'],
        ]);

        if (Carbon::parse($datos['desde'])->diffInDays(Carbon::parse($datos['hasta'])) > 366) {
            throw ValidationException::withMessages(['hasta' => 'Usa un rango de hasta un año.']);
        }

        return to_route('ambulatorio.index', ['busqueda' => Crypt::encrypt([
            'usuario' => $request->user()->id, 'hasta_epoch' => now()->addHours(4)->timestamp, 'filtros' => $datos,
        ])]);
    }

    public function identificar(Request $request): JsonResponse
    {
        $datos = $request->validate($this->reglasDocumento($request));
        $persona = $this->ambulatorio->persona((int) $datos['tipo_documento'], strtoupper($datos['amb_documento']));

        return response()->json(['paciente' => $persona?->only('nombre', 'apellido')]);
    }

    public function agendar(Request $request): RedirectResponse
    {
        $datos = $request->validate($this->reglasDocumento($request) + [
            'amb_nombre' => ['nullable', 'string', 'max:120'],
            'amb_apellido' => ['nullable', 'string', 'max:100'],
            'amb_nacimiento' => ['nullable', 'date_format:Y-m-d', 'before_or_equal:today'],
            'id_profesional' => ['required', 'integer', 'min:1'],
            'inicio' => ['required', 'date_format:Y-m-d\TH:i'],
            'duracion' => ['required', 'integer', 'between:5,480'],
            'tipo' => ['required', Rule::in(array_keys(FlujoAmbulatorio::TIPOS))],
            'consultorio' => ['nullable', 'string', 'max:80'],
            'especialidad' => ['nullable', 'string', 'max:100'],
            'seguro' => ['nullable', 'string', 'max:100'],
        ]);
        $datos['amb_documento'] = strtoupper($datos['amb_documento']);
        $inicio = Carbon::parse($datos['inicio'], config('auditoria.zona_horaria'));
        $datos['inicio'] = $inicio->toDateTimeString();
        $datos['fin'] = $inicio->copy()->addMinutes((int) $datos['duracion'])->toDateTimeString();
        $this->ambulatorio->agendar($datos, $request->user());

        return to_route('ambulatorio.index')->with('estado_ok', 'Turno agendado para el '.$inicio->format('d/m/Y H:i').'.');
    }

    public function recepcion(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate(['estado' => ['required', Rule::in(['espera', 'cancelado', 'ausente'])]]);
        $this->ambulatorio->transicion($turno, $datos['estado'], $request->user(), false);

        return back()->with('estado_ok', 'Estado del turno actualizado.');
    }

    public function atencion(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate(['estado' => ['required', Rule::in(['atencion', 'atendido'])]]);
        $this->ambulatorio->transicion($turno, $datos['estado'], $request->user(), true);

        return to_route('ambulatorio.ficha', $turno)->with('estado_ok', 'Estado de la atención actualizado.');
    }

    public function ficha(Request $request, int $turno): View
    {
        $cita = $this->ambulatorio->agenda()->where('t.id', $turno)->first();
        abort_if($cita === null, 404);

        $tarjetas = FlujoAmbulatorio::TARJETAS;
        $panel = $request->string('panel', 'resumen')->toString();
        abort_unless(isset($tarjetas[$panel]) || in_array($panel, ['resumen', 'bitacora', 'proximos'], true), 404);
        $historia = $this->ambulatorio->historico($cita->id_paciente);
        $conteos = (clone $historia)->selectRaw('r.tipo, count(*) as total')->groupBy('r.tipo')->pluck('total', 'tipo');
        $alergias = (clone $historia)->where('r.tipo', 'alergias')->orderByDesc('r.id')->value('r.contenido');
        $registros = isset($tarjetas[$panel])
            ? (clone $historia)->whereIn('r.tipo', $tarjetas[$panel][2])
                ->join('users as autor', 'autor.id', '=', 'r.id_usuario')
                ->leftJoin('amb_registros as resultado', 'resultado.id_orden', '=', 'r.id')
                ->orderByDesc('r.id')->select('r.*', 'autor.name as autor', 'resultado.id as id_resultado')
                ->simplePaginate(15)->appends(['panel' => $panel])
                ->through(function (stdClass $registro): stdClass {
                    $registro->contenido = Crypt::decrypt($registro->contenido);

                    return $registro;
                })
            : null;

        $responsable = $this->ambulatorio->responsable($request->user(), $cita);
        $escritura = $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'escribir']);
        $tiposDisponibles = $escritura ? array_filter($tarjetas[$panel][2] ?? [],
            fn (string $tipo): bool => FlujoAmbulatorio::permiteRegistro($cita->estado, $tipo)) : [];
        $ordenes = collect();
        if (array_intersect($tiposDisponibles, array_keys(FlujoAmbulatorio::RESULTADOS)) !== []) {
            $ordenes = DB::table('amb_registros as orden')->where('orden.id_turno', $turno)
                ->whereIn('orden.tipo', FlujoAmbulatorio::RESULTADOS)
                ->leftJoin('amb_registros as resultado', 'resultado.id_orden', '=', 'orden.id')
                ->whereNull('resultado.id')->orderByDesc('orden.id')
                ->get(['orden.id', 'orden.tipo', 'orden.contenido'])
                ->each(function (stdClass $orden): void {
                    $orden->titulo = Crypt::decrypt($orden->contenido)['amb_titulo'];
                });
        }

        return view('ambulatorio::ficha', [
            'cita' => $cita, 'panel' => $panel, 'tarjetas' => $tarjetas, 'conteos' => $conteos, 'registros' => $registros,
            'estados' => FlujoAmbulatorio::ESTADOS, 'tipos' => FlujoAmbulatorio::TIPOS, 'nombresRegistro' => FlujoAmbulatorio::REGISTROS,
            'acciones' => $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'actualizar'])
                ? (FlujoAmbulatorio::ATENCION[$cita->estado] ?? []) : [],
            'alergias' => $alergias === null ? null : Crypt::decrypt($alergias),
            'tiposDisponibles' => $tiposDisponibles, 'ordenes' => $ordenes, 'relaciones' => FlujoAmbulatorio::RESULTADOS,
            'bitacora' => $panel === 'bitacora' ? DB::table('amb_transiciones as b')->where('b.id_turno', $turno)
                ->join('users as u', 'u.id', '=', 'b.id_usuario')
                ->orderBy('b.id')->get(['b.estado', 'b.created_at', 'u.name']) : collect(),
            'proximos' => $panel === 'proximos' ? $this->ambulatorio->agenda()->where('t.id_paciente', $cita->id_paciente)
                ->where('t.id', '!=', $turno)->where('t.inicio', '>=', now(config('auditoria.zona_horaria'))->toDateTimeString())
                ->whereIn('t.estado', ['agendado', 'espera'])->orderBy('t.inicio')->simplePaginate(15)->appends(['panel' => $panel]) : null,
        ]);
    }

    public function registrar(Request $request, int $turno): RedirectResponse|JsonResponse
    {
        $tipo = $request->input('tipo_registro');
        $consulta = $tipo === 'consulta';
        $vinculable = is_string($tipo) && isset(FlujoAmbulatorio::RESULTADOS[$tipo]);
        $validador = validator($request->all(), [
            'clave' => ['required', 'uuid'],
            'tipo_registro' => ['required', Rule::in(array_keys(FlujoAmbulatorio::REGISTROS))],
            'amb_motivo' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_examen' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:10000'],
            'amb_diagnostico' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_plan' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:10000'],
            'amb_titulo' => [Rule::excludeIf($consulta), 'required', 'string', 'max:180'],
            'amb_detalle' => [Rule::excludeIf($consulta), 'required', 'string', 'max:16000'],
            'id_orden' => [Rule::excludeIf(! $vinculable), Rule::requiredIf(in_array($tipo, ['resultado_lab', 'resultado_imagen'], true)), 'nullable', 'integer', 'min:1'],
        ]);
        $datos = $validador->validate();
        $this->ambulatorio->registrar($turno, $request->user(), $datos['tipo_registro'],
            $validador->safe()->except(['clave', 'tipo_registro', 'id_orden']), $datos['id_orden'] ?? null, $datos['clave']);

        foreach (FlujoAmbulatorio::TARJETAS as $panel => [, , $tipos]) {
            if (in_array($datos['tipo_registro'], $tipos, true)) {
                $destino = route('ambulatorio.ficha', ['turno' => $turno, 'panel' => $panel]).'#panel-clinico';
                $request->session()->flash('estado_ok', 'Registro clínico guardado.');

                return $request->expectsJson() ? response()->json(['destino' => $destino]) : redirect()->to($destino);
            }
        }

        return to_route('ambulatorio.ficha', $turno);
    }

    private function reglasDocumento(Request $request): array
    {
        return [
            'tipo_documento' => ['required', Rule::in([1, 3])],
            'amb_documento' => ['required', 'string', $request->input('tipo_documento') == 1 ? 'digits:10' : 'regex:/^[A-Za-z0-9-]{3,30}$/D'],
        ];
    }
}
