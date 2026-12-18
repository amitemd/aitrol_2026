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
        if ($origen === 'rrhh.nomina') {
            [$origen, $id] = $this->origenDevengo($id);
        }

        return $this->tabla('co_asientos')->where('origen', $origen)->where('id_origen', $id)->first(['id', 'numero', 'fecha']);
    }

    private function origenDevengo(int $id): array
    {
        $ultimo = $this->datos->tabla('rh_reaperturas')->where('id_nomina', $id)->max('id');

        return $ultimo ? ['rrhh.recierre', (int) $ultimo] : ['rrhh.nomina', $id];
    }

    public function validarReapertura(stdClass $nomina, string $fecha): void
    {
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
        abort_if($nomina->estado !== 'cerrada' || $this->buscar('rrhh.pago', $nomina->id), 409,
            'Solo puedes reabrir una nómina cerrada y sin pago. Corrige diferencias pagadas con una novedad en un mes abierto.');
        abort_if($this->tabla('co_periodos')->where('desde', '<=', $fecha)->where('hasta', '>=', $fecha)->whereNotNull('cerrado_at')->exists(),
            409, 'El período contable está cerrado. Registra una corrección en un período abierto.');
    }

    public function revertirDevengo(int $id, int $revision, string $fecha, string $motivo): void
    {
        $this->libro->revertir($id, ['fecha' => $fecha, 'motivo' => $motivo], ['origen' => 'rrhh.reapertura', 'id_origen' => $revision]);
    }

    public function cobro(int $id, stdClass $prestamo, array $v, int $monto): int
    {
        $asiento = $this->buscar('rrhh.prestamo', $prestamo->id);
        abort_if(! $asiento || $this->tabla('co_asientos')->where('id_reversa_de', $asiento->id)->exists(), 409, 'Contabiliza primero el desembolso del préstamo.');
        abort_if($v['fecha_cobro'] < $asiento->fecha, 409, 'La fecha del cobro debe ser igual o posterior a la entrega efectiva del préstamo.');
        $cartera = $this->tabla('co_lineas')->where('id_asiento', $asiento->id)->where('debe', '>', 0)->value('id_cuenta');
        abort_unless($cartera, 409, 'Verifica la cuenta por cobrar del desembolso.');

        return $this->registrar('rrhh.cobro', $id, $v['fecha_cobro'], "Cobro de préstamo #{$prestamo->id} · ".$v['referencia_cobro'], [
            $this->linea($this->cuenta($v, 'banco', 'activo'), $monto, 0),
            $this->linea($this->cuenta(['cartera' => $cartera], 'cartera', 'activo'), 0, $monto),
        ], 'inversion');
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

    private function registrar(string $origen, int $id, string $fecha, string $concepto, array $lineas, string $flujo = 'operacion'): int
    {
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
        abort_if($this->buscar($origen, $id) !== null, 409, 'El documento ya está contabilizado.');

        $devengo = $origen === 'rrhh.nomina';
        if ($devengo) {
            [$origen, $id] = $this->origenDevengo($id);
        }

        return $this->libro->registrarAutomatico($origen, $id, [
            'fecha' => $fecha, 'concepto' => $concepto, 'referencia' => $origen.'/'.$id,
            'flujo' => $devengo ? null : $flujo,
        ], $lineas)->id;
    }

    public function desembolso(stdClass $p, array $v): int
    {
        return $this->registrar('rrhh.prestamo', $p->id, $v['fecha_desembolso'], "Desembolso {$p->tipo} #{$p->id} · Empleado #{$p->id_empleado} · ".$v['referencia'], [
            $this->linea($this->cuenta($v, 'cartera', 'activo'), $p->importe, 0),
            $this->linea($this->cuenta($v, 'banco', 'activo'), 0, $p->importe),
        ], $p->tipo === 'prestamo' ? 'inversion' : 'operacion');
    }

    public function rectificarDesembolso(stdClass $prestamo, array $entrada): int
    {
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'escribir']);
        $original = $this->tabla('co_asientos')->where('origen', 'rrhh.prestamo')->where('id_origen', $prestamo->id)->lockForUpdate()->first();
        abort_if(! $original || (int) $original->id !== (int) $entrada['asiento_original'] || $original->fecha === $entrada['fecha_desembolso'], 409, 'El asiento cambió o la fecha coincide. Actualiza el plan de cuotas.');
        abort_if($this->datos->pagosPrestamo($prestamo->id)->exists(), 409, 'El préstamo tiene cobros o cuotas aplicadas. Revisa sus movimientos antes de rectificar.');
        if ($this->datos->movimientosPrestamo($prestamo->id)->where('estado', '<>', 'rechazado')->where('inicio', '<', $entrada['fecha_desembolso'])->exists()) {
            throw ValidationException::withMessages(['fecha_desembolso' => 'La fecha de entrega no puede ser posterior a una cuota vigente.']);
        }
        $partidas = $this->tabla('co_lineas')->where('id_asiento', $original->id)->orderBy('id')->get();
        $lineas = $partidas->map(fn (stdClass $fila): array => [
            'id_cuenta' => $fila->id_cuenta, 'debe' => $fila->debe, 'haber' => $fila->haber, 'detalle' => $fila->detalle,
            'id_centro_costo' => $fila->id_centro_costo, 'movimiento_patrimonio' => $fila->movimiento_patrimonio,
        ])->all();
        abort_unless((int) $partidas->sum('debe') === (int) $prestamo->importe && (int) $partidas->sum('haber') === (int) $prestamo->importe, 409, 'Verifica el valor del asiento original y del préstamo.');
        $motivo = 'Rectificación fecha préstamo #'.$prestamo->id.' · asiento '.$original->numero.' · '.$entrada['motivo'];
        $this->libro->revertir($original->id, ['fecha' => $original->fecha, 'motivo' => $motivo], ['origen' => 'rrhh.prestamo.reversion', 'id_origen' => $original->id]);
        $this->tabla('co_asientos')->where('id', $original->id)->update(['origen' => 'rrhh.prestamo.historial', 'id_origen' => $original->id, 'id_usuario_modificacion' => auth()->id(), 'updated_at' => now()]);

        return $this->registrar('rrhh.prestamo', $prestamo->id, $entrada['fecha_desembolso'], $motivo, $lineas, $prestamo->tipo === 'prestamo' ? 'inversion' : 'operacion');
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
        $recierre = $this->tabla('co_asientos')->where('origen', 'rrhh.reapertura')->whereIn('id_origen',
            $this->datos->tabla('rh_reaperturas')->where('id_nomina', $nomina->id)->select('id'))->exists();
        if (! $recierre && ! $manual && ! $seleccion && ! $this->activa($fecha) && $carteras->isEmpty() && $cuotas->whereNotNull('tasa_anual_pb')->isEmpty()) {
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
