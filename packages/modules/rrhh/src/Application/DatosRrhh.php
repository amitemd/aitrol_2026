<?php

namespace Aitrol\Rrhh\Application;

use App\Services\ContextoOperativo;
use App\Services\EmpresaActiva;
use Closure;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;
use stdClass;

final readonly class DatosRrhh
{
    public function __construct(private EmpresaActiva $empresa, private ContextoOperativo $contexto) {}

    public function tabla(string $tabla): Builder
    {
        $alcance = $this->alcance();

        return DB::table($tabla)
            ->where($tabla.'.id_empresa', $alcance['id_empresa'])
            ->where($tabla.'.id_sucursal', $alcance['id_sucursal']);
    }

    public function procedimientos(string $seccion): Builder
    {
        return $this->tabla('rh_procesos')->where('rh_procesos.seccion', $seccion);
    }

    public function movimientosPrestamo(int $id): Builder
    {
        return $this->tabla('rh_procesos')->whereIn('seccion', ['novedades', 'cobros'])
            ->where('tipo', 'cuota')->where('id_prestamo', $id);
    }

    public function pagosPrestamo(int $id): Builder
    {
        return $this->movimientosPrestamo($id)->where(fn (Builder $q) => $q->whereNotNull('id_nomina')->orWhere('seccion', 'cobros'));
    }

    public function codigoEmpleadoOcupado(string $codigo, ?int $excluir): bool
    {
        return DB::table('rh_empleados')->where('id_empresa', $this->empresa->id())
            ->whereRaw('UPPER(codigo) = ?', [$codigo])->when($excluir !== null, fn (Builder $q) => $q->where('id', '<>', $excluir))->exists();
    }

    public function codigoEmpleadoAutomatico(): string
    {
        $consecutivo = DB::table('rh_empleados')->where('id_empresa', $this->empresa->id())->count() + 1;
        do {
            $codigo = sprintf('EMP-%06d', $consecutivo++);
        } while ($this->codigoEmpleadoOcupado($codigo, null));

        return $codigo;
    }

    public function registro(Builder $consulta, int $id): stdClass
    {
        return $consulta->where($consulta->from.'.id', $id)->first() ?? abort(404);
    }

    public function insertar(string $tabla, array $datos): int
    {
        return (int) DB::table($tabla)->insertGetId($this->alcance() + $datos + [
            'creado_por' => auth()->id(), 'created_at' => now(), 'updated_at' => now(),
        ]);
    }

    public function transaccion(Closure $trabajo, int $intentos = 3): mixed
    {
        return $this->empresa->transaccion($trabajo, $intentos);
    }

    private function alcance(): array
    {
        return [
            'id_empresa' => $this->empresa->id(),
            'id_sucursal' => $this->contexto->sucursal()->id,
        ];
    }

    public static function centavos(int|float|string $importe): int
    {
        [$entero, $fraccion] = array_pad(explode('.', (string) $importe, 2), 2, '');

        return (int) $entero * 100 + (int) str_pad($fraccion, 2, '0');
    }

    public static function importe(int $centavos): string
    {
        return intdiv($centavos, 100).'.'.str_pad((string) ($centavos % 100), 2, '0', STR_PAD_LEFT);
    }
}
