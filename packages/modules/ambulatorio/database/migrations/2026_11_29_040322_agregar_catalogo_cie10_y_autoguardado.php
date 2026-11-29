<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;

return new class extends Migration
{
    public function up(): void
    {
        // Catálogos cie_10_3 y cie_10_4 de IECED, con un punto después del tercer carácter.
        $archivo = new SplFileObject(__DIR__.'/../cie10-ieced.csv', 'rb');
        if ($archivo->fgetcsv(',', '"', '') !== ['codigo', 'descripcion']) {
            throw new RuntimeException('El catálogo CIE-10 de IECED tiene un encabezado inválido.');
        }

        Schema::create('amb_cie10', function (Blueprint $table): void {
            $table->string('codigo', 8)->primary();
            $table->string('descripcion', 512);
            $table->string('busqueda', 512);
        });

        try {
            DB::transaction(function () use ($archivo): void {
                $lote = [];
                $total = 0;
                while (($fila = $archivo->fgetcsv(',', '"', '')) !== false) {
                    if ($fila === [null] && $archivo->eof()) {
                        break;
                    }
                    [$codigo, $descripcion] = $fila;
                    $lote[] = [
                        'codigo' => $codigo, 'descripcion' => $descripcion,
                        'busqueda' => trim(preg_replace('/[^A-Z0-9]+/', ' ', Str::upper(Str::ascii($descripcion)))),
                    ];
                    $total++;
                    if (count($lote) === 200) {
                        DB::table('amb_cie10')->insert($lote);
                        $lote = [];
                    }
                }
                if ($total !== 18404) {
                    throw new RuntimeException('El catálogo CIE-10 de IECED está incompleto.');
                }
                if ($lote !== []) {
                    DB::table('amb_cie10')->insert($lote);
                }
            });

            Schema::table('amb_registros', function (Blueprint $table): void {
                $table->unsignedInteger('revision_nota')->nullable();
                $table->boolean('incompleto')->default(false);
                $table->string('categoria_antecedente', 36)->nullable();
                $table->index(['id_turno', 'categoria_antecedente'], 'amb_registros_antecedentes_idx');
            });
        } catch (Throwable $error) {
            Schema::dropIfExists('amb_cie10');
            throw $error;
        }
    }

    public function down(): void
    {
        if (DB::table('amb_registros')->where('incompleto', true)->exists()) {
            throw new RuntimeException('Hay borradores clínicos pendientes. Conserva sus datos antes de revertir esta migración.');
        }
        Schema::table('amb_registros', function (Blueprint $table): void {
            $table->dropIndex('amb_registros_antecedentes_idx');
            $table->dropColumn(['revision_nota', 'incompleto', 'categoria_antecedente']);
        });
        Schema::dropIfExists('amb_cie10');
    }
};
