<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('amb_vademecum', function (Blueprint $table): void {
            $table->id();
            $table->string('fuente', 20);
            $table->string('referencia', 40);
            $table->string('nombre', 300);
            $table->text('generico');
            $table->string('comercial', 300)->nullable();
            $table->text('composicion');
            $table->text('presentacion');
            $table->text('concentracion');
            $table->string('forma', 120)->nullable();
            $table->string('via', 180)->nullable();
            $table->string('laboratorio', 250)->nullable();
            $table->string('atc', 12)->nullable();
            $table->date('fin_comercializacion')->nullable();
            $table->boolean('vigente')->default(true);
            $table->unique(['fuente', 'referencia']);
            $table->index('nombre');
        });

        Schema::table('inv_productos', function (Blueprint $table): void {
            $table->foreignId('id_vademecum')->nullable()->constrained('amb_vademecum')->restrictOnDelete();
            $table->unique(['id_empresa', 'id_vademecum']);
        });

        $archivo = new SplFileObject(__DIR__.'/../vademecum-ieced.csv', 'rb');
        $archivo->fgetcsv(',', '"', '');
        $filas = [];
        while (($fila = $archivo->fgetcsv(',', '"', '')) !== false && $fila !== [null]) {
            [$referencia, $nombre, $generico, $presentacion, $concentracion, $atc] = $fila;
            $filas[] = [
                'fuente' => 'IECED', 'referencia' => $referencia, 'nombre' => $nombre, 'generico' => $generico,
                'composicion' => $generico.' '.$concentracion, 'presentacion' => $presentacion,
                'concentracion' => $concentracion, 'atc' => $atc,
            ];
        }
        DB::table('amb_vademecum')->insert($filas);
    }

    public function down(): void
    {
        if (DB::table('inv_productos')->whereNotNull('id_vademecum')->exists()) {
            throw new RuntimeException('Hay productos vinculados al vademécum.');
        }
        Schema::table('inv_productos', function (Blueprint $table): void {
            $table->dropUnique(['id_empresa', 'id_vademecum']);
            $table->dropConstrainedForeignId('id_vademecum');
        });
        Schema::dropIfExists('amb_vademecum');
    }
};
