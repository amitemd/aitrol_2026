<?php

namespace Aitrol\Clientes\Infrastructure\Http;

use Aitrol\Comercial\Application\DocumentosComerciales;
use Aitrol\Inventarios\Domain\CantidadInventario;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;
use stdClass;

final readonly class CrmController
{
    private const ETAPAS = [
        'prospecto' => ['Prospecto', 10], 'calificada' => ['Calificada', 30], 'propuesta' => ['Propuesta', 60],
        'negociacion' => ['Negociación', 80], 'ganada' => ['Ganada', 100], 'perdida' => ['Perdida', 0],
    ];

    private const TIPOS = ['llamada' => 'Llamada', 'reunion' => 'Reunión', 'correo' => 'Correo', 'tarea' => 'Tarea'];

    private const ORIGENES = ['referido' => 'Referido', 'web' => 'Web', 'cliente' => 'Cliente existente', 'campana' => 'Campaña', 'otro' => 'Otro'];

    public function __construct(private EmpresaActiva $empresa, private ContextoOperativo $contexto) {}

    private function tabla(string $tabla): Builder
    {
        return DB::table($tabla)->where($tabla.'.id_empresa', $this->empresa->id())->where($tabla.'.id_sucursal', $this->contexto->sucursal()->id);
    }

    private function consulta(): Builder
    {
        return $this->tabla('crm_oportunidades')
            ->leftJoin('erp_clientes as cliente', fn ($q) => $q->on('cliente.id', '=', 'crm_oportunidades.id_cliente')->on('cliente.id_empresa', '=', 'crm_oportunidades.id_empresa'))
            ->leftJoin('personas as persona', 'persona.id', '=', 'cliente.id_persona')
            ->join('users as responsable', fn ($q) => $q->on('responsable.id', '=', 'crm_oportunidades.id_responsable')->on('responsable.id_empresa', '=', 'crm_oportunidades.id_empresa'))
            ->select('crm_oportunidades.*', 'persona.nombre as cliente', 'responsable.name as responsable');
    }

    private function registro(int $id, bool $bloquear = false): stdClass
    {
        $consulta = $this->tabla('crm_oportunidades')->where('id', $id);
        if ($bloquear) {
            $consulta->lockForUpdate();
        }

        return $consulta->first() ?? abort(404);
    }

    private function hoy(): string
    {
        return now('America/Guayaquil')->toDateString();
    }

    private function cerrada(string $etapa): bool
    {
        return in_array($etapa, ['ganada', 'perdida'], true);
    }

    private function clientesActivos(): Builder
    {
        return DB::table('erp_clientes')->where('id_empresa', $this->empresa->id())->where('activo', true)->whereNull('deleted_at');
    }

    private function responsables(): Builder
    {
        return DB::table('users')->where('id_empresa', $this->empresa->id())->where('activo', true);
    }

    private function datos(Request $request): array
    {
        $datos = $request->validate([
            'titulo' => 'required|string|max:120', 'prospecto' => 'nullable|required_without:id_cliente|string|max:160',
            'id_cliente' => 'nullable|integer|min:1', 'id_responsable' => 'nullable|integer|min:1',
            'contacto' => 'nullable|string|max:120', 'correo' => 'nullable|email|max:150', 'telefono' => 'nullable|string|max:40',
            'origen' => ['nullable', Rule::in(array_keys(self::ORIGENES))], 'importe' => ['required', 'regex:/^\d{1,7}(\.\d{1,2})?$/D'],
            'fecha_prevista' => 'nullable|date_format:Y-m-d', 'notas' => 'nullable|string|max:500',
        ]);
        $datos['id_cliente'] ??= null;
        $datos['id_responsable'] ??= (int) auth()->id();
        if ($datos['id_cliente'] && ! $this->clientesActivos()->where('id', $datos['id_cliente'])->exists()) {
            throw ValidationException::withMessages(['id_cliente' => 'Selecciona un cliente activo de tu empresa.']);
        }
        if (! $this->responsables()->where('id', $datos['id_responsable'])->exists()) {
            throw ValidationException::withMessages(['id_responsable' => 'Selecciona un responsable activo de tu empresa.']);
        }
        $datos['importe'] = CantidadInventario::unidades($datos['importe'], 2);
        $datos['origen'] ??= 'otro';

        return $datos + array_fill_keys(['prospecto', 'contacto', 'correo', 'telefono', 'fecha_prevista', 'notas'], null);
    }

    private function actividad(int $oportunidad, array $datos): void
    {
        DB::table('crm_actividades')->insert($datos + [
            'id_empresa' => $this->empresa->id(), 'id_sucursal' => $this->contexto->sucursal()->id,
            'id_oportunidad' => $oportunidad, 'creado_por' => auth()->id(), 'created_at' => now(), 'updated_at' => now(),
        ]);
    }

    private function historial(int $oportunidad, string $descripcion, string $resultado): void
    {
        $this->actividad($oportunidad, ['tipo' => 'etapa', 'fecha' => $this->hoy(), 'descripcion' => $descripcion,
            'resultado' => $resultado, 'completada_at' => now(), 'completada_por' => auth()->id()]);
    }

    private function responder(Request $request, int $id, bool $creado = false): JsonResponse|RedirectResponse
    {
        return $request->wantsJson() ? response()->json(['data' => ['id' => $id]], $creado ? 201 : 200) : to_route('clientes.crm.show', $id);
    }

    public function index(Request $request): View|JsonResponse
    {
        $filtros = $request->validate(['q' => 'nullable|string|max:120', 'etapa' => ['nullable', Rule::in(array_keys(self::ETAPAS))], 'page' => 'nullable|integer|min:1|max:100000']);
        $q = trim($filtros['q'] ?? '');
        $etapa = $filtros['etapa'] ?? '';
        $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower($q)).'%';
        $oportunidades = $this->consulta()->selectSub($this->tabla('crm_actividades')->whereColumn('id_oportunidad', 'crm_oportunidades.id')->whereNull('completada_at')->selectRaw('min(fecha)'), 'proxima')
            ->when($etapa, fn (Builder $consulta) => $consulta->where('crm_oportunidades.etapa', $etapa))
            ->whereRaw("(lower(crm_oportunidades.titulo) like ? escape '!' or lower(coalesce(persona.nombre,crm_oportunidades.prospecto,'')) like ? escape '!')", [$patron, $patron])
            ->orderByDesc('crm_oportunidades.id')->paginate(25)->withQueryString();
        $grupos = $this->tabla('crm_oportunidades')->select('etapa')->selectRaw('count(*) as cantidad, sum(importe) as importe, sum(importe * probabilidad) as ponderado')->groupBy('etapa')->get()->keyBy('etapa');
        $resumen = collect(self::ETAPAS)->map(fn (array $dato, string $clave): array => [
            'etapa' => $clave, 'cantidad' => (int) ($grupos[$clave]->cantidad ?? 0), 'importe' => (int) ($grupos[$clave]->importe ?? 0),
            'ponderado' => intdiv((int) ($grupos[$clave]->ponderado ?? 0) + 50, 100),
        ])->values();
        $hoy = $this->hoy();
        $vencidas = $this->tabla('crm_actividades')->join('crm_oportunidades as o', fn ($join) => $join->on('o.id_empresa', '=', 'crm_actividades.id_empresa')->on('o.id_sucursal', '=', 'crm_actividades.id_sucursal')->on('o.id', '=', 'crm_actividades.id_oportunidad'))
            ->whereNull('crm_actividades.completada_at')->where('crm_actividades.fecha', '<', $hoy)->whereNotIn('o.etapa', ['ganada', 'perdida'])->count();
        if ($request->wantsJson()) {
            return response()->json(['data' => $oportunidades->getCollection()->map(fn (stdClass $o): array => [
                'id' => $o->id, 'titulo' => $o->titulo, 'titular' => $o->cliente ?? $o->prospecto, 'responsable' => $o->responsable,
                'etapa' => $o->etapa, 'importe' => (int) $o->importe, 'probabilidad' => (int) $o->probabilidad, 'fecha' => $o->fecha_prevista, 'proxima' => $o->proxima,
            ]), 'resumen' => $resumen, 'actividades_vencidas' => $vencidas, 'total' => $oportunidades->total(), 'page' => $oportunidades->currentPage()]);
        }

        return view('clientes::crm-index', compact('oportunidades', 'resumen', 'vencidas', 'q', 'etapa', 'hoy') + ['etapas' => self::ETAPAS]);
    }

    public function create(): View
    {
        return view('clientes::crm-detalle', ['oportunidad' => null, 'responsables' => $this->responsables()->orderBy('name')->get(['id', 'name']), 'origenes' => self::ORIGENES]);
    }

    public function agenda(Request $request): View|JsonResponse
    {
        $estados = ['pendientes' => 'Pendientes', 'vencidas' => 'Vencidas', 'completadas' => 'Completadas', 'todas' => 'Todas'];
        $filtros = $request->validate(['estado' => ['nullable', Rule::in(array_keys($estados))], 'page' => 'nullable|integer|min:1|max:100000']);
        $estado = $filtros['estado'] ?? 'pendientes';
        $hoy = $this->hoy();
        $consulta = $this->tabla('crm_actividades')
            ->join('crm_oportunidades as o', fn ($q) => $q->on('o.id_empresa', '=', 'crm_actividades.id_empresa')->on('o.id_sucursal', '=', 'crm_actividades.id_sucursal')->on('o.id', '=', 'crm_actividades.id_oportunidad'))
            ->leftJoin('erp_clientes as c', fn ($q) => $q->on('c.id_empresa', '=', 'o.id_empresa')->on('c.id', '=', 'o.id_cliente'))
            ->leftJoin('personas as p', 'p.id', '=', 'c.id_persona')
            ->join('users as u', fn ($q) => $q->on('u.id_empresa', '=', 'o.id_empresa')->on('u.id', '=', 'o.id_responsable'))
            ->where('crm_actividades.tipo', '<>', 'etapa');
        if (in_array($estado, ['pendientes', 'vencidas'], true)) {
            $consulta->whereNull('crm_actividades.completada_at')->whereNotIn('o.etapa', ['ganada', 'perdida']);
        }
        if ($estado === 'vencidas') {
            $consulta->where('crm_actividades.fecha', '<', $hoy);
        } elseif ($estado === 'completadas') {
            $consulta->whereNotNull('crm_actividades.completada_at');
        }
        $actividades = $consulta->select('crm_actividades.id', 'crm_actividades.id_oportunidad', 'crm_actividades.tipo', 'crm_actividades.fecha',
            'crm_actividades.descripcion', 'crm_actividades.completada_at', 'o.titulo', 'o.etapa', 'u.name as responsable')
            ->selectRaw("coalesce(p.nombre,o.prospecto,'') as titular")
            ->orderByRaw('case when crm_actividades.completada_at is null then 0 else 1 end')->orderBy('crm_actividades.fecha')->orderBy('crm_actividades.id')->paginate(25)->withQueryString();
        if ($request->wantsJson()) {
            return response()->json(['data' => $actividades->getCollection()->map(fn (stdClass $a): array => [
                'id' => $a->id, 'id_oportunidad' => $a->id_oportunidad, 'titulo' => $a->titulo, 'titular' => $a->titular, 'responsable' => $a->responsable,
                'tipo' => $a->tipo, 'fecha' => $a->fecha, 'descripcion' => $a->descripcion, 'completada' => $a->completada_at !== null,
                'vencida' => $a->completada_at === null && $a->fecha < $hoy && ! $this->cerrada($a->etapa),
            ]), 'total' => $actividades->total(), 'page' => $actividades->currentPage()]);
        }

        return view('clientes::crm-agenda', compact('actividades', 'estado', 'estados', 'hoy') + ['tipos' => self::TIPOS]);
    }

    public function store(Request $request): JsonResponse|RedirectResponse
    {
        $id = $this->empresa->transaccion(function () use ($request): int {
            $datos = $this->datos($request);
            $id = DB::table('crm_oportunidades')->insertGetId($datos + ['id_empresa' => $this->empresa->id(), 'id_sucursal' => $this->contexto->sucursal()->id,
                'creado_por' => auth()->id(), 'created_at' => now(), 'updated_at' => now()]);
            $this->historial($id, 'Oportunidad registrada', 'Prospecto');

            return $id;
        });

        return $this->responder($request, $id, true);
    }

    public function show(Request $request, int $oportunidad): View|JsonResponse
    {
        $oportunidad = $this->consulta()->where('crm_oportunidades.id', $oportunidad)->first() ?? abort(404);
        $actividades = $this->tabla('crm_actividades')->where('id_oportunidad', $oportunidad->id)->orderByRaw('case when completada_at is null then 0 else 1 end')->orderBy('fecha')->orderByDesc('id')->get();
        $cotizaciones = Gate::allows('permiso', ['ventas.cotizaciones.index', 'leer'])
            ? $this->tabla('crm_cotizaciones')->where('id_oportunidad', $oportunidad->id)
                ->join('com_documentos as d', fn ($q) => $q->on('d.id_empresa', '=', 'crm_cotizaciones.id_empresa')->on('d.id_sucursal', '=', 'crm_cotizaciones.id_sucursal')->on('d.id', '=', 'crm_cotizaciones.id_documento'))
                ->where('d.modulo', 'ventas')->where('d.tipo', 'cotizaciones')->orderByDesc('revision')
                ->get(['d.id', 'd.numero', 'd.fecha', 'd.total', 'd.anulado_at', 'crm_cotizaciones.valida_hasta', 'crm_cotizaciones.revision'])
            : collect();
        if ($request->wantsJson()) {
            return response()->json(['data' => array_intersect_key((array) $oportunidad, array_flip(['id', 'titulo', 'id_cliente', 'prospecto', 'id_responsable', 'contacto', 'correo', 'telefono', 'origen', 'importe', 'etapa', 'fecha_prevista', 'notas', 'cliente', 'motivo_cierre'])),
                'actividades' => $actividades->map(fn (stdClass $a): array => ['id' => $a->id, 'tipo' => $a->tipo, 'fecha' => $a->fecha, 'descripcion' => $a->descripcion, 'resultado' => $a->resultado, 'completada' => $a->completada_at !== null]),
                'cotizaciones' => $cotizaciones->map(fn (stdClass $c): array => ['id' => $c->id, 'numero' => $c->numero, 'fecha' => $c->fecha, 'total' => (int) $c->total, 'valida_hasta' => $c->valida_hasta, 'revision' => (int) $c->revision, 'anulada' => $c->anulado_at !== null])]);
        }

        return view('clientes::crm-detalle', compact('oportunidad', 'actividades', 'cotizaciones') + ['responsables' => $this->responsables()->orderBy('name')->get(['id', 'name']), 'etapas' => self::ETAPAS, 'origenes' => self::ORIGENES, 'tipos' => self::TIPOS, 'hoy' => $this->hoy()]);
    }

    public function update(Request $request, int $oportunidad): JsonResponse|RedirectResponse
    {
        $this->empresa->transaccion(function () use ($request, $oportunidad): void {
            $actual = $this->registro($oportunidad, true);
            abort_if($this->cerrada($actual->etapa), 409, 'La oportunidad ya está cerrada.');
            $datos = $this->datos($request);
            if ((int) $datos['id_cliente'] !== (int) $actual->id_cliente && $this->tabla('crm_cotizaciones')->where('id_oportunidad', $oportunidad)->exists()) {
                throw ValidationException::withMessages(['id_cliente' => 'Conserva el cliente de la oportunidad que ya tiene cotizaciones.']);
            }
            $this->tabla('crm_oportunidades')->where('id', $oportunidad)->update($datos + ['actualizado_por' => auth()->id(), 'updated_at' => now()]);
        });

        return $this->responder($request, $oportunidad);
    }

    private function clienteParaCotizar(stdClass $oportunidad): int
    {
        abort_if($this->cerrada($oportunidad->etapa), 409, 'La oportunidad ya está cerrada.');
        if (! $oportunidad->id_cliente || ! $this->clientesActivos()->where('id', $oportunidad->id_cliente)->exists()) {
            throw ValidationException::withMessages(['id_cliente' => 'Vincula un cliente activo antes de crear la cotización.']);
        }

        return (int) $oportunidad->id_cliente;
    }

    public function nuevaCotizacion(int $oportunidad): View
    {
        $oportunidad = $this->consulta()->where('crm_oportunidades.id', $oportunidad)->first() ?? abort(404);
        $this->clienteParaCotizar($oportunidad);
        $periodo = $this->contexto->periodo() ?? (int) substr($this->hoy(), 0, 4);
        $fecha = (int) substr($this->hoy(), 0, 4) === $periodo ? $this->hoy() : $periodo.'-01-01';
        $productos = DB::table('inv_productos')->where('id_empresa', $this->empresa->id())->where('activo', true)
            ->whereIn('id', collect(old('lineas', []))->pluck('id_producto')->filter())->get(['id', 'codigo', 'nombre'])->keyBy('id');

        return view('clientes::crm-cotizacion', compact('oportunidad', 'periodo', 'fecha', 'productos') + ['clave' => bin2hex(random_bytes(16)), 'vigencia' => Carbon::parse($fecha)->addDays(15)->toDateString()]);
    }

    public function guardarCotizacion(Request $request, int $oportunidad, DocumentosComerciales $documentos): JsonResponse|RedirectResponse
    {
        $datos = $request->validate([
            'clave_operacion' => ['required', 'regex:/\A[0-9a-f]{32}\z/'], 'fecha' => 'required|date_format:Y-m-d',
            'valida_hasta' => 'required|date_format:Y-m-d|after_or_equal:fecha', 'observacion' => 'nullable|string|max:500',
            'lineas' => 'required|list|min:1|max:100', 'lineas.*' => 'required|array:id_producto,descripcion,cantidad,precio,tasa',
            'lineas.*.id_producto' => 'nullable|integer|min:1', 'lineas.*.descripcion' => 'nullable|required_without:lineas.*.id_producto|string|max:255',
            'lineas.*.cantidad' => 'required|numeric|decimal:0,3|min:0.001|max:1000000',
            'lineas.*.precio' => 'required|numeric|decimal:0,4|min:0.0001|max:100000', 'lineas.*.tasa' => 'nullable|numeric|decimal:0,2|min:0|max:100',
        ]);
        [$id, $creado] = $this->empresa->transaccion(function () use ($oportunidad, $datos, $documentos): array {
            $actual = $this->registro($oportunidad, true);
            $reintento = DB::table('crm_cotizaciones')->where('id_empresa', $this->empresa->id())->where('clave_operacion', $datos['clave_operacion'])->first();
            if ($reintento) {
                abort_unless((int) $reintento->id_oportunidad === $oportunidad && (int) $reintento->id_sucursal === (int) $actual->id_sucursal, 409, 'La referencia de operación ya está en uso.');

                return [(int) $reintento->id_documento, false];
            }
            $cliente = $this->clienteParaCotizar($actual);
            $revision = (int) $this->tabla('crm_cotizaciones')->where('id_oportunidad', $oportunidad)->max('revision') + 1;
            $numero = sprintf('CRM-%d-%03d', $oportunidad, $revision);
            $documento = $documentos->registrar('ventas', 'cotizaciones', $datos + ['numero' => $numero, 'id_tercero' => $cliente]);
            DB::table('crm_cotizaciones')->insert(['id_documento' => $documento->id, 'id_empresa' => $actual->id_empresa, 'id_sucursal' => $actual->id_sucursal,
                'id_oportunidad' => $oportunidad, 'clave_operacion' => $datos['clave_operacion'], 'valida_hasta' => $datos['valida_hasta'], 'revision' => $revision]);
            if (in_array($actual->etapa, ['prospecto', 'calificada'], true)) {
                $this->tabla('crm_oportunidades')->where('id', $oportunidad)->update(['etapa' => 'propuesta', 'probabilidad' => 60, 'actualizado_por' => auth()->id(), 'updated_at' => now()]);
                $this->historial($oportunidad, self::ETAPAS[$actual->etapa][0].' → Propuesta', 'Cotización registrada');
            }
            $this->historial($oportunidad, 'Cotización '.$numero.' registrada', 'USD '.CantidadInventario::decimal((int) $documento->total, 2));

            return [(int) $documento->id, true];
        });

        return $request->wantsJson() ? response()->json(['data' => ['id' => $id, 'id_oportunidad' => $oportunidad]], $creado ? 201 : 200) : to_route('clientes.crm.show', $oportunidad)->with('status', 'Cotización vinculada a la oportunidad.');
    }

    public function etapa(Request $request, int $oportunidad): JsonResponse|RedirectResponse
    {
        $v = $request->validate(['etapa' => ['required', Rule::in(array_keys(self::ETAPAS))], 'etapa_anterior' => ['required', Rule::in(array_keys(self::ETAPAS))], 'motivo' => 'nullable|required_if:etapa,perdida|string|max:250']);
        $this->empresa->transaccion(function () use ($oportunidad, $v): void {
            $actual = $this->registro($oportunidad, true);
            abort_if($this->cerrada($actual->etapa) || $actual->etapa !== $v['etapa_anterior'] || $actual->etapa === $v['etapa'], 409, 'La etapa cambió o la oportunidad ya está cerrada. Actualiza la página.');
            if ($v['etapa'] === 'ganada' && ! $this->clientesActivos()->where('id', $actual->id_cliente)->exists()) {
                throw ValidationException::withMessages(['id_cliente' => 'Vincula un cliente activo antes de cerrar como ganada.']);
            }
            $cerrada = $this->cerrada($v['etapa']);
            $this->tabla('crm_oportunidades')->where('id', $oportunidad)->update(['etapa' => $v['etapa'], 'probabilidad' => self::ETAPAS[$v['etapa']][1],
                'cerrada_at' => $cerrada ? now() : null, 'motivo_cierre' => $cerrada ? ($v['motivo'] ?? null) : null, 'actualizado_por' => auth()->id(), 'updated_at' => now()]);
            $this->historial($oportunidad, self::ETAPAS[$actual->etapa][0].' → '.self::ETAPAS[$v['etapa']][0], $v['motivo'] ?? 'Etapa actualizada');
        });

        return $this->responder($request, $oportunidad);
    }

    public function agendar(Request $request, int $oportunidad): JsonResponse|RedirectResponse
    {
        $v = $request->validate(['tipo' => ['required', Rule::in(array_keys(self::TIPOS))], 'fecha' => 'required|date_format:Y-m-d', 'descripcion' => 'required|string|max:250']);
        $this->empresa->transaccion(function () use ($oportunidad, $v): void {
            abort_if($this->cerrada($this->registro($oportunidad, true)->etapa), 409, 'La oportunidad ya está cerrada.');
            $this->actividad($oportunidad, $v);
        });

        return $this->responder($request, $oportunidad, true);
    }

    public function completar(Request $request, int $oportunidad, int $actividad): JsonResponse|RedirectResponse
    {
        $v = $request->validate(['resultado' => 'required|string|max:500']);
        $this->empresa->transaccion(function () use ($oportunidad, $actividad, $v): void {
            $this->registro($oportunidad, true);
            $consulta = $this->tabla('crm_actividades')->where('id_oportunidad', $oportunidad)->where('id', $actividad);
            $fila = (clone $consulta)->lockForUpdate()->first() ?? abort(404);
            abort_if($fila->completada_at !== null, 409, 'La actividad ya se completó.');
            $consulta->update($v + ['completada_at' => now(), 'completada_por' => auth()->id(), 'updated_at' => now()]);
        });

        return $this->responder($request, $oportunidad);
    }

    public function clientes(Request $request): JsonResponse
    {
        $q = $request->validate(['q' => 'nullable|string|max:120'])['q'] ?? '';
        $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower(trim($q))).'%';
        $clientes = $this->clientesActivos()->join('personas as p', 'p.id', '=', 'erp_clientes.id_persona')
            ->whereRaw("(lower(p.nombre) like ? escape '!' or lower(coalesce(p.identificacion,'')) like ? escape '!')", [$patron, $patron])
            ->orderBy('p.nombre')->orderBy('erp_clientes.id')->limit(25)->get(['erp_clientes.id', 'p.nombre', 'p.identificacion']);

        return response()->json(['results' => $clientes->map(fn (stdClass $c): array => ['id' => $c->id, 'text' => $c->nombre.($c->identificacion ? ' · '.$c->identificacion : '')]), 'pagination' => ['more' => false]]);
    }
}
