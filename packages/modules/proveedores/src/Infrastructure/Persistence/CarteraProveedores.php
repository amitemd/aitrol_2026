<?php

namespace Aitrol\Proveedores\Infrastructure\Persistence;

use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use stdClass;

final readonly class CarteraProveedores
{
    public function __construct(private EmpresaActiva $empresa, private ContextoOperativo $contexto) {}

    public function facturas(CarbonImmutable $corte, ?string $busqueda = null, ?array $ids = null, ?int $proveedor = null): Builder
    {
        $fecha = $corte->toDateString();
        $fin = $corte->addDay()->startOfDay()->utc();
        $entero = in_array(DB::connection()->getDriverName(), ['mysql', 'mariadb'], true) ? 'SIGNED' : 'BIGINT';
        $facturas = $this->documentos('f', 'documentos')->where('f.fecha', '<=', $fecha)
            ->when($ids !== null, fn (Builder $q) => $q->whereIn('f.id', $ids))
            ->when($proveedor !== null, fn (Builder $q) => $q->where('f.id_proveedor', $proveedor))
            ->where(fn (Builder $query) => $query->whereNull('f.anulado_at')->orWhere('f.anulado_at', '>=', $fin))
            ->join('co_asientos as asiento', fn ($join) => $join->on('asiento.id_empresa', '=', 'f.id_empresa')
                ->on('asiento.id_origen', '=', 'f.id')->where('asiento.origen', 'comercial.documento')
                ->where('asiento.fecha', '<=', $fecha))
            ->leftJoin('erp_proveedores as proveedor', fn ($join) => $join->on('proveedor.id_empresa', '=', 'f.id_empresa')
                ->on('proveedor.id', '=', 'f.id_proveedor'))
            ->when(filled($busqueda), fn (Builder $query) => $query->where(fn (Builder $filtro) => $filtro
                ->whereLike('f.tercero', '%'.$busqueda.'%')->orWhereLike('f.numero', '%'.$busqueda.'%')
                ->orWhereLike('proveedor.nombre', '%'.$busqueda.'%')->orWhereLike('proveedor.identificacion', '%'.$busqueda.'%')));

        $ajustes = $this->documentos('aj')->whereIn('aj.tipo', ['notas-credito', 'notas-debito', 'retenciones'])
            ->when($ids !== null, fn (Builder $q) => $q->whereIn('aj.id_documento_origen', $ids))
            ->whereNotNull('aj.id_documento_origen')->where('aj.fecha', '<=', $fecha)
            ->where(fn (Builder $query) => $query->whereNull('aj.anulado_at')->orWhere('aj.anulado_at', '>=', $fin))
            ->join('co_asientos as asiento_ajuste', fn ($join) => $join->on('asiento_ajuste.id_empresa', '=', 'aj.id_empresa')
                ->on('asiento_ajuste.id_origen', '=', 'aj.id')->where('asiento_ajuste.origen', 'comercial.documento')
                ->where('asiento_ajuste.fecha', '<=', $fecha))
            ->select('aj.id_documento_origen')
            ->selectRaw("SUM(CASE WHEN aj.tipo = 'notas-debito' THEN CAST(aj.total AS $entero) ELSE -CAST(aj.total AS $entero) END) AS valor")
            ->groupBy('aj.id_documento_origen');

        $pagos = $this->pagos($corte)->whereNull('reversa.id')->select('pago.id_factura_compra')
            ->when($ids !== null, fn (Builder $q) => $q->whereIn('pago.id_factura_compra', $ids))
            ->selectRaw("SUM(CAST(pago.importe AS $entero)) AS total")->groupBy('pago.id_factura_compra');

        $detalle = $facturas->leftJoinSub($ajustes, 'ajustes', 'ajustes.id_documento_origen', '=', 'f.id')
            ->leftJoinSub($pagos, 'pagos', 'pagos.id_factura_compra', '=', 'f.id')
            ->select('f.id', 'f.id_proveedor', 'f.numero', 'f.fecha', 'f.total', 'asiento.id as id_asiento')
            ->selectRaw('COALESCE(proveedor.nombre, f.tercero) AS tercero')
            ->selectRaw($this->vencimiento().' AS vencimiento')
            ->selectRaw('COALESCE(ajustes.valor, 0) AS ajustes, COALESCE(pagos.total, 0) AS pagado')
            ->selectRaw("CAST(f.total AS $entero) + COALESCE(ajustes.valor, 0) - COALESCE(pagos.total, 0) AS saldo");

        return DB::query()->fromSub($detalle, 'cartera');
    }

    /** @param Collection<int, stdClass> $documentos */
    public function resumenes(Collection $documentos): Collection
    {
        if ($documentos->isEmpty()) {
            return collect();
        }

        $corte = CarbonImmutable::today('America/Guayaquil');
        $cuentas = $this->facturas($corte, ids: $documentos->pluck('id')->all())->get()->keyBy('id');

        return $documentos->mapWithKeys(function (stdClass $documento) use ($cuentas, $corte): array {
            $cuenta = $cuentas->get($documento->id);
            $estado = match (true) {
                $documento->anulado_at !== null => ['Anulada', 'text-bg-secondary'],
                $documento->fecha > $corte->toDateString() => ['Fecha futura', 'text-bg-secondary'],
                $cuenta === null => ['Sin contabilizar', 'text-bg-secondary'],
                default => null,
            };

            return [$documento->id => $estado === null ? $this->estadoPago($cuenta, $corte) : [
                'estado' => $estado[0], 'clase' => $estado[1], 'saldo' => null, 'pagado' => null,
                'ajustes' => null, 'vencido' => false, 'vencimiento' => null,
            ]];
        });
    }

    public function estadoPago(stdClass $cuenta, CarbonImmutable $corte): array
    {
        $saldo = (int) $cuenta->saldo;
        $pagado = (int) $cuenta->pagado;
        [$estado, $clase] = match (true) {
            $saldo < 0 => ['Saldo a favor', 'text-bg-info'],
            $saldo === 0 && $pagado > 0 => ['Pagada', 'text-bg-success'],
            $saldo === 0 => ['Sin saldo pendiente', 'text-bg-secondary'],
            $pagado > 0 => ['Pago parcial', 'text-bg-primary'],
            default => ['Pendiente', 'text-bg-warning'],
        };

        return compact('estado', 'clase', 'saldo', 'pagado') + [
            'ajustes' => (int) $cuenta->ajustes, 'vencimiento' => $cuenta->vencimiento,
            'vencido' => $saldo > 0 && $cuenta->vencimiento < $corte->toDateString(),
        ];
    }

    public function sinContabilizar(int $proveedor, CarbonImmutable $corte): stdClass
    {
        return $this->documentos('f', 'documentos')->where('f.id_proveedor', $proveedor)
            ->where('f.fecha', '<=', $corte->toDateString())
            ->where(fn (Builder $q) => $q->whereNull('f.anulado_at')->orWhere('f.anulado_at', '>=', $corte->addDay()->startOfDay()->utc()))
            ->whereNotExists(fn (Builder $q) => $q->selectRaw('1')->from('co_asientos as a')
                ->whereColumn('a.id_empresa', 'f.id_empresa')->whereColumn('a.id_origen', 'f.id')
                ->where('a.origen', 'comercial.documento')->where('a.fecha', '<=', $corte->toDateString()))
            ->selectRaw('COUNT(*) as cantidad, COALESCE(SUM(f.total), 0) as total')->first();
    }

    public function factura(int $id, CarbonImmutable $corte): stdClass
    {
        return $this->facturas($corte)->where('id', $id)->first()
            ?? abort(404, 'No se encontró una factura de compra contabilizada y vigente para esta sucursal.');
    }

    public function abonos(CarbonImmutable $corte, array $facturas): Collection
    {
        if ($facturas === []) {
            return collect();
        }
        $consulta = $this->pagos($corte)->whereIn('pago.id_factura_compra', $facturas)
            ->select('pago.id_factura_compra', 'pago.id', 'pago.fecha', 'pago.referencia', 'pago.importe',
                'reversa.id as id_reversa', 'reversa.fecha as revertido', 'reversa.concepto as motivo_reversa');
        foreach (['pago', 'reversa'] as $op) {
            $consulta->leftJoin("co_asientos as a_$op", fn ($join) => $join->on("a_$op.id_empresa", '=', "$op.id_empresa")
                ->on("a_$op.id_origen", '=', "$op.id")->where("a_$op.origen", 'tesoreria.operacion')
                ->where("a_$op.fecha", '<=', $corte->toDateString()))
                ->leftJoin("users as u_$op", fn ($join) => $join->on("u_$op.id", '=', "$op.id_usuario_creacion")
                    ->on("u_$op.id_empresa", '=', "$op.id_empresa"))
                ->addSelect("a_$op.id as id_asiento_$op", "a_$op.numero as asiento_$op", "u_$op.name as usuario_$op");
        }

        return $consulta->orderByDesc('pago.fecha')->orderByDesc('pago.id')->get()->groupBy('id_factura_compra');
    }

    public function pagos(CarbonImmutable $corte): Builder
    {
        return DB::table('cb_operaciones as pago')->where('pago.id_empresa', $this->empresa->id())
            ->where('pago.id_sucursal', $this->contexto->sucursal()->id)
            ->where('pago.tipo', 'egreso')->whereNotNull('pago.id_factura_compra')
            ->whereNull('pago.id_reversa_de')
            ->where('pago.fecha', '<=', $corte->toDateString())
            ->leftJoin('cb_operaciones as reversa', fn ($join) => $join->on('reversa.id_empresa', '=', 'pago.id_empresa')
                ->on('reversa.id_sucursal', '=', 'pago.id_sucursal')
                ->on('reversa.id_reversa_de', '=', 'pago.id')->where('reversa.fecha', '<=', $corte->toDateString()));
    }

    private function documentos(string $alias, ?string $tipo = null): Builder
    {
        return DB::table('com_documentos as '.$alias)->where($alias.'.id_empresa', $this->empresa->id())
            ->where($alias.'.id_sucursal', $this->contexto->sucursal()->id)->where($alias.'.modulo', 'compras')
            ->when($tipo !== null, fn (Builder $query) => $query->where($alias.'.tipo', $tipo));
    }

    private function vencimiento(): string
    {
        $plazo = DB::connection()->getQueryGrammar()->wrap('f.datos_factura->plazo_dias');

        return match (DB::connection()->getDriverName()) {
            'mysql', 'mariadb' => "DATE_ADD(f.fecha, INTERVAL COALESCE(CAST(NULLIF($plazo, 'null') AS SIGNED), 0) DAY)",
            'pgsql' => "f.fecha + COALESCE(CAST($plazo AS INTEGER), 0)",
            'sqlsrv' => "DATEADD(day, COALESCE(TRY_CAST($plazo AS INT), 0), f.fecha)",
            default => "date(f.fecha, printf('%+d days', COALESCE(CAST($plazo AS INTEGER), 0)))",
        };
    }
}
