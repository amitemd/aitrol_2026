<?php

namespace Aitrol\Rrhh\Application;

use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Collection;
use Illuminate\Validation\ValidationException;
use stdClass;

final readonly class Nomina
{
    public function __construct(private DatosRrhh $datos, private AsientosNomina $diario) {}

    public function abrir(string $mes): int
    {
        return $this->datos->transaccion(function () use ($mes): int {
            $periodo = $mes.'-01';
            if ($this->datos->tabla('rh_nominas')->where('periodo', $periodo)->exists()) {
                throw ValidationException::withMessages(['periodo' => 'Ya existe una nómina para ese mes y sucursal.']);
            }

            return $this->datos->insertar('rh_nominas', ['periodo' => $periodo]);
        });
    }

    public function cambiarEstado(int $id, string $accion, ?string $referencia, array $entrada = []): void
    {
        $this->datos->transaccion(function () use ($id, $accion, $referencia, $entrada): void {
            $nomina = $this->datos->registro($this->datos->tabla('rh_nominas'), $id);
            if ($accion === 'devengar') {
                abort_unless(in_array($nomina->estado, ['cerrada', 'pagada'], true), 409, 'Primero cierra la nómina.');
                $this->diario->devengar($nomina, $entrada, true);

                return;
            }
            if ($accion === 'contabilizar_pago') {
                abort_unless($nomina->estado === 'pagada', 409, 'El pago aún no está registrado.');
                $this->diario->pago($nomina, $entrada, true);

                return;
            }
            if ($accion === 'cerrar') {
                abort_unless($nomina->estado === 'borrador', 409, 'Esta nómina ya fue cerrada.');
                $this->cerrar($nomina);
                $this->diario->devengar($nomina, $entrada, false);

                return;
            }

            abort_unless($nomina->estado === 'cerrada', 409, 'Solo se puede confirmar el pago de una nómina cerrada.');
            $this->diario->pago($nomina, $entrada + ['referencia' => $referencia], false);
            $this->datos->tabla('rh_nominas')->where('id', $id)->update([
                'estado' => 'pagada', 'pagada_por' => auth()->id(), 'pagada_at' => now(),
                'referencia_pago' => $referencia, 'updated_at' => now(),
            ]);
        });
    }

    private function cerrar(stdClass $nomina): void
    {
        $mes = CarbonImmutable::parse($nomina->periodo);
        $desde = $mes->toDateString();
        $hasta = $mes->endOfMonth()->toDateString();
        $incidencias = $this->datos->tabla('rh_procesos')->whereIn('seccion', ['novedades', 'decimos'])
            ->whereBetween('inicio', [$desde, $hasta])->whereNull('id_nomina');
        if ((clone $incidencias)->where('estado', 'pendiente')->exists()) {
            throw ValidationException::withMessages(['estado' => 'Resuelve las novedades y beneficios pendientes del mes antes de cerrar.']);
        }
        $aprobadas = $incidencias->where('estado', 'aprobado')->orderBy('id')->get();
        $this->validarCuotas($aprobadas);

        $contratos = $this->datos->tabla('rh_contratos')->join('rh_empleados as empleado', 'empleado.id', '=', 'rh_contratos.id_empleado')
            ->where('rh_contratos.inicio', '<=', $hasta)
            ->where(fn (Builder $q) => $q->whereNull('rh_contratos.fin')->orWhere('rh_contratos.fin', '>=', $desde))
            ->where('empleado.ingreso', '<=', $hasta)
            ->where(fn (Builder $q) => $q->whereNull('empleado.salida')->orWhere('empleado.salida', '>=', $desde))
            ->get(['rh_contratos.*', 'empleado.nombre', 'empleado.ingreso', 'empleado.salida'])->groupBy('id_empleado');
        if ($contratos->isEmpty() || $aprobadas->contains(fn (stdClass $item): bool => ! $contratos->has($item->id_empleado))) {
            throw ValidationException::withMessages(['estado' => 'Verifica que los empleados con novedades tengan contrato vigente durante el mes.']);
        }

        $porEmpleado = $aprobadas->groupBy('id_empleado');
        $recurrentes = $this->datos->procedimientos('conceptos')->where('estado', 'aprobado')->where('activo', true)
            ->where('inicio', '<=', $hasta)->where(fn (Builder $q) => $q->whereNull('fin')->orWhere('fin', '>=', $hasta))
            ->orderBy('id')->get()->groupBy('id_empleado');
        foreach ($contratos as $empleado => $tramos) {
            $base = $tramos->sum(function (stdClass $tramo) use ($desde, $hasta): int {
                $inicio = max($desde, $tramo->inicio, $tramo->ingreso);
                $fin = min($hasta, $tramo->fin ?? $hasta, $tramo->salida ?? $hasta);
                $dias = $fin < $inicio ? 0 : (int) CarbonImmutable::parse($inicio)->diffInDays(CarbonImmutable::parse($fin)) + 1;

                return $tramo->sueldo * $dias;
            });
            $sueldo = intdiv($base + intdiv($mes->daysInMonth, 2), $mes->daysInMonth);
            if ($porEmpleado->get($empleado, collect())->where('es_anticipo', true)->sum('importe') > intdiv($sueldo, 10)) {
                throw ValidationException::withMessages(['estado' => 'Los anticipos superan el 10 % del sueldo del mes. Revisa las cuotas antes de cerrar.']);
            }
            $lineas = [[
                'concepto' => 'Sueldo base proporcional a días calendario', 'tipo' => 'ingreso',
                'importe' => $sueldo,
            ]];
            foreach ($recurrentes->get($empleado, []) as $item) {
                $porcentual = str_ends_with($item->tipo, '-porcentual');
                $lineas[] = [
                    'concepto' => $item->titulo, 'tipo' => str_starts_with($item->tipo, 'descuento-') ? 'descuento' : 'ingreso',
                    'importe' => $porcentual ? intdiv($sueldo * DatosRrhh::centavos($item->cantidad) + 5000, 10000) : (int) $item->importe,
                    'id_concepto' => $item->id,
                ];
            }
            foreach ($porEmpleado->get($empleado, []) as $item) {
                $lineas[] = [
                    'concepto' => $item->titulo,
                    'tipo' => in_array($item->tipo, ['cuota', 'descuento'], true) ? 'descuento' : 'ingreso',
                    'importe' => (int) $item->importe,
                    'id_novedad' => $item->id,
                ] + ($item->tipo === 'cuota' ? ['id_prestamo' => $item->id_prestamo, 'componente' => 'capital'] : []);
                if ($item->tipo === 'cuota' && $item->interes_cuota > 0) {
                    $lineas[] = [
                        'concepto' => 'Interés préstamo #'.$item->id_prestamo, 'tipo' => 'descuento',
                        'importe' => $item->interes_cuota, 'componente' => 'interes', 'id_prestamo' => $item->id_prestamo,
                        'id_novedad' => $item->id,
                    ];
                }
            }
            $conceptos = collect($lineas)->groupBy('tipo');
            $ingresos = (int) $conceptos->get('ingreso', collect())->sum('importe');
            $descuentos = (int) $conceptos->get('descuento', collect())->sum('importe');
            if ($descuentos > $ingresos) {
                throw ValidationException::withMessages(['estado' => 'Hay un rol de pago con descuentos mayores a los ingresos.']);
            }
            $this->datos->insertar('rh_roles', [
                'id_nomina' => $nomina->id, 'id_empleado' => $empleado, 'empleado' => $tramos->first()->nombre,
                'ingresos' => $ingresos, 'descuentos' => $descuentos, 'neto' => $ingresos - $descuentos,
                'lineas' => json_encode($lineas, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE),
            ]);
        }
        $this->datos->tabla('rh_procesos')->whereIn('id', $aprobadas->pluck('id'))->update(['id_nomina' => $nomina->id, 'updated_at' => now()]);
        $this->datos->tabla('rh_nominas')->where('id', $nomina->id)->update([
            'estado' => 'cerrada', 'cerrada_por' => auth()->id(), 'cerrada_at' => now(), 'updated_at' => now(),
        ]);
        foreach ($aprobadas->whereNotNull('id_beneficio')->pluck('id_prestamo')->unique() as $prestamo) {
            $this->ajustarPlan((int) $prestamo, $hasta);
        }
    }

    private function ajustarPlan(int $id, string $hasta): void
    {
        $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $id);
        $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $id);
        $saldo = $prestamo->importe - (clone $cuotas)->whereNotNull('id_nomina')->sum('importe');
        $futuras = $cuotas->whereNull('id_nomina')->whereNull('id_beneficio')->whereIn('estado', ['pendiente', 'aprobado'])
            ->orderBy('inicio')->orderBy('id')->lockForUpdate()->get();
        foreach ($futuras as $fila) {
            $capital = min($saldo, $fila->importe);
            $interes = intdiv($saldo * (int) $fila->tasa_anual_pb + 60000, 120000);
            $saldo -= $capital;
            if ($capital === $fila->importe && $interes === $fila->interes_cuota) {
                continue;
            }
            if ($fila->estado !== 'pendiente' || $fila->tasa_anual_pb === null) {
                throw ValidationException::withMessages(['estado' => 'El abono afecta una cuota manual o aprobada. Revisa el plan antes de cerrar.']);
            }
            $nota = "Ajuste por abono a capital al {$hasta}. Capital anterior USD ".DatosRrhh::importe($fila->importe).' · interés anterior USD '.DatosRrhh::importe($fila->interes_cuota).'.';
            $cambios = $capital === 0
                ? ['estado' => 'rechazado', 'resuelto_por' => auth()->id(), 'resuelto_at' => now()]
                : ['importe' => $capital, 'interes_cuota' => $interes];
            $this->datos->procedimientos('novedades')->where('id', $fila->id)->update($cambios + ['detalle' => $nota, 'updated_at' => now()]);
        }
    }

    private function validarCuotas(Collection $incidencias): void
    {
        $beneficios = $incidencias->where('seccion', 'decimos')->whereIn('tipo', ['decimo-tercero', 'decimo-cuarto', 'utilidades'])->keyBy('id');
        foreach ($incidencias->whereNotNull('id_beneficio') as $abono) {
            $origen = $beneficios->pull($abono->id_beneficio);
            if (! $origen || $origen->id_empleado !== $abono->id_empleado || $origen->inicio !== $abono->inicio
                || $origen->importe < $abono->importe || $abono->interes_cuota || blank($abono->autorizacion_descuento)) {
                throw ValidationException::withMessages(['estado' => 'Revisa el beneficio y la autorización del abono antes de cerrar.']);
            }
        }
        foreach ($incidencias->where('tipo', 'cuota')->groupBy('id_prestamo') as $id => $cuotas) {
            $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos')->where('estado', 'aprobado'), (int) $id);
            $cobrado = $this->datos->procedimientos('novedades')->where('id_prestamo', $id)->whereNotNull('id_nomina')->sum('importe');
            foreach ($cuotas as $cuota) {
                $cuota->es_anticipo = $prestamo->tipo === 'anticipo';
                if ($cuota->id_empleado !== $prestamo->id_empleado || ($cuota->es_anticipo && $cuota->tasa_anual_pb > 0)
                    || (int) $cuota->interes_cuota !== intdiv(($prestamo->importe - $cobrado) * (int) $cuota->tasa_anual_pb + 60000, 120000)) {
                    throw ValidationException::withMessages(['estado' => 'La cuota no corresponde al titular o saldo. Revisa los períodos anteriores.']);
                }
            }
            if ($cobrado + $cuotas->sum('importe') > $prestamo->importe) {
                throw ValidationException::withMessages(['estado' => 'Una cuota de préstamo o anticipo supera el saldo pendiente.']);
            }
        }
    }
}
