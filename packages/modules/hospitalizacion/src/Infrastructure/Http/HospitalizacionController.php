<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Http;

use Aitrol\Hospitalizacion\Application\AtencionHospitalaria;
use Aitrol\Hospitalizacion\Domain\FlujoHospitalario as Flujo;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\ConsultasHospitalarias;
use App\Models\Persona;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\Encryption\DecryptException;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Schema;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

final class HospitalizacionController
{
    public function __construct(
        private AtencionHospitalaria $atencion,
        private ConsultasHospitalarias $consultas,
        private EmpresaActiva $empresa,
    ) {}

    public function index(Request $request): View
    {
        $areas = $this->areasVisibles();
        $personalizable = count($areas) > 1 && Schema::hasTable('hosp_servicios_preferencias');
        if ($personalizable) {
            $orden = $this->consultas->ordenServicios($this->empresa->id(), $request->user()->id);
            $areas = array_replace(array_intersect_key(array_flip($orden), $areas), $areas);
        }

        return view('hospitalizacion::inicio', [
            'areas' => $areas, 'personalizable' => $personalizable,
            'camas' => Gate::allows('permiso', ['hospitalizacion.recepcion', 'leer']) ? $this->consultas->indicadores($this->empresa->id()) : null,
            'jornada' => now(config('auditoria.zona_horaria'))->locale('es')->isoFormat('dddd, D [de] MMMM [de] YYYY'),
        ]);
    }

    public function guardarOrdenServicios(Request $request): Response
    {
        abort_unless(Schema::hasTable('hosp_servicios_preferencias'), 503);
        $areas = array_keys($this->areasVisibles());
        abort_if(count($areas) < 2, 403);
        $datos = $request->validate([
            'orden' => ['required', 'array', 'list', 'size:'.count($areas)],
            'orden.*' => ['required', 'string', 'distinct:strict', Rule::in($areas)],
        ]);

        $this->consultas->guardarOrdenServicios($this->empresa->id(), $request->user()->id, $datos['orden']);

        return response()->noContent();
    }

    public function inicioAnterior(): RedirectResponse
    {
        return to_route('hospitalizacion.index', status: 301);
    }

    public function configurarCamas(): View
    {
        $catalogoInstalado = Schema::hasTable('hosp_habitaciones');

        return view('hospitalizacion::configurar-camas', [
            'catalogoInstalado' => $catalogoInstalado,
            'habitaciones' => $catalogoInstalado ? $this->consultas->habitaciones($this->empresa->id()) : collect(),
        ]);
    }

    public function crearHabitacion(Request $request): RedirectResponse
    {
        $this->exigirCatalogoHabitaciones();
        $datos = $request->validate([
            'unidad_habitacion' => ['required', Rule::in(array_keys(Flujo::UNIDADES))],
            'nombre_habitacion' => ['required', 'string', 'max:40'],
            'tipo_habitacion' => ['required', Rule::in(['sala', 'habitacion'])],
        ]);
        $this->atencion->crearHabitacion($datos['unidad_habitacion'], $datos['nombre_habitacion'], $datos['tipo_habitacion']);

        return redirect()->to(route('hospitalizacion.camas.configurar', ['unidad' => $datos['unidad_habitacion']]).'#nueva-cama')
            ->with('estado_ok', 'Sala o habitación registrada. Ya puedes agregarle camas.');
    }

    public function recepcion(Request $request): View
    {
        $filtros = $request->validate([
            'unidad' => ['nullable', Rule::in(array_keys(Flujo::UNIDADES))],
            'cama_estado' => ['nullable', Rule::in(['ocupada', ...array_keys(Flujo::CAMAS)])],
            'busqueda' => ['nullable', 'string', 'max:1800'],
            'censo' => ['nullable', Rule::in(['activos', 'egresados'])],
        ]);
        $empresa = $this->empresa->id();
        $admite = Gate::allows('permiso', ['hospitalizacion.recepcion', 'escribir']);
        $buscar = null;
        if (isset($filtros['busqueda'])) {
            try {
                $token = Crypt::decrypt($filtros['busqueda']);
            } catch (DecryptException) {
                abort(404);
            }
            abort_unless(($token['empresa'] ?? null) === $empresa && ($token['usuario'] ?? null) === $request->user()->id
                && ($token['vence'] ?? 0) >= now()->timestamp, 404);
            $buscar = $token['buscar'];
        }

        return view('hospitalizacion::recepcion', [
            'filtros' => $filtros,
            'indicadores' => $this->consultas->indicadores($empresa),
            'camas' => $this->consultas->camas($empresa, $filtros['unidad'] ?? null, $filtros['cama_estado'] ?? null),
            'estancias' => $this->consultas->censo($empresa, $filtros['unidad'] ?? null, ($filtros['censo'] ?? '') === 'egresados', $buscar),
            'disponibles' => $admite ? $this->consultas->camasDisponibles($empresa) : collect(),
            'responsables' => $admite ? $this->consultas->responsables($empresa) : collect(),
        ]);
    }

    public function buscarPaciente(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'hosp_buscar' => ['nullable', 'string', 'min:2', 'max:100'],
            'censo' => ['nullable', Rule::in(['activos', 'egresados'])],
        ]);
        $filtros = ['censo' => $datos['censo'] ?? 'activos'];
        if (isset($datos['hosp_buscar'])) {
            $filtros['busqueda'] = Crypt::encrypt([
                'empresa' => $this->empresa->id(), 'usuario' => $request->user()->id,
                'vence' => now()->addMinutes(30)->timestamp, 'buscar' => $datos['hosp_buscar'],
            ]);
        }

        return redirect()->to(route('hospitalizacion.recepcion', $filtros).'#censo');
    }

    public function identificar(Request $request): JsonResponse
    {
        $datos = $this->documento($request);
        $persona = Persona::query()->where('id_tipo_identificacion', $datos['tipo_documento'])
            ->where('identificacion', $datos['hosp_documento'])->first(['nombre', 'apellido', 'fecha_nacimiento']);

        return response()->json(['persona' => $persona === null ? null : [
            'nombre' => $persona->nombre,
            'apellido' => $persona->apellido,
            'nacimiento' => $persona->fecha_nacimiento?->toDateString(),
        ]]);
    }

    public function crearCama(Request $request): RedirectResponse
    {
        $datos = $request->validate([
            'unidad' => ['required', Rule::in(array_keys(Flujo::UNIDADES))],
            'habitacion' => ['required_without:id_habitacion', 'nullable', 'string', 'max:40'],
            'id_habitacion' => ['required_without:habitacion', 'nullable', 'integer', 'min:1'],
            'codigo' => ['required', 'string', 'max:30'],
        ]);
        if (isset($datos['id_habitacion'])) {
            $this->exigirCatalogoHabitaciones();
        }
        $this->atencion->crearCama($datos);

        if (isset($datos['id_habitacion'])) {
            return redirect()->to(route('hospitalizacion.camas.configurar', ['unidad' => $datos['unidad']]).'#nueva-cama')
                ->with('estado_ok', 'Cama registrada y disponible.');
        }

        return back()->with('estado_ok', 'Cama registrada y disponible.');
    }

    private function exigirCatalogoHabitaciones(): void
    {
        if (! Schema::hasTable('hosp_habitaciones')) {
            throw ValidationException::withMessages(['id_habitacion' => 'Aplica la migración de salas y habitaciones para habilitar el catálogo.']);
        }
    }

    public function estadoCama(Request $request, int $cama): RedirectResponse
    {
        $datos = $request->validate(['estado' => ['required', Rule::in(array_keys(Flujo::CAMAS))]]);
        $this->atencion->estadoCama($cama, $datos['estado']);

        return back()->with('estado_ok', 'Estado de la cama actualizado.');
    }

    public function admitir(Request $request): RedirectResponse
    {
        $datos = $this->documento($request) + $request->validate([
            'hosp_nombre' => ['nullable', 'string', 'max:100'],
            'hosp_apellido' => ['nullable', 'string', 'max:100'],
            'hosp_nacimiento' => ['nullable', 'date_format:Y-m-d', 'before_or_equal:today'],
            'unidad' => ['required', Rule::in(array_keys(Flujo::UNIDADES))],
            'id_cama' => ['required_unless:unidad,emergencia', 'nullable', 'integer', 'min:1'],
            'id_responsable' => ['nullable', 'integer', 'min:1'],
            'procedencia' => ['required', Rule::in(['emergencia', 'programado', 'referencia', 'ambulatorio'])],
            'hosp_sexo' => ['nullable', Rule::in(array_keys(Flujo::SEXOS))],
            'hosp_sangre' => ['nullable', Rule::in(Flujo::SANGRE)],
            'hosp_sangre_fuente' => ['required_with:hosp_sangre', 'nullable', 'string', 'max:200'],
            'hosp_motivo' => ['required', 'string', 'max:4000'],
        ]);
        $estancia = $this->atencion->admitir($request->user()->id, $datos);
        if ($datos['unidad'] === 'emergencia' && $request->boolean('desde_emergencia')
            && Gate::allows('permiso', [Flujo::permiso('emergencia'), 'leer'])) {
            return to_route('hospitalizacion.emergencia.index', ['estancia' => $estancia, 'panel' => 'triaje'])
                ->with('estado_ok', 'Ingreso registrado.');
        }

        return (Gate::allows('permiso', ['hospitalizacion.ficha', 'leer'])
            ? to_route('hospitalizacion.ficha', $estancia)
            : to_route('hospitalizacion.recepcion'))->with('estado_ok', 'Ingreso registrado.');
    }

    public function ficha(int $estancia): View
    {
        $empresa = $this->empresa->id();
        $ficha = $this->consultas->ficha($empresa, $estancia);
        $edad = $ficha->fecha_nacimiento === null ? null : Carbon::parse($ficha->fecha_nacimiento)
            ->diff(Carbon::parse($ficha->egreso_at ?? now(), config('auditoria.zona_horaria')));
        $areas = array_filter($this->areasVisibles(), static fn (string $area): bool => Flujo::AREAS[$area][4] !== null, ARRAY_FILTER_USE_KEY);

        return view('hospitalizacion::ficha', [
            'ficha' => $ficha,
            'edad' => $edad?->invert === 0 ? $edad : null,
            'movimientos' => $this->consultas->movimientos($estancia),
            'disponibles' => $ficha->egreso_at === null && Gate::allows('permiso', ['hospitalizacion.recepcion', 'actualizar']) ? $this->consultas->camasDisponibles($empresa) : collect(),
            'solicitudes' => $this->consultas->bandeja($empresa, array_keys($areas), $estancia, null),
        ]);
    }

    public function trasladar(Request $request, int $estancia): RedirectResponse
    {
        $datos = $request->validate(['id_cama' => ['required', 'integer', 'min:1']]);
        $this->atencion->trasladar($estancia, $datos['id_cama'], $request->user()->id);

        return to_route('hospitalizacion.ficha', $estancia)->with('estado_ok', 'Traslado registrado. La cama anterior queda en limpieza.');
    }

    public function egresar(Request $request, int $estancia): RedirectResponse
    {
        $datos = $request->validate([
            'egreso' => ['required', Rule::in(array_keys(Flujo::EGRESOS))],
            'hosp_resumen' => ['required', 'string', 'max:12000'],
        ]);
        $this->atencion->egresar($estancia, $request->user()->id, $datos['egreso'], $datos['hosp_resumen']);

        return to_route('hospitalizacion.ficha', $estancia)->with('estado_ok', 'Egreso registrado.');
    }

    public function servicio(Request $request, string $area): View
    {
        $config = $this->autorizarArea($area);
        $filtros = $request->validate([
            'estancia' => ['nullable', 'integer', 'min:1'],
            'modo' => ['nullable', Rule::in(['consulta', 'registro'])],
            'estado' => ['nullable', Rule::in(array_keys(Flujo::TAREAS))],
            'censo' => ['nullable', Rule::in(['activos', 'egresados'])],
        ]);
        $empresa = $this->empresa->id();
        $unidad = array_key_exists($area, Flujo::UNIDADES) ? $area : null;
        $restringido = in_array($area, Flujo::SERVICIOS_DE_UNIDAD, true);
        $areas = $area === 'ordenes' ? array_keys(array_filter($this->areasVisibles(), static fn (array $datos): bool => $datos[4] !== null)) : [$area];
        $estancia = isset($filtros['estancia']) ? $this->consultas->estanciaParaServicio(
            $empresa, $filtros['estancia'], $unidad, $areas,
            $area === 'alta' || Gate::allows('permiso', ['hospitalizacion.ficha', 'leer'])
                || ($config[4] !== null && ! $restringido && Gate::allows('permiso', [Flujo::permiso($area), 'escribir'])),
        ) : null;

        return view('hospitalizacion::servicio', [
            'area' => $area, 'config' => $config, 'filtros' => $filtros, 'estancia' => $estancia,
            'estancias' => $unidad !== null || $area === 'alta'
                ? $this->consultas->censo($empresa, $unidad, ($filtros['censo'] ?? '') === 'egresados') : null,
            'solicitudes' => $area === 'alta' ? null : $this->consultas->bandeja($empresa, $areas, $estancia?->id, $filtros['estado'] ?? null),
        ]);
    }

    public function solicitar(Request $request, string $area): RedirectResponse
    {
        $this->autorizarArea($area, 'escribir');
        $campos = Flujo::CAMPOS_SERVICIO[$area] ?? [];
        $reglas = [];
        foreach ($campos as $campo => [$etiqueta, $tipo]) {
            $reglas['hosp_campos.'.$campo] = ['nullable', ...($tipo === 'datetime-local' ? ['date_format:Y-m-d\TH:i'] : ['string', 'max:240'])];
        }
        $datos = $request->validate([
            'estancia' => ['required', 'integer', 'min:1'],
            'clave' => ['required', 'uuid'],
            'prioridad' => ['required', Rule::in(array_keys(Flujo::PRIORIDADES))],
            'hosp_titulo' => ['required', 'string', 'max:180'],
            'hosp_detalle' => ['required', 'string', 'max:6000'],
            'hosp_campos' => ['sometimes', 'array:'.implode(',', array_keys($campos))],
            ...$reglas,
        ]);
        $solicitud = $this->atencion->solicitar($datos['estancia'], $request->user()->id, $area, $datos);

        return to_route('hospitalizacion.solicitudes.show', [$area, $solicitud])->with('estado_ok', 'Registro guardado.');
    }

    public function solicitud(string $area, int $solicitud): View
    {
        $config = $this->autorizarArea($area);

        return view('hospitalizacion::solicitud', [
            'area' => $area, 'config' => $config, 'registro' => $this->consultas->detalleSolicitud($this->empresa->id(), $area, $solicitud),
        ]);
    }

    public function avanzar(Request $request, string $area, int $solicitud): RedirectResponse
    {
        $this->autorizarArea($area, 'actualizar');
        $datos = $request->validate([
            'estado' => ['required', Rule::in(['en_atencion', 'completada', 'cancelada'])],
            'hosp_resultado' => ['required_if:estado,completada,cancelada', 'nullable', 'string', 'max:12000'],
        ]);
        $this->atencion->avanzar($solicitud, $area, $datos['estado'], $request->user()->id, $datos['hosp_resultado'] ?? null);

        return to_route('hospitalizacion.solicitudes.show', [$area, $solicitud])->with('estado_ok', 'Estado actualizado.');
    }

    /** @return array{tipo_documento: int, hosp_documento: string} */
    private function documento(Request $request): array
    {
        $datos = $request->validate([
            'tipo_documento' => ['required', Rule::in(array_keys(Flujo::DOCUMENTOS))],
            'hosp_documento' => ['required', 'string', $request->input('tipo_documento') == 1 ? 'digits:10' : 'regex:/^[A-Za-z0-9-]{3,30}$/D'],
        ]);
        $datos['hosp_documento'] = mb_strtoupper($datos['hosp_documento']);

        return $datos;
    }

    private function areasVisibles(): array
    {
        return array_filter(Flujo::AREAS, static fn (string $area): bool => Gate::allows('permiso', [Flujo::permiso($area), 'leer']), ARRAY_FILTER_USE_KEY);
    }

    private function autorizarArea(string $area, ?string $accion = null): array
    {
        $config = Flujo::AREAS[$area] ?? abort(404);
        Gate::authorize('permiso', [Flujo::permiso($area), 'leer']);
        if ($accion !== null) {
            abort_if($config[4] === null, 404);
            Gate::authorize('permiso', [Flujo::permiso($area), $accion]);
        }

        return $config;
    }
}
