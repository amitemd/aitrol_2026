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
        Schema::table('com_lineas_solicitud_compra', function (Blueprint $table): void {
            $table->unique(['id_empresa', 'id_solicitud', 'id'], 'com_linea_solicitud_ambito_uq');
        });

        Schema::create('com_ofertas_compra', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_sucursal');
            $table->unsignedBigInteger('id_solicitud');
            $table->foreignId('id_proveedor')->constrained('erp_proveedores')->restrictOnDelete();
            $table->string('referencia', 60);
            $table->string('proveedor', 255);
            $table->date('fecha');
            $table->date('vigente_hasta');
            $table->unsignedSmallInteger('plazo_dias');
            $table->string('condiciones', 500)->nullable();
            $table->unsignedBigInteger('subtotal');
            $table->unsignedBigInteger('impuesto');
            $table->unsignedBigInteger('total');
            $table->foreignId('id_usuario')->nullable()->constrained('users')->nullOnDelete();
            $table->string('responsable', 255);
            $table->timestamp('created_at');
            $table->unique(['id_empresa', 'id_solicitud', 'id'], 'com_oferta_ambito_uq');
            $table->unique(['id_empresa', 'id_solicitud', 'id_proveedor', 'referencia'], 'com_oferta_referencia_uq');
            $table->foreign(['id_empresa', 'id_sucursal', 'id_solicitud'], 'com_oferta_solicitud_fk')
                ->references(['id_empresa', 'id_sucursal', 'id'])->on('com_solicitudes_compra')->restrictOnDelete();
        });

        Schema::create('com_lineas_oferta_compra', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_solicitud');
            $table->unsignedBigInteger('id_oferta');
            $table->unsignedBigInteger('id_linea_solicitud');
            $table->unsignedBigInteger('precio');
            $table->unsignedBigInteger('subtotal');
            $table->unsignedBigInteger('impuesto');
            $table->unsignedBigInteger('total');
            $table->unique(['id_empresa', 'id_solicitud', 'id_oferta', 'id_linea_solicitud'], 'com_linea_oferta_uq');
            $table->foreign(['id_empresa', 'id_solicitud', 'id_oferta'], 'com_linea_oferta_fk')
                ->references(['id_empresa', 'id_solicitud', 'id'])->on('com_ofertas_compra')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_solicitud', 'id_linea_solicitud'], 'com_linea_oferta_solicitud_fk')
                ->references(['id_empresa', 'id_solicitud', 'id'])->on('com_lineas_solicitud_compra')->restrictOnDelete();
        });

        Schema::create('com_adjudicaciones_compra', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_sucursal');
            $table->unsignedBigInteger('id_solicitud');
            $table->unsignedBigInteger('id_oferta');
            $table->unsignedBigInteger('total_estimado');
            $table->foreignId('id_usuario')->nullable()->constrained('users')->nullOnDelete();
            $table->string('responsable', 255);
            $table->string('motivo', 500);
            $table->timestamp('created_at');
            $table->unique(['id_empresa', 'id_solicitud'], 'com_adjudicacion_solicitud_uq');
            $table->foreign(['id_empresa', 'id_sucursal', 'id_solicitud'], 'com_adjudicacion_solicitud_fk')
                ->references(['id_empresa', 'id_sucursal', 'id'])->on('com_solicitudes_compra')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_solicitud', 'id_oferta'], 'com_adjudicacion_oferta_fk')
                ->references(['id_empresa', 'id_solicitud', 'id'])->on('com_ofertas_compra')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('com_adjudicaciones_compra');
        Schema::dropIfExists('com_lineas_oferta_compra');
        Schema::dropIfExists('com_ofertas_compra');
        Schema::table('com_lineas_solicitud_compra', function (Blueprint $table): void {
            $table->dropUnique('com_linea_solicitud_ambito_uq');
        });
    }
};
