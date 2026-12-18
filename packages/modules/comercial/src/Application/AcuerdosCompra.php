<?php

namespace Aitrol\Comercial\Application;

use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Illuminate\Database\Query\Builder;
use Illuminate\Pagination\LengthAwarePaginator;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use stdClass;

final readonly class AcuerdosCompra
{
    public function __construct(private EmpresaActiva $empresa, private ContextoOperativo $contexto, private DocumentosComerciales $documentos) {}

    private function acuerdos(): Builder
    {
        return DB::table('com_acuerdos_compra')->where('com_acuerdos_compra.id_empresa', $this->empresa->id())->where('com_acuerdos_compra.id_sucursal', $this->contexto->sucursal()->id);
    }

    private function consulta(): Builder
    {
        return $this->acuerdos()->join('erp_proveedores as p', fn ($q) => $q->on('p.id_empresa', '=', 'com_acuerdos_compra.id_empresa')->on('p.id', '=', 'com_acuerdos_compra.id_proveedor'))
            ->select('com_acuerdos_compra.*', 'p.nombre as proveedor');
    }

    private function acuerdo(int $id): stdClass
    {
        return $this->acuerdos()->where('id', $id)->lockForUpdate()->first() ?? abort(404);
    }

    private function proveedor(int $id): void
    {
        if (! DB::table('erp_proveedores')->where('id_empresa', $this->empresa->id())->where('id', $id)->where('activo', true)->whereNull('deleted_at')->exists()) {
            throw ValidationException::withMessages(['id_proveedor' => 'Selecciona un proveedor activo de la empresa.']);
        }
    }

    public function listar(string $q, ?string $estado): LengthAwarePaginator
    {
        $patron = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower($q)).'%';

        return $this->consulta()->whereRaw("(lower(com_acuerdos_compra.numero) like ? escape '!' or lower(p.nombre) like ? escape '!')", [$patron, $patron])
            ->when($estado, fn (Builder $consulta) => $consulta->where('com_acuerdos_compra.estado', $estado))->orderByDesc('com_acuerdos_compra.id')->paginate(25)->withQueryString();
    }

    private function ordenes(int $id): Builder
    {
        return DB::table('com_ordenes_acuerdo_compra as v')->join('com_documentos as d', fn ($q) => $q->on('d.id_empresa', '=', 'v.id_empresa')->on('d.id_sucursal', '=', 'v.id_sucursal')->on('d.id', '=', 'v.id_orden'))
            ->where('v.id_empresa', $this->empresa->id())->where('v.id_sucursal', $this->contexto->sucursal()->id)->where('v.id_acuerdo', $id)
            ->where('d.modulo', 'compras')->where('d.tipo', 'ordenes-compra');
    }

    private function lineas(int $id): Collection
    {
        $consumos = $this->ordenes($id)->whereNull('d.anulado_at')->where(fn ($q) => $q->whereNull('d.estado_aprobacion')->orWhere('d.estado_aprobacion', '<>', 'rechazada'))
            ->join('com_lineas as l', fn ($q) => $q->on('l.id_empresa', '=', 'd.id_empresa')->on('l.id_documento', '=', 'd.id'))
            ->groupBy('l.id_producto')->selectRaw('l.id_producto, sum(l.cantidad) as comprometida')->pluck('comprometida', 'id_producto');

        return DB::table('com_lineas_acuerdo_compra')->where('id_empresa', $this->empresa->id())->where('id_acuerdo', $id)->orderBy('id')->get()->map(function (stdClass $linea) use ($consumos): stdClass {
            $linea->comprometida = (int) ($consumos[$linea->id_producto] ?? 0);
            $linea->disponible = max(0, (int) $linea->cantidad - $linea->comprometida);

            return $linea;
        });
    }

    public function detalle(int $id): array
    {
        $acuerdo = $this->consulta()->where('com_acuerdos_compra.id', $id)->first() ?? abort(404);

        return ['acuerdo' => $acuerdo, 'lineas' => $this->lineas($id), 'ordenes' => $this->ordenes($id)->orderByDesc('v.secuencia')->get(['d.id', 'd.numero', 'd.fecha', 'd.total', 'd.estado_aprobacion', 'd.anulado_at', 'v.secuencia'])];
    }

    public function crear(array $datos): int
    {
        return $this->empresa->transaccion(function () use ($datos): int {
            $this->proveedor((int) $datos['id_proveedor']);
            $numero = mb_strtoupper(trim($datos['numero']));
            if (mb_strlen($numero) > 60 || DB::table('com_acuerdos_compra')->where('id_empresa', $this->empresa->id())->where('numero', $numero)->exists()) {
                throw ValidationException::withMessages(['numero' => 'El número del acuerdo debe ser único en la empresa y tener hasta 60 caracteres.']);
            }
            $lineas = $this->documentos->prepararLineas($datos['lineas']);
            $id = DB::table('com_acuerdos_compra')->insertGetId(['id_empresa' => $this->empresa->id(), 'id_sucursal' => $this->contexto->sucursal()->id,
                'id_proveedor' => $datos['id_proveedor'], 'numero' => $numero, 'vigente_desde' => $datos['vigente_desde'], 'vigente_hasta' => $datos['vigente_hasta'],
                'observacion' => $datos['observacion'] ?? null, 'creado_por' => auth()->id(), 'created_at' => now(), 'updated_at' => now()]);
            foreach ($lineas as $linea) {
                DB::table('com_lineas_acuerdo_compra')->insert(array_intersect_key($linea, array_flip(['id_producto', 'descripcion', 'cantidad', 'precio', 'tasa'])) + ['id_empresa' => $this->empresa->id(), 'id_acuerdo' => $id]);
            }

            return $id;
        });
    }

    public function activar(int $id): void
    {
        $this->empresa->transaccion(function () use ($id): void {
            $acuerdo = $this->acuerdo($id);
            abort_unless($acuerdo->estado === 'borrador' && $acuerdo->vigente_hasta >= now('America/Guayaquil')->toDateString(), 409, 'Solo se puede activar un borrador con vigencia pendiente.');
            $this->proveedor((int) $acuerdo->id_proveedor);
            $this->acuerdos()->where('id', $id)->update(['estado' => 'activo', 'activado_por' => auth()->id(), 'activado_at' => now(), 'updated_at' => now()]);
        });
    }

    public function cerrar(int $id, string $motivo): void
    {
        $this->empresa->transaccion(function () use ($id, $motivo): void {
            abort_if($this->acuerdo($id)->estado === 'cerrado', 409, 'El acuerdo ya está cerrado.');
            $this->acuerdos()->where('id', $id)->update(['estado' => 'cerrado', 'cerrado_por' => auth()->id(), 'cerrado_at' => now(), 'motivo_cierre' => $motivo, 'updated_at' => now()]);
        });
    }

    public function liberarOrden(int $id, array $datos): array
    {
        return $this->empresa->transaccion(function () use ($id, $datos): array {
            $acuerdo = $this->acuerdo($id);
            $previa = DB::table('com_ordenes_acuerdo_compra')->where('id_empresa', $acuerdo->id_empresa)->where('clave_operacion', $datos['clave_operacion'])->first();
            if ($previa) {
                abort_unless((int) $previa->id_acuerdo === $id && (int) $previa->id_sucursal === (int) $acuerdo->id_sucursal, 409, 'La referencia de operación ya está en uso.');

                return [(int) $previa->id_orden, false];
            }
            $hoy = now('America/Guayaquil')->toDateString();
            abort_unless($acuerdo->estado === 'activo' && $hoy >= $acuerdo->vigente_desde && $hoy <= $acuerdo->vigente_hasta, 409, 'El acuerdo debe estar activo y vigente.');
            if ($datos['fecha'] < $acuerdo->vigente_desde || $datos['fecha'] > $acuerdo->vigente_hasta) {
                throw ValidationException::withMessages(['fecha' => 'La orden debe emitirse dentro de la vigencia del acuerdo.']);
            }
            $lineas = $this->lineas($id)->keyBy('id');
            $orden = [];
            foreach ($datos['cantidades'] as $idLinea => $valor) {
                $linea = $lineas->get($idLinea);
                $cantidad = Cantidad::unidades($valor ?? 0, 3);
                if (! $linea || $cantidad > $linea->disponible) {
                    throw ValidationException::withMessages(['cantidades.'.$idLinea => 'La cantidad solicitada supera el saldo disponible o la línea no pertenece al acuerdo.']);
                }
                if ($cantidad > 0) {
                    $orden[] = ['id_producto' => $linea->id_producto, 'descripcion' => $linea->descripcion, 'cantidad' => Cantidad::decimal($cantidad, 3),
                        'precio' => Cantidad::decimal((int) $linea->precio, 4), 'tasa' => Cantidad::decimal((int) $linea->tasa, 2)];
                }
            }
            if ($orden === []) {
                throw ValidationException::withMessages(['cantidades' => 'Indica al menos una cantidad mayor que cero.']);
            }
            $secuencia = (int) DB::table('com_ordenes_acuerdo_compra')->where('id_empresa', $acuerdo->id_empresa)->where('id_sucursal', $acuerdo->id_sucursal)->where('id_acuerdo', $id)->max('secuencia') + 1;
            $documento = $this->documentos->registrar('compras', 'ordenes-compra', ['numero' => sprintf('AC-%d-%03d', $id, $secuencia), 'fecha' => $datos['fecha'],
                'id_tercero' => $acuerdo->id_proveedor, 'lineas' => $orden, 'observacion' => 'Acuerdo marco '.$acuerdo->numero]);
            DB::table('com_ordenes_acuerdo_compra')->insert(['id_orden' => $documento->id, 'id_empresa' => $acuerdo->id_empresa, 'id_sucursal' => $acuerdo->id_sucursal,
                'id_acuerdo' => $id, 'clave_operacion' => $datos['clave_operacion'], 'secuencia' => $secuencia]);

            return [(int) $documento->id, true];
        });
    }
}
