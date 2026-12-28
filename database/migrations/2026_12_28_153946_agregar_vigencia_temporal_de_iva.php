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
        Schema::table('erp_parametros_fiscales', function (Blueprint $tabla): void {
            $tabla->date('vigente_hasta')->nullable();
        });

        Schema::table('inv_productos', function (Blueprint $tabla): void {
            $tabla->boolean('iva_turistico')->default(false);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('inv_productos', function (Blueprint $tabla): void {
            $tabla->dropColumn('iva_turistico');
        });

        Schema::table('erp_parametros_fiscales', function (Blueprint $tabla): void {
            $tabla->dropColumn('vigente_hasta');
        });
    }
};
