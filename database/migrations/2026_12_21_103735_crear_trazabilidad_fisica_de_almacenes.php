<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('inv_wms_productos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->string('modo', 15);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_producto'], 'wms_producto_unico');
            $tabla->foreign(['id_empresa', 'id_producto'], 'wms_producto_fk')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
        });
        Schema::create('inv_wms_ubicaciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->string('codigo', 60);
            $tabla->string('nombre', 120);
            $tabla->string('tipo', 20)->default('almacen');
            $tabla->boolean('activa')->default(true);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_bodega', 'id'], 'wms_ubicacion_ambito');
            $tabla->unique(['id_empresa', 'id_bodega', 'codigo'], 'wms_ubicacion_codigo');
            $tabla->foreign(['id_empresa', 'id_bodega'], 'wms_ubicacion_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
        });
        Schema::create('inv_wms_trazas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->string('codigo', 120);
            $tabla->date('caducidad')->nullable();
            $tabla->boolean('bloqueada')->default(false);
            $tabla->string('motivo_bloqueo', 250)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_producto', 'id'], 'wms_traza_ambito');
            $tabla->unique(['id_empresa', 'id_producto', 'codigo'], 'wms_traza_codigo');
            $tabla->foreign(['id_empresa', 'id_producto'], 'wms_traza_producto')->references(['id_empresa', 'id_producto'])->on('inv_wms_productos')->restrictOnDelete();
        });
        Schema::create('inv_wms_pendientes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_traza')->nullable();
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('saldo');
            $tabla->string('tipo', 20);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_producto', 'id_bodega', 'id'], 'wms_pendiente_ambito');
            $tabla->unique(['id_empresa', 'id'], 'wms_pendiente_unico');
            $tabla->index(['id_empresa', 'id_operacion'], 'wms_pendiente_operacion_idx');
            $tabla->foreign(['id_empresa', 'id_producto'], 'wms_pendiente_producto')->references(['id_empresa', 'id_producto'])->on('inv_wms_productos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega'], 'wms_pendiente_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto', 'id_traza'], 'wms_pendiente_traza')->references(['id_empresa', 'id_producto', 'id'])->on('inv_wms_trazas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'wms_pendiente_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
        });
        Schema::create('inv_wms_existencias', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_ubicacion');
            $tabla->unsignedBigInteger('id_traza');
            $tabla->unsignedBigInteger('id_pendiente');
            $tabla->unsignedBigInteger('cantidad')->default(0);
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'wms_existencia_ambito');
            $tabla->unique(['id_empresa', 'id_pendiente', 'id_ubicacion', 'id_traza'], 'wms_existencia_unica');
            $tabla->index(['id_empresa', 'id_producto', 'id_bodega'], 'wms_existencia_producto_idx');
            $tabla->foreign(['id_empresa', 'id_producto', 'id_bodega', 'id_pendiente'], 'wms_existencia_pendiente')->references(['id_empresa', 'id_producto', 'id_bodega', 'id'])->on('inv_wms_pendientes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega', 'id_ubicacion'], 'wms_existencia_ubicacion')->references(['id_empresa', 'id_bodega', 'id'])->on('inv_wms_ubicaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto', 'id_traza'], 'wms_existencia_traza')->references(['id_empresa', 'id_producto', 'id'])->on('inv_wms_trazas')->restrictOnDelete();
        });
        Schema::create('inv_wms_movimientos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_existencia')->nullable();
            $tabla->unsignedBigInteger('id_pendiente')->nullable();
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_movimiento_origen')->nullable();
            $tabla->string('tipo', 20);
            $tabla->bigInteger('variacion');
            $tabla->string('motivo', 250);
            $tabla->uuid('clave_operacion')->nullable();
            $tabla->string('huella', 64)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'wms_movimiento_ambito');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'wms_movimiento_clave');
            $tabla->index(['id_empresa', 'id_operacion'], 'wms_movimiento_operacion_idx');
            $tabla->foreign(['id_empresa', 'id_pendiente'], 'wms_movimiento_pendiente')->references(['id_empresa', 'id'])->on('inv_wms_pendientes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_existencia'], 'wms_movimiento_existencia')->references(['id_empresa', 'id'])->on('inv_wms_existencias')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'wms_movimiento_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_movimiento_origen'], 'wms_movimiento_origen_fk')->references(['id_empresa', 'id'])->on('inv_wms_movimientos')->restrictOnDelete();
        });
        Schema::table('inv_wms_pendientes', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_movimiento_origen')->nullable();
            $tabla->foreign(['id_empresa', 'id_movimiento_origen'], 'wms_pendiente_movimiento')->references(['id_empresa', 'id'])->on('inv_wms_movimientos')->restrictOnDelete();
        });
        DB::table('erp_empresas')->select('id')->chunkById(500, function ($empresas): void {
            $permisos = [];
            foreach ($empresas as $empresa) {
                foreach (['leer', 'escribir', 'actualizar', 'eliminar'] as $accion) {
                    $permisos[] = ['id_empresa' => $empresa->id, 'opcion' => 'inventarios.wms.index', 'accion' => $accion];
                }
            }
            DB::table('permisos')->insertOrIgnore($permisos);
        });
    }

    public function down(): void
    {
        Schema::table('inv_wms_pendientes', function (Blueprint $tabla): void {
            $tabla->dropForeign('wms_pendiente_movimiento');
        });
        foreach (['inv_wms_movimientos', 'inv_wms_existencias', 'inv_wms_pendientes', 'inv_wms_trazas', 'inv_wms_ubicaciones', 'inv_wms_productos'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
        DB::table('permisos')->where('opcion', 'inventarios.wms.index')->delete();
    }
};
