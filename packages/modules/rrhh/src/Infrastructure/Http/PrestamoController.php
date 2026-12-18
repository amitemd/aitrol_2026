<?php

namespace Aitrol\Rrhh\Infrastructure\Http;

use Aitrol\Rrhh\Application\AsientosNomina;
use Aitrol\Rrhh\Application\DatosRrhh;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;
use stdClass;

final readonly class PrestamoController
{
    public function __construct(private DatosRrhh $datos, private AsientosNomina $diario) {}

    private function beneficiosDisponibles(stdClass $prestamo): Builder
    {
        return $this->datos->procedimientos('decimos')->where('id_empleado', $prestamo->id_empleado)
            ->whereIn('tipo', ['decimo-tercero', 'decimo-cuarto', 'utilidades'])
            ->where('estado', 'aprobado')->whereNull('id_nomina')->where('inicio', '>=', $prestamo->inicio)
            ->whereNotIn('id', $this->datos->procedimientos('novedades')->whereNotNull('id_beneficio')
                ->where('estado', '<>', 'rechazado')->select('id_beneficio'));
    }

    public function mostrar(int $registro): View
    {
        $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $prestamo->id_empleado);
        $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $registro)
            ->select('rh_procesos.*')->selectSub($this->datos->tabla('rh_roles')->whereColumn('rh_roles.id_nomina', 'rh_procesos.id_nomina')
            ->whereColumn('rh_roles.id_empleado', 'rh_procesos.id_empleado')->select('id'), 'rol')
            ->orderBy('inicio')->orderBy('id')->get();
        $saldo = $prestamo->importe - $cuotas->whereNotNull('id_nomina')->sum('importe');
        $programado = min($saldo, $cuotas->whereNull('id_nomina')->whereIn('estado', ['pendiente', 'aprobado'])->sum('importe'));
        $interesPagado = $cuotas->whereNotNull('id_nomina')->sum('interes_cuota');
        $beneficios = $prestamo->estado === 'aprobado' && $prestamo->tipo === 'prestamo' && $saldo > 0
            && Gate::allows('permiso', ['rrhh.decimos.index', 'leer']) && Gate::allows('permiso', ['rrhh.novedades.index', 'escribir'])
            ? $this->beneficiosDisponibles($prestamo)->orderBy('inicio')->orderBy('id')->get() : null;
        $asiento = $this->diario->buscar('rrhh.prestamo', $registro);
        $cuentas = $this->diario->cuentas();

        return view('rrhh::cuotas', compact('prestamo', 'empleado', 'cuotas', 'saldo', 'programado', 'asiento', 'cuentas', 'interesPagado', 'beneficios'));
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
            $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $registro)
                ->where('estado', '<>', 'rechazado');
            $hasta = $mes->endOfMonth()->toDateString();
            // Conservar el plan hasta el último compromiso aunque se pidan los abonos en orden inverso.
            $compromisos = (clone $cuotas)->whereNull('id_nomina')->where('inicio', '>', $hasta)
                ->where(fn ($q) => $q->whereNotNull('id_beneficio')->orWhere('estado', 'aprobado')->orWhereNull('tasa_anual_pb'))
                ->get(['inicio', 'interes_cuota']);
            if ($compromisos->contains('interes_cuota', '>', 0)) {
                throw ValidationException::withMessages(['abono' => 'El abono cambiaría intereses ya aprobados de un mes posterior. Revisa el plan.']);
            }
            if ($compromisos->isNotEmpty()) {
                $hasta = CarbonImmutable::parse($compromisos->max('inicio'))->endOfMonth()->toDateString();
            }
            $reservado = $cuotas->where(fn ($q) => $q->whereNotNull('id_nomina')->orWhere('inicio', '<=', $hasta))->sum('importe');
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
        $entrada = $request->validate(['referencia' => 'required|string|max:80', 'banco' => 'required|integer', 'cartera' => 'required|integer']);
        $asiento = $this->datos->transaccion(function () use ($entrada, $registro): int {
            $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
            abort_unless($prestamo->estado === 'aprobado', 409, 'Primero aprueba el préstamo.');

            return $this->diario->desembolso($prestamo, $entrada);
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
            $capital = $p->importe - $cuotas->whereNotNull('id_nomina')->sum('importe');
            abort_if($capital <= 0, 409, 'El capital ya está cubierto.');
            $tasa = DatosRrhh::centavos($v['tasa'] ?? 0);
            $plazo = (int) ($v['cuotas'] ?? 0);
            $tope = DatosRrhh::centavos($v['cuota_maxima'] ?? 0);
            if ($p->tipo === 'anticipo' && $tasa > 0) {
                throw ValidationException::withMessages(['tasa' => 'Un anticipo de remuneración no admite intereses.']);
            }
            $primera = CarbonImmutable::parse($v['inicio']);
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
                if ($inicio < $p->inicio || ($empleado->salida && $inicio > $empleado->salida) ||
                    $this->datos->tabla('rh_nominas')->where('periodo', $fecha->startOfMonth()->toDateString())->whereIn('estado', ['cerrada', 'pagada'])->exists()) {
                    throw ValidationException::withMessages(['inicio' => 'Revisa la fecha de desembolso, la salida del empleado y los meses cerrados.']);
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
