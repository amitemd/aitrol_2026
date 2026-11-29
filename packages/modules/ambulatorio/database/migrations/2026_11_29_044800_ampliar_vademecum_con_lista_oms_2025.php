<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    private const FUENTE = 'OMS-2025';

    public function up(): void
    {
        // eEML 2025, instantánea del 20 de julio de 2026 en IAHSoft, https://list.essentialmeds.org/
        $archivo = new SplFileObject(__DIR__.'/../vademecum-oms-2025.csv', 'rb');
        if ($archivo->fgetcsv(',', '"', '') !== ['referencia', 'generico', 'composicion', 'presentacion', 'concentracion', 'forma', 'via']) {
            throw new RuntimeException('El encabezado del vademécum OMS 2025 es inválido.');
        }

        DB::transaction(function () use ($archivo): void {
            $lote = [];
            $total = 0;
            while (($fila = $archivo->fgetcsv(',', '"', '')) !== false && $fila !== [null]) {
                [$referencia, $generico, $composicion, $presentacion, $concentracion, $forma, $via] = $fila;
                $lote[] = [
                    'fuente' => self::FUENTE, 'referencia' => $referencia, 'nombre' => $generico,
                    'generico' => $generico, 'composicion' => $composicion,
                    'presentacion' => $presentacion, 'concentracion' => $concentracion,
                    'forma' => $forma === '' ? null : $forma, 'via' => $via === '' ? null : $via,
                ];
                $total++;
                if (count($lote) === 100) {
                    DB::table('amb_vademecum')->insert($lote);
                    $lote = [];
                }
            }
            if ($total !== 1012) {
                throw new RuntimeException('El archivo del vademécum OMS 2025 está incompleto.');
            }
            DB::table('amb_vademecum')->insert($lote);
        });
    }

    public function down(): void
    {
        DB::table('amb_vademecum')->where('fuente', self::FUENTE)->delete();
    }
};
