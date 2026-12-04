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
    public function __construct(private readonly EstadoColaImportaciones $cola) {}

    public function index(): View
    {
        return view('configuracion::personas-importaciones', ['tareas' => $this->tareas()]);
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
            'archivo' => ['required', 'file', 'extensions:xlsx', 'mimes:xlsx', 'max:16384'],
        ], [
            'archivo.required' => 'Seleccione el archivo Excel que desea importar.',
            'archivo.uploaded' => 'El archivo no pudo cargarse. Compruebe el límite de carga del servidor.',
            'archivo.extensions' => 'Seleccione un archivo Excel en formato .xlsx.',
            'archivo.mimes' => 'Seleccione un archivo Excel en formato .xlsx.',
            'archivo.max' => 'El archivo Excel debe pesar hasta 16 MB.',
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
                Bus::dispatch(new ImportarPersonas($id));
            });
        } catch (Throwable $error) {
            $disk->delete($ruta);
            Log::error("Importación de personas [{$id}] no pudo encolar el trabajo.", ['tipo_error' => $error::class]);
            throw $error;
        }

        Log::info("Importación de personas [{$id}] encolada en personas/importaciones-personas.", ['bytes' => $archivo->getSize()]);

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
