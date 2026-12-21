<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('inv_wms_conteos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_ubicacion')->nullable();
            $tabla->string('numero', 60);
            $tabla->date('fecha');
            $tabla->string('estado', 20)->default('abierto');
            $tabla->string('motivo', 250);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('aprobado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('aprobado_at')->nullable();
            $tabla->foreignId('revertido_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('revertido_at')->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'wms_conteo_unico');
            $tabla->unique(['id_empresa', 'id_bodega', 'id'], 'wms_conteo_ambito');
            $tabla->unique(['id_empresa', 'numero'], 'wms_conteo_numero');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'wms_conteo_clave');
            $tabla->index(['id_empresa', 'id_sucursal', 'fecha'], 'wms_conteo_fecha');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'wms_conteo_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega'], 'wms_conteo_bodega')->references(['id_empresa', 'id'])->on('inv_bodegas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega', 'id_ubicacion'], 'wms_conteo_ubicacion')->references(['id_empresa', 'id_bodega', 'id'])->on('inv_wms_ubicaciones')->restrictOnDelete();
        });
        Schema::create('inv_wms_conteo_lineas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_conteo');
            $tabla->unsignedBigInteger('id_producto');
            $tabla->unsignedBigInteger('id_bodega');
            $tabla->unsignedBigInteger('id_ubicacion');
            $tabla->unsignedBigInteger('id_traza');
            $tabla->unsignedBigInteger('esperada');
            $tabla->unsignedBigInteger('contada')->nullable();
            $tabla->unsignedBigInteger('id_ultimo_movimiento')->nullable();
            $tabla->unsignedBigInteger('costo_unitario')->nullable();
            $tabla->unsignedBigInteger('id_operacion')->nullable();
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->unsignedBigInteger('id_operacion_reversa')->nullable();
            $tabla->unsignedBigInteger('id_asiento_reversa')->nullable();
            $tabla->foreignId('contado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('contado_at')->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_conteo', 'id'], 'wms_conteo_linea_ambito');
            $tabla->unique(['id_empresa', 'id_conteo', 'id_ubicacion', 'id_traza'], 'wms_conteo_linea_unica');
            $tabla->foreign(['id_empresa', 'id_bodega', 'id_conteo'], 'wms_conteo_linea_conteo')->references(['id_empresa', 'id_bodega', 'id'])->on('inv_wms_conteos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_producto', 'id_traza'], 'wms_conteo_linea_traza')->references(['id_empresa', 'id_producto', 'id'])->on('inv_wms_trazas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_bodega', 'id_ubicacion'], 'wms_conteo_linea_ubicacion')->references(['id_empresa', 'id_bodega', 'id'])->on('inv_wms_ubicaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_ultimo_movimiento'], 'wms_conteo_linea_movimiento')->references(['id_empresa', 'id'])->on('inv_wms_movimientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion'], 'wms_conteo_linea_operacion')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_operacion_reversa'], 'wms_conteo_linea_operacion_rev')->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'wms_conteo_linea_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento_reversa'], 'wms_conteo_linea_asiento_rev')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
        });
        Schema::create('inv_wms_conteo_eventos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_conteo');
            $tabla->unsignedBigInteger('id_linea')->nullable();
            $tabla->string('tipo', 30);
            $tabla->string('detalle', 250);
            $tabla->unsignedBigInteger('cantidad_anterior')->nullable();
            $tabla->unsignedBigInteger('cantidad_nueva')->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id_conteo', 'id'], 'wms_conteo_evento_idx');
            $tabla->foreign(['id_empresa', 'id_conteo'], 'wms_conteo_evento_conteo')->references(['id_empresa', 'id'])->on('inv_wms_conteos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_conteo', 'id_linea'], 'wms_conteo_evento_linea')->references(['id_empresa', 'id_conteo', 'id'])->on('inv_wms_conteo_lineas')->restrictOnDelete();
        });
    }

    public function down(): void
    {
        foreach (['inv_wms_conteo_eventos', 'inv_wms_conteo_lineas', 'inv_wms_conteos'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
    }
};
