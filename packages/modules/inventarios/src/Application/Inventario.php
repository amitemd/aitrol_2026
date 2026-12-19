<?php

namespace Aitrol\Inventarios\Application;

use Aitrol\Inventarios\Domain\CantidadInventario as Cantidad;
use App\Events\OperacionContabilizable;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Validation\ValidationException;
use stdClass;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

final readonly class Inventario
{
    public function __construct(private RepositorioInventario $repositorio) {}

    /** @return array{operacion: stdClass, repetida: bool} */
    public function registrar(array $datos, bool $contabilizar = true, bool $bodegaOrigenExterna = false, ?int $cuentaApertura = null, ?array $cuentasTraslado = null, ?int $idTrasladoOriginal = null): array
    {
        $operacion = [
            'tipo' => $datos['tipo'],
            'id_producto' => (int) $datos['id_producto'],
            'id_bodega' => (int) $datos['id_bodega'],
            'id_bodega_destino' => isset($datos['id_bodega_destino']) ? (int) $datos['id_bodega_destino'] : null,
            'cantidad' => Cantidad::unidades($datos['cantidad'], 3),
            'costo_unitario' => isset($datos['costo_unitario']) ? Cantidad::unidades($datos['costo_unitario'], 4) : null,
            'motivo' => $datos['motivo'],
            'referencia' => $datos['referencia'] ?? null,
        ] + ($idTrasladoOriginal === null ? [] : ['id_traslado_original' => $idTrasladoOriginal]);
        $clave = isset($datos['clave_operacion']) ? strtolower($datos['clave_operacion']) : null;
        $huella = hash('sha256', json_encode($operacion
            + ($cuentaApertura === null ? [] : ['cuenta_apertura' => $cuentaApertura])
            + ($cuentasTraslado === null ? [] : ['cuentas_traslado' => $cuentasTraslado]), JSON_THROW_ON_ERROR));

        try {
            return $this->repositorio->transaccion(function () use ($operacion, $clave, $huella, $contabilizar, $bodegaOrigenExterna, $cuentaApertura, $cuentasTraslado): array {
                $producto = $this->catalogo('productos', $operacion['id_producto'], 'id_producto');
                if ($clave !== null && ($existente = $this->repositorio->porClave($clave)) !== null) {
                    return $this->repetida($existente, $huella);
                }
                $this->verificarActivo($producto, 'id_producto');
                if (($producto->tipo_producto ?? 'producto') !== 'producto') {
                    throw ValidationException::withMessages(['id_producto' => 'Solo los productos inventariables manejan existencias.']);
                }

                $bodegas = array_filter([$operacion['id_bodega'], $operacion['id_bodega_destino']]);
                sort($bodegas, SORT_NUMERIC);
                foreach ($bodegas as $id) {
                    $campo = $id === $operacion['id_bodega'] ? 'id_bodega' : 'id_bodega_destino';
                    $todaEmpresa = $campo === 'id_bodega_destino' || $bodegaOrigenExterna;
                    $this->verificarActivo($this->catalogo('bodegas', $id, $campo, $todaEmpresa), $campo);
                }

                $origen = $this->repositorio->saldo($producto->id, $operacion['id_bodega']);
                $suma = in_array($operacion['tipo'], ['entrada', 'ajuste_entrada'], true);
                $costo = $operacion['costo_unitario'] ?? (int) $origen->costo_promedio;
                $cantidad = $operacion['cantidad'];
                $lineas = [$this->linea($origen, $suma ? $cantidad : -$cantidad, $costo, isset($operacion['id_traslado_original']))];
                if ($operacion['tipo'] === 'transferencia') {
                    $destino = $this->repositorio->saldo($producto->id, $operacion['id_bodega_destino']);
                    $lineas[] = $this->linea($destino, $cantidad, $costo);
                }

                $registro = $this->repositorio->registrar(array_replace($operacion, [
                    'costo_unitario' => $costo, 'clave_operacion' => $clave, 'huella' => $huella,
                ]), $lineas);
                if ($contabilizar) {
                    $valor = intdiv($registro->cantidad * $registro->costo_unitario + 50000, 100000);
                    $obligatoria = $cuentaApertura !== null || $cuentasTraslado !== null || in_array($registro->tipo, ['ajuste_entrada', 'ajuste_salida'], true)
                        || ($registro->tipo !== 'transferencia' && $valor > 0);
                    event(new OperacionContabilizable('inventario.movimiento', (int) $registro->id, $obligatoria, $cuentaApertura, $cuentasTraslado));
                    if ($obligatoria) {
                        $registro = $this->repositorio->operacion((int) $registro->id, $bodegaOrigenExterna);
                    }
                }

                return ['operacion' => $registro, 'repetida' => false];
            });
        } catch (UniqueConstraintViolationException $error) {
            $existente = $clave === null ? null : $this->repositorio->porClave($clave);
            if ($existente === null) {
                throw $error;
            }

            return $this->repetida($existente, $huella);
        }
    }

    public function recibirTraslado(int $id, int $sucursal, string $estado, ?string $observacion): void
    {
        $this->repositorio->transaccion(function () use ($id, $sucursal, $estado, $observacion): void {
            $traslado = $this->repositorio->operacion($id);
            abort_unless($traslado->tipo === 'transferencia', 404);
            abort_unless((int) $traslado->sucursal_destino === $sucursal, 403, 'Confirma la recepción desde la sucursal de destino.');
            abort_if($traslado->recibido_at || $this->repositorio->reversiones($id)->sum('cantidad') >= $traslado->cantidad, 409, 'El traslado ya fue recibido o revertido en su totalidad.');
            $this->repositorio->registrarRecepcion($id, $estado, $observacion);
        });
    }

    public function revertirTraslado(int $id, ?string $cantidad, string $motivo, string $clave): void
    {
        $this->repositorio->transaccion(function () use ($id, $cantidad, $motivo, $clave): void {
            $original = $this->repositorio->operacion($id);
            abort_unless($original->tipo === 'transferencia' && $original->id_traslado_original === null, 404);
            $unidades = $cantidad === null ? null : Cantidad::unidades($cantidad, 3);
            if ($existente = $this->repositorio->porClave(strtolower($clave))) {
                abort_unless((int) $existente->id_traslado_original === $id && $existente->motivo === $motivo
                    && ($unidades === null || (int) $existente->cantidad === $unidades), 409, 'La clave ya se usó para otra operación.');

                return;
            }
            $pendiente = (int) $original->cantidad - (int) $this->repositorio->reversiones($id)->sum('cantidad');
            $unidades ??= $pendiente;
            if ($unidades <= 0 || $unidades > $pendiente) {
                throw ValidationException::withMessages(['cantidad' => 'La cantidad debe ser positiva y no superar el saldo por revertir.']);
            }

            $resultado = $this->registrar([
                'tipo' => 'transferencia', 'id_producto' => $original->id_producto,
                'id_bodega' => $original->id_bodega_destino, 'id_bodega_destino' => $original->id_bodega,
                'cantidad' => Cantidad::decimal($unidades, 3), 'costo_unitario' => Cantidad::decimal($original->costo_unitario, 4),
                'motivo' => $motivo, 'referencia' => 'Reversión de traslado '.$id, 'clave_operacion' => $clave,
            ], contabilizar: false, bodegaOrigenExterna: true, idTrasladoOriginal: $id);
            event(new OperacionContabilizable('inventario.reversion', (int) $resultado['operacion']->id));
            if ($unidades === $pendiente) {
                $this->repositorio->invalidarGuiaSinEmitir($id);
            }
        });
    }

    private function catalogo(string $catalogo, int $id, string $campo, bool $todaEmpresa = false): stdClass
    {
        try {
            return $todaEmpresa ? $this->repositorio->bodegaEmpresa($id, bloquear: true)
                : $this->repositorio->catalogo($catalogo, $id, bloquear: true);
        } catch (NotFoundHttpException) {
            throw ValidationException::withMessages([$campo => 'Selecciona un registro activo de tu empresa.']);
        }
    }

    private function verificarActivo(stdClass $registro, string $campo): void
    {
        if (! $registro->activo) {
            throw ValidationException::withMessages([$campo => 'Selecciona un registro activo de tu empresa.']);
        }
    }

    private function repetida(stdClass $existente, string $huella): array
    {
        abort_unless($existente->huella === $huella, 409, 'La clave ya se usó para otra operación.');

        return ['operacion' => $existente, 'repetida' => true];
    }

    private function linea(stdClass $existencia, int $variacion, int $costo, bool $retirarAlCostoOriginal = false): array
    {
        $anterior = (int) $existencia->cantidad;
        $saldo = $anterior + $variacion;
        if ($saldo < 0 || $saldo > Cantidad::MAXIMO) {
            throw ValidationException::withMessages([
                'cantidad' => $saldo < 0 ? 'La existencia disponible es insuficiente.' : 'El movimiento supera el máximo de existencia admitido.',
            ]);
        }

        $promedio = (int) $existencia->costo_promedio;
        if ($retirarAlCostoOriginal) {
            $valorRestante = $anterior * $promedio + $variacion * $costo;
            if (($saldo > 0 && $valorRestante < 0) || ($saldo === 0 && abs($valorRestante) >= 50000)) {
                throw ValidationException::withMessages(['cantidad' => 'El valor actual de destino no permite devolver al costo original sin dejar una diferencia contable.']);
            }
            $promedio = $saldo === 0 ? 0 : intdiv($valorRestante + intdiv($saldo, 2), $saldo);
        } elseif ($saldo === 0) {
            $promedio = 0;
        } elseif ($variacion > 0) {
            $promedio = intdiv($anterior * $promedio + $variacion * $costo + intdiv($saldo, 2), $saldo);
        }

        return [
            'id_bodega' => $existencia->id_bodega,
            'variacion' => $variacion, 'saldo_anterior' => $anterior, 'saldo' => $saldo,
            'costo_unitario' => $costo, 'costo_promedio' => $promedio,
        ];
    }
}
