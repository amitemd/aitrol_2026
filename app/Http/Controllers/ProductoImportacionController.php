<?php

namespace App\Http\Controllers;

use Aitrol\Inventarios\Application\RepositorioInventario;
use App\Jobs\ImportarProductos;
use App\Services\EmpresaActiva;
use App\Services\EstadoColaImportaciones;
use App\Services\LectorExcel;
use App\Services\PreparacionImportacionProductos;
use Illuminate\Database\Query\Builder;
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
use stdClass;
use Symfony\Component\HttpFoundation\BinaryFileResponse;
use Throwable;

final class ProductoImportacionController extends Controller
{
    public function __construct(
        private readonly EmpresaActiva $empresa,
        private readonly PreparacionImportacionProductos $preparador,
        private readonly EstadoColaImportaciones $cola,
    ) {}

    public function index(): View
    {
        return view('configuracion::productos-importaciones', ['tareas' => $this->tareas()]);
    }

    public function estado(): Response
    {
        return response()->view('configuracion::importaciones-estado', ['tareas' => $this->tareas()])
            ->header('Cache-Control', 'private, no-store');
    }

    public function plantilla(): BinaryFileResponse
    {
        return response()->download(base_path('packages/modules/inventarios/resources/plantilla-productos.xlsx'),
            'plantilla-productos.xlsx', ['Content-Type' => 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet']);
    }

    public function show(string $importacion): JsonResponse
    {
        $estado = $this->consulta()->where('id', $importacion)->first();
        abort_if($estado === null, 404);
        $estado->preparacion = $this->preparador->datos($estado);
        if ($estado->estado === 'por_confirmar') {
            $estado->categorias = $this->preparador->categorias($this->empresa->id(), $estado->preparacion['categorias']);
            $estado->url_confirmacion = route('api.v1.inventarios.productos.importaciones.confirmar', $importacion);
        }

        return response()->json(['data' => $estado])->header('Cache-Control', 'private, no-store');
    }

    public function revisar(Request $request, string $importacion): View|RedirectResponse
    {
        $empresa = $this->empresa->id();
        $tarea = $this->tarea($importacion);
        if ($tarea->estado !== 'por_confirmar') {
            return $this->revisionCerrada($request, $tarea);
        }
        $datos = $this->preparador->datos($tarea);
        $requiereRevalidar = $this->preparador->requiereRevalidar($tarea, $datos);
        $categorias = $this->preparador->categorias($empresa, $datos['categorias']);
        $plantillas = DB::table('inv_plantillas_contables')->where('id_empresa', $empresa)->where('activo', true)
            ->orderBy('nombre')->get(['id', 'nombre']);
        $bodegas = DB::table('inv_bodegas as b')->join('erp_sucursales as s', function ($union): void {
            $union->on('s.id', '=', 'b.id_sucursal')->on('s.id_empresa', '=', 'b.id_empresa');
        })->where('b.id_empresa', $empresa)->where('b.activo', true)->orderBy('s.nombre')->orderBy('b.nombre')
            ->get(['b.id', 'b.nombre', 'b.es_principal', 's.nombre as sucursal']);
        $cuentas = $this->preparador->cuentasApertura($empresa)->orderBy('codigo')->get(['id', 'codigo', 'nombre']);

        return view('configuracion::revisar-importacion-productos', compact('tarea', 'datos', 'categorias', 'plantillas', 'bodegas', 'cuentas', 'requiereRevalidar'));
    }

    public function confirmar(Request $request, string $importacion, RepositorioInventario $inventario, LectorExcel $excel): RedirectResponse|JsonResponse
    {
        $entrada = $request->validate([
            'revalidar' => ['sometimes', 'boolean'],
            'plantillas' => ['sometimes', 'array'],
            'plantillas.*' => ['nullable', 'integer', 'min:1'],
            'id_bodega_apertura' => ['nullable', 'integer', 'min:1'],
            'id_cuenta_apertura' => ['nullable', 'integer', 'min:1'],
        ]);
        $empresa = $this->empresa->id();
        $respuesta = $this->empresa->transaccion(function () use ($request, $entrada, $empresa, $importacion, $inventario, $excel): RedirectResponse|JsonResponse|null {
            $tarea = $this->tarea($importacion, bloquear: true);
            if ($tarea->estado !== 'por_confirmar') {
                return $this->revisionCerrada($request, $tarea);
            }
            $datos = $this->preparador->datos($tarea);
            $requiereRevalidar = $this->preparador->requiereRevalidar($tarea, $datos);
            if ($requiereRevalidar) {
                $revision = (new ImportarProductos($importacion, $tarea->formato))->recalcularPreparacion($empresa, $excel, $inventario);
                DB::table('inv_importaciones')->where('id', $importacion)->where('id_empresa', $empresa)->update([
                    'total' => $revision['total'],
                    'preparacion' => json_encode($revision['preparacion'], JSON_THROW_ON_ERROR),
                    'error' => null, 'updated_at' => now(),
                ]);
            }
            if ($requiereRevalidar || $request->boolean('revalidar')) {
                return $request->routeIs('api.*')
                    ? $this->show($importacion)
                    : to_route('configuracion.importaciones.productos.revisar', $importacion);
            }
            foreach (array_filter($entrada['plantillas'] ?? []) as $idCategoria => $idPlantilla) {
                if (! array_key_exists($idCategoria, $datos['categorias'])) {
                    throw ValidationException::withMessages(['plantillas' => 'Elige una categoría de esta importación.']);
                }
                $categoria = $inventario->catalogo('categorias', (int) $idCategoria);
                $inventario->guardarCatalogo('categorias', (int) $idCategoria, [
                    'nombre' => $categoria->nombre, 'codigo' => $categoria->codigo, 'activo' => $categoria->activo,
                    'id_plantilla_contable' => (int) $idPlantilla,
                ]);
            }
            $bodega = isset($entrada['id_bodega_apertura']) ? (int) $entrada['id_bodega_apertura'] : null;
            $contrapartida = isset($entrada['id_cuenta_apertura']) ? (int) $entrada['id_cuenta_apertura'] : null;
            $this->preparador->verificar($empresa, $datos, $bodega, $contrapartida);
            DB::table('inv_importaciones')->where('id', $importacion)->where('id_empresa', $empresa)->update([
                'estado' => 'pendiente', 'confirmada_en' => now(), 'updated_at' => now(), 'error' => null,
                'id_bodega_apertura' => $datos['filas_existencias'] > 0 ? $bodega : null,
                'id_cuenta_apertura' => $datos['filas_existencias'] > 0 ? $contrapartida : null,
            ]);
            Bus::dispatch(new ImportarProductos($importacion, $tarea->formato));

            return null;
        });
        if ($respuesta !== null) {
            return $respuesta;
        }

        Log::info("Importación de productos [{$importacion}] confirmada y encolada.");

        if ($request->routeIs('api.*')) {
            $estado = route('api.v1.inventarios.productos.importaciones.show', $importacion);

            return response()->json(['data' => ['id' => $importacion, 'estado' => 'pendiente', 'url_estado' => $estado]], 202)
                ->header('Location', $estado);
        }

        return to_route('configuracion.importaciones.productos.index')->with('estado', 'Solicitud recibida. Consulta el avance de la importación.');
    }

    public function store(Request $request): RedirectResponse|JsonResponse
    {
        $request->validate([
            'archivo' => ['required', 'file', 'extensions:xlsx,csv', 'mimes:xlsx,csv,txt', 'max:4096'],
        ], [
            'archivo.required' => 'Selecciona el archivo de productos.',
            'archivo.extensions' => 'Selecciona un archivo Excel .xlsx o CSV .csv.',
            'archivo.mimes' => 'El archivo debe ser un libro Excel .xlsx o un CSV de texto.',
            'archivo.max' => 'El archivo debe pesar hasta 4 MB.',
        ]);

        $archivo = $request->file('archivo');
        $id = (string) Str::uuid();
        $formato = strtolower($archivo->getClientOriginalExtension());
        $ruta = ImportarProductos::ruta($id, $formato);
        $disk = Storage::disk('local');
        if ($disk->putFileAs(dirname($ruta), $archivo, basename($ruta)) === false) {
            Log::warning("Importación de productos [{$id}] no pudo guardar el archivo.");
            throw ValidationException::withMessages(['archivo' => 'No se pudo guardar el archivo. Vuelve a intentarlo.']);
        }

        try {
            DB::transaction(function () use ($request, $archivo, $id, $formato): void {
                DB::table('inv_importaciones')->insert([
                    'id' => $id, 'id_empresa' => $this->empresa->id(), 'id_usuario' => $request->user()->id,
                    'archivo' => Str::limit($archivo->getClientOriginalName(), 255, ''), 'formato' => $formato,
                    'created_at' => now(), 'updated_at' => now(),
                ]);
                Bus::dispatch(new ImportarProductos($id, $formato));
            });
        } catch (Throwable $error) {
            $disk->delete($ruta);
            Log::error("Importación de productos [{$id}] no pudo encolar el trabajo.", ['tipo_error' => $error::class]);
            throw $error;
        }

        Log::info("Importación de productos [{$id}] encolada en personas/importaciones-personas.", [
            'formato' => $formato, 'bytes' => $archivo->getSize(),
        ]);

        if ($request->routeIs('api.*')) {
            $estado = route('api.v1.inventarios.productos.importaciones.show', $id);

            return response()->json(['data' => ['id' => $id, 'estado' => 'pendiente', 'url_estado' => $estado]], 202)
                ->header('Location', $estado);
        }

        return to_route('configuracion.importaciones.productos.index')
            ->with('estado', 'Archivo recibido. Puedes consultar el avance en el historial.');
    }

    private function consulta(): Builder
    {
        return DB::table('inv_importaciones')->where('id_empresa', $this->empresa->id())
            ->select('id', 'archivo', 'estado', 'total', 'procesadas', 'importadas', 'existentes', 'omitidas',
                'procesadas_inicio', 'inicio_progreso', 'updated_at', 'created_at', 'error', 'preparacion', 'ingresos_iniciales');
    }

    private function tareas(): array
    {
        $consulta = $this->consulta()->addSelect('confirmada_en')->latest();
        $activas = (clone $consulta)->whereIn('estado', ['pendiente', 'preparando', 'procesando'])->get();

        return [
            'activas' => $activas,
            'cola' => $this->cola->consultar($activas, ImportarProductos::class),
            'pendientes' => (clone $consulta)->where('estado', 'por_confirmar')->get(),
            'historial' => $consulta->whereIn('estado', ['completada', 'fallida'])->limit(20)->get(),
        ];
    }

    private function tarea(string $id, bool $bloquear = false): stdClass
    {
        $tarea = DB::table('inv_importaciones')->where('id_empresa', $this->empresa->id())->where('id', $id)
            ->when($bloquear, fn (Builder $consulta) => $consulta->lockForUpdate())->first();
        abort_if($tarea === null, 404);

        return $tarea;
    }

    private function revisionCerrada(Request $request, stdClass $tarea): RedirectResponse
    {
        abort_if($request->routeIs('api.*') || $request->expectsJson(), 409, 'La importación ya no está pendiente de confirmación.');

        $aviso = match ($tarea->estado) {
            'completada' => 'La importación de productos ya se completó. Puedes ver el resultado en el historial de importaciones.',
            'fallida' => 'La importación de productos se interrumpió. Puedes ver el motivo en el historial de importaciones.',
            default => 'La importación de productos está en cola o en proceso. Puedes seguir su avance en el historial de importaciones.',
        };

        return to_route('dashboard')->with('aviso_revision_importacion', $aviso);
    }
}
