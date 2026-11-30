<?php

namespace App\Services;

use DateTimeImmutable;
use DateTimeZone;

final class HistorialLogs
{
    private const POR_PAGINA = 25;

    private const BLOQUE = 65536;

    private const MAXIMO_POR_CONSULTA = 4 * 1024 * 1024;

    private const ENCABEZADO = '/^\[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\] [^\s]{1,80}\.(DEBUG|INFO|NOTICE|WARNING|ERROR|CRITICAL|ALERT|EMERGENCY):[ \t]?([^\r\n]{0,2048})/m';

    /**
     * @return array{entradas: list<array{fecha: string, fecha_iso: string, nivel: string, descripcion: string}>, siguiente: ?string, omisiones: bool}
     */
    public function consultar(?string $desde, ?string $hasta, ?string $descripcion, ?string $cursor): array
    {
        $guayaquil = new DateTimeZone('America/Guayaquil');
        $utc = new DateTimeZone('UTC');
        $inicioUtc = $desde === null ? null : (new DateTimeImmutable($desde, $guayaquil))->setTimezone($utc)->format('Y-m-d H:i:s');
        $finUtc = $hasta === null ? null : (new DateTimeImmutable($hasta, $guayaquil))->setTime(23, 59, 59)->setTimezone($utc)->format('Y-m-d H:i:s');
        $archivos = [];
        foreach (glob(storage_path('logs/laravel*.log'), GLOB_NOSORT) ?: [] as $ruta) {
            $nombre = basename($ruta);
            if (! preg_match('/\Alaravel(?:-(\d{4}-\d{2}(?:-\d{2})?))?\.log\z/', $nombre, $partes) || is_link($ruta) || ! is_file($ruta)) {
                continue;
            }
            if (isset($partes[1])) {
                $periodo = $partes[1];
                $longitudPeriodo = strlen($periodo);
                if (($inicioUtc !== null && $periodo < substr($inicioUtc, 0, $longitudPeriodo))
                    || ($finUtc !== null && $periodo > substr($finUtc, 0, $longitudPeriodo))) {
                    continue;
                }
            }
            $archivos[$nombre] = @filemtime($ruta) ?: 0;
        }
        arsort($archivos);

        [$archivoCursor, $posicionCursor] = array_pad(explode(':', $cursor ?? '', 2), 2, null);
        if (isset($archivos[$archivoCursor])) {
            $archivos = array_slice($archivos, array_search($archivoCursor, array_keys($archivos), true), null, true);
        }
        $entradas = [];
        $omisiones = false;
        $restante = self::MAXIMO_POR_CONSULTA;

        foreach (array_keys($archivos) as $nombre) {
            $archivo = @fopen(storage_path('logs/'.$nombre), 'rb');
            if ($archivo === false) {
                $omisiones = true;

                continue;
            }

            try {
                $tamano = fstat($archivo)['size'] ?? 0;
                $fin = $nombre === $archivoCursor ? min($tamano, (int) $posicionCursor) : $tamano;
                while ($fin > 0) {
                    if ($restante <= 0) {
                        return ['entradas' => $entradas, 'siguiente' => $nombre.':'.$fin, 'omisiones' => $omisiones];
                    }

                    $inicio = max(0, $fin - self::BLOQUE);
                    $lectura = max(0, $inicio - 1);
                    // El solapamiento conserva los encabezados partidos entre dos bloques.
                    $longitud = min($tamano, $fin + 2304) - $lectura;
                    $bloque = fseek($archivo, $lectura) === 0 ? fread($archivo, $longitud) : false;
                    $restante -= $longitud;
                    if ($bloque === false || $bloque === '') {
                        $omisiones = true;
                        break;
                    }

                    preg_match_all(self::ENCABEZADO, $bloque, $registros, PREG_SET_ORDER | PREG_OFFSET_CAPTURE);
                    foreach (array_reverse($registros) as [[, $offset], [$fecha], [$nivel], [$mensaje]]) {
                        $posicion = $lectura + $offset;
                        if ($posicion < $inicio || $posicion >= $fin || ($inicioUtc !== null && $fecha < $inicioUtc) || ($finUtc !== null && $fecha > $finUtc)) {
                            continue;
                        }

                        $mensaje = trim(explode(' {"', mb_scrub($mensaje, 'UTF-8'), 2)[0]);
                        if ($descripcion !== null && mb_stripos($mensaje, $descripcion) === false) {
                            continue;
                        }
                        if (count($entradas) === self::POR_PAGINA) {
                            return ['entradas' => $entradas, 'siguiente' => $nombre.':'.($posicion + 1), 'omisiones' => $omisiones];
                        }

                        $fechaLocal = (new DateTimeImmutable($fecha, $utc))->setTimezone($guayaquil);
                        $entradas[] = ['fecha' => $fechaLocal->format('Y-m-d H:i:s'), 'fecha_iso' => $fechaLocal->format(DATE_ATOM), 'nivel' => $nivel, 'descripcion' => $mensaje];
                    }
                    $fin = $inicio;
                }
            } finally {
                fclose($archivo);
            }
        }

        return ['entradas' => $entradas, 'siguiente' => null, 'omisiones' => $omisiones];
    }
}
