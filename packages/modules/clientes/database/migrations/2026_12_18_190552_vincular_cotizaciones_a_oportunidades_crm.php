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
        Schema::create('crm_cotizaciones', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_documento')->primary();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_oportunidad');
            $tabla->string('clave_operacion', 32);
            $tabla->date('valida_hasta');
            $tabla->unsignedInteger('revision');
            $tabla->foreign(['id_empresa', 'id_documento'], 'crm_cotizacion_documento')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_oportunidad'], 'crm_cotizacion_oportunidad')->references(['id_empresa', 'id_sucursal', 'id'])->on('crm_oportunidades')->restrictOnDelete();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'crm_cotizacion_clave');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id_oportunidad', 'revision'], 'crm_cotizacion_revision');
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('crm_cotizaciones');
    }
};
