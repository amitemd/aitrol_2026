<?php

namespace App\Services;

use Aitrol\Clientes\Infrastructure\Persistence\CarteraClientes;
use Aitrol\Comercial\Application\DocumentosComerciales;
use Aitrol\Proveedores\Infrastructure\Persistence\CarteraProveedores;
use Carbon\CarbonImmutable;
use Closure;
use Illuminate\Database\ConnectionInterface;
use Illuminate\Database\Query\Builder;
use Illuminate\Database\QueryException;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Log;

final readonly class VickyReportes
{
    public const PERMISOS = [
        'ventas' => 'ventas.reportes.index',
        'compras' => 'compras.reportes.index',
        'banco' => 'caja-bancos.cuentas.index',
        'cobrar' => 'clientes.reportes.cuentas-por-cobrar',
        'pagar' => 'proveedores.reportes.cuentas-por-pagar',
    ];

    public function __construct(
        private EmpresaActiva $empresa,
        private DocumentosComerciales $documentos,
        private CarteraClientes $clientes,
        private CarteraProveedores $proveedores,
    ) {}

    /** @param array{desde?: string, hasta?: string} $fechas */
    public function consultar(string $tipo, array $fechas, ?string $tercero, ?Closure $alConsultar = null): array
    {
        Gate::authorize('permiso', [self::PERMISOS[$tipo], 'leer']);
        $alConsultar?->__invoke();

        return match ($tipo) {
            'ventas', 'compras' => $this->comercial($tipo, $fechas),
            'banco' => $this->bancos($tercero),
            'cobrar', 'pagar' => $this->cartera($tipo, $fechas, $tercero),
        };
    }

    private function comercial(string $tipo, array $fechas): array
    {
        $datos = $this->documentos->reporte($tipo, $fechas, $this->conexion());
        $titulo = $tipo === 'ventas' ? 'Ventas netas' : 'Compras netas';
        $periodo = $this->periodo($fechas);
        $nombres = [
            'documentos' => $tipo === 'ventas' ? 'Ventas' : 'Compras',
            'notas-debito' => 'Notas de débito',
            'notas-credito' => 'Notas de crédito',
        ];
        $filas = $datos['filas']->filter(fn ($fila): bool => ! $fila->anulado && isset($nombres[$fila->tipo]))
            ->map(fn ($fila): array => [$nombres[$fila->tipo], (int) $fila->cantidad, $this->importe((int) $fila->total)])
            ->values()->all();
        $texto = $filas === [] ? "No hay documentos vigentes en el período {$periodo}."
            : "{$titulo} del {$periodo}: ".$this->importe($datos['neto']).'. Incluye impuestos y ajusta las notas de crédito y débito vigentes.';
        $filas[] = ['Total neto', '', $this->importe($datos['neto'])];

        return $this->reporte($texto, "{$titulo} · {$periodo}", ['Documento', 'Cantidad', 'Total'], $filas);
    }

    private function bancos(?string $banco): array
    {
        $consulta = $this->tabla('cb_cuentas')->where('tipo', 'banco')->where('activo', true);
        if ($banco !== null) {
            $consulta->where(function (Builder $query) use ($banco): void {
                $query->whereRaw("banco LIKE ? ESCAPE '!'", [$this->patron($banco)])
                    ->orWhereRaw("nombre LIKE ? ESCAPE '!'", [$this->patron($banco)]);
            });
        }

        $totales = (clone $consulta)->select('moneda')->selectRaw('SUM(saldo) AS saldo')
            ->groupBy('moneda')->orderBy('moneda')->get();
        if ($totales->isEmpty()) {
            return ['respuesta' => 'No encontré cuentas bancarias activas para esa consulta en tu empresa.'];
        }
        $cuentas = $consulta->orderBy('moneda')->orderBy('nombre')->orderBy('id')
            ->limit(101)->get(['banco', 'nombre', 'moneda', 'saldo']);
        $filas = $cuentas->take(100)->map(fn ($cuenta): array => [
            $cuenta->banco ?? '', $cuenta->nombre, $this->importe((int) $cuenta->saldo, $cuenta->moneda),
        ])->all();
        $saldos = $totales->map(fn ($total): string => $this->importe((int) $total->saldo, $total->moneda))->implode(' · ');
        $detalle = $cuentas->count() > 100 ? ' El detalle muestra las primeras 100 cuentas.' : '';

        return $this->reporte("Saldo en libros de cuentas bancarias activas: {$saldos}. Fuente: Caja y bancos de Aitrol.{$detalle}",
            'Saldo bancario en libros', ['Banco', 'Cuenta', 'Saldo'], $filas);
    }

    private function cartera(string $tipo, array $fechas, ?string $tercero): array
    {
        $titulo = $tipo === 'cobrar' ? 'Cuentas por cobrar' : 'Cuentas por pagar';
        if (config('services.vicky.cartera_'.$tipo)) {
            try {
                return $this->resumirCartera($this->tabla('vicky_cartera_'.$tipo), $titulo, $fechas, $tercero, 'empresa activa');
            } catch (QueryException $error) {
                Log::warning('vicky.cartera.vista_no_disponible', [
                    'informe' => $tipo,
                    'conexion' => $error->getConnectionName(),
                    'codigo' => $error->getCode(),
                ]);
            }
        }

        $corte = CarbonImmutable::today('America/Guayaquil');
        $facturas = $tipo === 'cobrar'
            ? $this->clientes->facturas($corte, null, null)
            : $this->proveedores->facturas($corte);
        $facturas->select('tercero', 'vencimiento as fecha_vencimiento', 'saldo as saldo_centavos')->selectRaw("'USD' AS moneda");
        $consulta = $facturas->getConnection()->query()->fromSub($facturas, 'cartera_vicky');

        return $this->resumirCartera($consulta, $titulo, $fechas, $tercero, 'sucursal activa') + [
            'sugerencias' => [['titulo' => 'Abrir '.$titulo, 'ruta' => self::PERMISOS[$tipo], 'url' => route(self::PERMISOS[$tipo])]],
        ];
    }

    /** @param array{desde?: string, hasta?: string} $fechas */
    private function resumirCartera(Builder $consulta, string $titulo, array $fechas, ?string $tercero, string $alcance): array
    {
        $consulta->where('saldo_centavos', '>', 0);
        if ($fechas !== []) {
            $consulta->whereBetween('fecha_vencimiento', [$fechas['desde'], $fechas['hasta']]);
        }
        if ($tercero !== null) {
            $consulta->whereRaw("LOWER(tercero) LIKE LOWER(?) ESCAPE '!'", [$this->patron($tercero)]);
            $coincidencias = (clone $consulta)->select('tercero')->distinct()->orderBy('tercero')->limit(2)->pluck('tercero');
            if ($coincidencias->count() > 1) {
                return [
                    'respuesta' => 'Hay más de un tercero con ese nombre. Escribe la razón social completa para precisar la consulta.',
                    'estado_informe' => 'rejected',
                ];
            }
        }
        $totales = (clone $consulta)->select('moneda')->selectRaw('SUM(saldo_centavos) AS saldo')
            ->groupBy('moneda')->orderBy('moneda')->get();
        if ($totales->isEmpty()) {
            return ['respuesta' => "No encontré saldos pendientes en {$titulo} para ese filtro en la {$alcance}."];
        }
        $detalle = $consulta->select('tercero', 'moneda', 'fecha_vencimiento')->selectRaw('SUM(saldo_centavos) AS saldo')
            ->groupBy('tercero', 'moneda', 'fecha_vencimiento')->orderBy('fecha_vencimiento')
            ->orderBy('tercero')->orderBy('moneda')->limit(101)->get();
        $filas = $detalle->take(100)->map(fn ($fila): array => [
            $fila->tercero, $fila->fecha_vencimiento ?? 'Sin fecha', $this->importe((int) $fila->saldo, $fila->moneda),
        ])->all();
        $saldos = $totales->map(fn ($total): string => $this->importe((int) $total->saldo, $total->moneda))->implode(' · ');
        $periodo = $fechas === [] ? 'todos los vencimientos' : 'vencimientos del '.$this->periodo($fechas);
        $limite = $detalle->count() > 100 ? ' El detalle muestra las primeras 100 filas.' : '';

        return $this->reporte("{$titulo} de la {$alcance}, {$periodo}. Saldo pendiente actual: {$saldos}.{$limite}", "{$titulo} · {$periodo}",
            ['Tercero', 'Vencimiento', 'Pendiente'], $filas);
    }

    public function tablaOperativa(string $fuente): Builder
    {
        $tabla = config("vicky-reportes.{$fuente}.tabla");
        abort_unless(is_string($tabla), 404);

        if ($fuente === 'pacientes') {
            return $this->pacientes($tabla);
        }
        $consulta = $this->tabla($tabla);
        if ($fuente !== 'clientes') {
            return $consulta;
        }
        $clientes = $consulta->join('personas as persona', 'persona.id', '=', 'erp_clientes.id_persona')
            ->join('tipos_identificacion as tipo', 'tipo.id', '=', 'persona.id_tipo_identificacion')
            ->select('erp_clientes.id', 'erp_clientes.activo', 'erp_clientes.created_at', 'erp_clientes.deleted_at',
                'tipo.codigo as tipo_identificacion', 'persona.identificacion', 'persona.email', 'persona.telefono', 'persona.direccion')
            ->selectRaw("TRIM(CONCAT(persona.nombre, ' ', COALESCE(persona.apellido, ''))) AS nombre");

        return $consulta->getConnection()->query()->fromSub($clientes, 'clientes');
    }

    private function pacientes(string $vista): Builder
    {
        $conexion = $this->conexion();
        $esquema = $conexion->getSchemaBuilder();
        if ($esquema->hasTable($vista) || $esquema->hasView($vista)) {
            return $this->tabla($vista);
        }
        $empresa = $this->empresa->id();
        $vinculos = $conexion->table('amb_pacientes')->where('id_empresa', $empresa)
            ->select('id_persona')->selectRaw('created_at as fecha_registro')
            ->unionAll($conexion->table('hosp_estancias')->where('id_empresa', $empresa)
                ->select('id_persona')->selectRaw('ingreso_at as fecha_registro'));
        $registro = $conexion->query()->fromSub($vinculos, 'vinculos')
            ->join('personas as persona', 'persona.id', '=', 'vinculos.id_persona')
            ->selectRaw("persona.identificacion AS codigo, TRIM(CONCAT(persona.nombre, ' ', COALESCE(persona.apellido, ''))) AS nombre, 'activo' AS estado, MIN(vinculos.fecha_registro) AS fecha_registro")
            ->groupBy('persona.id', 'persona.identificacion', 'persona.nombre', 'persona.apellido');

        return $conexion->query()->fromSub($registro, 'pacientes');
    }

    private function tabla(string $tabla): Builder
    {
        return $this->conexion()->table($tabla)->where($tabla.'.id_empresa', $this->empresa->id());
    }

    private function conexion(): ConnectionInterface
    {
        $conexion = config('database.default');

        return DB::connection(match (config("database.connections.{$conexion}.driver")) {
            'sqlite' => 'vicky_sqlite',
            'pgsql' => 'vicky_pgsql',
            default => 'vicky_mysql',
        });
    }

    private function patron(string $texto): string
    {
        return '%'.strtr($texto, ['!' => '!!', '%' => '!%', '_' => '!_']).'%';
    }

    private function periodo(array $fechas): string
    {
        return $fechas['desde'].' al '.$fechas['hasta'];
    }

    private function importe(int $centavos, string $moneda = 'USD'): string
    {
        return $moneda.' '.number_format($centavos / 100, 2, '.', ',');
    }

    private function reporte(string $respuesta, string $titulo, array $columnas, array $filas): array
    {
        return ['respuesta' => $respuesta, 'reporte' => compact('titulo', 'columnas', 'filas')];
    }
}
