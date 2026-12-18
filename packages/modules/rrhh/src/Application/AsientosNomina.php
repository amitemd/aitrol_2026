<?php

namespace Aitrol\Rrhh\Application;

use Aitrol\Contabilidad\Application\LibroContable;
use App\Services\EmpresaActiva;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\ValidationException;
use stdClass;

final readonly class AsientosNomina
{
    public function __construct(private DatosRrhh $datos, private LibroContable $libro, private EmpresaActiva $empresa) {}

    private function tabla(string $tabla): Builder
    {
        return DB::table($tabla)->where('id_empresa', $this->empresa->id());
    }

    public function buscar(string $origen, int $id): ?stdClass
    {
        return $this->tabla('co_asientos')->where('origen', $origen)->where('id_origen', $id)->first(['id', 'numero']);
    }

    public function cuentas(): Collection
    {
        if (! Gate::allows('permiso', ['contabilidad.asientos.index', 'escribir'])) {
            return collect();
        }

        return $this->tabla('co_cuentas')->where('activo', true)->where('auxiliar', true)->orderBy('codigo')->get();
    }

    private function cuenta(array $v, string $campo, string $clase): int
    {
        $id = $this->tabla('co_cuentas')->where('activo', true)->where('auxiliar', true)
            ->where('efectivo', $campo === 'banco')->where('clase', $clase)->where('id', $v[$campo] ?? 0)->lockForUpdate()->value('id');
        if (! $id) {
            throw ValidationException::withMessages([$campo => 'Selecciona una cuenta auxiliar activa de la clase correspondiente.']);
        }

        return $id;
    }

    private function linea(int $cuenta, int $debe, int $haber, ?string $detalle = null): array
    {
        return ['id_cuenta' => $cuenta, 'debe' => $debe, 'haber' => $haber, 'detalle' => $detalle, 'movimiento_patrimonio' => null];
    }

    private function registrar(string $origen, int $id, string $fecha, string $concepto, array $lineas): int
    {
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
        abort_if($this->buscar($origen, $id) !== null, 409, 'El documento ya está contabilizado.');

        return $this->libro->registrarAutomatico($origen, $id, [
            'fecha' => $fecha, 'concepto' => $concepto, 'referencia' => $origen.'/'.$id,
            'flujo' => $origen === 'rrhh.nomina' ? null : 'operacion',
        ], $lineas)->id;
    }

    public function desembolso(stdClass $p, array $v): int
    {
        return $this->registrar('rrhh.prestamo', $p->id, $p->inicio, "Desembolso {$p->tipo} #{$p->id} · Empleado #{$p->id_empleado} · ".$v['referencia'], [
            $this->linea($this->cuenta($v, 'cartera', 'activo'), $p->importe, 0),
            $this->linea($this->cuenta($v, 'banco', 'activo'), 0, $p->importe),
        ]);
    }

    private function activa(string $fecha): bool
    {
        return $this->tabla('co_integraciones')->where('activa', true)->where('fecha_inicio', '<=', $fecha)->exists();
    }

    public function devengar(stdClass $nomina, array $v, bool $manual): void
    {
        $fecha = CarbonImmutable::parse($nomina->periodo)->endOfMonth()->toDateString();
        $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_nomina', $nomina->id)->get();
        $carteras = $this->tabla('co_asientos')->where('origen', 'rrhh.prestamo')->whereIn('id_origen', $cuotas->pluck('id_prestamo'))
            ->selectSub($this->tabla('co_lineas')->whereColumn('id_asiento', 'co_asientos.id')->where('debe', '>', 0)->select('id_cuenta'), 'cuenta')
            ->addSelect('id_origen')->get()->pluck('cuenta', 'id_origen');
        $seleccion = array_filter(array_intersect_key($v, array_flip(['gasto', 'sueldos', 'otros', 'intereses'])));
        if (! $manual && ! $seleccion && ! $this->activa($fecha) && $carteras->isEmpty() && $cuotas->whereNotNull('tasa_anual_pb')->isEmpty()) {
            return;
        }
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
        $roles = $this->datos->tabla('rh_roles')->where('id_nomina', $nomina->id)->get(['ingresos', 'neto']);
        $bruto = $roles->sum('ingresos');
        $neto = $roles->sum('neto');
        $lineas = [$this->linea($this->cuenta($v, 'gasto', 'gasto'), $bruto, 0)];
        foreach ($cuotas->groupBy('id_prestamo') as $id => $filas) {
            if (! isset($carteras[$id])) {
                throw ValidationException::withMessages(['estado' => 'Contabiliza primero el desembolso del préstamo #'.$id.' en Préstamos y anticipos → Cuotas.']);
            }
            $lineas[] = $this->linea($carteras[$id], 0, $filas->sum('importe'), 'Capital préstamo #'.$id);
        }
        $intereses = $cuotas->sum('interes_cuota');
        $otros = $bruto - $neto - $intereses - $cuotas->sum('importe');
        if ($intereses > 0) {
            $lineas[] = $this->linea($this->cuenta($v, 'intereses', 'ingreso'), 0, $intereses);
        }
        if ($otros > 0) {
            $lineas[] = $this->linea($this->cuenta($v, 'otros', 'pasivo'), 0, $otros);
        }
        if ($neto > 0) {
            $lineas[] = $this->linea($this->cuenta($v, 'sueldos', 'pasivo'), 0, $neto, 'Neto de nómina por pagar');
        }
        $this->registrar('rrhh.nomina', $nomina->id, $fecha, 'Devengo de nómina #'.$nomina->id.' · '.substr($fecha, 0, 7), $lineas);
    }

    public function pago(stdClass $nomina, array $v, bool $manual): void
    {
        $devengo = $this->buscar('rrhh.nomina', $nomina->id);
        if (! $devengo && ! $manual && empty($v['banco']) && ! $this->activa(CarbonImmutable::parse($nomina->periodo)->endOfMonth()->toDateString())) {
            return;
        }
        abort_unless($devengo !== null, 409, 'Contabiliza primero el devengo de nómina.');
        $neto = $this->datos->tabla('rh_roles')->where('id_nomina', $nomina->id)->sum('neto');
        if (! $neto) {
            return;
        }
        $pasivo = $this->tabla('co_lineas')->where('id_asiento', $devengo->id)->where('haber', $neto)->where('detalle', 'Neto de nómina por pagar')->value('id_cuenta');
        abort_unless($pasivo !== null, 409, 'Verifica el neto del asiento de nómina.');
        if (empty($v['fecha_pago'])) {
            throw ValidationException::withMessages(['fecha_pago' => 'Indica la fecha real del pago.']);
        }
        $referencia = $manual ? $nomina->referencia_pago : $v['referencia'];
        $this->registrar('rrhh.pago', $nomina->id, $v['fecha_pago'], "Pago nómina #{$nomina->id} · ".$referencia, [
            $this->linea($pasivo, $neto, 0),
            $this->linea($this->cuenta($v, 'banco', 'activo'), 0, $neto),
        ]);
    }
}
