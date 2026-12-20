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
        Schema::create('co_saldos_iniciales', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->foreignId('id_importacion')->constrained('erp_importaciones_datos')->restrictOnDelete();
            $tabla->foreignId('id_cuenta')->constrained('co_cuentas')->restrictOnDelete();
            $tabla->foreignId('id_contrapartida')->constrained('co_cuentas')->restrictOnDelete();
            $tabla->foreignId('id_asiento')->nullable()->constrained('co_asientos')->restrictOnDelete();
            $tabla->string('clase', 24);
            $tabla->string('referencia', 80);
            $tabla->string('acreedor', 160)->nullable();
            $tabla->date('fecha');
            $tabla->date('vencimiento')->nullable();
            $tabla->string('naturaleza', 5);
            $tabla->unsignedBigInteger('importe');
            $tabla->timestamps();
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'co_saldos_iniciales_sucursal')
                ->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->unique(['id_empresa', 'id_sucursal', 'clase', 'id_cuenta', 'referencia'], 'co_saldos_iniciales_referencia');
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('co_saldos_iniciales');
    }
};
