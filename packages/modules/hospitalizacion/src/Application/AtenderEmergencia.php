<?php

namespace Aitrol\Hospitalizacion\Application;

use Aitrol\Hospitalizacion\Domain\FlujoEmergencia;
use Aitrol\Hospitalizacion\Domain\RepositorioEmergencia;
use App\Services\EmpresaActiva;
use Illuminate\Validation\ValidationException;

final class AtenderEmergencia
{
    public function __construct(private RepositorioEmergencia $repositorio, private EmpresaActiva $empresa) {}

    /** @param array{movimiento: int, anterior: int, clave: string, accion: string, nivel?: int|null, hosp_detalle?: string|null, hosp_campos?: array, hosp_glasgow?: array, hosp_clasificacion?: array} $datos */
    public function registrar(int $estancia, int $usuario, array $datos, bool $automatico = false): array
    {
        return $this->empresa->transaccion(function () use ($estancia, $usuario, $datos, $automatico): array {
            $ingreso = $this->repositorio->ingreso($this->empresa->id(), $estancia);
            if ($ingreso->unidad !== 'emergencia' || $ingreso->egreso_at !== null || (int) $ingreso->movimiento !== $datos['movimiento']) {
                throw ValidationException::withMessages(['accion' => 'El paciente ya no está en este ingreso de Emergencia.']);
            }
            $accion = $datos['accion'];
            $ultimo = $this->repositorio->ultimoEvento($ingreso->movimiento);
            $fase = $ultimo?->fase ?? 'sin_triaje';
            $nivel = $accion === 'triaje' ? $datos['nivel'] : $ultimo?->nivel;
            $campos = array_filter($datos['hosp_campos'] ?? [], fn (?string $valor): bool => filled($valor));
            if ($accion !== 'triaje') {
                $campos = array_map(mb_strtoupper(...), $campos);
            }
            $contenido = [
                'nota' => isset($datos['hosp_detalle']) ? mb_strtoupper($datos['hosp_detalle']) : null,
                'campos' => $campos,
            ];
            $glasgow = [];
            foreach (array_keys(FlujoEmergencia::GLASGOW) as $componente) {
                if (isset($datos['hosp_glasgow'][$componente])) {
                    $valor = $datos['hosp_glasgow'][$componente];
                    $glasgow[$componente] = $valor === 'NV' ? $valor : (int) $valor;
                }
            }
            if ($glasgow !== []) {
                $contenido['glasgow'] = $glasgow + ['total' => FlujoEmergencia::puntuarGlasgow($glasgow)];
            }
            if ($accion === 'triaje') {
                $evaluacion = array_filter($datos['hosp_clasificacion'] ?? [], fn (mixed $valor): bool => filled($valor));
                if (isset($evaluacion['inicio'])) {
                    $evaluacion['inicio'] = mb_strtoupper(trim($evaluacion['inicio']));
                }
                if ((string) ($evaluacion['hallazgo'] ?? '') !== '0') {
                    unset($evaluacion['recursos']);
                }
                $sugerido = FlujoEmergencia::sugerirTriaje($contenido['glasgow']['total'] ?? null, $evaluacion, $campos);
                if ($sugerido !== null && $sugerido !== $nivel) {
                    $justificacion = trim($evaluacion['justificacion'] ?? '');
                    if ($justificacion === '') {
                        throw ValidationException::withMessages(['hosp_clasificacion.justificacion' => 'Explica el motivo del cambio de prioridad.']);
                    }
                    $evaluacion['justificacion'] = mb_strtoupper($justificacion);
                } else {
                    unset($evaluacion['justificacion']);
                }
                if ($evaluacion !== [] || $sugerido !== null) {
                    $contenido['clasificacion'] = $evaluacion + ['sugerido' => $sugerido];
                }
            }
            $previo = $this->repositorio->envioRegistrado($ingreso->movimiento, $usuario, $datos['clave']);
            if ($previo !== null) {
                if ($automatico) {
                    if ($previo->tipo !== $accion || $previo->id !== $ultimo?->id) {
                        throw ValidationException::withMessages(['accion' => 'Hay un registro posterior. Revisa la cronología antes de continuar.']);
                    }
                    if ($accion === 'valoracion') {
                        // La edición básica no envía las secciones adicionales del 008 de Rust.
                        $contenido['campos'] += array_diff_key($previo->contenido['campos'] ?? [], FlujoEmergencia::CAMPOS[$accion]);
                        $contenido += $previo->contenido;
                    }
                    if ($previo->contenido !== $contenido || $previo->nivel !== $nivel) {
                        if ((int) $previo->id !== $datos['anterior']) {
                            throw ValidationException::withMessages(['accion' => 'La atención cambió. Recarga la ficha antes de guardar.']);
                        }
                        $this->repositorio->editarEnvio($previo->id, $nivel, $contenido);
                    }
                }

                return ['id' => $previo->id, 'fase' => $previo->fase, 'nivel' => $automatico ? $nivel : $previo->nivel];
            }
            if ((int) ($ultimo?->id ?? 0) !== $datos['anterior'] || ! in_array($accion, FlujoEmergencia::acciones($fase), true)) {
                throw ValidationException::withMessages(['accion' => 'La atención cambió. Revisa la ficha actualizada antes de guardar.']);
            }

            $fase = FlujoEmergencia::faseTras($fase, $accion);
            $id = $this->repositorio->registrar($ingreso->movimiento, $usuario, [
                'clave' => $datos['clave'], 'tipo' => $accion, 'fase' => $fase, 'nivel' => $nivel, 'contenido' => $contenido,
            ]);

            return ['id' => $id, 'fase' => $fase, 'nivel' => $nivel];
        });
    }
}
