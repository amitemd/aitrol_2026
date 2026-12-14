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
        Schema::table('hosp_solicitud_eventos', function (Blueprint $table): void {
            $table->dateTime('proximo_contacto_at')->nullable();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('hosp_solicitud_eventos')->whereNotNull('proximo_contacto_at')->exists()) {
            throw new RuntimeException('Conserva los plazos registrados con una migración de corrección.');
        }

        Schema::table('hosp_solicitud_eventos', function (Blueprint $table): void {
            $table->dropColumn('proximo_contacto_at');
        });
    }
};
