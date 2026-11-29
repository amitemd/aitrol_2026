<?php

namespace App\Console\Commands;

use Generator;
use Illuminate\Console\Command;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Str;
use RuntimeException;
use ZipArchive;

final class ImportarVademecum extends Command
{
    protected $signature = 'ambulatorio:vademecum-fda {archivo? : Ruta al archivo ndctext.zip de la FDA}';

    protected $description = 'Importa las presentaciones humanas del directorio NDC al vademécum';

    public function handle(): int
    {
        $archivo = $this->argument('archivo');
        $temporal = null;
        try {
            if ($archivo === null) {
                $temporal = tempnam(sys_get_temp_dir(), 'aitrol-ndc-');
                if ($temporal === false) {
                    throw new RuntimeException('No se pudo abrir un archivo temporal.');
                }
                Http::connectTimeout(12)->timeout(180)->sink($temporal)
                    ->get('https://www.accessdata.fda.gov/cder/ndctext.zip')->throw();
                $archivo = $temporal;
            }

            $zip = new ZipArchive;
            if ($zip->open($archivo, ZipArchive::RDONLY) !== true) {
                throw new RuntimeException('El archivo no es un ZIP válido del directorio NDC.');
            }
            try {
                $total = $this->importar($zip);
            } finally {
                $zip->close();
            }
        } catch (RuntimeException $error) {
            $this->error(Str::limit($error->getMessage(), 320));

            return self::FAILURE;
        } finally {
            if (is_string($temporal)) {
                unlink($temporal);
            }
        }

        $this->info("Presentaciones FDA importadas o actualizadas: {$total}.");

        return self::SUCCESS;
    }

    private function importar(ZipArchive $zip): int
    {
        $paquetes = [];
        foreach ($this->filas($zip, 'package.txt', ['productid', 'ndcpackagecode', 'packagedescription']) as $paquete) {
            if (($paquete['samplepackage'] ?? '') === 'Y') {
                continue;
            }
            $paquetes[$paquete['productid']][$paquete['ndcpackagecode']] = $paquete['packagedescription'];
        }
        if ($paquetes === []) {
            throw new RuntimeException('El directorio NDC no contiene presentaciones.');
        }

        return DB::transaction(function () use ($zip, $paquetes): int {
            DB::table('amb_vademecum')->where('fuente', 'FDA')->where('vigente', true)->update(['vigente' => false]);
            $lote = [];
            $total = 0;
            $columnas = ['productid', 'producttypename', 'proprietaryname', 'nonproprietaryname', 'dosageformname', 'substancename'];
            foreach ($this->filas($zip, 'product.txt', $columnas) as $producto) {
                if (! in_array(strtoupper($producto['producttypename']), ['HUMAN PRESCRIPTION DRUG', 'HUMAN OTC DRUG'], true)) {
                    continue;
                }
                if ($producto['substancename'] === '' || $producto['dosageformname'] === '' || $producto['nonproprietaryname'] === '') {
                    continue;
                }
                $fin = $producto['endmarketingdate'] ?? '';
                $nombre = Str::squish($producto['proprietaryname'].' '.($producto['proprietarynamesuffix'] ?? ''));
                $sustancias = explode(';', $producto['substancename']);
                $cantidades = explode(';', $producto['activenumeratorstrength'] ?? $producto['strengthnumber'] ?? '');
                $unidades = explode(';', $producto['activeingredunit'] ?? $producto['strengthunit'] ?? '');
                $composicion = [];
                $concentraciones = [];
                foreach ($sustancias as $indice => $sustancia) {
                    $concentracion = trim(($cantidades[$indice] ?? '').' '.($unidades[$indice] ?? ''));
                    $composicion[] = trim($sustancia.' '.$concentracion);
                    $concentraciones[] = $concentracion;
                }
                foreach ($paquetes[$producto['productid']] ?? [] as $codigo => $presentacion) {
                    if (! preg_match('/^[0-9]{4,6}-[0-9]{2,4}-[0-9]{1,3}$/D', $codigo)) {
                        continue;
                    }
                    $lote[$codigo] = [
                        'fuente' => 'FDA', 'referencia' => $codigo, 'vigente' => true,
                        'nombre' => Str::limit($nombre !== '' ? $nombre : $producto['nonproprietaryname'], 300, ''),
                        'comercial' => $nombre === '' ? null : Str::limit($nombre, 300, ''),
                        'generico' => $producto['nonproprietaryname'], 'composicion' => implode('; ', $composicion),
                        'concentracion' => implode('; ', array_filter($concentraciones)),
                        'presentacion' => $presentacion, 'forma' => Str::limit($producto['dosageformname'], 120, ''),
                        'via' => Str::limit($producto['routename'] ?? '', 180, ''),
                        'laboratorio' => Str::limit($producto['labelername'] ?? '', 250, ''),
                        'fin_comercializacion' => preg_match('/^\d{8}$/D', $fin) ? substr($fin, 0, 4).'-'.substr($fin, 4, 2).'-'.substr($fin, 6, 2) : null,
                    ];
                    $total++;
                    if (count($lote) >= 120) {
                        $this->guardarLote($lote);
                        $lote = [];
                    }
                }
            }
            if ($total === 0) {
                throw new RuntimeException('El directorio NDC no contiene medicamentos humanos utilizables.');
            }
            if ($lote !== []) {
                $this->guardarLote($lote);
            }

            return $total;
        });
    }

    private function guardarLote(array $lote): void
    {
        $actualizables = array_diff(array_keys(reset($lote)), ['fuente', 'referencia']);
        DB::table('amb_vademecum')->upsert(array_values($lote), ['fuente', 'referencia'], $actualizables);
    }

    /** @return Generator<int, array<string, string>> */
    private function filas(ZipArchive $zip, string $archivo, array $requeridas): Generator
    {
        $entrada = $zip->locateName($archivo, ZipArchive::FL_NOCASE | ZipArchive::FL_NODIR);
        $flujo = $entrada === false ? false : $zip->getStreamIndex($entrada);
        if ($flujo === false) {
            throw new RuntimeException("Falta {$archivo} en el ZIP de la FDA.");
        }
        try {
            $encabezado = fgets($flujo);
            $columnas = array_map(
                fn (string $campo): string => strtolower(preg_replace('/[^a-z0-9]/i', '', $campo)),
                explode("\t", trim($encabezado ?: '')),
            );
            if (array_diff($requeridas, $columnas) !== []) {
                throw new RuntimeException("El encabezado de {$archivo} no corresponde al directorio NDC.");
            }
            while (($linea = fgets($flujo)) !== false) {
                $linea = rtrim($linea, "\r\n");
                if ($linea === '') {
                    continue;
                }
                if (! mb_check_encoding($linea, 'UTF-8')) {
                    $linea = mb_convert_encoding($linea, 'UTF-8', 'Windows-1252');
                }
                $campos = explode("\t", $linea);
                if (count($campos) !== count($columnas)) {
                    throw new RuntimeException("Hay una fila inválida en {$archivo}.");
                }

                yield array_combine($columnas, array_map('trim', $campos));
            }
        } finally {
            fclose($flujo);
        }
    }
}
