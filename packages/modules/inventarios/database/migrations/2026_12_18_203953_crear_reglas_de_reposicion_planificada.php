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
        Schema::create('inv_reglas_reposicion', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('id_proveedor')->nullable();
            $tabla->unsignedBigInteger('minimo');
            $tabla->unsignedBigInteger('maximo');
            $tabla->unsignedBigInteger('seguridad');
            $tabla->unsignedSmallInteger('plazo_dias');
            $tabla->unsignedBigInteger('multiplo');
            $tabla->boolean('activa')->default(true);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('actualizado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_sucursal', 'id_producto'], 'inv_regla_producto_sucursal');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id'], 'inv_regla_ambito');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'inv_regla_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'inv_regla_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proveedor'], 'inv_regla_proveedor')->references(['id_empresa', 'id'])->on('erp_proveedores')->restrictOnDelete();
        });
        Schema::create('inv_ordenes_reposicion', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_orden')->primary();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_regla');
            $tabla->string('clave_operacion', 32);
            $tabla->unsignedSmallInteger('dias_historial');
            $tabla->unsignedBigInteger('cantidad_sugerida');
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_regla'], 'inv_reposicion_regla')->references(['id_empresa', 'id_sucursal', 'id'])->on('inv_reglas_reposicion')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_reposicion_orden')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_reposicion_clave');
            $tabla->index(['id_empresa', 'id_sucursal', 'id_regla'], 'inv_reposicion_historial');
        });
        if (! DB::table('menu')->where('ruta', 'inventarios.reposicion.index')->exists()) {
            $padre = DB::table('menu')->where('ruta', 'inventarios.reportes.index')->orderBy('id')->value('padre_id');
            DB::table('menu')->insert(['padre_id' => $padre, 'nombre' => 'Reposición planificada', 'ruta' => 'inventarios.reposicion.index', 'icono' => 'bi-graph-up-arrow', 'orden' => 65, 'activo' => true, 'created_at' => now(), 'updated_at' => now()]);
        }
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        DB::table('menu')->where('ruta', 'inventarios.reposicion.index')->delete();
        Schema::dropIfExists('inv_ordenes_reposicion');
        Schema::dropIfExists('inv_reglas_reposicion');
    }
};
