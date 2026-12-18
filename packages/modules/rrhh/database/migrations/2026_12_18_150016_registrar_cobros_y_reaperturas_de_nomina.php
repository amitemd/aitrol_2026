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
        Schema::table('rh_procesos', function (Blueprint $t): void {
            $t->string('referencia_cobro', 80)->nullable();
            $t->unique(['id_empresa', 'referencia_cobro'], 'rh_cobro_unico');
        });
        Schema::table('rh_nominas', function (Blueprint $t): void {
            $t->longText('ajustes_prestamos')->nullable();
            $t->unsignedBigInteger('ultimo_proceso')->nullable();
        });
        Schema::create('rh_reaperturas', function (Blueprint $t): void {
            $t->id();
            $t->unsignedBigInteger('id_empresa');
            $t->unsignedBigInteger('id_sucursal');
            $t->unsignedBigInteger('id_nomina');
            $t->foreign(['id_empresa', 'id_sucursal', 'id_nomina'], 'rh_reapertura_nomina')
                ->references(['id_empresa', 'id_sucursal', 'id'])->on('rh_nominas')->restrictOnDelete();
            $t->index(['id_empresa', 'id_sucursal', 'id_nomina'], 'rh_reaperturas_indice');
            $t->string('motivo', 160);
            $t->longText('respaldo');
            $t->unsignedBigInteger('creado_por');
            $t->timestamps();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('rh_reaperturas');
        Schema::table('rh_nominas', fn (Blueprint $t) => $t->dropColumn(['ajustes_prestamos', 'ultimo_proceso']));
        Schema::table('rh_procesos', function (Blueprint $t): void {
            $t->dropUnique('rh_cobro_unico');
            $t->dropColumn('referencia_cobro');
        });
    }
};
