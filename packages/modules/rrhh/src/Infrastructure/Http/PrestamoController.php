<?php

namespace Aitrol\Rrhh\Infrastructure\Http;

use Aitrol\Rrhh\Application\AsientosNomina;
use Aitrol\Rrhh\Application\DatosRrhh;
use Carbon\CarbonImmutable;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;

final readonly class PrestamoController
{
    public function __construct(private DatosRrhh $datos, private AsientosNomina $diario) {}

    public function mostrar(int $registro): View
    {
        $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $registro);
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $prestamo->id_empleado);
        $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $registro)
            ->select('rh_procesos.*')->selectSub($this->datos->tabla('rh_roles')->whereColumn('rh_roles.id_nomina', 'rh_procesos.id_nomina')
            ->whereColumn('rh_roles.id_empleado', 'rh_procesos.id_empleado')->select('id'), 'rol')
            ->orderBy('inicio')->orderBy('id')->get();
        $saldo = $prestamo->importe - $cuotas->whereNotNull('id_nomina')->sum('importe');
        $programado = $cuotas->whereNull('id_nomina')->whereIn('estado', ['pendiente', 'aprobado'])->sum('importe');
        $asiento = $this->diario->buscar('rrhh.prestamo', $registro);
        $cuentas = $this->diario->cuentas();

        return view('rrhh::cuotas', compact('prestamo', 'empleado', 'cuotas', 'saldo', 'programado', 'asiento', 'cuentas'));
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
        $v = $request->validate([
            'inicio' => 'required|date_format:Y-m-d', 'autorizacion' => 'required|string|max:120',
            'cuotas' => 'nullable|required_without:cuota_maxima|prohibits:cuota_maxima|integer|between:1,60',
            'cuota_maxima' => ['nullable', 'required_without:cuotas', 'regex:/^\d{1,7}(\.\d{1,2})?$/D', 'numeric', 'min:0.01'],
            'tasa' => ['nullable', 'regex:/^\d{1,3}(\.\d{1,2})?$/D', 'numeric', 'between:0,100'],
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
