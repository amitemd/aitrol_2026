<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        foreach (['com_sri_consultas', 'inv_guias_remision'] as $nombre) {
            Schema::table($nombre, function (Blueprint $tabla): void {
                $tabla->json('respuestas_sri')->nullable();
            });
        }
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['com_sri_consultas', 'inv_guias_remision'] as $nombre) {
            Schema::table($nombre, function (Blueprint $tabla): void {
                $tabla->dropColumn('respuestas_sri');
            });
        }
    }
};
