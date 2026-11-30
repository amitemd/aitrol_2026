<?php

namespace App\Jobs;

use Aitrol\Inventarios\Application\Inventario;
use Aitrol\Inventarios\Application\RepositorioInventario;
use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use App\Models\User;
use App\Services\LectorExcel;
use App\Services\PreparacionImportacionProductos;
use DateTimeImmutable;
use Generator;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Middleware\WithoutOverlapping;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Facades\Validator;
use Illuminate\Support\Str;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use Ramsey\Uuid\Uuid;
use RuntimeException;
use SplFileObject;
use stdClass;
use Throwable;

final class ImportarProductos implements ShouldQueue
{
    use Queueable;

    private const COLUMNAS = ['codigo', 'nombre', 'unidad', 'tipo_producto', 'precio_venta', 'codigo_barras', 'descripcion', 'marca', 'categoria'];

    private const RELACIONES = ['unidad' => 'unidades', 'marca' => 'marcas', 'categoria' => 'categorias'];

    public int $tries = 3;

    public int $timeout = 900;

    public array $backoff = [10, 30];

    public string $formato = 'csv';

    public bool $soloPreparar = false;

    public function __construct(public readonly string $importacion, string $formato = 'csv', bool $soloPreparar = false)
    {
        $this->formato = $formato;
        $this->soloPreparar = $soloPreparar;
        $this->onConnection('personas');
    }

    public static function ruta(string $id, string $formato = 'csv'): string
    {
        return 'importaciones-productos/'.$id.($formato === 'xlsx' ? '.xlsx' : '.csv');
    }

    public function middleware(): array
    {
        return [(new WithoutOverlapping($this->importacion))->expireAfter(960)->releaseAfter(30)];
    }

    public function handle(RepositorioInventario $inventario, LectorExcel $excel, Inventario $movimientos, PreparacionImportacionProductos $preparador): void
    {
        Log::info("Importación de productos [{$this->importacion}] tomada por el trabajador. Intento {$this->attempts()}.");
        $tarea = DB::table('inv_importaciones')->find($this->importacion);
        if ($tarea === null || in_array($tarea->estado, ['completada', 'fallida', 'por_confirmar'], true)) {
            return;
        }

        $usuario = User::query()->find($tarea->id_usuario);
        if (! $usuario?->activo || ! $usuario->is_admin || $usuario->debe_cambiar_clave || (int) $usuario->id_empresa !== (int) $tarea->id_empresa
            || ! $usuario->empresa()->where('activo', true)->exists()) {
            $this->terminar('fallida', 'El usuario ya no está autorizado para importar en esta empresa.');

            return;
        }

        $this->actualizar(['estado' => 'preparando', 'formato' => $this->formato]);
        $ruta = Storage::disk('local')->path(self::ruta($this->importacion, $this->formato));
        try {
            $archivo = @fopen($ruta, 'rb');
            if ($archivo === false) {
                throw new RuntimeException('El trabajador no puede acceder al archivo guardado. Revisa los permisos de importación.');
            }
            fclose($archivo);
            ['total' => $total, 'filas' => $filas] = $this->leerArchivoParaImportar($ruta, $excel);
        } catch (RuntimeException $error) {
            $codigo = $error->getCode();
            $diagnostico = $this->formato === 'xlsx' && $codigo > 0 ? " ZIP código {$codigo}." : '';
            Log::warning("Importación de productos [{$this->importacion}] falló en la lectura. {$error->getMessage()}{$diagnostico}");
            $this->terminar('fallida', $error->getMessage());

            return;
        }

        Log::info("Importación de productos [{$this->importacion}] archivo leído. Filas detectadas: {$total}.");
        $procesadas = (int) $tarea->procesadas;
        $guardia = Auth::guard('web');
        $guardiaAnterior = Auth::getDefaultDriver();
        $usuarioAnterior = $guardia->user();
        Auth::shouldUse('web');
        $guardia->setUser($usuario);
        try {
            $preparacion = $preparador->datos($tarea);
            if ($tarea->preparacion === null && $procesadas === 0) {
                $preparacion = $this->prepararCatalogos((int) $tarea->id_empresa, $filas, $inventario);
                $this->actualizar(['total' => $total, 'preparacion' => json_encode($preparacion, JSON_THROW_ON_ERROR)]);
                if ($this->soloPreparar || $preparacion['filas_existencias'] > 0) {
                    $this->actualizar(['estado' => 'por_confirmar']);
                    Log::info("Importación de productos [{$this->importacion}] pendiente de revisión.");

                    return;
                }
                $filas = $this->prepararArchivo($ruta, $excel)['filas'];
            }
            $bodega = $tarea->id_bodega_apertura === null ? null : (int) $tarea->id_bodega_apertura;
            $cuenta = $tarea->id_cuenta_apertura === null ? null : (int) $tarea->id_cuenta_apertura;
            if ($preparacion['filas_existencias'] > 0 && $tarea->confirmada_en === null) {
                $this->actualizar(['estado' => 'por_confirmar']);
                Log::info("Importación de productos [{$this->importacion}] pendiente de revisión.");

                return;
            }
            $preparador->verificar((int) $tarea->id_empresa, $preparacion, $bodega, $cuenta);
            $this->actualizar([
                'estado' => 'procesando', 'total' => $total, 'error' => null,
                'procesadas_inicio' => $procesadas, 'inicio_progreso' => now(),
            ]);
            $lote = [];
            $inicioLote = $procesadas;
            foreach ($filas as $indice => $fila) {
                if ($indice < $procesadas) {
                    continue;
                }
                $lote[] = $fila;
                if (count($lote) === 25) {
                    $this->guardarLote($tarea, $lote, $inicioLote, $inventario, $movimientos);
                    $inicioLote += count($lote);
                    $lote = [];
                }
            }
            if ($lote !== []) {
                $this->guardarLote($tarea, $lote, $inicioLote, $inventario, $movimientos);
            }
            $this->terminar('completada');
        } catch (ValidationException $error) {
            $this->actualizar(['estado' => 'por_confirmar', 'error' => Str::limit($error->validator->errors()->first(), 255, '')]);
            Log::warning("Importación de productos [{$this->importacion}] requiere revisar los datos de apertura.");
        } finally {
            if ($usuarioAnterior === null) {
                $guardia->forgetUser();
            } else {
                $guardia->setUser($usuarioAnterior);
            }
            Auth::shouldUse($guardiaAnterior);
        }
    }

    public function failed(?Throwable $error): void
    {
        $tipo = $error === null ? 'desconocido' : class_basename($error);
        Log::error("Importación de productos [{$this->importacion}] agotó los intentos del trabajador. Tipo: {$tipo}.");
        $this->terminar('fallida', 'La importación se interrumpió. Puedes volver a cargar el archivo para importar las filas pendientes.');
    }

    /** @return array{total: int, preparacion: array{categorias: array, filas_existencias: int, filas_invalidas: int, incidencias: array, version: int}} */
    public function recalcularPreparacion(int $empresa, LectorExcel $excel, RepositorioInventario $inventario): array
    {
        $ruta = Storage::disk('local')->path(self::ruta($this->importacion, $this->formato));
        try {
            ['total' => $total, 'filas' => $filas] = $this->leerArchivoParaImportar($ruta, $excel);
        } catch (RuntimeException $error) {
            throw ValidationException::withMessages(['archivo' => $error->getMessage()]);
        }

        return ['total' => $total, 'preparacion' => $this->prepararCatalogos($empresa, $filas, $inventario)];
    }

    /** @return array{total: int, filas: Generator<int, list<string|null>>} */
    private function leerArchivoParaImportar(string $ruta, LectorExcel $excel): array
    {
        $archivo = $this->prepararArchivo($ruta, $excel);
        if ($archivo['total'] > 20000) {
            throw new RuntimeException('La importación admite hasta 20.000 filas.');
        }
        if ($archivo['total'] === 0) {
            throw new RuntimeException('El archivo no contiene filas de productos.');
        }

        return $archivo;
    }

    /** @return array{total: int, filas: Generator<int, list<string|null>>} */
    private function prepararArchivo(string $ruta, LectorExcel $excel): array
    {
        if ($this->formato === 'xlsx') {
            ['total' => $total, 'filas' => $filas, 'fechasDesde1904' => $fechasDesde1904] = $excel->leer($ruta, static function (array $encabezados): array {
                $columnas = LectorExcel::mapearColumnas($encabezados, [
                    'codigo' => ['codigo'],
                    'nombre' => ['nombre'],
                    'unidad' => ['unidad', 'unidad_de_medida', 'medida'],
                    'tipo_producto' => ['tipo_de_producto', 'tipo_producto', 'producto'],
                    'precio_venta' => ['precio_de_venta', 'precio_venta'],
                    'codigo_barras' => ['codigo_de_barras', 'codigo_barras', 'codigo_barra'],
                    'descripcion' => ['descripcion'],
                    'marca' => ['marca'],
                    'categoria' => ['categoria'],
                    'fecha_vencimiento' => ['fecha_de_vencimiento', 'fecha_vencimiento', 'fecha_expiracion', 'fecha_de_expiracion', 'vencimiento', 'expiracion'],
                    'registro_sanitario' => ['registro_sanitario'],
                    'fabricante' => ['fabricante'],
                    'codigo_externo' => ['codigo_externo', 'codigo_esterno'],
                    'id_producto_externo' => ['id_de_producto_externo', 'id_producto_externo', 'id_codigo_externo'],
                    'sistema_externo' => ['sistema_externo', 'origen_externo'],
                    'codigo_qr' => ['codigo_qr', 'qr'],
                    'cantidad_inicial' => ['cantidad_inicial', 'cantidad', 'existencia_inicial'],
                    'costo_unitario_inicial' => ['costo_unitario_inicial', 'costo_unitario', 'costo_inicial', 'precio_compra'],
                ]);

                return array_diff(['codigo', 'nombre', 'unidad'], $columnas) === [] ? $columnas : [];
            }, 'No se encontró una hoja con Código, Nombre y Unidad. Usa la plantilla Excel de productos.', omitirVacias: true);

            return ['total' => $total, 'filas' => $this->ordenarFilasExcel($filas, $fechasDesde1904)];
        }

        $total = 0;
        foreach ($this->filasCsv($ruta) as $fila) {
            if (++$total > 20000) {
                break;
            }
        }

        return ['total' => $total, 'filas' => $this->filasCsv($ruta)];
    }

    /** @return Generator<int, list<string|null>> */
    private function ordenarFilasExcel(Generator $filas, bool $fechasDesde1904): Generator
    {
        $columnas = $this->columnas();
        foreach ($filas as $fila) {
            $vencimiento = $fila['fecha_vencimiento'] ?? '';
            if (preg_match('/\A[0-9]{1,7}(?:\.0+)?\z/', $vencimiento)) {
                $dias = (int) $vencimiento;
                if ($dias <= 2_958_465 && ($fechasDesde1904 || $dias !== 60)) {
                    $base = $fechasDesde1904 ? '1904-01-01' : ($dias < 60 ? '1899-12-31' : '1899-12-30');
                    $fila['fecha_vencimiento'] = (new DateTimeImmutable($base))->modify(sprintf('+%d days', $dias))->format('Y-m-d');
                }
            }
            yield array_map(fn (string $campo): ?string => $fila[$campo] ?? null, $columnas);
        }
    }

    /** @return Generator<int, list<string|null>> */
    private function filasCsv(string $ruta): Generator
    {
        if (! is_file($ruta)) {
            throw new RuntimeException('El archivo de importación ya no está disponible.');
        }
        $archivo = new SplFileObject($ruta);
        $archivo->setCsvControl(';', '"', '');
        $encabezado = $archivo->fgetcsv();
        if (is_array($encabezado)) {
            $encabezado[0] = Str::chopStart($encabezado[0] ?? '', "\xEF\xBB\xBF");
            $encabezado = array_map(fn (?string $columna): string => Str::lower(trim($columna ?? '')), $encabezado);
        }
        if (! in_array($encabezado, [$this->columnas(), array_slice($this->columnas(), 0, -2), self::COLUMNAS, array_slice(self::COLUMNAS, 0, 7)], true)) {
            throw new RuntimeException('La cabecera del CSV debe coincidir con la plantilla de productos y usar punto y coma.');
        }
        while (! $archivo->eof()) {
            $fila = $archivo->fgetcsv();
            if (is_array($fila) && array_filter($fila, fn (?string $valor): bool => trim($valor ?? '') !== '') !== []) {
                yield $fila;
            }
        }
    }

    /** @return list<string> */
    private function columnas(): array
    {
        return [...self::COLUMNAS, ...array_keys(config('inventarios.trazabilidad_producto')), 'cantidad_inicial', 'costo_unitario_inicial'];
    }

    private function cargarCatalogos(int $empresa): array
    {
        $catalogos = [];
        foreach (self::RELACIONES as $campo => $seccion) {
            $catalogos[$campo] = DB::table('inv_'.$seccion)->where('id_empresa', $empresa)
                ->orderBy('activo')->orderByDesc('id')->get(['id', 'nombre', 'activo'])
                ->keyBy(fn (stdClass $registro): string => $this->claveNombre($registro->nombre))->all();
        }

        return $catalogos;
    }

    private function prepararCatalogos(int $empresa, Generator $filas, RepositorioInventario $inventario): array
    {
        $candidatas = [];
        $incidencias = [];
        $filasInvalidas = 0;
        foreach ($filas as $indice => $fila) {
            $error = null;
            $datos = $this->validarFila($fila, $error);
            if ($datos === null) {
                $filasInvalidas++;
                if (count($incidencias) < 15) {
                    $incidencias[] = ['fila' => $indice + 1, 'motivo' => $error];
                }

                continue;
            }
            $candidatas[] = array_intersect_key($datos,
                array_fill_keys(['codigo', 'unidad', 'marca', 'categoria', 'cantidad_inicial'], true));
        }

        return DB::transaction(function () use ($empresa, $candidatas, $incidencias, $filasInvalidas, $inventario): array {
            DB::table('erp_empresas')->where('id', $empresa)->lockForUpdate()->first(['id']);
            $catalogos = $this->cargarCatalogos($empresa);
            $categorias = [];
            $existencias = 0;
            foreach (array_chunk($candidatas, 250) as $lote) {
                $existentes = DB::table('inv_productos')->where('id_empresa', $empresa)->whereIn('codigo', array_column($lote, 'codigo'))
                    ->pluck('codigo')->map(fn (string $codigo): string => Str::upper($codigo))->flip();
                foreach ($lote as $datos) {
                    if ($existentes->has($datos['codigo'])) {
                        continue;
                    }
                    $conExistencias = (float) $datos['cantidad_inicial'] > 0;
                    foreach (self::RELACIONES as $campo => $seccion) {
                        $nombre = $datos[$campo];
                        if ($nombre === null) {
                            continue;
                        }
                        $clave = $this->claveNombre($nombre);
                        $registro = $catalogos[$campo][$clave] ??= $this->encontrarCatalogo($empresa, $seccion, $nombre, $inventario);
                        if ($campo === 'categoria') {
                            $categorias[$registro->id] = $conExistencias || ($categorias[$registro->id] ?? false);
                        }
                    }
                    $existencias += (int) $conExistencias;
                }
            }

            return ['categorias' => $categorias, 'filas_existencias' => $existencias, 'filas_invalidas' => $filasInvalidas,
                'incidencias' => $incidencias, 'version' => PreparacionImportacionProductos::VERSION];
        }, attempts: 3);
    }

    /** @param list<list<string|null>> $lote */
    private function guardarLote(stdClass $tarea, array $lote, int $inicioLote, RepositorioInventario $inventario, Inventario $movimientos): void
    {
        DB::transaction(function () use ($tarea, $lote, $inicioLote, $inventario, $movimientos): void {
            DB::table('erp_empresas')->where('id', $tarea->id_empresa)->lockForUpdate()->first(['id']);
            $consulta = DB::table('inv_importaciones')->where('id', $this->importacion);
            $avance = (clone $consulta)->lockForUpdate()->first(['estado', 'procesadas']);
            if ($avance === null || $avance->estado !== 'procesando' || (int) $avance->procesadas !== $inicioLote) {
                return;
            }
            $catalogos = $this->cargarCatalogos((int) $tarea->id_empresa);
            $conteo = ['importadas' => 0, 'existentes' => 0, 'omitidas' => 0, 'ingresos_iniciales' => 0];
            foreach ($lote as $indice => $fila) {
                $estado = $this->guardarFila($tarea, $fila, $inicioLote + $indice, $inventario, $movimientos, $catalogos);
                if ($estado === 'ingresos_iniciales') {
                    $conteo['importadas']++;
                }
                $conteo[$estado]++;
            }
            $consulta->incrementEach(
                $conteo + ['procesadas' => count($lote)], ['updated_at' => now()],
            );
        }, attempts: 3);
    }

    /** @param list<string|null> $fila */
    private function validarFila(array $fila, ?string &$error = null): ?array
    {
        $columnas = $this->columnas();
        if (count($fila) > count($columnas) || ! mb_check_encoding($fila, 'UTF-8')) {
            $error = 'La fila tiene columnas adicionales o caracteres inválidos.';

            return null;
        }
        $datos = array_combine($columnas, array_pad(array_map(
            fn (?string $valor): ?string => trim($valor ?? '') === '' ? null : trim($valor), $fila,
        ), count($columnas), null));
        $datos['codigo'] = Str::upper($datos['codigo'] ?? '');
        $datos['tipo_producto'] ??= 'producto';
        foreach (array_keys(self::RELACIONES) as $campo) {
            $datos[$campo] = $datos[$campo] === null ? null : Str::squish($datos[$campo]);
        }
        foreach (['precio_venta', 'cantidad_inicial', 'costo_unitario_inicial'] as $campo) {
            if ($datos[$campo] !== null) {
                $decimal = str_replace(',', '.', $datos[$campo]);
                $datos[$campo] = preg_match('/\A[+-]?\d+\.\d+\z/', $decimal)
                    ? rtrim(rtrim($decimal, '0'), '.')
                    : $decimal;
            }
        }
        if (preg_match('/\A-(?:\d+(?:\.\d*)?|\.\d+)\z/', $datos['cantidad_inicial'] ?? '')) {
            $datos['cantidad_inicial'] = '0';
        }
        if (preg_match('/\A\+?(?:\d+(?:\.\d*)?|\.\d+)\z/', $datos['costo_unitario_inicial'] ?? '')
            && (float) $datos['costo_unitario_inicial'] <= 100000) {
            $datos['costo_unitario_inicial'] = number_format((float) $datos['costo_unitario_inicial'], 2, '.', '');
        }
        if (preg_match('/\A[0-9]{2}\/[0-9]{2}\/[0-9]{4}\z/', $datos['fecha_vencimiento'] ?? '')) {
            $fecha = DateTimeImmutable::createFromFormat('!d/m/Y', $datos['fecha_vencimiento']);
            if ($fecha && $fecha->format('d/m/Y') === $datos['fecha_vencimiento']) {
                $datos['fecha_vencimiento'] = $fecha->format('Y-m-d');
            }
        }
        $validacion = Validator::make($datos, [
            'codigo' => ['required', 'max:60'],
            'nombre' => ['required', 'max:255'],
            'unidad' => ['required', 'max:30'],
            'marca' => ['nullable', 'max:100'],
            'categoria' => ['nullable', 'max:100'],
            'tipo_producto' => ['required', Rule::in(array_keys(config('inventarios.tipos_producto')))],
            'precio_venta' => ['nullable', 'numeric', 'decimal:0,2', 'min:0', 'max:1000000'],
            'codigo_barras' => ['nullable', 'max:80'],
            'descripcion' => ['nullable', 'max:500'],
            'cantidad_inicial' => ['nullable', 'numeric', 'decimal:0,3', 'min:0', 'max:1000000'],
            'costo_unitario_inicial' => ['nullable', 'numeric', 'decimal:0,2', 'min:0', 'max:100000'],
        ] + config('inventarios.reglas_trazabilidad_producto'));
        if ($validacion->fails()) {
            $error = 'Revisa los campos de la fila: '.implode(', ', array_keys($validacion->errors()->messages())).'.';

            return null;
        }

        if ((float) $datos['cantidad_inicial'] > 0) {
            if ($datos['tipo_producto'] !== 'producto' || $datos['categoria'] === null) {
                $error = 'La cantidad inicial requiere un producto inventariable con categoría.';

                return null;
            }
            $cantidad = Cantidad::unidades($datos['cantidad_inicial'], 3);
            $costo = Cantidad::unidades($datos['costo_unitario_inicial'] ?? 0, 4);
            if (intdiv($cantidad * $costo + 50000, 100000) < 1) {
                $error = 'Indica un costo unitario que dé un valor inicial de al menos USD 0,01.';

                return null;
            }
        }

        return $validacion->validated();
    }

    private function guardarFila(stdClass $tarea, array $fila, int $indice, RepositorioInventario $inventario, Inventario $movimientos, array &$catalogos): string
    {
        $datos = $this->validarFila($fila);
        if ($datos === null) {
            return 'omitidas';
        }
        $empresa = (int) $tarea->id_empresa;
        $productos = DB::table('inv_productos')->where('id_empresa', $empresa);
        if ((clone $productos)->where('codigo', $datos['codigo'])->exists()) {
            return 'existentes';
        }
        if ($datos['codigo_barras'] !== null && $productos->where('codigo_barras', $datos['codigo_barras'])->exists()) {
            return 'omitidas';
        }
        try {
            $relaciones = DB::transaction(function () use ($empresa, $inventario, $movimientos, $catalogos, $datos, $tarea, $indice): array {
                $campos = array_diff_key($datos, ['cantidad_inicial' => true, 'costo_unitario_inicial' => true]);
                $resueltos = [];
                foreach (self::RELACIONES as $campo => $seccion) {
                    $nombre = $campos[$campo];
                    if ($nombre === null) {
                        continue;
                    }
                    $clave = $this->claveNombre($nombre);
                    $registro = $catalogos[$campo][$clave] ?? ($tarea->preparacion === null && $tarea->procesadas > 0
                        ? $this->encontrarCatalogo($empresa, $seccion, $nombre, $inventario) : null);
                    if (! $registro?->activo) {
                        throw ValidationException::withMessages([$campo => 'Selecciona un registro activo de tu empresa.']);
                    }
                    $campos['id_'.$campo] = $registro->id;
                    $resueltos[$campo] = [$clave, $registro];
                }
                $producto = $inventario->guardarCatalogo('productos', null, $campos + ['activo' => true]);
                if ((float) $datos['cantidad_inicial'] > 0) {
                    $apertura = (int) $tarea->id_cuenta_apertura;
                    $movimientos->registrar([
                        'tipo' => 'entrada', 'id_producto' => $producto->id, 'id_bodega' => $tarea->id_bodega_apertura,
                        'cantidad' => $datos['cantidad_inicial'], 'costo_unitario' => $datos['costo_unitario_inicial'],
                        'motivo' => 'Ingreso inicial de inventario · '.$producto->codigo,
                        'referencia' => $this->importacion,
                        'clave_operacion' => Uuid::uuid5(Uuid::NAMESPACE_OID, $this->importacion.':'.$indice)->toString(),
                    ], bodegaOrigenExterna: true, cuentaApertura: $apertura);
                }

                return $resueltos;
            });
        } catch (ValidationException $error) {
            if ((float) $datos['cantidad_inicial'] > 0) {
                throw $error;
            }

            return 'omitidas';
        }

        foreach ($relaciones as $campo => [$clave, $registro]) {
            $catalogos[$campo][$clave] = $registro;
        }

        return (float) $datos['cantidad_inicial'] > 0 ? 'ingresos_iniciales' : 'importadas';
    }

    private function encontrarCatalogo(int $empresa, string $seccion, string $nombre, RepositorioInventario $inventario): stdClass
    {
        $consulta = DB::table('inv_'.$seccion)->where('id_empresa', $empresa);
        $registro = (clone $consulta)->where('nombre', $nombre)->orderByDesc('activo')->orderBy('id')->first(['id', 'nombre', 'activo']);
        if ($registro !== null) {
            return $registro;
        }
        $base = Str::upper(Str::limit(Str::slug($nombre), 45, '')) ?: 'IMP-'.substr(hash('sha256', $nombre), 0, 16);
        $codigo = $base;
        for ($sufijo = 2; (clone $consulta)->where('codigo', $codigo)->exists(); $sufijo++) {
            $codigo = $base.'-'.$sufijo;
        }

        return $inventario->guardarCatalogo($seccion, null, compact('codigo', 'nombre') + ['activo' => true]);
    }

    private function claveNombre(string $nombre): string
    {
        return Str::lower(Str::squish($nombre));
    }

    private function actualizar(array $datos): void
    {
        DB::table('inv_importaciones')->where('id', $this->importacion)->update($datos + ['updated_at' => now()]);
    }

    private function terminar(string $estado, ?string $error = null): void
    {
        $actualizadas = DB::table('inv_importaciones')->where('id', $this->importacion)
            ->whereNotIn('estado', ['completada', 'fallida', 'por_confirmar'])
            ->when($estado === 'completada', fn ($consulta) => $consulta->where('estado', 'procesando')->whereColumn('procesadas', 'total'))
            ->update(['estado' => $estado, 'error' => $error, 'updated_at' => now()]);
        if ($actualizadas > 0) {
            Log::log($estado === 'fallida' ? 'warning' : 'info', "Importación de productos [{$this->importacion}] finalizó con estado {$estado}.");
            Storage::disk('local')->delete(self::ruta($this->importacion, $this->formato));
        }
    }
}
