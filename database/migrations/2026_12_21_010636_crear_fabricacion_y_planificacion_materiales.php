<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        Schema::create('inv_fabricacion_recetas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_producto');
            $tabla->string('nombre', 120);
            $tabla->unsignedInteger('version');
            $tabla->unsignedBigInteger('rendimiento');
            $tabla->boolean('activa')->default(true);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'inv_fab_receta_ambito');
            $tabla->unique(['id_empresa', 'id_producto', 'version'], 'inv_fab_receta_version');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_receta_clave');
            $tabla->foreign(['id_empresa', 'id_producto'], 'inv_fab_receta_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_componentes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_receta');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedInteger('merma');
            $tabla->unique(['id_empresa', 'id_receta', 'id_producto'], 'inv_fab_componente_unico');
            $tabla->foreign(['id_empresa', 'id_receta'], 'inv_fab_componente_receta')->references(['id_empresa', 'id'])->on('inv_fabricacion_recetas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'inv_fab_componente_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_ordenes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_receta');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_destino');
            $tabla->unsignedBigInteger('id_cuenta_proceso');
            $tabla->unsignedBigInteger('id_cuenta_merma')->nullable();
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->date('fecha_prevista');
            $tabla->date('fecha_cierre')->nullable();
            $tabla->date('fecha_reversion')->nullable();
            $tabla->string('estado', 24)->default('planificada');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('cantidad_producida')->nullable();
            $tabla->unsignedBigInteger('costo_total')->nullable();
            $tabla->unsignedBigInteger('costo_merma')->nullable();
            $tabla->unsignedBigInteger('costo_unitario')->nullable();
            $tabla->unsignedBigInteger('id_operacion_entrada')->nullable();
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->unsignedBigInteger('id_asiento_reversa')->nullable();
            $tabla->string('observacion', 500)->nullable();
            $tabla->string('motivo_cierre', 250)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('cerrado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->foreignId('revertido_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'inv_fab_orden_ambito');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_orden_clave');
            $tabla->index(['id_empresa', 'id_sucursal', 'estado', 'fecha_prevista'], 'inv_fab_plan');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'inv_fab_orden_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_receta'], 'inv_fab_orden_receta')->references(['id_empresa', 'id'])->on('inv_fabricacion_recetas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega'], 'inv_fab_orden_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_destino'], 'inv_fab_orden_destino')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_proceso'], 'inv_fab_cuenta_proceso')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta_merma'], 'inv_fab_cuenta_merma')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_entrada'], 'inv_fab_entrada')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'inv_fab_entrada_reversa')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'inv_fab_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento_reversa'], 'inv_fab_asiento_reversa')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_consumos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('cantidad_plan');
            $tabla->unsignedBigInteger('merma_plan');
            $tabla->unsignedInteger('tasa_merma');
            $tabla->unsignedBigInteger('cantidad_real')->nullable();
            $tabla->unsignedBigInteger('merma_real')->nullable();
            $tabla->unsignedBigInteger('costo_total')->nullable();
            $tabla->unsignedBigInteger('costo_merma')->nullable();
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->unique(['id_empresa', 'id_orden', 'id_producto'], 'inv_fab_consumo_unico');
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_fab_consumo_orden')->references(['id_empresa', 'id'])->on('inv_fabricacion_ordenes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'inv_fab_consumo_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'inv_fab_consumo_salida')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'inv_fab_consumo_reversa')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_calidad', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->uuid('clave_operacion');
            $tabla->string('resultado', 16);
            $tabla->unsignedBigInteger('cantidad_aceptada');
            $tabla->string('observacion', 500);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id_orden', 'id'], 'inv_fab_calidad_historia');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_calidad_clave');
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_fab_calidad_orden')->references(['id_empresa', 'id'])->on('inv_fabricacion_ordenes')->restrictOnDelete();
        });

        DB::table('erp_empresas')->select('id')->chunkById(500, function ($empresas): void {
            $permisos = [];
            foreach ($empresas as $empresa) {
                foreach (['leer', 'escribir', 'actualizar', 'eliminar'] as $accion) {
                    $permisos[] = ['id_empresa' => $empresa->id, 'opcion' => 'inventarios.fabricacion.index', 'accion' => $accion];
                }
            }
            DB::table('permisos')->insertOrIgnore($permisos);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['inv_fabricacion_calidad', 'inv_fabricacion_consumos', 'inv_fabricacion_ordenes', 'inv_fabricacion_componentes', 'inv_fabricacion_recetas'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
        DB::table('permisos')->where('opcion', 'inventarios.fabricacion.index')->delete();
    }
};
