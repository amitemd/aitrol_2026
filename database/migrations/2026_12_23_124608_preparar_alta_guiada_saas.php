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
        Schema::table('saas_cuentas', function (Blueprint $tabla): void {
            $tabla->boolean('registro_pendiente')->default(false);
        });
        Schema::table('saas_empresas', function (Blueprint $tabla): void {
            $tabla->string('ruc', 13)->nullable()->change();
            $tabla->string('razon_social', 160)->nullable()->change();
        });
        Schema::table('saas_pagos', function (Blueprint $tabla): void {
            $tabla->string('documento_pagador', 13)->nullable();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('saas_empresas', function (Blueprint $tabla): void {
            $tabla->string('ruc', 13)->nullable(false)->change();
            $tabla->string('razon_social', 160)->nullable(false)->change();
        });
        Schema::table('saas_pagos', function (Blueprint $tabla): void {
            $tabla->dropColumn('documento_pagador');
        });
        Schema::table('saas_cuentas', function (Blueprint $tabla): void {
            $tabla->dropColumn('registro_pendiente');
        });
    }
};
