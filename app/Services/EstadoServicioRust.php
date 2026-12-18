<?php

namespace App\Services;

/**
 * El trabajador publica solo la disponibilidad del receptor. El consumidor vuelve
 * a consultar systemd antes de actuar y nunca toma comandos del archivo.
 */
final readonly class EstadoServicioRust
{
    private const ESTADOS = ['active', 'inactive', 'failed', 'activating', 'deactivating', 'reloading'];

    private const CANALES = ['listo', 'pendiente', 'permisos', 'receptor', 'unidad'];

    public function __construct(private string $ruta) {}

    public function publicar(string $estado, string $canal): void
    {
        $contenido = json_encode([
            'servicio' => MantenimientoServidor::SERVICIO_RUST, 'ts' => time(),
            'estado' => $estado, 'canal' => $canal,
        ], JSON_THROW_ON_ERROR);
        $temporal = $this->ruta.'.'.bin2hex(random_bytes(8));
        $archivo = @fopen($temporal, 'xb');
        if ($archivo === false) {
            throw new \RuntimeException('El trabajador no puede escribir en storage/framework.');
        }
        try {
            $completo = fwrite($archivo, $contenido) === strlen($contenido);
        } finally {
            fclose($archivo);
        }
        // La cuenta del motor Rust puede diferir del grupo de PHP.
        if (! $completo || ! @chmod($temporal, 0644) || ! @rename($temporal, $this->ruta)) {
            @unlink($temporal);
            throw new \RuntimeException('No se pudo publicar el estado de Rust.');
        }
    }

    /** @return array{estado:string,canal:string}|null */
    public function leer(): ?array
    {
        clearstatcache(true, $this->ruta);
        if (! @is_file($this->ruta) || @is_link($this->ruta)) {
            return null;
        }
        $contenido = @file_get_contents($this->ruta, false, null, 0, 513);
        if ($contenido === false || strlen($contenido) > 512) {
            return null;
        }
        $datos = json_decode($contenido, true);
        $ahora = time();
        if (($datos['servicio'] ?? null) !== MantenimientoServidor::SERVICIO_RUST
            || ! is_int($datos['ts'] ?? null) || $datos['ts'] > $ahora || $ahora - $datos['ts'] > 90
            || ! in_array($datos['estado'] ?? '', self::ESTADOS, true) || ! in_array($datos['canal'] ?? '', self::CANALES, true)) {
            return null;
        }

        return ['estado' => $datos['estado'], 'canal' => $datos['canal']];
    }
}
