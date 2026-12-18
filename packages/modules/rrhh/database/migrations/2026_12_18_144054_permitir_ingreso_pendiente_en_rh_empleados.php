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
        Schema::table('rh_empleados', function (Blueprint $table) {
            $table->date('ingreso')->nullable()->change();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('rh_empleados')->whereNull('ingreso')->exists()) {
            throw new RuntimeException('Completa las fechas de ingreso pendientes antes de revertir esta migración.');
        }
        Schema::table('rh_empleados', function (Blueprint $table) {
            $table->date('ingreso')->nullable(false)->change();
        });
    }
};
