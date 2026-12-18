<?php

namespace App\Services;

use Aitrol\Inventarios\Application\RepositorioInventario;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Schema;
use SensitiveParameter;

final readonly class PanelAdministrativo
{
    public const ORDEN = [
        'indicadores' => ['ventas', 'compras', 'bancos', 'cobrar', 'pagar'],
        'paneles' => ['tendencia', 'alertas', 'accesos', 'productos'],
    ];

    public const GRAFICOS = ['line' => 'Líneas', 'bar' => 'Barras', 'scatter' => 'Dispersión', 'area' => 'Área'];

    public const GRAFICO_INICIAL = 'area';

    public function __construct(private EmpresaActiva $empresa, private MotorRust $rust) {}

    public function preferencias(int $usuario): array
    {
        $personalizable = $this->personalizable();
        $baseRust = $personalizable && $this->usaPreferenciasRust() ? $this->basePreferenciasRust() : null;
        if ($baseRust !== null) {
            return $this->procesarPreferencias('leer', [], [
                'base' => $baseRust,
                'empresa' => $this->empresa->id(),
                'usuario' => $usuario,
            ]);
        }

        $fila = $personalizable ? DB::table('dashboard_preferencias')
            ->where('id_empresa', $this->empresa->id())->where('id_usuario', $usuario)->first() : null;
        $guardado = $fila ? json_decode($fila->distribucion, true) : [];
        if ($this->usaPreferenciasRust()) {
            return $this->procesarPreferencias('leer', [
                'distribucion' => $guardado,
                'grafico' => $fila->grafico ?? null,
            ]);
        }
        $distribucion = [];
        foreach (self::ORDEN as $grupo => $ids) {
            $vigentes = array_intersect($guardado[$grupo] ?? [], $ids);
            $distribucion[$grupo] = array_values(array_unique([...$vigentes, ...$ids]));
        }

        return [
            'distribucion' => $distribucion,
            'grafico' => isset(self::GRAFICOS[$fila->grafico ?? '']) ? $fila->grafico : self::GRAFICO_INICIAL,
        ];
    }

    /**
     * @param  array{distribucion: array<string, list<string>>, grafico: string}  $datos
     */
    public function guardarPreferencias(int $usuario, array $datos): void
    {
        $empresa = $this->empresa->id();
        if ($this->usaPreferenciasRust()) {
            $baseRust = $this->basePreferenciasRust();
            if ($baseRust !== null) {
                $this->procesarPreferencias('guardar', $datos, [
                    'base' => $baseRust,
                    'empresa' => $empresa,
                    'usuario' => $usuario,
                ]);

                return;
            }
            $datos = $this->procesarPreferencias('guardar', $datos);
        }

        DB::table('dashboard_preferencias')->upsert([[
            'id_empresa' => $empresa,
            'id_usuario' => $usuario,
            'distribucion' => json_encode($datos['distribucion'], JSON_THROW_ON_ERROR),
            'grafico' => $datos['grafico'],
        ]], ['id_empresa', 'id_usuario'], ['distribucion', 'grafico']);
    }

    private function usaPreferenciasRust(): bool
    {
        return config('app.rust_preferencias_panel') && $this->rust->disponible();
    }

    /**
     * @param  array{distribucion?: mixed, grafico?: ?string}  $datos
     * @param  array<string, mixed>  $contexto
     * @return array{distribucion: array<string, list<string>>, grafico: string}
     */
    private function procesarPreferencias(string $modo, array $datos, #[SensitiveParameter] array $contexto = []): array
    {
        $resultado = $this->rust->ejecutar('preferencias-panel', [
            'modo' => $modo,
            'orden' => self::ORDEN,
            'graficos' => array_keys(self::GRAFICOS),
            'preferencias' => $datos,
        ] + $contexto);
        abort_unless($resultado->successful(), 503, 'El panel no pudo procesar las preferencias.');

        $preferencias = json_decode($resultado->output(), true);
        abort_unless(is_array($preferencias['distribucion'] ?? null) && is_string($preferencias['grafico'] ?? null), 503, 'El panel no pudo procesar las preferencias.');
        abort_if(isset($contexto['base']) && ($preferencias['almacenamiento'] ?? null) !== 'mysql', 503, 'El motor de Rust no confirmó la operación en MariaDB.');

        return ['distribucion' => $preferencias['distribucion'], 'grafico' => $preferencias['grafico']];
    }

    /** @return array{host: string, puerto: int, base: string, usuario: string, clave: string}|null */
    private function basePreferenciasRust(): ?array
    {
        return config('app.rust_preferencias_mysql') ? $this->rust->configuracionMysqlLocal() : null;
    }

    public function personalizable(): bool
    {
        return Schema::hasTable('dashboard_preferencias');
    }

    public function datos(int $periodo, int $sucursal): array
    {
        $indicadores = [];
        $series = [];
        $alertas = [];
        $accesos = [];
        $acciones = [];
        $fecha = now('America/Guayaquil')->toDateString();
        $desde = "$periodo-01-01";
        $hasta = "$periodo-12-31";
        $meses = array_map(fn (int $mes): string => CarbonImmutable::create($periodo, $mes, 1)
            ->locale(app()->getLocale())->isoFormat('MMM'), range(1, 12));

        foreach (['ventas' => ['Ventas netas', 'bi-cart-check'], 'compras' => ['Compras netas', 'bi-bag-check']] as $modulo => [$titulo, $icono]) {
            $ruta = "$modulo.reportes.index";
            if (! $this->permite($ruta)) {
                continue;
            }
            $mensual = [];
            if (Schema::hasColumn('com_documentos', 'id_sucursal')) {
                $mensual = $this->mensual($modulo, $sucursal, $desde, $hasta);
                $series[] = [
                    'id' => $modulo,
                    'titulo' => __($titulo),
                    'valores' => array_map(fn (int $valor): float => $valor / 100, $mensual ?: array_fill(0, count($meses), 0)),
                ];
            }
            $valores = $mensual === [] ? [] : ['USD' => array_sum($mensual)];
            $indicadores[$modulo] = [$titulo, $icono, $valores, (string) $periodo, route($ruta, compact('desde', 'hasta'))];
        }

        if ($this->permite('caja-bancos.cuentas.index')) {
            $saldos = Schema::hasColumn('cb_cuentas', 'id_sucursal')
                ? DB::table('cb_cuentas')->where('id_empresa', $this->empresa->id())->where('id_sucursal', $sucursal)
                    ->where('activo', true)->selectRaw('moneda, SUM(saldo) AS saldo')->groupBy('moneda')
                    ->orderBy('moneda')->pluck('saldo', 'moneda')->all()
                : [];
            $indicadores['bancos'] = ['Caja y bancos', 'bi-bank', $saldos, $fecha, route('caja-bancos.cuentas.index')];
        }

        foreach (['cobrar' => ['Cartera vencida', 'bi-receipt'], 'pagar' => ['Cuentas por pagar', 'bi-wallet2']] as $tipo => [$titulo, $icono]) {
            if (! Gate::allows('permiso', [VickyReportes::PERMISOS[$tipo], 'leer'])) {
                continue;
            }
            $tabla = "vicky_cartera_$tipo";
            $valores = [];
            $nota = __('Fuente de cartera pendiente de conectar');
            if (config("services.vicky.cartera_$tipo") && (Schema::hasTable($tabla) || Schema::hasView($tabla))) {
                $consulta = DB::table($tabla)->where('id_empresa', $this->empresa->id())->where('saldo_centavos', '>', 0);
                if ($tipo === 'cobrar') {
                    $consulta->where('fecha_vencimiento', '<', $fecha);
                }
                $valores = $consulta->selectRaw('moneda, SUM(saldo_centavos) AS saldo')->groupBy('moneda')
                    ->orderBy('moneda')->pluck('saldo', 'moneda')->all() ?: ['USD' => 0];
                $nota = __('Consolidado de empresa').' · '.$fecha;
            }
            $indicadores[$tipo] = [$titulo, $icono, $valores, $nota, null];
        }

        if ($this->permite('inventarios.existencias.index') && Schema::hasColumn('inv_bodegas', 'id_sucursal') && Schema::hasTable('inv_existencias')) {
            $filtros = ['bajo_minimo' => true];
            $cantidad = app(RepositorioInventario::class)->listar('existencias', $filtros + ['per_page' => 1])->total();
            $alertas[] = ['Existencias en mínimo o por debajo', $cantidad, route('inventarios.existencias.index', $filtros)];
        }
        if ($this->permite('caja-bancos.cierres.index') && Schema::hasTable('cb_cierres') && Schema::hasColumn('cb_cuentas', 'id_sucursal')) {
            $cantidad = DB::table('cb_cierres as c')->join('cb_cuentas as a', fn ($join) => $join
                ->on('a.id', '=', 'c.id_cuenta')->on('a.id_empresa', '=', 'c.id_empresa'))
                ->where('a.id_empresa', $this->empresa->id())->where('a.id_sucursal', $sucursal)
                ->whereNull('c.cerrado_at')->count();
            $alertas[] = ['Cajas con cierre pendiente', $cantidad, route('caja-bancos.cierres.index')];
        }

        foreach ([
            'ventas.documentos.index' => ['Ventas', 'bi-cart-check'],
            'compras.ordenes-compra.index' => ['Órdenes de compra', 'bi-clipboard-check'],
            'caja-bancos.cuentas.index' => ['Caja y bancos', 'bi-bank'],
            'inventarios.productos.index' => ['Productos', 'bi-box-seam'],
            'clientes.index' => ['Clientes', 'bi-people'],
        ] as $ruta => [$titulo, $icono]) {
            if ($this->permite($ruta)) {
                $accesos[$ruta] = [$titulo, $icono];
            }
        }
        foreach ([
            'ventas.documentos' => ['Nueva factura', 'bi-cart-plus'],
            'compras.ordenes-compra' => ['Nueva orden de compra', 'bi-clipboard-plus'],
            'caja-bancos.movimientos' => ['Nuevo movimiento', 'bi-cash-stack'],
        ] as $ruta => [$titulo, $icono]) {
            if (Route::has($ruta.'.create') && Gate::allows('permiso', [$ruta.'.index', 'escribir'])) {
                $acciones[$ruta.'.create'] = [$titulo, $icono];
            }
        }

        return compact('indicadores', 'series', 'meses', 'alertas', 'accesos', 'acciones');
    }

    private function permite(string $ruta): bool
    {
        return Route::has($ruta) && Gate::allows('permiso', [$ruta, 'leer']);
    }

    /** @return list<int> */
    private function mensual(string $modulo, int $sucursal, string $desde, string $hasta): array
    {
        $conexion = DB::connection();
        $mes = $conexion->getDriverName() === 'pgsql' ? 'EXTRACT(MONTH FROM fecha)' : 'SUBSTR(fecha, 6, 2)';
        $filas = $conexion->table('com_documentos')->where('id_empresa', $this->empresa->id())
            ->where('id_sucursal', $sucursal)->where('modulo', $modulo)->whereNull('anulado_at')
            ->whereBetween('fecha', [$desde, $hasta])->whereIn('tipo', ['documentos', 'notas-debito', 'notas-credito'])
            ->where(fn (Builder $q) => $q->where('tipo', '<>', 'notas-debito')
                ->orWhereNull('datos_factura->nota_debito_aplicada')->orWhere('datos_factura->nota_debito_aplicada', '1'))
            ->select('tipo')->selectRaw("$mes AS mes, SUM(total) AS importe")
            ->groupBy('tipo', 'mes')->get();
        if ($filas->isEmpty()) {
            return [];
        }

        $meses = array_fill(0, 12, 0);
        foreach ($filas as $fila) {
            $meses[(int) $fila->mes - 1] += $fila->tipo === 'notas-credito' ? -(int) $fila->importe : (int) $fila->importe;
        }

        return $meses;
    }
}
