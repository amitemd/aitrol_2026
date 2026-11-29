<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('hosp_habitaciones', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->string('unidad', 24);
            $table->string('nombre', 40);
            $table->string('tipo', 12);
            $table->timestamps();
            $table->unique(['id_empresa', 'unidad', 'nombre'], 'hosp_habitacion_unica');
        });

        DB::table('hosp_camas')->select('id', 'id_empresa', 'unidad', 'habitacion')->chunkById(250, function ($camas): void {
            $ahora = now();
            DB::table('hosp_habitaciones')->insertOrIgnore($camas->map(fn (object $cama): array => [
                'id_empresa' => $cama->id_empresa,
                'unidad' => $cama->unidad,
                'nombre' => $cama->habitacion,
                'tipo' => 'habitacion',
                'created_at' => $ahora,
                'updated_at' => $ahora,
            ])->all());
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('hosp_habitaciones');
    }
};
