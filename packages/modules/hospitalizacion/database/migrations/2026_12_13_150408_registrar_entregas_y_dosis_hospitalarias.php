<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        Schema::create('hosp_entregas_traslado', function (Blueprint $table): void {
            $table->foreignId('id_movimiento')->constrained('hosp_movimientos')->restrictOnDelete();
            $table->primary('id_movimiento');
            $table->string('unidad_origen', 24);
            $table->longText('contenido');
            $table->foreignId('id_receptor')->nullable()->constrained('users')->restrictOnDelete();
            $table->longText('confirmacion')->nullable();
            $table->timestamp('recibido_at')->nullable();
        });

        Schema::create('hosp_dosis_programadas', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_solicitud')->constrained('hosp_solicitudes')->restrictOnDelete();
            $table->foreignId('id_programador')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_responsable')->nullable()->constrained('users')->restrictOnDelete();
            $table->foreignId('id_consumo')->nullable()->constrained('hosp_consumos')->restrictOnDelete();
            $table->dateTime('programada_para');
            $table->string('estado', 16)->default('programada');
            $table->longText('motivo')->nullable();
            $table->timestamp('resuelta_at')->nullable();
            $table->timestamp('created_at');
            $table->unique(['id_solicitud', 'programada_para'], 'hosp_dosis_solicitud_hora');
            $table->unique('id_consumo', 'hosp_dosis_consumo_unico');
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['hosp_dosis_programadas', 'hosp_entregas_traslado'] as $tabla) {
            if (DB::table($tabla)->exists()) {
                throw new RuntimeException('Conserva la trazabilidad clínica con una migración de corrección.');
            }
        }

        Schema::dropIfExists('hosp_dosis_programadas');
        Schema::dropIfExists('hosp_entregas_traslado');
    }
};
