<?php

namespace App\Http\Controllers;

use App\Services\EmpresaActiva;
use Illuminate\Contracts\View\View;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use stdClass;

final class FormulariosDinamicosController extends Controller
{
    private const TIPOS = [
        'texto' => 'Texto', 'parrafo' => 'Párrafo', 'numero' => 'Número',
        'fecha' => 'Fecha', 'opciones' => 'Lista de opciones',
    ];

    public function __construct(private readonly EmpresaActiva $empresa) {}

    public function index(): View
    {
        return view('configuracion::formularios-dinamicos', [
            'formularios' => $this->formularios()->addSelect('formularios_dinamicos.*')
                ->selectSub($this->ultimaRevision(), 'publicada')->orderByDesc('id')->paginate(20),
        ]);
    }

    public function editar(?int $id = null): View
    {
        $formulario = $id === null ? null : $this->buscar($id);

        return view('configuracion::formulario-diseno', ['formulario' => $formulario, 'tipos' => self::TIPOS]);
    }

    public function guardar(Request $request, ?int $id = null): RedirectResponse
    {
        $datos = $request->validate([
            'titulo' => ['required', 'string', 'max:120'],
            'campos' => ['required', 'array', 'min:1', 'max:30'],
            'campos.*' => ['required', 'array:etiqueta,tipo,requerido,opciones'],
            'campos.*.etiqueta' => ['required', 'string', 'max:120'],
            'campos.*.tipo' => ['required', Rule::in(array_keys(self::TIPOS))],
            'campos.*.requerido' => ['sometimes', 'boolean'],
            'campos.*.opciones' => ['nullable', 'string', 'max:2000'],
            'revision' => [$id === null ? 'exclude' : 'required', 'integer', 'min:1'],
        ]);
        $campos = [];
        foreach ($datos['campos'] as $indice => $campo) {
            $opciones = $campo['tipo'] === 'opciones'
                ? (preg_split('/\R/u', $campo['opciones'] ?? '', -1, PREG_SPLIT_NO_EMPTY) ?: [])
                : [];
            $opciones = array_values(array_unique(array_filter(array_map(trim(...), $opciones), fn (string $valor): bool => $valor !== '')));
            if ($campo['tipo'] === 'opciones' && (count($opciones) < 2 || count($opciones) > 30 || array_any($opciones, fn (string $valor): bool => mb_strlen($valor) > 120))) {
                throw ValidationException::withMessages(["campos.$indice.opciones" => 'Usa de 2 a 30 opciones distintas, una por línea, de hasta 120 caracteres.']);
            }
            $campos[] = ['etiqueta' => $campo['etiqueta'], 'tipo' => $campo['tipo'], 'requerido' => (bool) ($campo['requerido'] ?? false), 'opciones' => $opciones];
        }
        $contenido = ['titulo' => $datos['titulo'], 'campos' => json_encode($campos, JSON_THROW_ON_ERROR), 'updated_at' => now()];
        if ($id === null) {
            $id = $this->formularios()->insertGetId($contenido + ['id_empresa' => $this->empresa->id(), 'created_at' => now()]);
        } else {
            DB::transaction(function () use ($id, $datos, $contenido): void {
                $formulario = $this->buscar($id, true);
                $this->validarRevision((int) $formulario->revision === (int) $datos['revision']);
                $this->formularios()->where('id', $id)
                    ->update($contenido + ['revision' => DB::raw('revision + 1'), 'revision_probada' => null, 'probado_por' => null]);
            });
        }

        return to_route('disenador-formularios.editar', $id)->with('estado', 'Borrador guardado.');
    }

    public function sandbox(int $id): View
    {
        return view('configuracion::formulario-ejecucion', ['formulario' => $this->buscar($id), 'sandbox' => true]);
    }

    public function probar(Request $request, int $id): RedirectResponse
    {
        $datos = $request->validate(['revision' => ['required', 'integer', 'min:1']]);
        DB::transaction(function () use ($request, $id, $datos): void {
            $formulario = $this->buscar($id, true);
            $this->validarRevision((int) $datos['revision'] === (int) $formulario->revision);
            $this->validarRespuestas($request, $formulario->campos);
            $this->formularios()->where('id', $id)->update(['revision_probada' => $formulario->revision, 'probado_por' => $request->user()->id]);
        });

        return to_route('disenador-formularios.sandbox', $id)->with('estado', 'Prueba superada. La revisión está lista para publicar.');
    }

    public function publicar(Request $request, int $id): RedirectResponse
    {
        $datos = $request->validate(['revision' => ['required', 'integer', 'min:1']]);
        DB::transaction(function () use ($request, $id, $datos): void {
            $formulario = $this->buscar($id, true);
            $this->validarRevision((int) $datos['revision'] === (int) $formulario->revision);
            abort_unless((int) $formulario->revision_probada === (int) $formulario->revision, 409, 'Prueba la revisión actual en el sandbox antes de publicarla.');
            DB::table('formularios_versiones')->insertOrIgnore([
                'id_formulario' => $id, 'revision' => $formulario->revision, 'titulo' => $formulario->titulo,
                'campos' => json_encode($formulario->campos, JSON_THROW_ON_ERROR), 'publicado_por' => $request->user()->id, 'publicado_at' => now(),
            ]);
        });

        return to_route('disenador-formularios.index')->with('estado', 'Versión publicada.');
    }

    public function publicados(): View
    {
        return view('configuracion::formularios-publicados', [
            'versiones' => $this->versiones()->where('v.revision', '=', $this->ultimaRevision())
                ->select('v.id_formulario', 'v.titulo', 'v.revision')->orderBy('v.titulo')->orderBy('v.id')->paginate(20),
        ]);
    }

    public function abrir(int $id): View
    {
        return view('configuracion::formulario-ejecucion', ['formulario' => $this->version($id), 'sandbox' => false]);
    }

    public function enviar(Request $request, int $id): RedirectResponse
    {
        $datos = $request->validate(['clave' => ['required', 'uuid'], 'revision' => ['required', 'integer']]);
        DB::transaction(function () use ($request, $id, $datos): void {
            $this->buscar($id, true, validarEditor: false);
            $version = $this->version($id);
            $this->validarRevision((int) $datos['revision'] === (int) $version->revision);
            $respuestas = $this->validarRespuestas($request, $version->campos);
            $clave = hash('sha256', $version->id.':'.$request->user()->id.':'.$datos['clave']);
            DB::table('formularios_respuestas')->insertOrIgnore([
                'id_version' => $version->id, 'id_usuario' => $request->user()->id,
                'contenido' => Crypt::encrypt($respuestas), 'clave' => $clave, 'created_at' => now(),
            ]);
        });

        return to_route('formularios-dinamicos.index')->with('estado', 'Respuesta registrada.');
    }

    public function respuestas(int $id): View
    {
        $version = $this->version($id);
        $respuestas = DB::table('formularios_respuestas as r')->join('formularios_versiones as v', 'v.id', '=', 'r.id_version')
            ->where('v.id_formulario', $id)->orderByDesc('r.id')
            ->paginate(15, ['r.created_at', 'r.contenido', 'v.revision', 'v.campos'])
            ->through(function (stdClass $respuesta): stdClass {
                $respuesta->campos = json_decode($respuesta->campos, true, flags: JSON_THROW_ON_ERROR);
                $respuesta->contenido = ($respuesta->campos[0]['lienzo']['nativo'] ?? false)
                    ? array_fill(0, count($respuesta->campos), 'Consulta esta revisión en Aitrol Rust.')
                    : Crypt::decrypt($respuesta->contenido);

                return $respuesta;
            });

        return view('configuracion::formulario-respuestas', ['formulario' => $version, 'respuestas' => $respuestas]);
    }

    private function formularios(): Builder
    {
        return DB::table('formularios_dinamicos')->where('formularios_dinamicos.id_empresa', $this->empresa->id());
    }

    private function buscar(int $id, bool $bloquear = false, bool $validarEditor = true): stdClass
    {
        $consulta = $this->formularios()->where('id', $id);
        $formulario = ($bloquear ? $consulta->lockForUpdate() : $consulta)->first();
        abort_if($formulario === null, 404);
        $formulario->campos = json_decode($formulario->campos, true, flags: JSON_THROW_ON_ERROR);
        if ($validarEditor) {
            $this->validarMotor($formulario->campos);
        }

        return $formulario;
    }

    private function versiones(): Builder
    {
        return $this->formularios()->join('formularios_versiones as v', 'v.id_formulario', '=', 'formularios_dinamicos.id');
    }

    private function ultimaRevision(): Builder
    {
        return DB::table('formularios_versiones as publicada')->whereColumn('publicada.id_formulario', 'formularios_dinamicos.id')->selectRaw('MAX(publicada.revision)');
    }

    private function version(int $id): stdClass
    {
        $version = $this->versiones()->where('v.id_formulario', $id)->orderByDesc('v.revision')->first(['v.*']);
        abort_if($version === null, 404);
        $version->campos = json_decode($version->campos, true, flags: JSON_THROW_ON_ERROR);
        $this->validarMotor($version->campos);

        return $version;
    }

    private function validarRevision(bool $coincide): void
    {
        abort_unless($coincide, 409, 'La revisión cambió. Vuelve a abrir el formulario.');
    }

    private function validarMotor(array $campos): void
    {
        abort_if($campos[0]['lienzo']['nativo'] ?? false, 409, 'Abre este formulario desde Aitrol Rust.');
    }

    private function validarRespuestas(Request $request, array $campos): array
    {
        $reglas = ['respuestas' => ['nullable', 'array:'.implode(',', array_keys($campos))]];
        $atributos = [];
        foreach ($campos as $indice => $campo) {
            $clave = "respuestas.$indice";
            $atributos[$clave] = $campo['etiqueta'];
            $reglas[$clave] = [$campo['requerido'] ? 'required' : 'nullable', ...match ($campo['tipo']) {
                'fecha' => ['date_format:Y-m-d'],
                'numero' => ['numeric', 'between:-1000000000,1000000000'],
                'opciones' => ['string', Rule::in($campo['opciones'])],
                'parrafo' => ['string', 'max:4000'],
                'texto' => ['string', 'max:250'],
            }];
        }

        return $request->validate($reglas, [], $atributos)['respuestas'] ?? [];
    }
}
