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
        Schema::create('co_presupuestos_financieros', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_centro_costo')->nullable();
            $tabla->unsignedBigInteger('id_revision_de')->nullable();
            $tabla->unsignedSmallInteger('anio');
            $tabla->string('nombre', 160);
            $tabla->string('estado', 16)->default('borrador');
            $tabla->unsignedBigInteger('revision')->default(0);
            $tabla->uuid('clave_operacion');
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('aprobado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('aprobado_at')->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'co_pf_ambito');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'co_pf_clave');
            $tabla->index(['id_empresa', 'anio', 'estado'], 'co_pf_anio_estado');
            $tabla->foreign(['id_empresa', 'id_centro_costo'], 'co_pf_centro')->references(['id_empresa', 'id'])->on('co_centros_costos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_revision_de'], 'co_pf_revision')->references(['id_empresa', 'id'])->on('co_presupuestos_financieros')->restrictOnDelete();
        });
        Schema::create('co_presupuesto_financiero_lineas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_presupuesto');
            $tabla->unsignedBigInteger('id_cuenta');
            $tabla->unsignedSmallInteger('mes');
            $tabla->unsignedBigInteger('monto');
            $tabla->unique(['id_empresa', 'id_presupuesto', 'id_cuenta', 'mes'], 'co_pfl_cuenta_mes');
            $tabla->foreign(['id_empresa', 'id_presupuesto'], 'co_pfl_presupuesto')->references(['id_empresa', 'id'])->on('co_presupuestos_financieros')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta'], 'co_pfl_cuenta')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('co_presupuesto_financiero_lineas');
        Schema::dropIfExists('co_presupuestos_financieros');
    }
};
