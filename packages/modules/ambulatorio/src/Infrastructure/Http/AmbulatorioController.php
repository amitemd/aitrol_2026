<?php

namespace Aitrol\Ambulatorio\Infrastructure\Http;

use Aitrol\Ambulatorio\Application\AtencionAmbulatoria;
use Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio;
use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Aitrol\Ambulatorio\Infrastructure\Persistence\CatalogosAgendaSql;
use Aitrol\Ambulatorio\Infrastructure\Persistence\ConsultasAmbulatorias;
use Aitrol\Ambulatorio\Infrastructure\Persistence\RecursosClinicosSql;
use App\Models\User;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\Encryption\DecryptException;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use Symfony\Component\HttpFoundation\Response;

final class AmbulatorioController
{
    public function __construct(
        private AtencionAmbulatoria $ambulatorio,
        private ConsultasAmbulatorias $consultas,
        private EmpresaActiva $empresa,
        private CatalogosAgendaSql $catalogos,
    ) {}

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
            abort_unless($busqueda['usuario'] === $request->user()->id && ($busqueda['empresa'] ?? null) === $this->empresa->id()
                && $busqueda['hasta_epoch'] >= now()->timestamp, 404);
            $filtros = $busqueda['filtros'];
        } elseif ($request->query('vista') === 'semana') {
            $filtros['hasta'] = Carbon::parse($hoy)->addDays(6)->toDateString();
        }

        $pendientes = Gate::allows('permiso', ['ambulatorio.ficha', 'leer']) ? $this->consultas->pendientesLaboratorio() : null;

        return view('ambulatorio::agenda', [
            'turnos' => $this->consultas->listado($filtros, $laboratorio)
                ->appends($request->only('busqueda', 'vista')),
            'profesionales' => $this->consultas->profesionales(),
            'catalogosAgenda' => $this->catalogos->opciones($this->empresa->id()),
            'estados' => FlujoAmbulatorio::ESTADOS,
            'tipos' => FlujoAmbulatorio::TIPOS,
            'recepcion' => FlujoAmbulatorio::RECEPCION,
            'filtros' => $filtros, 'hoy' => $hoy, 'conteos' => $this->consultas->conteos($hoy), 'pendientes' => $pendientes, 'laboratorio' => $laboratorio,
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
            'usuario' => $request->user()->id, 'empresa' => $this->empresa->id(), 'hasta_epoch' => now()->addHours(4)->timestamp, 'filtros' => $datos,
        ])]);
    }

    public function identificar(Request $request): JsonResponse
    {
        $datos = $request->validate($this->reglasDocumento($request));
        $persona = $this->consultas->persona((int) $datos['tipo_documento'], strtoupper($datos['amb_documento']));

        return response()->json(['paciente' => $persona === null ? null : [
            ...$persona->only('nombre', 'apellido', 'telefono', 'celular', 'email', 'direccion', 'ciudad',
                'urbanizacion', 'etapa', 'manzana', 'villa', 'referencia'),
            'fecha_nacimiento' => $persona->fecha_nacimiento?->toDateString(),
        ]])->header('Cache-Control', 'private, no-store');
    }

    public function opcionesCatalogos(): JsonResponse
    {
        return response()->json($this->catalogos->opciones($this->empresa->id()));
    }

    public function agendar(Request $request): RedirectResponse|JsonResponse
    {
        $datos = $request->validate($this->reglasDocumento($request) + [
            'clave_reserva' => ['nullable', 'uuid'],
            'editar_persona' => ['sometimes', 'boolean'],
            'amb_nombre' => [Rule::when($request->boolean('editar_persona'), 'filled', 'nullable'), 'string', 'max:255'],
            'amb_apellido' => ['nullable', 'string', 'max:100'],
            'amb_nacimiento' => ['nullable', 'date_format:Y-m-d', 'before_or_equal:today'],
            'amb_telefono' => ['nullable', 'string', 'max:100'],
            'amb_celular' => ['nullable', 'string', 'max:100'],
            'amb_email' => ['nullable', 'email', 'max:500'],
            'amb_direccion' => ['nullable', 'string', 'max:255'],
            'amb_urbanizacion' => ['nullable', 'string', 'max:100'],
            'amb_etapa' => ['nullable', 'string', 'max:100'],
            'amb_manzana' => ['nullable', 'string', 'max:100'],
            'amb_villa' => ['nullable', 'string', 'max:100'],
            'amb_referencia' => ['nullable', 'string', 'max:1000'],
            'tipo' => ['required', Rule::in(array_keys(FlujoAmbulatorio::TIPOS))],
            'especialidad' => ['nullable', 'string', 'max:100'],
            'seguro' => ['nullable', 'string', 'max:100'],
            'cortesia' => ['sometimes', 'boolean'],
        ] + $this->reglasHorario());
        $datos['amb_documento'] = strtoupper($datos['amb_documento']);
        $datos['tipo_documento'] = (int) $datos['tipo_documento'];
        $datos['cortesia'] = $request->boolean('cortesia');
        $datos = array_replace($datos, $this->horario($datos));
        foreach (['seguro', 'especialidad'] as $campo) {
            if (array_key_exists($campo, $datos)) {
                $datos[$campo] = $this->nombreCatalogo($campo, $datos[$campo]);
            }
        }
        unset($datos['duracion']);
        $this->ambulatorio->agendar($this->empresa->id(), (int) $request->user()->id, $datos);

        $request->session()->flash('estado_ok', 'Turno agendado para el '.Carbon::parse($datos['inicio'])->format('d/m/Y H:i').'.');

        return $request->expectsJson() ? response()->json(['destino' => route('ambulatorio.index')]) : to_route('ambulatorio.index');
    }

    public function reprogramar(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate(['revision' => ['required', 'integer', 'min:1']] + $this->reglasHorario());
        $this->ambulatorio->reprogramar($this->empresa->id(), (int) $request->user()->id, $turno, (int) $datos['revision'], $this->horario($datos));

        return back()->with('estado_ok', 'Turno reprogramado.');
    }

    public function recepcion(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate(['estado' => ['required', Rule::in(['confirmado', 'espera', 'cancelado', 'ausente'])]]);
        $this->ambulatorio->transicion($this->empresa->id(), $turno, $datos['estado'], (int) $request->user()->id, $request->user()->is_admin === true, false);

        return back()->with('estado_ok', 'Estado del turno actualizado.');
    }

    public function atencion(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate(['estado' => ['required', Rule::in(['atencion', 'atendido'])]]);
        $this->ambulatorio->transicion($this->empresa->id(), $turno, $datos['estado'], (int) $request->user()->id, $request->user()->is_admin === true, true);

        return to_route('ambulatorio.ficha', $turno)->with('estado_ok', 'Estado de la atención actualizado.');
    }

    public function ficha(Request $request, int $turno): View
    {
        $cita = $this->consultas->ficha($turno);
        abort_if($cita === null, 404);

        $tarjetas = FlujoAmbulatorio::TARJETAS;
        $panel = $request->string('panel', 'resumen')->toString();
        abort_unless(isset($tarjetas[$panel]) || in_array($panel, ['resumen', 'bitacora', 'proximos', 'historia'], true), 404);
        $tiposPanel = $tarjetas[$panel][2] ?? [];
        $registros = $tiposPanel !== [] || $panel === 'historia'
            ? $this->consultas->registros($cita->id_paciente, $tiposPanel)->appends(['panel' => $panel])
            : null;
        $responsable = $this->consultas->responsable($request->user(), $cita);
        $escritura = $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'escribir']);
        $tiposDisponibles = $escritura ? array_filter($tarjetas[$panel][2] ?? [],
            fn (string $tipo): bool => FlujoAmbulatorio::permiteRegistro($cita->estado, $tipo)) : [];
        $ordenes = array_intersect($tiposDisponibles, array_keys(FlujoAmbulatorio::RESULTADOS)) !== []
            ? $this->consultas->ordenesPendientes($turno)
            : collect();

        return view('ambulatorio::ficha', [
            'cita' => $cita, 'panel' => $panel, 'tarjetas' => $tarjetas, 'conteos' => $this->consultas->resumenHistoria($cita->id_paciente), 'registros' => $registros,
            'estados' => FlujoAmbulatorio::ESTADOS, 'tipos' => FlujoAmbulatorio::TIPOS, 'nombresRegistro' => FlujoAmbulatorio::REGISTROS,
            'acciones' => $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'actualizar'])
                ? (FlujoAmbulatorio::ATENCION[$cita->estado] ?? []) : [],
            'alergias' => $this->consultas->alergias($cita->id_paciente),
            'tiposDisponibles' => $tiposDisponibles, 'ordenes' => $ordenes, 'relaciones' => FlujoAmbulatorio::RESULTADOS,
            'catalogos' => CatalogoAmbulatorio::PARA_REGISTRO,
            'tiposConAdjunto' => FlujoAmbulatorio::ADJUNTOS,
            'subtiposProcedimiento' => FlujoAmbulatorio::SUBTIPOS_PROCEDIMIENTO,
            'tiposConProcedimiento' => FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO,
            'procedimientos' => array_intersect($tiposDisponibles, FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO) !== []
                ? $this->consultas->procedimientos($turno) : collect(),
            'bitacora' => $panel === 'bitacora' ? $this->consultas->bitacora($turno) : collect(),
            'proximos' => $panel === 'proximos' ? $this->consultas->proximos($cita->id_paciente, $turno)->appends(['panel' => $panel]) : null,        ]);
    }

    public function sugerencias(Request $request, string $tipo, RecursosClinicosSql $recursos): JsonResponse
    {
        abort_unless(in_array($tipo, CatalogoAmbulatorio::PARA_REGISTRO, true), 404);
        $datos = $request->validate(['q' => ['nullable', 'string', 'max:100']]);
        $consulta = $recursos->consulta($this->empresa->id(), (int) $request->user()->id, $tipo);
        if (filled($datos['q'] ?? null)) {
            $consulta->whereLike('nombre', '%'.$datos['q'].'%');
        }

        return response()->json($consulta->orderBy('nombre')->orderBy('id')->limit(20)->get(['nombre', 'detalle']));
    }

    public function registrar(Request $request, int $turno): RedirectResponse|JsonResponse
    {
        $tipo = $request->input('tipo_registro');
        $consulta = $tipo === 'consulta';
        $vinculable = is_string($tipo) && isset(FlujoAmbulatorio::RESULTADOS[$tipo]);
        $requiereProcedimiento = in_array($tipo, FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO, true);
        $validador = validator($request->all(), [
            'clave' => ['required', 'uuid'],
            'tipo_registro' => ['required', Rule::in(array_keys(FlujoAmbulatorio::REGISTROS))],
            'amb_motivo' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_examen' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:10000'],
            'amb_diagnostico' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_cie10' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:200', 'regex:/^[A-Za-z][0-9]{2}(?:\.?[A-Za-z0-9]{1,4})?(?: *, *[A-Za-z][0-9]{2}(?:\.?[A-Za-z0-9]{1,4})?)*$/D'],
            'amb_signos' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:1500'],
            'amb_plan' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:10000'],
            'amb_titulo' => [Rule::excludeIf($consulta), 'required', 'string', 'max:180'],
            'amb_detalle' => [Rule::excludeIf($consulta), 'required', 'string', 'max:16000'],
            'subtipo_procedimiento' => ['exclude_unless:tipo_registro,procedimiento', 'nullable', Rule::in(array_keys(FlujoAmbulatorio::SUBTIPOS_PROCEDIMIENTO))],
            'id_orden' => [Rule::excludeIf(! $vinculable), Rule::requiredIf($vinculable && $tipo !== 'procedimiento'), 'nullable', 'integer', 'min:1'],
            'id_procedimiento' => [$requiereProcedimiento ? 'required' : 'exclude', 'integer', 'min:1'],
            'archivo_clinico' => [Rule::prohibitedIf(! in_array($tipo, FlujoAmbulatorio::ADJUNTOS, true)),
                $tipo === 'imagen_clinica' ? 'required' : 'nullable', 'file',
                $tipo === 'imagen_clinica' ? 'mimetypes:image/jpeg,image/png' : 'mimetypes:application/pdf,image/jpeg,image/png', 'max:1536'],
        ]);
        $datos = $validador->validate();
        $archivo = $datos['archivo_clinico'] ?? null;
        $adjunto = $archivo === null ? null : ['mime' => $archivo->getMimeType(), 'bytes' => $archivo->get()];
        $this->ambulatorio->registrar($this->empresa->id(), $turno, (int) $request->user()->id, $request->user()->is_admin === true, $datos['tipo_registro'],
            $validador->safe()->except(['clave', 'tipo_registro', 'id_orden', 'archivo_clinico', 'id_procedimiento']),
            isset($datos['id_orden']) ? (int) $datos['id_orden'] : null, $datos['clave'], $adjunto,
            isset($datos['id_procedimiento']) ? (int) $datos['id_procedimiento'] : null);

        foreach (FlujoAmbulatorio::TARJETAS as $panel => [, , $tipos]) {
            if (in_array($datos['tipo_registro'], $tipos, true)) {
                $destino = route('ambulatorio.ficha', ['turno' => $turno, 'panel' => $panel]).'#panel-clinico';
                $request->session()->flash('estado_ok', 'Registro clínico guardado.');

                return $request->expectsJson() ? response()->json(['destino' => $destino]) : redirect()->to($destino);
            }
        }

        return to_route('ambulatorio.ficha', $turno);
    }

    public function adjunto(Request $request, int $turno, int $registro): Response
    {
        $archivo = $this->consultas->adjunto($turno, $registro);
        abort_if($archivo === null, 404);
        $extension = ['application/pdf' => 'pdf', 'image/jpeg' => 'jpg', 'image/png' => 'png'][$archivo->mime];
        $disposicion = $request->boolean('vista') && in_array($extension, ['jpg', 'png'], true) ? 'inline' : 'attachment';

        return response(base64_decode(Crypt::decryptString($archivo->contenido)), 200, [
            'Content-Type' => $archivo->mime,
            'Content-Disposition' => $disposicion.'; filename="adjunto-clinico.'.$extension.'"',
        ]);
    }

    private function reglasDocumento(Request $request): array
    {
        return [
            'tipo_documento' => ['required', Rule::in([1, 3])],
            'amb_documento' => ['required', 'string', $request->input('tipo_documento') == 1 ? 'digits:10' : 'regex:/^[A-Za-z0-9-]{3,30}$/D'],
        ];
    }

    private function reglasHorario(): array
    {
        return [
            'id_profesional' => ['required', 'integer', 'min:1'],
            'inicio' => ['required', 'date_format:Y-m-d\TH:i'],
            'duracion' => ['required', 'integer', 'between:5,480'],
            'consultorio' => ['nullable', 'string', 'max:80'],
        ];
    }

    private function horario(array $datos): array
    {
        $profesional = User::query()->where('id_empresa', $this->empresa->id())->where('activo', true)->find($datos['id_profesional']);
        if ($profesional === null || ! $this->consultas->esClinico($profesional)) {
            throw ValidationException::withMessages(['id_profesional' => 'Selecciona un profesional activo con permiso clínico.']);
        }
        $inicio = Carbon::parse($datos['inicio'], config('auditoria.zona_horaria'));

        return [
            'id_profesional' => (int) $profesional->id,
            'inicio' => $inicio->toDateTimeString(),
            'fin' => $inicio->copy()->addMinutes((int) $datos['duracion'])->toDateTimeString(),
            'consultorio' => $this->nombreCatalogo('consultorio', $datos['consultorio'] ?? null),
        ];
    }

    private function nombreCatalogo(string $campo, ?string $nombre): ?string
    {
        if ($nombre === null || $nombre === '') {
            return null;
        }

        return $this->catalogos->nombre($this->empresa->id(), $campo, $nombre)
            ?? throw ValidationException::withMessages([$campo => 'Selecciona una opción del catálogo de tu empresa.']);
    }
}
