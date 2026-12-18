<?php

namespace Aitrol\Rrhh\Infrastructure\Http;

use Aitrol\Rrhh\Application\AsientosNomina;
use Aitrol\Rrhh\Application\DatosRrhh;
use Aitrol\Rrhh\Application\Nomina;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;
use stdClass;

final readonly class PrestamoController
{
    public function __construct(private DatosRrhh $datos, private AsientosNomina $diario) {}

    private function beneficiosDisponibles(stdClass $prestamo): Builder
    {
        return $this->datos->procedimientos('decimos')->where('id_empleado', $prestamo->id_empleado)
            ->whereIn('tipo', ['decimo-tercero', 'decimo-cuarto', 'utilidades', 'vacaciones-pago', 'beneficio'])
            ->where('estado', 'aprobado')->whereNull('id_nomina')->where('inicio', '>=', $prestamo->inicio)
            ->whereNotIn('id', $this->datos->procedimientos('novedades')->whereNotNull('id_beneficio')
                ->where('estado', '<>', 'rechazado')->select('id_beneficio'));
    }

    public function mostrar(int $registro): View
    {
        $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $prestamo->id_empleado);
        $cuotas = $this->datos->movimientosPrestamo($registro)
            ->leftJoin('co_asientos as j', fn ($join) => $join->on('j.id_empresa', '=', 'rh_procesos.id_empresa')
                ->on('j.id_origen', '=', 'rh_procesos.id')->where('j.origen', 'rrhh.cobro'))
            ->select('rh_procesos.*', 'j.id as asiento_id', 'j.numero as asiento_numero')->selectSub($this->datos->tabla('rh_roles')->whereColumn('rh_roles.id_nomina', 'rh_procesos.id_nomina')
            ->whereColumn('rh_roles.id_empleado', 'rh_procesos.id_empleado')->select('id'), 'rol')
            ->orderBy('rh_procesos.inicio')->orderBy('rh_procesos.id')->get();
        $saldo = $prestamo->importe - $cuotas->filter(fn ($fila) => $fila->id_nomina || $fila->seccion === 'cobros')->sum('importe');
        $programado = min($saldo, $cuotas->where('seccion', 'novedades')->whereNull('id_nomina')->whereIn('estado', ['pendiente', 'aprobado'])->sum('importe'));
        $interesPagado = $cuotas->whereNotNull('id_nomina')->sum('interes_cuota');
        $beneficios = $prestamo->estado === 'aprobado' && $prestamo->tipo === 'prestamo' && $saldo > 0
            && Gate::allows('permiso', ['rrhh.decimos.index', 'leer']) && Gate::allows('permiso', ['rrhh.novedades.index', 'escribir'])
            ? $this->beneficiosDisponibles($prestamo)->orderBy('inicio')->orderBy('id')->get() : null;
        $asiento = $this->diario->buscar('rrhh.prestamo', $registro);
        $cuentas = $this->diario->cuentas();

        return view('rrhh::cuotas', compact('prestamo', 'empleado', 'cuotas', 'saldo', 'programado', 'asiento', 'cuentas', 'interesPagado', 'beneficios'));
    }

    private function reservado(int $registro, string $hasta): int
    {
        $cuotas = $this->datos->movimientosPrestamo($registro)
            ->where('estado', '<>', 'rechazado');
        // Conservar el plan hasta el último compromiso aunque se pidan los abonos en orden inverso.
        $compromisos = (clone $cuotas)->where('seccion', 'novedades')->whereNull('id_nomina')->where('inicio', '>', $hasta)
            ->where(fn ($q) => $q->whereNotNull('id_beneficio')->orWhere('estado', 'aprobado')->orWhereNull('tasa_anual_pb'))
            ->get(['inicio', 'interes_cuota']);
        if ($compromisos->contains('interes_cuota', '>', 0)) {
            throw ValidationException::withMessages(['abono' => 'El abono cambiaría intereses ya aprobados. Revisa el plan.']);
        }
        if ($compromisos->isNotEmpty()) {
            $hasta = CarbonImmutable::parse($compromisos->max('inicio'))->endOfMonth()->toDateString();
        }

        return (int) $cuotas->where(fn ($q) => $q->where('seccion', 'cobros')->orWhereNotNull('id_nomina')->orWhere('inicio', '<=', $hasta))->sum('importe');
    }

    public function cobrar(Request $request, int $registro, Nomina $nomina): JsonResponse|RedirectResponse
    {
        $v = $request->validate([
            'fecha_cobro' => ['required', 'date_format:Y-m-d', 'before_or_equal:'.now('America/Guayaquil')->toDateString()],
            'importe' => ['required', 'numeric', 'min:0.01', 'regex:/^\d{1,7}(\.\d{1,2})?$/D'],
            'referencia_cobro' => 'required|string|max:80', 'banco' => 'required|integer',
        ], [
            'referencia_cobro.*' => 'Indica una referencia única de hasta 80 caracteres.',
            'importe.*' => 'Indica un cobro positivo con hasta dos decimales.',
            'fecha_cobro.*' => 'Indica la fecha real del cobro, hasta hoy.',
            'banco.*' => 'Selecciona la caja o el banco receptor.',
        ]);
        $v['referencia_cobro'] = Str::upper(trim($v['referencia_cobro']));
        if (Str::length($v['referencia_cobro']) > 80) {
            throw ValidationException::withMessages(['referencia_cobro' => 'La referencia admite hasta 80 caracteres.']);
        }
        $resultado = $this->datos->transaccion(function () use ($registro, $v, $nomina): array {
            $p = $this->datos->registro($this->datos->procedimientos('prestamos')->where('tipo', 'prestamo')->lockForUpdate(), $registro);
            abort_if($p->estado !== 'aprobado', 409, 'Revisa la aprobación y la fecha de desembolso del préstamo.');
            abort_if(DB::table('rh_procesos')->where('id_empresa', $p->id_empresa)->where('referencia_cobro', $v['referencia_cobro'])->exists(), 409,
                'Ya se registró un cobro con esa referencia.');
            $monto = DatosRrhh::centavos($v['importe']);
            if ($monto > $p->importe - $this->reservado($registro, '1000-01-01')) {
                throw ValidationException::withMessages(['importe' => 'Revisa el saldo y los descuentos ya comprometidos.']);
            }
            $cobro = $this->datos->insertar('rh_procesos', [
                'seccion' => 'cobros', 'tipo' => 'cuota', 'estado' => 'aprobado', 'titulo' => 'Pago externo · préstamo #'.$registro,
                'id_prestamo' => $registro, 'id_empleado' => $p->id_empleado, 'importe' => $monto,
                'inicio' => $v['fecha_cobro'], 'referencia_cobro' => $v['referencia_cobro'],
            ]);
            $asiento = $this->diario->cobro($cobro, $p, $v, $monto);
            $nomina->ajustarPlan($registro, $v['fecha_cobro']);

            return compact('cobro', 'asiento');
        });

        return $request->wantsJson() ? response()->json(['data' => $resultado], 201) : to_route('rrhh.prestamos.cuotas', $registro);
    }

    public function abonar(Request $request, int $registro): JsonResponse|RedirectResponse
    {
        $v = $request->validate([
            'id_beneficio' => 'required|integer|min:1',
            'abono' => ['required', 'numeric', 'min:0.01', 'regex:/^\d{1,7}(\.\d{1,2})?$/D'],
            'autorizacion_abono' => 'required|string|max:120',
        ], [
            'id_beneficio.required' => 'Selecciona un beneficio aprobado.',
            'abono.*' => 'Indica un abono mayor a cero con hasta dos decimales.',
            'autorizacion_abono.required' => 'Indica la referencia de la autorización expresa del empleado.',
        ]);
        $id = $this->datos->transaccion(function () use ($registro, $v): int {
            $p = $this->datos->registro($this->datos->procedimientos('prestamos')->where('tipo', 'prestamo')->lockForUpdate(), $registro);
            abort_unless($p->estado === 'aprobado', 409, 'Primero aprueba el préstamo.');
            $b = $this->datos->registro($this->datos->procedimientos('decimos')->where('id_empleado', $p->id_empleado)->lockForUpdate(), (int) $v['id_beneficio']);
            abort_unless($this->beneficiosDisponibles($p)->where('id', $b->id)->exists(), 409, 'El beneficio ya está comprometido o no está disponible.');
            $mes = CarbonImmutable::parse($b->inicio);
            abort_if($this->datos->tabla('rh_nominas')->where('periodo', $mes->startOfMonth()->toDateString())
                ->whereIn('estado', ['cerrada', 'pagada'])->exists(), 409, 'La nómina del beneficio ya está cerrada.');
            $reservado = $this->reservado($registro, $mes->endOfMonth()->toDateString());
            $abono = DatosRrhh::centavos($v['abono']);
            if ($abono > $b->importe || $reservado + $abono > $p->importe) {
                throw ValidationException::withMessages(['abono' => 'Revisa el importe del beneficio y el capital disponible después de las cuotas comprometidas.']);
            }
            $concepto = config('rrhh.procesos.decimos.tipos.'.$b->tipo);

            return $this->datos->insertar('rh_procesos', [
                'seccion' => 'novedades', 'tipo' => 'cuota', 'id_prestamo' => $registro, 'id_beneficio' => $b->id,
                'titulo' => "Abono · {$concepto} #{$b->id} · préstamo #{$registro}", 'id_empleado' => $p->id_empleado,
                'inicio' => $b->inicio, 'importe' => $abono, 'tasa_anual_pb' => 0, 'autorizacion_descuento' => $v['autorizacion_abono'],
            ]);
        });

        return $request->wantsJson() ? response()->json(['data' => ['abono' => $id]], 201) : to_route('rrhh.prestamos.cuotas', $registro);
    }

    public function desembolsar(Request $request, int $registro): JsonResponse|RedirectResponse
    {
        $entrada = $request->validate([
            'referencia' => 'required|string|max:80', 'banco' => 'required|integer', 'cartera' => 'required|integer',
            'fecha_desembolso' => ['nullable', 'date_format:Y-m-d', 'before_or_equal:'.now('America/Guayaquil')->toDateString()],
        ], ['fecha_desembolso.*' => 'Indica la fecha efectiva de entrega del dinero, hasta hoy.']);
        $asiento = $this->datos->transaccion(function () use ($entrada, $registro): int {
            $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
            abort_unless($prestamo->estado === 'aprobado', 409, 'Primero aprueba el préstamo.');
            $entrada['fecha_desembolso'] ??= $prestamo->inicio;
            if ($entrada['fecha_desembolso'] > now('America/Guayaquil')->toDateString()) {
                throw ValidationException::withMessages(['fecha_desembolso' => 'Indica la fecha efectiva de entrega del dinero, hasta hoy.']);
            }
            if ($this->datos->movimientosPrestamo($registro)->where('estado', '<>', 'rechazado')->where('inicio', '<', $entrada['fecha_desembolso'])->exists()) {
                throw ValidationException::withMessages(['fecha_desembolso' => 'La fecha de entrega no puede ser posterior a una cuota o cobro vigente.']);
            }

            return $this->diario->desembolso($prestamo, $entrada);
        });

        return $request->wantsJson() ? response()->json(['data' => ['asiento' => $asiento]], 201) : to_route('rrhh.prestamos.cuotas', $registro);
    }

    public function rectificarDesembolso(Request $request, int $registro): JsonResponse|RedirectResponse
    {
        $entrada = $request->validate([
            'asiento_original' => 'required|integer|min:1', 'motivo' => 'required|string|max:120',
            'fecha_desembolso' => ['required', 'date_format:Y-m-d', 'before_or_equal:'.now('America/Guayaquil')->toDateString()],
        ], ['fecha_desembolso.*' => 'Indica la fecha efectiva de entrega del dinero, hasta hoy.']);
        $asiento = $this->datos->transaccion(function () use ($entrada, $registro): int {
            $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
            abort_unless($prestamo->estado === 'aprobado', 409, 'El préstamo debe estar aprobado.');

            return $this->diario->rectificarDesembolso($prestamo, $entrada);
        });

        return $request->wantsJson() ? response()->json(['data' => ['asiento' => $asiento]], 201) : to_route('rrhh.prestamos.cuotas', $registro);
    }

    public function programar(Request $request, int $registro): JsonResponse|RedirectResponse
    {
        // El valor calculado es informativo. Solo manda el último campo editado.
        if ($request->input('calcular_por') === 'meses') {
            $request->merge(['cuota_maxima' => null]);
        } elseif ($request->input('calcular_por') === 'cuota') {
            $request->merge(['cuotas' => null]);
        }
        $v = $request->validate([
            'calcular_por' => 'nullable|in:meses,cuota',
            'inicio' => 'required|date_format:Y-m-d', 'autorizacion' => 'required|string|max:120',
            'cuotas' => 'nullable|required_without:cuota_maxima|prohibits:cuota_maxima|integer|between:1,60',
            'cuota_maxima' => ['nullable', 'required_without:cuotas', 'regex:/^\d{1,7}(\.\d{1,2})?$/D', 'numeric', 'min:0.01'],
            'tasa' => ['nullable', 'regex:/^\d{1,3}(\.\d{1,2})?$/D', 'numeric', 'between:0,100'],
        ], [
            'cuotas.prohibits' => 'Indica el plazo o la cuota mensual y deja el otro campo para el cálculo automático.',
            'cuotas.required_without' => 'Indica los meses o la cuota mensual.',
            'cuota_maxima.required_without' => 'Indica los meses o la cuota mensual.',
            'cuotas.*' => 'El plazo debe estar entre 1 y 60 meses.',
            'cuota_maxima.*' => 'Indica una cuota mensual mayor a cero con hasta dos decimales.',
            'tasa.*' => 'Revisa el interés nominal anual.',
        ]);
        $cantidad = $this->datos->transaccion(function () use ($v, $registro): int {
            $p = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
            abort_unless($p->estado === 'aprobado', 409, 'Primero aprueba el préstamo.');
            $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $p->id_empleado);
            $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $registro);
            abort_if((clone $cuotas)->whereNull('id_nomina')->whereIn('estado', ['pendiente', 'aprobado'])->exists(), 409, 'Ya hay cuotas sin aplicar.');
            $capital = $p->importe - $this->datos->pagosPrestamo($registro)->sum('importe');
            abort_if($capital <= 0, 409, 'El capital ya está cubierto.');
            $tasa = DatosRrhh::centavos($v['tasa'] ?? 0);
            $plazo = (int) ($v['cuotas'] ?? 0);
            $tope = DatosRrhh::centavos($v['cuota_maxima'] ?? 0);
            if ($p->tipo === 'anticipo' && $tasa > 0) {
                throw ValidationException::withMessages(['tasa' => 'Un anticipo de remuneración no admite intereses.']);
            }
            $primera = CarbonImmutable::parse($v['inicio']);
            $fechaDesembolso = max($p->inicio, $this->diario->buscar('rrhh.prestamo', $registro)?->fecha ?? $p->inicio);
            $saldo = $capital;
            $plan = [];
            for ($i = 0; $saldo > 0; $i++) {
                $interes = intdiv($saldo * $tasa + 60000, 120000);
                $abono = $plazo ? intdiv($capital, $plazo) + (int) ($i < $capital % $plazo) : min($saldo, $tope - $interes);
                if ($i >= 60 || $abono <= 0 || $plazo > $capital) {
                    throw ValidationException::withMessages(['cuotas' => 'El plan debe reducir el capital y cubrir el saldo en un máximo de 60 meses.']);
                }
                $fecha = $primera->addMonthsNoOverflow($i);
                $inicio = $fecha->toDateString();
                if ($inicio < $fechaDesembolso) {
                    throw ValidationException::withMessages(['inicio' => 'La primera cuota debe ser igual o posterior al desembolso del '.$fechaDesembolso.'.']);
                }
                if ($empleado->salida && $inicio > $empleado->salida) {
                    throw ValidationException::withMessages(['inicio' => "La cuota del {$inicio} supera la fecha de salida del empleado ({$empleado->salida}). Revisa el plazo o la ficha del empleado."]);
                }
                $estado = $this->datos->tabla('rh_nominas')->where('periodo', $fecha->startOfMonth()->toDateString())->whereIn('estado', ['cerrada', 'pagada'])->value('estado');
                if ($estado) {
                    throw ValidationException::withMessages(['inicio' => 'La nómina de '.$fecha->format('Y-m').' está '.$estado.'. Elige un mes abierto o revisa la nómina en RR. HH.']);
                }
                $plan[] = ['inicio' => $inicio, 'importe' => $abono, 'interes_cuota' => $interes];
                $saldo -= $abono;
            }
            foreach ($plan as $i => $fila) {
                $this->datos->insertar('rh_procesos', $fila + [
                    'seccion' => 'novedades', 'tipo' => 'cuota', 'id_prestamo' => $registro, 'id_empleado' => $empleado->id,
                    'titulo' => 'Cuota '.($i + 1).' de '.count($plan).' · préstamo #'.$registro,
                    'tasa_anual_pb' => $tasa, 'autorizacion_descuento' => $v['autorizacion'], 'detalle' => $v['autorizacion'],
                ]);
            }

            return count($plan);
        });

        return $request->wantsJson() ? response()->json(['data' => ['cuotas' => $cantidad]], 201) : to_route('rrhh.prestamos.cuotas', $registro);
    }
}
