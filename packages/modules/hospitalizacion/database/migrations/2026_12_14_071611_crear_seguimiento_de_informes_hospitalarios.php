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
        Schema::create('hosp_seguimiento_informes', function (Blueprint $table): void {
            $table->foreignId('id_informe')->constrained('hosp_solicitud_eventos')->restrictOnDelete();
            $table->primary('id_informe');
            $table->foreignId('id_responsable')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_respaldo')->constrained('users')->restrictOnDelete();
            $table->dateTime('vence_at');
            $table->unsignedInteger('version')->default(1);
            $table->foreignId('id_receptor')->nullable()->constrained('users')->restrictOnDelete();
            $table->dateTime('recibido_at')->nullable();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('hosp_seguimiento_informes')->exists()) {
            throw new RuntimeException('Conserva las asignaciones clínicas con una migración de corrección.');
        }

        Schema::dropIfExists('hosp_seguimiento_informes');
    }
};
