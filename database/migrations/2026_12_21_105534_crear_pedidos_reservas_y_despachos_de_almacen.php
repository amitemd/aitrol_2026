<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('erp_clientes', function (Blueprint $tabla): void {
            $tabla->unique(['id_empresa', 'id'], 'wms_cliente_ambito');
        });
        Schema::create('inv_wms_pedidos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_cliente');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_cotizacion')->nullable();
            $tabla->unsignedBigInteger('id_proyecto')->nullable();
            $tabla->string('numero', 60);
            $tabla->date('fecha');
            $tabla->string('estado', 20)->default('borrador');
            $tabla->string('observacion', 250)->nullable();
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'wms_pedido_ambito');
            $tabla->unique(['id_empresa', 'numero'], 'wms_pedido_numero');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'wms_pedido_clave');
            $tabla->unique(['id_empresa', 'id_cotizacion'], 'wms_pedido_cotizacion_unica');
            $tabla->index(['id_empresa', 'id_sucursal', 'fecha'], 'wms_pedido_fecha_idx');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'wms_pedido_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega'], 'wms_pedido_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cliente'], 'wms_pedido_cliente')->references(['id_empresa', 'id'])->on('erp_clientes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cotizacion'], 'wms_pedido_cotizacion')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'wms_pedido_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
        });
        Schema::create('inv_wms_partidas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_pedido');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('precio');
            $tabla->uuid('clave_operacion')->nullable();
            $tabla->string('huella', 64)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_pedido', 'id'], 'wms_partida_ambito');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'wms_partida_clave');
            $tabla->foreign(['id_empresa', 'id_pedido'], 'wms_partida_pedido')->references(['id_empresa', 'id'])->on('inv_wms_pedidos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto'], 'wms_partida_producto')->references(['id_empresa', 'id_producto'])->on('inv_wms_productos')->restrictOnDelete();
        });
        Schema::create('inv_wms_reservas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_pedido');
            $tabla->unsignedBigInteger('id_partida');
            $tabla->unsignedBigInteger('id_existencia');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unsignedBigInteger('recogida')->default(0);
            $tabla->unsignedBigInteger('empacada')->default(0);
            $tabla->unsignedBigInteger('despachada')->default(0);
            $tabla->unsignedBigInteger('liberada')->default(0);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'wms_reserva_unica');
            $tabla->unique(['id_empresa', 'id_pedido', 'id'], 'wms_reserva_ambito');
            $tabla->index(['id_empresa', 'id_existencia'], 'wms_reserva_existencia_idx');
            $tabla->foreign(['id_empresa', 'id_pedido', 'id_partida'], 'wms_reserva_partida')->references(['id_empresa', 'id_pedido', 'id'])->on('inv_wms_partidas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_existencia'], 'wms_reserva_existencia')->references(['id_empresa', 'id'])->on('inv_wms_existencias')->restrictOnDelete();
        });
        Schema::create('inv_wms_paquetes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_pedido');
            $tabla->string('codigo', 60);
            $tabla->string('estado', 20)->default('empacado');
            $tabla->unsignedBigInteger('id_documento')->nullable();
            $tabla->timestamp('despachado_at')->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_pedido', 'id'], 'wms_paquete_ambito');
            $tabla->unique(['id_empresa', 'id_pedido', 'codigo'], 'wms_paquete_codigo');
            $tabla->unique(['id_empresa', 'id_documento'], 'wms_paquete_documento_unico');
            $tabla->foreign(['id_empresa', 'id_pedido'], 'wms_paquete_pedido')->references(['id_empresa', 'id'])->on('inv_wms_pedidos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_documento'], 'wms_paquete_documento')->references(['id_empresa', 'id'])->on('com_documentos')->restrictOnDelete();
        });
        Schema::create('inv_wms_paquete_lineas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_pedido');
            $tabla->unsignedBigInteger('id_paquete');
            $tabla->unsignedBigInteger('id_reserva');
            $tabla->unsignedBigInteger('cantidad');
            $tabla->unique(['id_empresa', 'id_paquete', 'id_reserva'], 'wms_paquete_linea_unica');
            $tabla->foreign(['id_empresa', 'id_pedido', 'id_paquete'], 'wms_paquete_linea_paquete')->references(['id_empresa', 'id_pedido', 'id'])->on('inv_wms_paquetes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_pedido', 'id_reserva'], 'wms_paquete_linea_reserva')->references(['id_empresa', 'id_pedido', 'id'])->on('inv_wms_reservas')->restrictOnDelete();
        });
        Schema::create('inv_wms_eventos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_pedido');
            $tabla->string('tipo', 30);
            $tabla->unsignedBigInteger('id_registro')->nullable();
            $tabla->string('detalle', 500);
            $tabla->uuid('clave_operacion')->nullable();
            $tabla->string('huella', 64)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'wms_evento_clave');
            $tabla->index(['id_empresa', 'id_pedido', 'id'], 'wms_evento_pedido_idx');
            $tabla->foreign(['id_empresa', 'id_pedido'], 'wms_evento_pedido')->references(['id_empresa', 'id'])->on('inv_wms_pedidos')->restrictOnDelete();
        });
        Schema::table('inv_wms_movimientos', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_reserva')->nullable();
            $tabla->foreign(['id_empresa', 'id_reserva'], 'wms_movimiento_reserva')->references(['id_empresa', 'id'])->on('inv_wms_reservas')->restrictOnDelete();
        });
    }

    public function down(): void
    {
        Schema::table('inv_wms_movimientos', function (Blueprint $tabla): void {
            $tabla->dropForeign('wms_movimiento_reserva');
            $tabla->dropColumn('id_reserva');
        });
        foreach (['inv_wms_eventos', 'inv_wms_paquete_lineas', 'inv_wms_paquetes', 'inv_wms_reservas', 'inv_wms_partidas', 'inv_wms_pedidos'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
        Schema::table('erp_clientes', function (Blueprint $tabla): void {
            $tabla->dropUnique('wms_cliente_ambito');
        });
    }
};
