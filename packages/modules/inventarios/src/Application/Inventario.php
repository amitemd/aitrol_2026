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
    public function registrar(array $datos, bool $contabilizar = true, bool $bodegaOrigenExterna = false, ?int $cuentaApertura = null, ?array $cuentasTraslado = null): array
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
        ];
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
                $lineas = [$this->linea($origen, $suma ? $cantidad : -$cantidad, $costo)];
                if ($operacion['tipo'] === 'transferencia') {
                    $destino = $this->repositorio->saldo($producto->id, $operacion['id_bodega_destino']);
                    $lineas[] = $this->linea($destino, $cantidad, $costo);
                }

                $registro = $this->repositorio->registrar(array_replace($operacion, [
                    'costo_unitario' => $costo, 'clave_operacion' => $clave, 'huella' => $huella,
                ]), $lineas);
                if ($contabilizar) {
                    $obligatoria = $cuentaApertura !== null || $cuentasTraslado !== null || in_array($registro->tipo, ['ajuste_entrada', 'ajuste_salida'], true);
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

    private function linea(stdClass $existencia, int $variacion, int $costo): array
    {
        $anterior = (int) $existencia->cantidad;
        $saldo = $anterior + $variacion;
        if ($saldo < 0 || $saldo > Cantidad::MAXIMO) {
            throw ValidationException::withMessages([
                'cantidad' => $saldo < 0 ? 'La existencia disponible es insuficiente.' : 'El movimiento supera el máximo de existencia admitido.',
            ]);
        }

        $promedio = (int) $existencia->costo_promedio;
        if ($saldo === 0) {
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
