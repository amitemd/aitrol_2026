<?php

namespace Aitrol\Hospitalizacion\Infrastructure\Http;

use Aitrol\Hospitalizacion\Application\AtenderEmergencia;
use Aitrol\Hospitalizacion\Domain\FlujoEmergencia as Flujo;
use Aitrol\Hospitalizacion\Domain\FlujoHospitalario;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\ConsultasHospitalarias;
use Aitrol\Hospitalizacion\Infrastructure\Persistence\EmergenciaSql;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Schema;
use Illuminate\Validation\Rule;

final class EmergenciaController
{
    public function __construct(
        private EmergenciaSql $consultas,
        private EmpresaActiva $empresa,
        private ConsultasHospitalarias $consultasHospitalarias,
    ) {}

    public function index(Request $request): View
    {
        if (! Schema::hasTable('hosp_emergencia_eventos')) {
            return view('hospitalizacion::emergencia-pendiente');
        }

        $filtros = $request->validate([
            'fase' => ['nullable', Rule::in([...array_keys(Flujo::FASES), 'salidas'])],
            'estancia' => ['nullable', 'integer', 'min:1'],
            'panel' => ['nullable', Rule::in(['triaje', 'valoracion', 'evolucion', 'observacion', 'historial'])],
            'evento' => ['nullable', Rule::in(array_keys(Flujo::EVENTOS))],
            'seccion' => ['nullable', Rule::in([...array_keys(FlujoHospitalario::AREAS), 'traslado', 'egreso', 'registros'])],
        ]);
        $empresa = $this->empresa->id();
        if (isset($filtros['seccion'])) {
            abort_unless(isset($filtros['estancia']), 404);

            return $this->seccion($empresa, (int) $filtros['estancia'], $filtros['seccion']);
        }
        if (isset($filtros['estancia'])) {
            return $this->paciente($empresa, (int) $filtros['estancia'], $filtros['panel'] ?? null, $request->user()->id, $request->boolean('nueva_toma'), $filtros['evento'] ?? null);
        }

        $fase = $filtros['fase'] ?? null;

        return view('hospitalizacion::emergencia-cola', [
            'fase' => $fase,
            'conteos' => $this->consultas->conteos($empresa),
            'pacientes' => $fase === 'salidas' ? $this->consultas->salidasRecientes($empresa) : $this->consultas->cola($empresa, $fase),
            'ahora' => now(),
        ]);
    }

    private function seccion(int $empresa, int $estancia, string $seccion): View
    {
        $paciente = $this->consultas->paciente($empresa, $estancia);
        $verFicha = Gate::allows('permiso', ['hospitalizacion.ficha', 'leer']);
        $activo = $paciente->unidad === 'emergencia' && $paciente->egreso_at === null;

        if (in_array($seccion, ['traslado', 'egreso'], true)) {
            abort_unless($activo && $verFicha, 403);
            if ($seccion === 'traslado') {
                Gate::authorize('permiso', ['hospitalizacion.recepcion', 'actualizar']);
            } else {
                Gate::authorize('permiso', [FlujoHospitalario::permiso('alta'), 'leer']);
                Gate::authorize('permiso', [FlujoHospitalario::permiso('alta'), 'actualizar']);
            }

            return view('hospitalizacion::emergencia-seccion', [
                'titulo' => $seccion === 'traslado' ? 'Hospitalizar o trasladar' : 'Alta o traslado externo',
                'descripcion' => $seccion === 'traslado' ? 'Selecciona la unidad y la cama de destino en la ficha hospitalaria.' : 'Registra el motivo y el destino del egreso en la ficha hospitalaria.',
                'ruta' => route('hospitalizacion.ficha', $estancia).'#'.$seccion,
                'accion' => $seccion === 'traslado' ? 'Abrir formulario de traslado' : 'Abrir formulario de egreso',
            ]);
        }

        $area = $seccion === 'registros' ? 'emergencia' : $seccion;
        Gate::authorize('permiso', [FlujoHospitalario::permiso($area), 'leer']);
        [$titulo, $descripcion, , , $campoRegistro] = FlujoHospitalario::AREAS[$area];
        $areas = $area === 'ordenes'
            ? array_keys(array_filter(FlujoHospitalario::AREAS, static fn (array $datos, string $servicio): bool => $datos[4] !== null
                && Gate::allows('permiso', [FlujoHospitalario::permiso($servicio), 'leer']), ARRAY_FILTER_USE_BOTH))
            : [$area];
        $parametros = $verFicha ? ['estancia' => $estancia] : [];
        $ruta = match ($seccion) {
            'registros' => route('hospitalizacion.emergencia.registros', $parametros),
            'cirugia' => route('hospitalizacion.cirugia.registros', $parametros),
            default => route('hospitalizacion.servicio', ['area' => $area] + $parametros),
        };

        return view('hospitalizacion::emergencia-seccion', [
            'titulo' => match ($seccion) {
                'registros' => 'Registros previos de Emergencia',
                'farmacia' => 'Medicamentos',
                default => $titulo,
            },
            'descripcion' => $seccion === 'registros' ? 'Consulta los registros previos del servicio de Emergencia.' : $descripcion,
            'ruta' => $ruta,
            'accion' => $verFicha ? 'Ver todos los registros' : 'Abrir servicio',
            'nueva' => $activo && $verFicha && $seccion !== 'registros' && $campoRegistro !== null
                && Gate::allows('permiso', [FlujoHospitalario::permiso($area), 'escribir']) ? $ruta.'#nueva-solicitud' : null,
            'registros' => $verFicha ? $this->consultasHospitalarias->bandeja($empresa, $areas, $estancia, null)->items() : null,
        ]);
    }

    public function registrar(Request $request, int $estancia, AtenderEmergencia $atencion): RedirectResponse|JsonResponse
    {
        abort_unless(Schema::hasTable('hosp_emergencia_eventos'), 503);
        $accion = $request->validate(['accion' => ['required', Rule::in(array_keys(Flujo::EVENTOS))]])['accion'];
        $automatico = $request->expectsJson() && $request->boolean('autoguardado') && in_array($accion, ['triaje', 'valoracion'], true);
        $campos = Flujo::CAMPOS[$accion] ?? [];
        $reglasCampos = [];
        foreach ($campos as $campo => [$etiqueta, $unidad]) {
            $reglasCampos['hosp_campos.'.$campo] = [
                $campo === 'plan' && $accion === 'observacion' ? 'required' : 'nullable',
                ...match ($campo) {
                    'toma' => ['date_format:Y-m-d\TH:i'],
                    'pa' => ['regex:/^\d{1,3}\s*\/\s*\d{1,3}$/D'],
                    'fc', 'fr', 'temp', 'spo2' => ['numeric'],
                    default => ['string', 'max:2000'],
                },
            ];
        }
        if ($accion === 'triaje') {
            foreach (Flujo::GLASGOW as $componente => [, , $opciones]) {
                $reglasCampos['hosp_glasgow.'.$componente] = ['nullable', Rule::in(array_keys($opciones))];
            }
            $reglasCampos += [
                'hosp_clasificacion.motivo' => ['nullable', Rule::in(array_keys(Flujo::MOTIVOS_TRIAJE))],
                'hosp_clasificacion.inicio' => ['nullable', 'string', 'max:120'],
                'hosp_clasificacion.dolor' => ['nullable', 'integer', 'between:0,10'],
                'hosp_clasificacion.hallazgo' => ['nullable', Rule::in(array_keys(Flujo::HALLAZGOS_TRIAJE))],
                'hosp_clasificacion.recursos' => ['nullable', Rule::in(array_keys(Flujo::RECURSOS_TRIAJE))],
                'hosp_clasificacion.justificacion' => ['nullable', 'string', 'max:500'],
            ];
        }

        $datos = $request->validate([
            'movimiento' => ['required', 'integer', 'min:1'],
            'anterior' => ['required', 'integer', 'min:0'],
            'clave' => ['required', 'uuid'],
            'nivel' => [$accion === 'triaje' ? 'required' : 'prohibited', 'integer', Rule::in(array_keys(Flujo::NIVELES))],
            'hosp_detalle' => [match ($accion) {
                'valoracion' => 'required_without_all:hosp_campos.antecedentes,hosp_campos.diagnostico,hosp_campos.plan',
                'evolucion' => 'required',
                default => 'nullable',
            }, 'nullable', 'string', 'max:6000'],
            'hosp_campos' => $campos === [] ? ['prohibited'] : ['sometimes', 'array:'.implode(',', array_keys($campos))],
            'hosp_glasgow' => $accion === 'triaje' ? ['sometimes', 'array:'.implode(',', array_keys(Flujo::GLASGOW))] : ['prohibited'],
            'hosp_clasificacion' => $accion === 'triaje' ? ['sometimes', 'array:motivo,inicio,dolor,hallazgo,recursos,justificacion'] : ['prohibited'],
            ...$reglasCampos,
        ]);
        $datos['movimiento'] = (int) $datos['movimiento'];
        $datos['anterior'] = (int) $datos['anterior'];
        $datos['nivel'] = isset($datos['nivel']) ? (int) $datos['nivel'] : null;
        $registro = $atencion->registrar($estancia, $request->user()->id, $datos + ['accion' => $accion], $automatico);
        if ($automatico) {
            return response()->json([
                'registro' => $registro['id'],
                'fase' => Flujo::FASES[$registro['fase']],
                'nivel' => $registro['nivel'],
                'prioridad' => $registro['nivel'] === null ? null : Flujo::NIVELES[$registro['nivel']],
                'acciones' => Flujo::acciones($registro['fase']),
            ]);
        }

        return to_route('hospitalizacion.emergencia.index', [
            'estancia' => $estancia, 'panel' => $accion === 'iniciar' ? 'valoracion' : 'historial',
        ])->with('estado_ok', 'Registro clínico guardado.');
    }

    private function paciente(int $empresa, int $estancia, ?string $panel, int $actor, bool $nuevaToma, ?string $evento): View
    {
        $paciente = $this->consultas->paciente($empresa, $estancia);
        $ultimo = $this->consultas->ultimoEvento($paciente->movimiento);
        $fase = $ultimo?->fase ?? 'sin_triaje';
        $activo = $paciente->unidad === 'emergencia' && $paciente->egreso_at === null;
        $acciones = $activo && Gate::allows('permiso', [FlujoHospitalario::permiso('emergencia'), 'escribir'])
            ? Flujo::acciones($fase) : [];
        $zona = config('auditoria.zona_horaria');
        $llegada = Carbon::parse($paciente->llegada)->timezone($zona)->startOfDay();
        $edad = $paciente->fecha_nacimiento === null ? null : Carbon::parse($paciente->fecha_nacimiento, $zona)->diff($llegada);
        $panel ??= match ($fase) {
            'sin_triaje' => 'triaje',
            'espera' => 'valoracion',
            default => 'historial',
        };
        $panel = in_array($panel, $acciones, true) ? $panel : 'historial';
        $edicion = ! $nuevaToma && in_array($panel, ['triaje', 'valoracion'], true)
            && $ultimo?->tipo === $panel && (int) $ultimo->id_usuario === $actor
            ? $this->consultas->envioRegistrado($paciente->movimiento, $actor, $ultimo->clave) : null;

        return view('hospitalizacion::emergencia-paciente', [
            'paciente' => $paciente, 'edad' => $edad?->invert === 0 ? $edad : null, 'fase' => $fase, 'nivel' => $ultimo?->nivel,
            'activo' => $activo, 'acciones' => $acciones, 'anterior' => $ultimo?->id ?? 0,
            'panel' => $panel, 'edicion' => $edicion,
            'historial' => $this->consultas->cronologia($paciente->movimiento, $evento),
            'eventoConsultado' => $evento,
        ]);
    }
}
