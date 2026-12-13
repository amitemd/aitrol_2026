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
        Schema::create('hosp_consumos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_solicitud')->nullable()->constrained('hosp_solicitudes')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_revisor')->nullable()->constrained('users')->restrictOnDelete();
            $table->foreignId('id_producto')->constrained('inv_productos')->restrictOnDelete();
            $table->foreignId('id_pagador')->nullable()->constrained('erp_clientes')->restrictOnDelete();
            $table->foreignId('id_bodega')->nullable()->constrained('inv_bodegas')->restrictOnDelete();
            $table->foreignId('id_factura')->nullable()->constrained('com_documentos')->restrictOnDelete();
            $table->uuid('clave');
            $table->uuid('clave_factura')->nullable();
            $table->string('tipo', 24);
            $table->string('area', 24);
            $table->string('estado', 16)->default('pendiente');
            $table->unsignedBigInteger('cantidad_milesimas');
            $table->unsignedBigInteger('precio_diezmilesimas')->nullable();
            $table->string('motivo_revision', 255)->nullable();
            $table->longText('detalle')->nullable();
            $table->timestamps();
            $table->unique(['id_estancia', 'clave'], 'hosp_consumo_idempotencia');
            $table->index(['id_estancia', 'estado', 'id_pagador', 'id'], 'hosp_consumo_cuenta');
            $table->index(['id_estancia', 'clave_factura'], 'hosp_consumo_facturacion');
        });

        Schema::create('hosp_tramites', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_pagador')->constrained('erp_clientes')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_factura')->nullable()->constrained('com_documentos')->restrictOnDelete();
            $table->string('estado', 24);
            $table->string('referencia', 120);
            $table->timestamp('created_at');
            $table->index(['id_estancia', 'id_pagador', 'id'], 'hosp_tramite_historial');
        });

        Schema::create('hosp_registros_clinicos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->string('formulario', 12);
            $table->date('fecha');
            $table->longText('contenido');
            $table->timestamp('created_at');
            $table->unique(['id_estancia', 'clave'], 'hosp_registro_idempotencia');
            $table->index(['id_estancia', 'formulario', 'fecha', 'id'], 'hosp_registro_expediente');
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['hosp_registros_clinicos', 'hosp_tramites', 'hosp_consumos'] as $tabla) {
            if (\Illuminate\Support\Facades\DB::table($tabla)->exists()) {
                throw new RuntimeException('El módulo hospitalario ya contiene registros. Conserva el historial con una migración de corrección.');
            }
        }

        Schema::dropIfExists('hosp_registros_clinicos');
        Schema::dropIfExists('hosp_tramites');
        Schema::dropIfExists('hosp_consumos');
    }
};
