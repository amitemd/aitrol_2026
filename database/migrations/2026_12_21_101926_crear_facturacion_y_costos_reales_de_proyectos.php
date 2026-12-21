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
        Schema::table('pr_tiempos', function (Blueprint $tabla): void {
            $tabla->unique(['id_empresa', 'id_proyecto', 'id'], 'pr_tiempo_ambito');
        });

        Schema::create('pr_facturaciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_factura');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->unsignedBigInteger('importe');
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('liberado_at')->nullable();
            $tabla->foreignId('liberado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->string('motivo_liberacion', 250)->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_facturacion_clave');
            $tabla->unique(['id_empresa', 'id_proyecto', 'id'], 'pr_facturacion_ambito');
            $tabla->unique(['id_empresa', 'id_factura'], 'pr_facturacion_documento');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_facturacion_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_factura'], 'pr_facturacion_factura')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
        });

        Schema::create('pr_facturacion_tiempos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_facturacion');
            $tabla->unsignedBigInteger('id_tiempo');
            $tabla->unsignedBigInteger('importe');
            $tabla->unique(['id_empresa', 'id_facturacion', 'id_tiempo'], 'pr_facturacion_tiempo_unico');
            $tabla->index(['id_empresa', 'id_tiempo'], 'pr_facturacion_tiempo_buscar');
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_facturacion'], 'pr_facturacion_tiempo_lote')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_facturaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_tiempo'], 'pr_facturacion_tiempo_hora')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_tiempos')->restrictOnDelete();
        });

        Schema::create('pr_costos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_tiempo')->nullable();
            $tabla->unsignedBigInteger('id_fuente_asiento');
            $tabla->foreignId('id_fuente_linea')->constrained('co_lineas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_cuenta_proyecto');
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->unsignedBigInteger('id_asiento_reversa')->nullable();
            $tabla->date('fecha');
            $tabla->string('tipo', 20);
            $tabla->unsignedBigInteger('importe');
            $tabla->string('motivo', 250);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('revertido_at')->nullable();
            $tabla->foreignId('revertido_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->string('motivo_reversion', 250)->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_costo_clave');
            $tabla->unique(['id_empresa', 'id_asiento'], 'pr_costo_asiento_unico');
            $tabla->index(['id_empresa', 'id_fuente_linea'], 'pr_costo_fuente_linea');
            $tabla->index(['id_empresa', 'id_fuente_asiento'], 'pr_costo_fuente_asiento');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_costo_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_tiempo'], 'pr_costo_tiempo')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_tiempos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_fuente_asiento'], 'pr_costo_fuente')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_proyecto'], 'pr_costo_cuenta')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'pr_costo_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento_reversa'], 'pr_costo_asiento_rev')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('pr_costos');
        Schema::dropIfExists('pr_facturacion_tiempos');
        Schema::dropIfExists('pr_facturaciones');
        Schema::table('pr_tiempos', function (Blueprint $tabla): void {
            $tabla->dropUnique('pr_tiempo_ambito');
        });
    }
};
