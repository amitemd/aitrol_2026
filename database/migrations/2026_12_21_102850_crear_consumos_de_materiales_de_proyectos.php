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
        Schema::create('pr_materiales', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_tarea')->nullable();
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_cuenta_inventario');
            $tabla->unsignedBigInteger('id_cuenta_gasto');
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->unsignedBigInteger('id_asiento_reversa')->nullable();
            $tabla->date('fecha');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('costo_unitario')->default(0);
            $tabla->unsignedBigInteger('importe')->default(0);
            $tabla->string('motivo', 250);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('revertido_at')->nullable();
            $tabla->foreignId('revertido_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->string('motivo_reversion', 250)->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_material_clave');
            $tabla->unique(['id_empresa', 'id_asiento'], 'pr_material_asiento_unico');
            $tabla->unique(['id_empresa', 'id_operacion'], 'pr_material_operacion_unica');
            $tabla->index(['id_empresa', 'id_proyecto', 'id'], 'pr_material_proyecto_id');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_material_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_tarea'], 'pr_material_tarea')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_tareas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'pr_material_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega'], 'pr_material_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_inventario'], 'pr_material_cuenta_inv')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_gasto'], 'pr_material_cuenta_gasto')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'pr_material_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'pr_material_operacion_rev')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'pr_material_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento_reversa'], 'pr_material_asiento_rev')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('pr_materiales');
    }
};
