<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('erp_importaciones_datos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->unsignedBigInteger('id_sucursal');
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('clase', 24);
            $table->string('archivo', 180);
            $table->string('huella', 64);
            $table->json('filas');
            $table->json('resultados')->nullable();
            $table->string('estado', 16)->default('preparada');
            $table->timestamp('confirmada_at')->nullable();
            $table->timestamps();
            $table->foreign(['id_empresa', 'id_sucursal'], 'erp_import_datos_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $table->unique(['id_empresa', 'id_sucursal', 'clase', 'huella'], 'erp_import_datos_huella');
            $table->index(['id_empresa', 'id_sucursal', 'clase', 'id'], 'erp_import_datos_historial');
        });
        Schema::create('com_importaciones_compra', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->unsignedBigInteger('id_sucursal');
            $table->unsignedBigInteger('id_orden');
            $table->unsignedBigInteger('id_bodega');
            $table->unsignedBigInteger('id_cuenta_transito');
            $table->string('numero', 60);
            $table->string('procedencia', 120);
            $table->string('referencia_embarque', 120)->nullable();
            $table->string('observacion', 500)->nullable();
            $table->date('fecha');
            $table->string('estado', 16)->default('abierta');
            $table->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $table->foreignId('liquidado_por')->nullable()->constrained('users')->restrictOnDelete();
            $table->date('fecha_liquidacion')->nullable();
            $table->unsignedBigInteger('id_asiento')->nullable();
            $table->timestamps();
            $table->unique(['id_empresa', 'id'], 'com_importacion_empresa');
            $table->unique(['id_empresa', 'numero'], 'com_importacion_numero');
            $table->unique(['id_empresa', 'id_orden'], 'com_importacion_orden');
            $table->foreign(['id_empresa', 'id_sucursal'], 'com_importacion_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_orden'], 'com_importacion_orden_fk')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_bodega'], 'com_importacion_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_cuenta_transito'], 'com_importacion_transito')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_asiento'], 'com_importacion_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $table->index(['id_empresa', 'id_sucursal', 'estado', 'id'], 'com_importacion_estado');
        });
        Schema::create('com_documentos_importacion', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_importacion');
            $table->unsignedBigInteger('id_documento');
            $table->string('clase', 20);
            $table->string('moneda', 3)->default('USD');
            $table->string('referencia_original', 120)->nullable();
            $table->unique(['id_empresa', 'id_documento'], 'com_importacion_documento');
            $table->index(['id_empresa', 'id_importacion'], 'com_importacion_documentos');
            $table->foreign(['id_empresa', 'id_importacion'], 'com_doc_importacion_fk')->references(['id_empresa', 'id'])->on('com_importaciones_compra')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_documento'], 'com_doc_importacion_doc')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
        });
        Schema::create('com_partidas_importacion', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_importacion');
            $table->unsignedBigInteger('id_linea_orden');
            $table->unsignedBigInteger('id_producto');
            $table->unsignedBigInteger('cantidad');
            $table->unsignedBigInteger('costo_mercaderia');
            $table->unsignedBigInteger('costo_gastos');
            $table->unsignedBigInteger('costo_unitario');
            $table->unsignedBigInteger('id_operacion');
            $table->unique(['id_empresa', 'id_importacion', 'id_linea_orden'], 'com_importacion_partida');
            $table->foreign(['id_empresa', 'id_importacion'], 'com_partida_importacion_fk')->references(['id_empresa', 'id'])->on('com_importaciones_compra')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_producto'], 'com_partida_importacion_producto')->references(['id_empresa', 'id'])->on('inv_productos')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_linea_orden'], 'com_partida_importacion_linea')->references(['id_empresa', 'id'])->on('com_lineas')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_operacion'], 'com_partida_importacion_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
        });
        if (! DB::table('menu')->where('ruta', 'compras.importaciones.index')->exists()) {
            $padre = DB::table('menu')->where('ruta', 'compras.ordenes-compra.index')->orderBy('id')->value('padre_id');
            DB::table('menu')->insert(['padre_id' => $padre, 'nombre' => 'Importaciones de compras', 'ruta' => 'compras.importaciones.index', 'icono' => 'bi-globe-americas', 'orden' => 26, 'activo' => true, 'created_at' => now(), 'updated_at' => now()]);
        }
    }

    public function down(): void
    {
        DB::table('menu')->where('ruta', 'compras.importaciones.index')->delete();
        Schema::dropIfExists('com_partidas_importacion');
        Schema::dropIfExists('com_documentos_importacion');
        Schema::dropIfExists('com_importaciones_compra');
        Schema::dropIfExists('erp_importaciones_datos');
    }
};
