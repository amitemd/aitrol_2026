<?php

namespace App\Http\Controllers;

use App\Jobs\ImportarPersonas;
use App\Services\EstadoColaImportaciones;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;
use Throwable;

final class PersonaImportacionController extends Controller
{
    private const LIMITE_MB = 64;

    public function __construct(private readonly EstadoColaImportaciones $cola) {}

    public function index(): View
    {
        $limiteArchivo = self::LIMITE_MB * 1024 * 1024;
        $limiteCarga = $limiteArchivo;
        $limiteSubida = ini_parse_quantity((string) ini_get('upload_max_filesize'));
        $limitePeticion = ini_parse_quantity((string) ini_get('post_max_size'));
        if ($limiteSubida > 0) {
            $limiteCarga = min($limiteCarga, $limiteSubida);
        }
        if ($limitePeticion > 0) {
            $limiteCarga = min($limiteCarga, max(1, $limitePeticion - 64 * 1024));
        }

        return view('configuracion::personas-importaciones', [
            'tareas' => $this->tareas(),
            'limiteArchivoMb' => self::LIMITE_MB,
            'limiteCarga' => $limiteCarga,
            'limiteServidorMb' => $limiteCarga < $limiteArchivo ? round($limiteCarga / (1024 * 1024), 2) : null,
        ]);
    }

    public function estado(): Response
    {
        return response()->view('configuracion::importaciones-estado', ['tareas' => $this->tareas()])
            ->header('Cache-Control', 'private, no-store');
    }

    public function emitirToken(Request $request): JsonResponse
    {
        $datos = $request->validate([
            'nombre' => ['required', 'string', 'max:100'],
        ], [
            'nombre.required' => 'Ingrese el nombre de la integración.',
            'nombre.string' => 'Ingrese el nombre como texto.',
            'nombre.max' => 'El nombre de la integración admite hasta 100 caracteres.',
        ]);

        $token = $request->user()->createToken($datos['nombre'], ['personas:leer'], now()->addDays(90));

        return response()->json(['token' => $token->plainTextToken], 201)
            ->header('Cache-Control', 'private, no-store');
    }

    public function store(Request $request): RedirectResponse
    {
        $request->validate([
            'archivo' => ['required', 'file', 'extensions:xlsx', 'mimes:xlsx', 'max:'.(self::LIMITE_MB * 1024)],
        ], [
            'archivo.required' => 'Seleccione el archivo Excel que desea importar.',
            'archivo.uploaded' => 'El servidor no pudo recibir el archivo completo. Compruebe su límite de carga o vuelva a intentarlo.',
            'archivo.extensions' => 'Seleccione un archivo Excel en formato .xlsx.',
            'archivo.mimes' => 'Seleccione un archivo Excel en formato .xlsx.',
            'archivo.max' => 'El archivo Excel debe pesar hasta '.self::LIMITE_MB.' MB.',
        ]);

        $archivo = $request->file('archivo');
        $id = (string) Str::uuid();
        $ruta = ImportarPersonas::ruta($id);
        $disk = Storage::disk('local');
        if ($disk->putFileAs(dirname($ruta), $archivo, basename($ruta)) === false) {
            Log::warning("Importación de personas [{$id}] no pudo guardar el archivo.");
            throw ValidationException::withMessages(['archivo' => 'No se pudo guardar el archivo. Vuelva a intentarlo.']);
        }

        try {
            DB::transaction(function () use ($request, $archivo, $id): void {
                DB::table('personas_importaciones')->insert([
                    'id' => $id,
                    'id_usuario' => $request->user()->id,
                    'archivo' => Str::limit($archivo->getClientOriginalName(), 255, ''),
                    'created_at' => now(),
                    'updated_at' => now(),
                ]);
                if (config('queue.connections.personas.nativa')) {
                    $ahora = now()->getTimestamp();
                    DB::table('jobs')->insert([
                        'queue' => 'aitrol-rust-importaciones',
                        'payload' => json_encode(['clase' => 'personas', 'importacion' => $id, 'legado' => true], JSON_THROW_ON_ERROR),
                        'attempts' => 0,
                        'reserved_at' => null,
                        'available_at' => $ahora,
                        'created_at' => $ahora,
                    ]);
                } else {
                    Bus::dispatch(new ImportarPersonas($id));
                }
            });
        } catch (Throwable $error) {
            $disk->delete($ruta);
            Log::error("Importación de personas [{$id}] no pudo encolar el trabajo.", ['tipo_error' => $error::class]);
            throw $error;
        }

        Log::info("Importación de personas [{$id}] encolada.", ['bytes' => $archivo->getSize()]);

        return to_route('configuracion.personas.importaciones.index')
            ->with('estado', 'Archivo recibido. Puede salir de esta pantalla y consultar el avance cuando vuelva.');
    }

    private function tareas(): array
    {
        $columnas = ['id', 'archivo', 'estado', 'total', 'procesadas', 'importadas', 'existentes', 'omitidas',
            'procesadas_inicio', 'inicio_progreso', 'updated_at', 'created_at', 'error'];
        $consulta = DB::table('personas_importaciones')->select($columnas)->latest();
        $activas = (clone $consulta)->whereIn('estado', ['pendiente', 'preparando', 'procesando'])->get();

        return [
            'activas' => $activas,
            'cola' => $this->cola->consultar($activas, ImportarPersonas::class),
            'historial' => $consulta->whereIn('estado', ['completada', 'fallida'])->limit(20)->get(),
        ];
    }
}
