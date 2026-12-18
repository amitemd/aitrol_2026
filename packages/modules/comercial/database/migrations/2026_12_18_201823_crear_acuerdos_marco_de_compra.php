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
        Schema::table('erp_proveedores', fn (Blueprint $tabla) => $tabla->unique(['id_empresa', 'id'], 'erp_proveedor_ambito_acuerdo'));
        Schema::create('com_acuerdos_compra', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_proveedor');
            $tabla->string('numero', 60);
            $tabla->date('vigente_desde');
            $tabla->date('vigente_hasta');
            $tabla->string('estado', 16)->default('borrador');
            $tabla->string('observacion', 500)->nullable();
            $tabla->unsignedBigInteger('creado_por');
            $tabla->unsignedBigInteger('activado_por')->nullable();
            $tabla->timestamp('activado_at')->nullable();
            $tabla->unsignedBigInteger('cerrado_por')->nullable();
            $tabla->timestamp('cerrado_at')->nullable();
            $tabla->string('motivo_cierre', 500)->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'numero'], 'com_acuerdo_numero');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id'], 'com_acuerdo_ambito');
            $tabla->unique(['id_empresa', 'id'], 'com_acuerdo_empresa');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'com_acuerdo_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proveedor'], 'com_acuerdo_proveedor')->references(['id_empresa', 'id'])->on('erp_proveedores')->restrictOnDelete();
            foreach (['creado_por', 'activado_por', 'cerrado_por'] as $campo) {
                $tabla->foreign($campo)->references('id')->on('users')->restrictOnDelete();
            }
            $tabla->index(['id_empresa', 'id_sucursal', 'estado', 'vigente_hasta'], 'com_acuerdo_vigencia');
        });
        Schema::create('com_lineas_acuerdo_compra', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_acuerdo');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->string('descripcion', 255);
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('precio');
            $tabla->unsignedInteger('tasa');
            $tabla->unique(['id_empresa', 'id_acuerdo', 'id_producto'], 'com_acuerdo_producto');
            $tabla->foreign(['id_empresa', 'id_acuerdo'], 'com_linea_acuerdo')->references(['id_empresa', 'id'])->on('com_acuerdos_compra')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'com_linea_acuerdo_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
        });
        Schema::create('com_ordenes_acuerdo_compra', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_orden')->primary();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_acuerdo');
            $tabla->string('clave_operacion', 32);
            $tabla->unsignedInteger('secuencia');
            $tabla->foreign(['id_empresa', 'id_orden'], 'com_acuerdo_orden')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_acuerdo'], 'com_orden_acuerdo')->references(['id_empresa', 'id_sucursal', 'id'])->on('com_acuerdos_compra')->restrictOnDelete();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'com_acuerdo_clave');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id_acuerdo', 'secuencia'], 'com_acuerdo_secuencia');
        });
        if (! DB::table('menu')->where('ruta', 'compras.acuerdos.index')->exists()) {
            $padre = DB::table('menu')->where('ruta', 'compras.ordenes-compra.index')->orderBy('id')->value('padre_id');
            DB::table('menu')->insert(['padre_id' => $padre, 'nombre' => 'Acuerdos marco', 'ruta' => 'compras.acuerdos.index', 'icono' => 'bi-file-earmark-check', 'orden' => 25, 'activo' => true, 'created_at' => now(), 'updated_at' => now()]);
        }
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        DB::table('menu')->where('ruta', 'compras.acuerdos.index')->delete();
        Schema::dropIfExists('com_ordenes_acuerdo_compra');
        Schema::dropIfExists('com_lineas_acuerdo_compra');
        Schema::dropIfExists('com_acuerdos_compra');
        Schema::table('erp_proveedores', fn (Blueprint $tabla) => $tabla->dropUnique('erp_proveedor_ambito_acuerdo'));
    }
};
