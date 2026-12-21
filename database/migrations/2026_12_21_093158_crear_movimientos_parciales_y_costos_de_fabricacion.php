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
        Schema::create('inv_fabricacion_lotes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->string('tipo', 20);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->date('fecha');
            $tabla->string('motivo', 250)->nullable();
            $tabla->unsignedBigInteger('cantidad')->default(0);
            $tabla->unsignedBigInteger('importe')->default(0);
            $tabla->unsignedBigInteger('costo_merma')->default(0);
            $tabla->unsignedBigInteger('costo_unitario')->nullable();
            $tabla->string('clase_conversion', 20)->nullable();
            $tabla->unsignedBigInteger('id_cuenta_merma')->nullable();
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->unsignedBigInteger('id_asiento_reversa')->nullable();
            $tabla->unsignedBigInteger('id_fuente_asiento')->nullable();
            $tabla->foreignId('id_fuente_linea')->nullable()->constrained('co_lineas')->restrictOnDelete();
            $tabla->foreignId('id_calidad')->nullable()->constrained('inv_fabricacion_calidad')->restrictOnDelete();
            $tabla->foreignId('id_operacion_ruta')->nullable()->constrained('inv_fabricacion_ruta_orden')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('revertido_at')->nullable();
            $tabla->foreignId('revertido_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->string('motivo_reversion', 250)->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_lote_clave');
            $tabla->unique(['id_empresa', 'id_orden', 'id'], 'inv_fab_lote_ambito');
            $tabla->unique(['id_empresa', 'id_asiento'], 'inv_fab_lote_asiento_unico');
            $tabla->index(['id_empresa', 'id_fuente_asiento'], 'inv_fab_lote_fuente_asiento');
            $tabla->index(['id_empresa', 'id_fuente_linea'], 'inv_fab_lote_fuente_linea');
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_fab_lote_orden')->references(['id_empresa', 'id'])->on('inv_fabricacion_ordenes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_merma'], 'inv_fab_lote_merma')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'inv_fab_lote_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento_reversa'], 'inv_fab_lote_asiento_rev')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_fuente_asiento'], 'inv_fab_lote_fuente')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'inv_fab_lote_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'inv_fab_lote_operacion_rev')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_lote_materiales', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->unsignedBigInteger('id_lote');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('merma');
            $tabla->unsignedBigInteger('merma_normal');
            $tabla->unsignedBigInteger('costo');
            $tabla->unsignedBigInteger('costo_merma');
            $tabla->unsignedBigInteger('costo_unitario');
            $tabla->unsignedBigInteger('id_operacion');
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->unique(['id_empresa', 'id_lote', 'id_producto'], 'inv_fab_lote_material_unico');
            $tabla->index(['id_empresa', 'id_orden', 'id_producto'], 'inv_fab_lote_material_orden');
            $tabla->foreign(['id_empresa', 'id_orden', 'id_lote'], 'inv_fab_lote_material_fk')->references(['id_empresa', 'id_orden', 'id'])->on('inv_fabricacion_lotes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_orden', 'id_producto'], 'inv_fab_lote_consumo_fk')->references(['id_empresa', 'id_orden', 'id_producto'])->on('inv_fabricacion_consumos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'inv_fab_lote_material_salida')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'inv_fab_lote_material_rev')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('inv_fabricacion_lote_materiales');
        Schema::dropIfExists('inv_fabricacion_lotes');
    }
};
