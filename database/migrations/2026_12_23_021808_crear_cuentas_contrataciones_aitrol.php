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
        Schema::table('personas', function (Blueprint $tabla): void {
            $tabla->string('nombre_catastro_sri', 255)->nullable();
            $tabla->string('direccion_catastro_sri', 255)->nullable();
        });
        Schema::create('saas_cuentas', function (Blueprint $tabla): void {
            $tabla->foreignId('id_usuario')->primary()->constrained('users')->restrictOnDelete();
            $tabla->string('correo_verificado', 255);
            $tabla->timestamp('verificado_at');
            $tabla->timestamps();
        });
        Schema::create('saas_verificaciones', function (Blueprint $tabla): void {
            $tabla->string('correo', 255)->primary();
            $tabla->foreignId('id_usuario')->nullable()->constrained('users')->cascadeOnDelete();
            $tabla->string('nombre', 160)->nullable();
            $tabla->string('clave', 255)->nullable();
            $tabla->string('desafio', 64)->unique();
            $tabla->string('codigo_hash', 255);
            $tabla->unsignedBigInteger('vence');
            $tabla->unsignedBigInteger('enviado')->index();
            $tabla->unsignedBigInteger('ventana');
            $tabla->unsignedSmallInteger('envios')->default(1);
            $tabla->unsignedSmallInteger('intentos')->default(0);
        });
        Schema::create('saas_planes', function (Blueprint $tabla): void {
            $tabla->string('codigo', 16)->primary();
            $tabla->unsignedSmallInteger('meses');
            $tabla->unsignedBigInteger('monto');
            $tabla->unsignedBigInteger('gravado')->default(0);
            $tabla->unsignedBigInteger('impuesto')->default(0);
            $tabla->boolean('activo')->default(false);
            $tabla->foreignId('actualizado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
        });
        Schema::create('saas_empresas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_cuenta')->constrained('saas_cuentas', 'id_usuario')->restrictOnDelete();
            $tabla->foreignId('id_empresa')->nullable()->unique()->constrained('erp_empresas')->restrictOnDelete();
            $tabla->foreignId('id_usuario_empresa')->nullable()->unique()->constrained('users')->restrictOnDelete();
            $tabla->string('ruc', 13)->unique();
            $tabla->string('razon_social', 160);
            $tabla->string('nombre_comercial', 160)->nullable();
            $tabla->string('email', 254)->nullable();
            $tabla->string('telefono', 30)->nullable();
            $tabla->string('direccion', 255)->nullable();
            $tabla->date('vence_el')->nullable();
            $tabla->index('id_cuenta');
            $tabla->timestamps();
        });
        Schema::create('saas_pagos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_saas_empresa')->constrained('saas_empresas')->restrictOnDelete();
            $tabla->string('referencia', 64)->unique();
            $tabla->string('plan', 16);
            $tabla->unsignedSmallInteger('meses');
            $tabla->unsignedBigInteger('monto');
            $tabla->unsignedBigInteger('gravado');
            $tabla->unsignedBigInteger('impuesto');
            $tabla->string('correo', 255);
            $tabla->string('modo', 10);
            $tabla->string('id_pago', 32)->nullable()->unique();
            $tabla->unsignedBigInteger('transaccion')->nullable();
            $tabla->string('estado', 24)->default('pendiente');
            $tabla->unsignedBigInteger('ultima_consulta')->default(0);
            $tabla->timestamp('aplicado_at')->nullable();
            $tabla->date('vence_el')->nullable();
            $tabla->unique(['modo', 'transaccion'], 'saas_pago_transaccion_unica');
            $tabla->index(['id_saas_empresa', 'estado']);
            $tabla->timestamps();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('saas_pagos');
        Schema::dropIfExists('saas_empresas');
        Schema::dropIfExists('saas_planes');
        Schema::dropIfExists('saas_verificaciones');
        Schema::dropIfExists('saas_cuentas');
        Schema::table('personas', function (Blueprint $tabla): void {
            $tabla->dropColumn(['nombre_catastro_sri', 'direccion_catastro_sri']);
        });
    }
};
