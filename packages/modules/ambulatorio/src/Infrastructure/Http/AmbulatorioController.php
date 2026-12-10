<?php

namespace Aitrol\Ambulatorio\Infrastructure\Http;

use Aitrol\Ambulatorio\Application\AtencionAmbulatoria;
use Aitrol\Ambulatorio\Domain\AntecedentesClinicos;
use Aitrol\Ambulatorio\Domain\CatalogoAmbulatorio;
use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Aitrol\Ambulatorio\Infrastructure\Persistence\CatalogosAgendaSql;
use Aitrol\Ambulatorio\Infrastructure\Persistence\ConsultasAmbulatorias;
use Aitrol\Ambulatorio\Infrastructure\Persistence\RecursosClinicosSql;
use App\Models\Persona;
use App\Models\User;
use App\Services\EmpresaActiva;
use Illuminate\Contracts\Encryption\DecryptException;
use Illuminate\Contracts\View\View;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use stdClass;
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
            'amb_paciente' => ['nullable', 'string', 'max:160'],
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
        $datos = array_replace($datos, $this->horario($datos, usarEspecialidadAsignada: true));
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
        $datos = $request->validate([
            'estado' => ['required', Rule::in(['confirmado', 'espera', 'cancelado', 'ausente'])],
            'panel' => ['sometimes', Rule::in($this->panelesFicha())],
        ]);
        $this->ambulatorio->transicion($this->empresa->id(), $turno, $datos['estado'], (int) $request->user()->id, $request->user()->is_admin === true, false);

        if (isset($datos['panel'])) {
            return to_route('ambulatorio.ficha', ['turno' => $turno, 'panel' => $datos['panel']])->with('estado_ok', 'Estado del turno actualizado.');
        }

        return back()->with('estado_ok', 'Estado del turno actualizado.');
    }

    public function atencion(Request $request, int $turno): RedirectResponse
    {
        $datos = $request->validate([
            'estado' => ['required', Rule::in(['atencion', 'atendido'])],
            'panel' => ['sometimes', Rule::in($this->panelesFicha())],
        ]);
        $this->ambulatorio->transicion($this->empresa->id(), $turno, $datos['estado'], (int) $request->user()->id, $request->user()->is_admin === true, true);

        return to_route('ambulatorio.ficha', ['turno' => $turno, 'panel' => $datos['panel'] ?? 'resumen'])
            ->with('estado_ok', 'Estado de la atención actualizado.');
    }

    public function actualizarContacto(Request $request, int $turno): RedirectResponse
    {
        $cita = $this->consultas->contextoFicha($turno);
        abort_if($cita === null, 404);
        abort_unless($this->consultas->responsable($request->user(), $cita), 403);
        $datos = $request->validate([
            'telefono' => ['present', 'nullable', 'string', 'max:30'],
            'celular' => ['present', 'nullable', 'string', 'max:30'],
            'email' => ['present', 'nullable', 'email:rfc', 'max:254'],
            'direccion' => ['present', 'nullable', 'string', 'max:255'],
            'referencia' => ['present', 'nullable', 'string', 'max:255'],
        ]);
        $empresa = $this->empresa->id();
        $this->empresa->transaccion(function () use ($cita, $datos, $empresa): void {
            $idPersona = DB::table('amb_pacientes')->where('id_empresa', $empresa)->where('id', $cita->id_paciente)->value('id_persona');
            $persona = Persona::query()->lockForUpdate()->findOrFail($idPersona);
            $persona->fill($datos)->save();
        });

        return to_route('ambulatorio.ficha', ['turno' => $turno, 'contacto' => 1])->with('estado_ok', 'Contacto del paciente actualizado.');
    }

    public function ficha(Request $request, int $turno): View|JsonResponse|RedirectResponse
    {
        $fragmento = $request->string('fragmento')->toString();
        abort_unless(in_array($fragmento, ['', 'resumen', 'panel', 'conteos', 'visita'], true), 404);

        if ($fragmento !== '' && ! $request->wantsJson()) {
            $request->session()->keep(['errors', '_old_input', 'estado_ok']);

            return to_route('ambulatorio.ficha', ['turno' => $turno] + $request->only('panel', 'page', 'visitas', 'solo_visita', 'completa', 'vista', 'principal', 'editar_receta'));
        }

        $cita = $fragmento === '' ? $this->consultas->ficha($turno) : $this->consultas->contextoFicha($turno);
        abort_if($cita === null, 404);

        if ($fragmento === 'visita') {
            return response()->json(['visita' => view('ambulatorio::ficha-visita', [
                'cita' => $cita, 'notaVisita' => $this->consultas->consultaDelTurno($cita->id_paciente, $turno),
                'proximaVisita' => $this->consultas->proximaVisita($cita->id_paciente, $turno),
                'respaldoVisita' => $this->consultas->coberturaDelTurno($cita->id_paciente, $turno),
            ])->render()])->header('Cache-Control', 'private, no-store');
        }

        $tarjetas = FlujoAmbulatorio::TARJETAS;
        if ($fragmento === 'conteos') {
            return response()->json($this->resumenTarjetas($cita, $this->consultas->proximaVisita($cita->id_paciente, $turno)))
                ->header('Cache-Control', 'private, no-store');
        }
        $panel = $request->string('panel', 'resumen')->toString();
        abort_unless(in_array($panel, $this->panelesFicha(), true), 404);
        $completa = $request->boolean('completa');
        $vistaDividida = $panel !== 'resumen' && $request->string('vista')->toString() === 'dividida';
        $panelPrincipal = $vistaDividida ? $request->string('principal', 'resumen')->toString() : $panel;
        abort_unless(in_array($panelPrincipal, $this->panelesFicha(), true), 404);
        $soloEstaVisita = isset($tarjetas[$panel]) && ! in_array($panel, ['recetas', 'cobertura'], true) && $request->boolean('solo_visita');
        $consultaPagina = ['panel' => $panel] + ($vistaDividida ? ['vista' => 'dividida', 'principal' => $panelPrincipal] : [])
            + $request->only('page', 'visitas', 'solo_visita', 'editar_receta');
        $navegacion = ['turno' => $turno] + $consultaPagina;
        $navegacionPrincipal = $vistaDividida ? ['turno' => $turno, 'panel' => $panelPrincipal] : $navegacion;

        $responsable = $this->consultas->responsable($request->user(), $cita);
        $escritura = $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'escribir']);
        $puedeIniciar = $responsable && Gate::allows('permiso', ['ambulatorio.ficha', 'actualizar']);
        $vista = [
            'cita' => $cita, 'panel' => $panel, 'tarjetas' => $tarjetas, 'completa' => $completa, 'vistaDividida' => $vistaDividida,
            'panelPrincipal' => $panelPrincipal, 'soloEstaVisita' => $soloEstaVisita,
            'estados' => FlujoAmbulatorio::ESTADOS, 'tipos' => FlujoAmbulatorio::TIPOS,
            'acciones' => $puedeIniciar ? (FlujoAmbulatorio::ATENCION[$cita->estado] ?? []) : [],
            'puedeRegistrarLlegada' => isset(FlujoAmbulatorio::RECEPCION[$cita->estado]['espera'])
                && Gate::allows('permiso', ['ambulatorio.index', 'actualizar']),
            'escrituraClinica' => $escritura,
            'escrituraTriaje' => $escritura || Gate::allows('permiso', ['ambulatorio.triaje', 'escribir']),
            'puedeEditarAntecedentes' => $escritura && AntecedentesClinicos::editable($cita->estado),
            'datosClinicos' => $fragmento === '' || ($fragmento === 'panel' && $panel === 'antecedentes')
                ? $this->consultas->datosClinicos($cita->id_paciente) : [],
            'medicionesTriaje' => FlujoAmbulatorio::MEDICIONES_TRIAJE,
            'urlCompleta' => route('ambulatorio.ficha', $navegacion + ['completa' => 1]),
            'urlResumen' => route('ambulatorio.ficha', $navegacion + ['fragmento' => 'resumen']),
            'urlPanel' => route('ambulatorio.ficha', $navegacion + ['fragmento' => 'panel']),
            'urlPrincipal' => route('ambulatorio.ficha', $navegacionPrincipal + ['fragmento' => 'panel']),
            'urlTrabajo' => route('ambulatorio.ficha', $navegacionPrincipal),
        ];

        if ($fragmento === '' && ! $completa) {
            return view('ambulatorio::ficha', $vista);
        }

        if ($fragmento === 'resumen' || $completa) {
            $proxima = $this->consultas->proximaVisita($cita->id_paciente, $turno);
            $vista += [
                'ultimoTriaje' => $panelPrincipal === 'triaje' && ! $vistaDividida ? null : $this->consultas->ultimoTriaje($cita->id_paciente),
                'alergias' => $this->consultas->alergias($cita->id_paciente),
                'antecedentesActuales' => $this->consultas->antecedentes($cita->id_paciente),
                'notaVisita' => $this->consultas->consultaDelTurno($cita->id_paciente, $turno),
                'proximaVisita' => $proxima,
                'respaldoVisita' => $this->consultas->coberturaDelTurno($cita->id_paciente, $turno),
            ] + $this->resumenTarjetas($cita, $proxima);
        }
        if ($fragmento === 'resumen') {
            return response()->json([
                'alergias' => view('ambulatorio::ficha-alergias', $vista)->render(),
                'triaje' => view('ambulatorio::ficha-triaje', $vista)->render(),
                'antecedentes' => view('ambulatorio::ficha-antecedentes', $vista)->render(),
                'visita' => view('ambulatorio::ficha-visita', $vista)->render(),
                'conteos' => $vista['conteos'],
                'resumenes' => $vista['resumenes'],
            ])->header('Cache-Control', 'private, no-store');
        }

        // Los enlaces del paginador vuelven a la ficha, no a la respuesta parcial.
        $consultaPagina += $completa ? ['completa' => 1] : [];
        $idUsuario = (int) $request->user()->id;
        $datosPanel = $this->datosPanelFicha($vista, $consultaPagina, $idUsuario);
        if ($fragmento === 'panel') {
            return response()->json(['panel' => view('ambulatorio::ficha-panel', $vista + $datosPanel)->render()]);
        }

        if ($vistaDividida) {
            $trabajo = array_replace($vista, [
                'panel' => $panelPrincipal, 'vistaDividida' => false, 'soloEstaVisita' => false, 'urlPanel' => $vista['urlPrincipal'],
            ]);
            $vista['trabajo'] = $trabajo + $this->datosPanelFicha($trabajo, ['panel' => $panelPrincipal, 'completa' => 1], $idUsuario);
        }

        return view('ambulatorio::ficha', $vista + $datosPanel);
    }

    private function datosPanelFicha(array $vista, array $consultaPagina, int $idUsuario): array
    {
        ['cita' => $cita, 'panel' => $panel, 'tarjetas' => $tarjetas, 'soloEstaVisita' => $soloEstaVisita,
            'escrituraClinica' => $escritura, 'vistaDividida' => $vistaDividida] = $vista;
        $turno = (int) $cita->id;
        $ancla = $vistaDividida ? 'panel-consulta' : 'panel-clinico';
        $tiposPanel = $tarjetas[$panel][2] ?? [];
        $registros = $tiposPanel !== [] || $panel === 'historia'
            ? $this->consultas->registros($cita->id_paciente, $tiposPanel, $panel === 'recetas' ? $turno : null, $soloEstaVisita || $panel === 'cobertura' ? $turno : null)
                ->appends($consultaPagina)->fragment($ancla)
            : null;
        $escrituraPanel = $panel === 'triaje' ? $vista['escrituraTriaje'] : $escritura;
        $tiposDisponibles = $escrituraPanel && ! $vistaDividida ? array_filter($tarjetas[$panel][2] ?? [],
            fn (string $tipo): bool => FlujoAmbulatorio::permiteRegistro($cita->estado, $tipo)) : [];
        $ordenes = array_intersect($tiposDisponibles, array_keys(FlujoAmbulatorio::RESULTADOS)) !== []
            ? $this->consultas->ordenesPendientes($turno)
            : collect();
        $recetaActual = $panel === 'recetas' ? $this->consultas->recetaDelTurno($cita->id_paciente, $turno) : collect();
        $edicionReceta = null;
        if (isset($consultaPagina['editar_receta'])) {
            $clave = $consultaPagina['editar_receta'];
            abort_unless(is_string($clave) && Str::isUuid($clave) && in_array('receta', $tiposDisponibles, true), 404);
            $edicionReceta = $this->ambulatorio->ultimaNota($turno, $idUsuario, 'receta', $clave);
            abort_if($edicionReceta === null, 404);
        }

        $notas = [];
        foreach (array_intersect($tiposDisponibles, array_keys(FlujoAmbulatorio::NOTAS_AUTOGUARDADAS)) as $tipoNota) {
            $nota = $tipoNota === 'receta' && $edicionReceta !== null ? $edicionReceta : $this->ambulatorio->ultimaNota($turno, $idUsuario, $tipoNota);
            if ($tipoNota === 'evolucion' && $cita->estado === 'atendido' && ! ($nota['contenido']['posterior_al_cierre'] ?? false)) {
                $nota = null;
            }
            $notas[$tipoNota] = $nota;
        }
        $codigos = $notas['consulta']['contenido']['amb_cie10'] ?? [];

        return [
            'registros' => $registros, 'nombresRegistro' => FlujoAmbulatorio::REGISTROS,
            'recetaActual' => $recetaActual, 'edicionReceta' => $edicionReceta,
            'coberturaActual' => $panel === 'cobertura' ? ($vista['respaldoVisita'] ?? $this->consultas->coberturaDelTurno($cita->id_paciente, $turno)) : [],
            'visitas' => $panel === 'historia' ? $this->consultas->visitas($cita->id_paciente)->appends($consultaPagina)->fragment($ancla) : null,
            'notas' => $notas, 'diagnosticosSeleccionados' => $codigos === [] ? collect() : $this->consultas->describirCie10($codigos),
            'tiposDisponibles' => $tiposDisponibles, 'ordenes' => $ordenes, 'relaciones' => FlujoAmbulatorio::RESULTADOS,
            'escrituraPanel' => $escrituraPanel,
            'catalogos' => CatalogoAmbulatorio::PARA_REGISTRO,
            'tiposConAdjunto' => FlujoAmbulatorio::ADJUNTOS,
            'subtiposProcedimiento' => FlujoAmbulatorio::SUBTIPOS_PROCEDIMIENTO,
            'tiposConProcedimiento' => FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO,
            'procedimientos' => array_intersect($tiposDisponibles, FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO) !== []
                ? $this->consultas->procedimientos($turno) : collect(),
            'bitacora' => $panel === 'bitacora' ? $this->consultas->bitacora($turno) : collect(),
            'proximos' => $panel === 'proximos' ? $this->consultas->proximos($cita->id_paciente, $turno)->appends($consultaPagina)->fragment($ancla) : null,
        ];

    }

    /** @return array{conteos: array<string, int>, resumenes: array<string, array{detalle: string, fecha: string, autor: ?string}>} */
    private function resumenTarjetas(stdClass $cita, ?stdClass $proxima): array
    {
        $registros = $this->consultas->resumenHistoria($cita->id_paciente, $cita->id);
        $conteos = [];
        $resumenes = [];

        foreach (FlujoAmbulatorio::TARJETAS as $seccion => [, , $tipos]) {
            $filas = $registros->only($tipos);
            $conteos[$seccion] = (int) $filas->sum('total');
            $ultimo = $filas->sortByDesc('id', SORT_NUMERIC)->first();
            if ($ultimo === null) {
                continue;
            }

            try {
                $contenido = Crypt::decrypt($ultimo->contenido);
            } catch (DecryptException) {
                $contenido = [];
            }

            $resumenes[$seccion] = [
                'detalle' => Str::limit(Str::squish($this->detalleTarjeta($ultimo->tipo, is_array($contenido) ? $contenido : [])), 120),
                'fecha' => Carbon::parse($ultimo->created_at)->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i'),
                'autor' => $ultimo->autor,
            ];
        }
        if ($proxima !== null) {
            $resumenes['proximos'] = [
                'detalle' => (FlujoAmbulatorio::TIPOS[$proxima->tipo] ?? 'Próximo turno').($proxima->consultorio ? ' · '.$proxima->consultorio : ''),
                'fecha' => Carbon::parse($proxima->inicio)->format('d/m/Y H:i'),
                'autor' => $proxima->profesional,
            ];
        }

        return compact('conteos', 'resumenes');
    }

    private function detalleTarjeta(string $tipo, array $contenido): string
    {
        if ($tipo === 'triaje') {
            $mediciones = [];
            if (isset($contenido['amb_presion_sistolica'], $contenido['amb_presion_diastolica'])) {
                $mediciones[] = 'PA '.$contenido['amb_presion_sistolica'].'/'.$contenido['amb_presion_diastolica'].' mmHg';
            }
            foreach (['amb_frecuencia_cardiaca' => 'FC', 'amb_saturacion' => 'SpO₂', 'amb_temperatura' => 'Temperatura', 'amb_peso' => 'Peso'] as $campo => $etiqueta) {
                if (filled($contenido[$campo] ?? null)) {
                    $mediciones[] = $etiqueta.' '.$contenido[$campo].' '.FlujoAmbulatorio::MEDICIONES_TRIAJE[$campo][1];
                }
            }
            if ($mediciones !== []) {
                return implode(' · ', array_slice($mediciones, 0, 3));
            }
        }

        if ($tipo === 'consulta' && filled($contenido['amb_diagnostico'] ?? null)) {
            $tipoDiagnostico = FlujoAmbulatorio::TIPOS_DIAGNOSTICO[$contenido['amb_tipo_diagnostico'] ?? ''] ?? null;

            return ($tipoDiagnostico === null ? '' : $tipoDiagnostico.' · ').$contenido['amb_diagnostico'];
        }

        $detalle = match ($tipo) {
            'consulta' => $contenido['amb_motivo'] ?? null,
            'cobertura' => $contenido['amb_entidad_derivadora'] ?? null,
            default => $contenido['amb_titulo'] ?? null,
        };

        return filled($detalle) ? $detalle : FlujoAmbulatorio::REGISTROS[$tipo];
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

    public function editarAntecedente(Request $request, int $turno, string $categoria): JsonResponse
    {
        abort_unless(isset(AntecedentesClinicos::CATEGORIAS[$categoria]), 404);
        $cita = $this->consultas->contextoFicha($turno);
        abort_if($cita === null, 404);
        abort_unless($this->consultas->responsable($request->user(), $cita) && AntecedentesClinicos::editable($cita->estado), 403);

        return response()->json(['formulario' => view('ambulatorio::antecedente-form', [
            'cita' => $cita, 'categoria' => $categoria, 'titulo' => AntecedentesClinicos::CATEGORIAS[$categoria],
            'grupos' => AntecedentesClinicos::CATALOGOS[$categoria] ?? [], 'parentescos' => AntecedentesClinicos::PARENTESCOS,
            'permiteCie10' => in_array($categoria, AntecedentesClinicos::CATEGORIAS_CIE10, true),
            'actual' => $this->consultas->antecedentes($cita->id_paciente, $categoria)->get($categoria),
        ])->render()]);
    }

    public function guardarAntecedente(Request $request, int $turno, string $categoria): JsonResponse
    {
        abort_unless(isset(AntecedentesClinicos::CATEGORIAS[$categoria]), 404);
        $cita = $this->consultas->contextoFicha($turno);
        abort_if($cita === null, 404);
        abort_unless($this->consultas->responsable($request->user(), $cita) && AntecedentesClinicos::editable($cita->estado), 403);

        $opciones = collect(AntecedentesClinicos::CATALOGOS[$categoria] ?? [])->collapse()->keyBy('nombre');
        $familiares = $categoria === 'familiares';
        $patologicos = $categoria === 'patologicos';
        $permiteCie10 = in_array($categoria, AntecedentesClinicos::CATEGORIAS_CIE10, true);
        $parentescosAdmitidos = [...AntecedentesClinicos::PARENTESCOS, ...AntecedentesClinicos::PARENTESCOS_ANTERIORES];
        $datos = $request->validate([
            'revision' => ['required', 'integer', 'min:0'], 'clave' => ['required', 'uuid'],
            'amb_observacion' => ['nullable', 'string', 'max:4000'],
            'amb_seleccion' => ['sometimes', 'array', 'list', 'max:80'],
            'amb_seleccion.*' => ['required', 'array:nombre,codigo,detalle,paciente,parentescos,familiares'],
            'amb_seleccion.*.nombre' => ['required_without:amb_seleccion.*.codigo', 'prohibits:amb_seleccion.*.codigo', 'string', 'distinct', Rule::in($opciones->keys()->all())],
            'amb_seleccion.*.codigo' => [$permiteCie10 ? 'sometimes' : 'prohibited', 'string', 'max:12', 'distinct'],
            'amb_seleccion.*.detalle' => ['nullable', 'string', 'max:250'],
            'amb_seleccion.*.paciente' => [$patologicos ? 'sometimes' : 'prohibited', 'boolean'],
            'amb_seleccion.*.parentescos' => [$familiares ? 'required' : ($patologicos ? 'sometimes' : 'prohibited'), 'array', 'list', 'max:'.count($parentescosAdmitidos)],
            'amb_seleccion.*.parentescos.*' => ['string', Rule::in($parentescosAdmitidos)],
            'amb_seleccion.*.familiares' => [$permiteCie10 ? 'sometimes' : 'prohibited', 'array', 'list', 'max:'.count($parentescosAdmitidos)],
            'amb_seleccion.*.familiares.*' => ['required', 'array:parentesco,referencia,situacion,edad_diagnostico,nota'],
            'amb_seleccion.*.familiares.*.parentesco' => ['required', 'string', Rule::in($parentescosAdmitidos)],
            'amb_seleccion.*.familiares.*.referencia' => ['nullable', 'string', 'max:80'],
            'amb_seleccion.*.familiares.*.situacion' => ['nullable', 'string', Rule::in(array_keys(AntecedentesClinicos::SITUACIONES_FAMILIARES))],
            'amb_seleccion.*.familiares.*.edad_diagnostico' => ['nullable', 'integer', 'min:0', 'max:130'],
            'amb_seleccion.*.familiares.*.nota' => ['nullable', 'string', 'max:300'],
        ], ['amb_seleccion.*.parentescos.required' => 'Indica al menos un familiar para cada antecedente seleccionado.']);
        $items = $datos['amb_seleccion'] ?? [];
        $codigos = array_column($items, 'codigo');
        $catalogo = $codigos === [] ? collect() : $this->consultas->describirCie10($codigos);
        $seleccion = [];
        $lineas = [];
        foreach ($items as $indice => $item) {
            $codigo = $item['codigo'] ?? null;
            $nombre = $codigo === null ? $item['nombre'] : $catalogo->get($codigo);
            if ($nombre === null) {
                throw ValidationException::withMessages(['amb_seleccion.'.$indice.'.codigo' => 'Selecciona una enfermedad existente en el catálogo CIE-10.']);
            }
            $detalle = Str::upper($item['detalle'] ?? '');
            if (($opciones[$nombre]['requiere_detalle'] ?? false) && $detalle === '') {
                throw ValidationException::withMessages(['amb_seleccion' => 'Completa el detalle de '.$nombre.'.']);
            }
            $parentescos = array_values(array_unique($item['parentescos'] ?? []));
            $esDelPaciente = $patologicos && (bool) ($item['paciente'] ?? true);
            if ($patologicos && $esDelPaciente === ($parentescos !== [])) {
                throw ValidationException::withMessages([
                    'amb_seleccion.'.$indice.'.parentescos' => 'Indica si '.$nombre.' corresponde al paciente o selecciona al menos un familiar.',
                ]);
            }
            $datosFamiliares = [];
            foreach ($item['familiares'] ?? [] as $familiar) {
                $parentesco = $familiar['parentesco'];
                if (! in_array($parentesco, $parentescos, true) || array_key_exists($parentesco, $datosFamiliares)) {
                    throw ValidationException::withMessages(['amb_seleccion.'.$indice.'.familiares' => 'Registra una ficha por cada parentesco marcado en '.$nombre.'.']);
                }
                $datosFamiliares[$parentesco] = array_filter([
                    'referencia' => Str::upper($familiar['referencia'] ?? ''),
                    'situacion' => $familiar['situacion'] ?? null,
                    'edad_diagnostico' => isset($familiar['edad_diagnostico']) ? (int) $familiar['edad_diagnostico'] : null,
                    'nota' => Str::upper($familiar['nota'] ?? ''),
                ], fn ($valor): bool => $valor !== null && $valor !== '');
            }
            // Mantiene el mismo orden y formato para guardados repetidos.
            $datosFamiliares = array_filter(array_replace(array_fill_keys($parentescos, []), $datosFamiliares));
            $seleccion[$codigo ?? $nombre] = ['detalle' => $detalle, 'parentescos' => $parentescos]
                + ($codigo === null ? [] : ['codigo' => $codigo, 'nombre' => $nombre])
                + ($patologicos && ! $esDelPaciente ? ['paciente' => false] : [])
                + ($datosFamiliares === [] ? [] : ['familiares' => $datosFamiliares]);
            $lineas[] = ($codigo === null ? '' : $codigo.' · ').Str::upper($nombre)
                .($patologicos && ! $esDelPaciente ? ' · ANTECEDENTE FAMILIAR' : '')
                .($parentescos === [] ? '' : ' · '.Str::upper(implode(', ', $parentescos)))
                .($detalle === '' ? '' : ' · '.$detalle);
            foreach ($datosFamiliares as $parentesco => $familiar) {
                $resumen = array_filter([
                    $familiar['referencia'] ?? null,
                    AntecedentesClinicos::SITUACIONES_FAMILIARES[$familiar['situacion'] ?? ''] ?? null,
                    isset($familiar['edad_diagnostico']) ? 'Diagnóstico a los '.$familiar['edad_diagnostico'].' años' : null,
                    $familiar['nota'] ?? null,
                ], fn ($valor): bool => $valor !== null);
                $lineas[] = Str::upper($parentesco.' · '.implode(' · ', $resumen));
            }
        }
        $observacion = Str::upper($datos['amb_observacion'] ?? '');
        if ($observacion !== '') {
            $lineas[] = $observacion;
        }
        $this->ambulatorio->guardarAntecedente(
            $this->empresa->id(), $turno, (int) $request->user()->id, $request->user()->is_admin === true,
            $categoria, (int) $datos['revision'], $datos['clave'], [
                'amb_categoria' => $categoria, 'amb_titulo' => AntecedentesClinicos::CATEGORIAS[$categoria],
                'amb_detalle' => implode("\n", $lineas), 'amb_seleccion' => $seleccion, 'amb_observacion' => $observacion,
            ],
        );

        return response()->json(['antecedentes' => view('ambulatorio::ficha-antecedentes', [
            'cita' => $cita, 'puedeEditarAntecedentes' => true,
            'antecedentesActuales' => $this->consultas->antecedentes($cita->id_paciente),
        ])->render()]);
    }

    public function buscarCie10(Request $request): JsonResponse
    {
        $datos = $request->validate(['q' => ['required', 'string', 'min:2', 'max:100'], 'page' => ['sometimes', 'integer', 'min:1', 'max:750']]);
        $termino = Str::upper(Str::ascii($datos['q']));
        $palabras = preg_split('/[^A-Z0-9]+/', $termino, -1, PREG_SPLIT_NO_EMPTY);
        if ($palabras === []) {
            return response()->json(['results' => [], 'pagination' => ['more' => false]]);
        }

        $compacto = str_replace('.', '', $termino);
        $codigo = strlen($compacto) > 3 ? substr($compacto, 0, 3).'.'.substr($compacto, 3) : $compacto;
        $pagina = $this->consultas->buscarCie10($palabras, $codigo, (int) ($datos['page'] ?? 1));

        return response()->json([
            'results' => $pagina->getCollection()->map(fn (object $fila): array => [
                'id' => $fila->codigo, 'text' => $fila->codigo.' · '.$fila->descripcion,
            ]),
            'pagination' => ['more' => $pagina->hasMorePages()],
        ]);
    }

    public function autoguardarNota(Request $request, int $turno): JsonResponse
    {
        $tipo = $request->validate(['tipo_registro' => ['required', Rule::in(array_keys(FlujoAmbulatorio::NOTAS_AUTOGUARDADAS))]])['tipo_registro'];
        $campos = FlujoAmbulatorio::NOTAS_AUTOGUARDADAS[$tipo];
        $reglas = ['clave' => ['required', 'uuid'], 'revision' => ['required', 'integer', 'min:0', 'max:4294967294']];
        foreach ($campos as $campo => $longitud) {
            $reglas[$campo] = ['nullable', 'string', 'max:'.$longitud];
        }
        if ($tipo === 'consulta') {
            $reglas['amb_tipo_diagnostico'] = ['nullable', 'string', Rule::in(array_keys(FlujoAmbulatorio::TIPOS_DIAGNOSTICO))];
            $reglas['amb_cie10'] = ['sometimes', 'array', 'list', 'max:20'];
            $reglas['amb_cie10.*'] = ['required', 'string', 'distinct', 'regex:/^[A-Z][0-9]{2}(?:[.][A-Z0-9]{1,2})?$/D'];
        }
        if ($tipo === 'receta') {
            $reglas['amb_medicamento'] = ['nullable', 'string', 'regex:/^(?:producto|vademecum):[1-9][0-9]{0,17}$/D'];
            $reglas += [
                'amb_dosis' => ['nullable', 'numeric', 'decimal:0,3', 'min:0.001', 'max:999999'],
                'amb_unidad_dosis' => ['nullable', Rule::in(array_keys(FlujoAmbulatorio::UNIDADES_RECETA))],
                'amb_via' => ['nullable', 'string', 'max:80'],
                'amb_frecuencia_tipo' => ['nullable', Rule::in(['horas', 'personalizada'])],
                'amb_intervalo_horas' => ['exclude_if:amb_frecuencia_tipo,personalizada', 'nullable', 'integer', 'min:1', 'max:8760'],
                'amb_frecuencia' => ['exclude_unless:amb_frecuencia_tipo,personalizada', 'nullable', 'string', 'max:200'],
                'amb_total_tomas' => ['exclude_unless:amb_frecuencia_tipo,personalizada', 'nullable', 'integer', 'min:1', 'max:87600'],
                'amb_duracion_dias' => ['nullable', 'integer', 'min:1', 'max:3650'],
            ];
        }

        $datos = $request->validate($reglas);
        $contenido = [];
        foreach (array_keys($campos) as $campo) {
            $contenido[$campo] = Str::upper($datos[$campo] ?? '');
        }
        if ($tipo === 'consulta') {
            $codigos = $datos['amb_cie10'] ?? [];
            if ($codigos !== [] && $this->consultas->describirCie10($codigos)->count() !== count($codigos)) {
                throw ValidationException::withMessages(['amb_cie10' => 'Selecciona códigos del catálogo CIE-10.']);
            }
            $contenido['amb_cie10'] = $codigos;
            if (array_key_exists('amb_tipo_diagnostico', $datos)) {
                $contenido['amb_tipo_diagnostico'] = $datos['amb_tipo_diagnostico'];
            }
        }
        if ($tipo === 'receta') {
            foreach ([...FlujoAmbulatorio::CAMPOS_RECETA, 'amb_frecuencia_tipo', 'amb_intervalo_horas', 'amb_frecuencia', 'amb_total_tomas'] as $campo) {
                $contenido[$campo] = (string) ($datos[$campo] ?? '');
            }
            $contenido['amb_frecuencia_tipo'] = $datos['amb_frecuencia_tipo'] ?? 'horas';
            $contenido['amb_cantidad'] = FlujoAmbulatorio::cantidadReceta($contenido);
            $contenido['amb_unidad_cantidad'] = $contenido['amb_unidad_dosis'];
            $contenido['amb_cantidad_letras'] = FlujoAmbulatorio::cantidadRecetaEnLetras($contenido['amb_cantidad']);
            $contenido['amb_via'] = Str::upper($contenido['amb_via']);
            $contenido['amb_frecuencia'] = Str::upper($contenido['amb_frecuencia']);
        }

        return response()->json($this->ambulatorio->autoguardar(
            $this->empresa->id(), $turno, (int) $request->user()->id, $request->user()->is_admin === true,
            $tipo, $datos['clave'], (int) $datos['revision'], $contenido,
        ) + ['siguiente' => (string) Str::uuid(), 'cantidad_letras' => $contenido['amb_cantidad_letras'] ?? null]);
    }

    public function imprimirReceta(int $turno): Response
    {
        $cita = $this->consultas->ficha($turno);
        abort_if($cita === null, 404);
        $receta = $this->consultas->recetaDelTurno($cita->id_paciente, $turno);
        abort_if($receta->isEmpty(), 404, 'Esta atención todavía no tiene medicamentos para imprimir.');

        $empresa = DB::table('erp_empresas as empresa')
            ->leftJoin('erp_identidad_empresas as identidad', 'identidad.id_empresa', '=', 'empresa.id')
            ->where('empresa.id', $this->empresa->id())
            ->first(['empresa.nombre_comercial', 'empresa.razon_social', 'empresa.direccion', 'empresa.telefono', 'empresa.email', 'identidad.logo_mime', 'identidad.logo']);
        $logo = filled($empresa?->logo) && in_array($empresa->logo_mime, ['image/jpeg', 'image/png', 'image/webp'], true)
            ? "data:{$empresa->logo_mime};base64,{$empresa->logo}"
            : null;

        return response()->view('ambulatorio::receta-impresion', [
            'cita' => $cita, 'prescripciones' => $receta->groupBy('id_usuario'),
            'empresa' => $empresa, 'logo' => $logo,
            'notaVisita' => $this->consultas->consultaDelTurno($cita->id_paciente, $turno),
            'alergias' => $this->consultas->alergias($cita->id_paciente),
        ])->header('Cache-Control', 'private, no-store')->header('X-Robots-Tag', 'noindex, nofollow');
    }

    public function retirarReceta(Request $request, int $turno, int $registro): RedirectResponse
    {
        $usuario = $request->user();
        $this->ambulatorio->retirarReceta($this->empresa->id(), $turno, $registro, (int) $usuario->id, $usuario->is_admin === true);

        return redirect()->to(route('ambulatorio.ficha', ['turno' => $turno, 'panel' => 'recetas']).'#panel-clinico')
            ->with('estado_ok', 'Medicamento eliminado de la receta.');
    }

    public function buscarMedicamentos(Request $request): JsonResponse
    {
        $datos = $request->validate(['q' => ['required', 'string', 'min:2', 'max:80'], 'page' => ['sometimes', 'integer', 'min:1', 'max:1000']]);
        $termino = Str::upper(Str::squish(str_replace(['%', '_', '\\'], ' ', $datos['q'])));
        if (mb_strlen($termino) < 2) {
            return response()->json(['results' => [], 'pagination' => ['more' => false]]);
        }

        $pagina = $this->consultas->buscarMedicamentos($termino, (int) ($datos['page'] ?? 1));

        return response()->json([
            'results' => $pagina->getCollection()->map(fn (object $fila): array => [
                'id' => ($fila->fuente === 'producto' ? 'producto:' : 'vademecum:').$fila->id,
                'text' => implode(' · ', array_filter([$fila->nombre, $fila->concentracion, $fila->forma, Str::limit($fila->presentacion ?? '', 100), $fila->laboratorio,
                    $fila->fuente === 'producto' ? 'Inventario de la empresa' : $fila->fuente.' '.$fila->referencia])),
            ]),
            'pagination' => ['more' => $pagina->hasMorePages()],
        ]);
    }

    public function registrar(Request $request, int $turno): RedirectResponse|JsonResponse
    {
        $tipo = $request->input('tipo_registro');
        $consulta = $tipo === 'consulta';
        $triaje = $tipo === 'triaje';
        $triajeDelegado = $triaje && Gate::allows('permiso', ['ambulatorio.triaje', 'escribir']);
        if (! $triajeDelegado) {
            Gate::authorize('permiso', ['ambulatorio.ficha', 'escribir']);
        }
        $cobertura = $tipo === 'cobertura';
        $respaldo = $tipo === 'respaldo_cobertura';
        $datosClinicos = $tipo === 'datos_clinicos';
        $vinculable = is_string($tipo) && isset(FlujoAmbulatorio::RESULTADOS[$tipo]);
        $requiereProcedimiento = in_array($tipo, FlujoAmbulatorio::VINCULADOS_A_PROCEDIMIENTO, true);
        $validador = validator($request->all(), [
            'clave' => ['required', 'uuid'],
            'tipo_registro' => ['required', Rule::in(array_keys(FlujoAmbulatorio::REGISTROS))],
            'amb_motivo' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_examen' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:10000'],
            'amb_diagnostico' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:4000'],
            'amb_tipo_diagnostico' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', Rule::in(array_keys(FlujoAmbulatorio::TIPOS_DIAGNOSTICO))],
            'amb_cie10' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:200', 'regex:/^[A-Za-z][0-9]{2}(?:\.?[A-Za-z0-9]{1,4})?(?: *, *[A-Za-z][0-9]{2}(?:\.?[A-Za-z0-9]{1,4})?)*$/D'],
            'amb_signos' => ['exclude_unless:tipo_registro,consulta', 'nullable', 'string', 'max:1500'],
            'amb_plan' => ['exclude_unless:tipo_registro,consulta', 'required', 'string', 'max:10000'],
            'amb_titulo' => [Rule::excludeIf($consulta || $triaje || $cobertura || $respaldo || $datosClinicos), 'required', 'string', 'max:180'],
            'amb_detalle' => [Rule::excludeIf($consulta || $datosClinicos), Rule::requiredIf(! ($triaje || $cobertura || $respaldo)), 'nullable', 'string', 'max:16000'],
            'amb_tipo_respaldo' => ['exclude_unless:tipo_registro,respaldo_cobertura', 'required', Rule::in(array_keys(FlujoAmbulatorio::DOCUMENTOS_COBERTURA))],
            'amb_revision_cobertura' => ['exclude_unless:tipo_registro,cobertura', 'required', 'integer', 'min:0'],
            'amb_revision_datos_clinicos' => ['exclude_unless:tipo_registro,datos_clinicos', 'required', 'integer', 'min:0'],
            'amb_sexo_registrado' => ['exclude_unless:tipo_registro,datos_clinicos', 'nullable', Rule::in(array_keys(FlujoAmbulatorio::SEXOS_REGISTRADOS))],
            'amb_grupo_sanguineo' => ['exclude_unless:tipo_registro,datos_clinicos', 'nullable', Rule::in(FlujoAmbulatorio::GRUPOS_SANGUINEOS)],
            'amb_fuente_sangre' => [Rule::excludeIf(! $datosClinicos || ! $request->filled('amb_grupo_sanguineo')), 'required', 'string', 'max:200'],
            'subtipo_procedimiento' => ['exclude_unless:tipo_registro,procedimiento', 'nullable', Rule::in(array_keys(FlujoAmbulatorio::SUBTIPOS_PROCEDIMIENTO))],
            'id_orden' => [Rule::excludeIf(! $vinculable), Rule::requiredIf($vinculable && $tipo !== 'procedimiento'), 'nullable', 'integer', 'min:1'],
            'id_procedimiento' => [$requiereProcedimiento ? 'required' : 'exclude', 'integer', 'min:1'],
            'archivo_clinico' => [Rule::prohibitedIf(! in_array($tipo, FlujoAmbulatorio::ADJUNTOS, true)),
                $tipo === 'imagen_clinica' || $respaldo ? 'required' : 'nullable', 'file',
                $tipo === 'imagen_clinica' ? 'mimetypes:image/jpeg,image/png' : 'mimetypes:application/pdf,image/jpeg,image/png', 'max:1536'],
        ] + array_fill_keys(array_keys(FlujoAmbulatorio::MEDICIONES_TRIAJE), ['exclude_unless:tipo_registro,triaje', 'nullable', 'numeric', 'gt:0'])
            + array_fill_keys(array_keys(FlujoAmbulatorio::CAMPOS_COBERTURA), ['exclude_unless:tipo_registro,cobertura', 'nullable', 'string', 'max:120']));
        $datos = $validador->validate();
        if ($triaje && ! collect($datos)->only([...array_keys(FlujoAmbulatorio::MEDICIONES_TRIAJE), 'amb_detalle'])->contains(fn (mixed $valor): bool => filled($valor))) {
            throw ValidationException::withMessages(['amb_detalle' => 'Registra al menos una medición o una observación.']);
        }
        if ($triaje && ($datos['amb_saturacion'] ?? 0) > 100) {
            throw ValidationException::withMessages(['amb_saturacion' => 'La saturación debe expresarse como un porcentaje de hasta 100.']);
        }
        if ($cobertura && ! collect($datos)->only([...array_keys(FlujoAmbulatorio::CAMPOS_COBERTURA), 'amb_detalle'])->contains(fn (mixed $valor): bool => filled($valor))) {
            throw ValidationException::withMessages(['amb_detalle' => 'Registra al menos una referencia o una observación de cobertura.']);
        }
        if ($datosClinicos && (int) $datos['amb_revision_datos_clinicos'] === 0 && ! filled($datos['amb_sexo_registrado'] ?? null) && ! filled($datos['amb_grupo_sanguineo'] ?? null)) {
            throw ValidationException::withMessages(['amb_sexo_registrado' => 'Registra el sexo o el grupo sanguíneo disponible.']);
        }
        $archivo = $datos['archivo_clinico'] ?? null;
        $adjunto = $archivo === null ? null : ['mime' => $archivo->getMimeType(), 'bytes' => $archivo->get()];
        $contenido = $validador->safe()->except(['clave', 'tipo_registro', 'id_orden', 'archivo_clinico', 'id_procedimiento']);
        if ($respaldo) {
            $contenido['amb_titulo'] = FlujoAmbulatorio::DOCUMENTOS_COBERTURA[$datos['amb_tipo_respaldo']];
        }
        $this->ambulatorio->registrar($this->empresa->id(), $turno, (int) $request->user()->id, $request->user()->is_admin === true, $datos['tipo_registro'],
            $contenido,
            isset($datos['id_orden']) ? (int) $datos['id_orden'] : null, $datos['clave'], $adjunto,
            isset($datos['id_procedimiento']) ? (int) $datos['id_procedimiento'] : null, $triajeDelegado);

        $panelSolicitado = $request->input('panel_registro');
        $tarjetas = FlujoAmbulatorio::TARJETAS;
        if (is_string($panelSolicitado) && isset($tarjetas[$panelSolicitado])) {
            $tarjetas = [$panelSolicitado => $tarjetas[$panelSolicitado]] + $tarjetas;
        }

        foreach ($tarjetas as $panel => [, , $tipos]) {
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
        $extension = ['application/pdf' => 'pdf', 'image/jpeg' => 'jpg', 'image/png' => 'png'][$archivo->mime] ?? null;
        abort_if($extension === null, 404);
        $disposicion = $request->boolean('vista') && in_array($extension, ['jpg', 'png'], true) ? 'inline' : 'attachment';

        $contenido = base64_decode(Crypt::decryptString($archivo->contenido), true);
        abort_if($contenido === false, 404);

        return response($contenido, 200, [
            'Content-Type' => $archivo->mime,
            'Content-Disposition' => $disposicion.'; filename="adjunto-clinico.'.$extension.'"',
            'Cache-Control' => 'private, no-store',
            'X-Content-Type-Options' => 'nosniff',
        ]);
    }

    /** @return list<string> */
    private function panelesFicha(): array
    {
        return [...array_keys(FlujoAmbulatorio::TARJETAS), 'resumen', 'bitacora', 'proximos', 'historia'];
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

    private function horario(array $datos, bool $usarEspecialidadAsignada = false): array
    {
        $profesional = User::query()->where('id_empresa', $this->empresa->id())->where('activo', true)->find($datos['id_profesional']);
        if ($profesional === null || ! $this->consultas->esClinico($profesional)) {
            throw ValidationException::withMessages(['id_profesional' => 'Selecciona un profesional activo con permiso clínico.']);
        }
        $inicio = Carbon::parse($datos['inicio'], config('auditoria.zona_horaria'));

        $horario = [
            'id_profesional' => (int) $profesional->id,
            'inicio' => $inicio->toDateTimeString(),
            'fin' => $inicio->copy()->addMinutes((int) $datos['duracion'])->toDateTimeString(),
            'consultorio' => $this->nombreCatalogo('consultorio', $datos['consultorio'] ?? null),
        ];

        if ($usarEspecialidadAsignada && $profesional->id_especialidad_ambulatoria !== null) {
            $especialidad = $this->catalogos->consulta($this->empresa->id())->where('campo', 'especialidad')
                ->where('id', $profesional->id_especialidad_ambulatoria)->value('nombre');
            if ($especialidad !== null) {
                $horario['especialidad'] = $especialidad;
            }
        }

        return $horario;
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
