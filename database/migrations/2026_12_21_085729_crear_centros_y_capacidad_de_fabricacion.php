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
        Schema::create('inv_fabricacion_centros', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->string('codigo', 40);
            $tabla->string('nombre', 120);
            $tabla->boolean('activo')->default(true);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('modificado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id'], 'inv_fab_centro_ambito');
            $tabla->unique(['id_empresa', 'codigo'], 'inv_fab_centro_codigo');
        });

        Schema::create('inv_fabricacion_calendarios', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->unsignedTinyInteger('dia');
            $tabla->unsignedSmallInteger('inicio');
            $tabla->unsignedSmallInteger('fin');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id_centro', 'dia'], 'inv_fab_calendario_dia');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'inv_fab_calendario_suc')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_centro'], 'inv_fab_calendario_centro')->references(['id_empresa', 'id'])->on('inv_fabricacion_centros')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_excepciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->date('fecha');
            $tabla->unsignedSmallInteger('inicio');
            $tabla->unsignedSmallInteger('fin');
            $tabla->string('motivo', 250);
            $tabla->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_sucursal', 'id_centro', 'fecha'], 'inv_fab_excepcion_fecha');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'inv_fab_excepcion_suc')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_centro'], 'inv_fab_excepcion_centro')->references(['id_empresa', 'id'])->on('inv_fabricacion_centros')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_ruta_receta', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_receta');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->unsignedSmallInteger('secuencia');
            $tabla->string('nombre', 120);
            $tabla->unsignedInteger('minutos_preparacion');
            $tabla->unsignedInteger('minutos_produccion');
            $tabla->unique(['id_empresa', 'id_receta', 'secuencia'], 'inv_fab_ruta_receta_paso');
            $tabla->foreign(['id_empresa', 'id_receta'], 'inv_fab_ruta_receta_fk')->references(['id_empresa', 'id'])->on('inv_fabricacion_recetas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_centro'], 'inv_fab_ruta_receta_centro')->references(['id_empresa', 'id'])->on('inv_fabricacion_centros')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_ruta_orden', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->unsignedSmallInteger('secuencia');
            $tabla->string('nombre', 120);
            $tabla->unsignedBigInteger('minutos');
            $tabla->unique(['id_empresa', 'id_orden', 'secuencia'], 'inv_fab_ruta_orden_paso');
            $tabla->unique(['id_empresa', 'id_orden', 'id_centro', 'id'], 'inv_fab_ruta_orden_ambito');
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_fab_ruta_orden_fk')->references(['id_empresa', 'id'])->on('inv_fabricacion_ordenes')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_centro'], 'inv_fab_ruta_orden_centro')->references(['id_empresa', 'id'])->on('inv_fabricacion_centros')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_reservas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->unsignedBigInteger('id_operacion');
            $tabla->date('fecha');
            $tabla->unsignedSmallInteger('inicio');
            $tabla->unsignedSmallInteger('fin');
            $tabla->index(['id_empresa', 'id_sucursal', 'id_centro', 'fecha', 'inicio'], 'inv_fab_reservas_agenda');
            $tabla->index(['id_empresa', 'id_orden'], 'inv_fab_reservas_orden');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'inv_fab_reserva_suc')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_orden', 'id_centro', 'id_operacion'], 'inv_fab_reserva_operacion')->references(['id_empresa', 'id_orden', 'id_centro', 'id'])->on('inv_fabricacion_ruta_orden')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['inv_fabricacion_reservas', 'inv_fabricacion_ruta_orden', 'inv_fabricacion_ruta_receta', 'inv_fabricacion_excepciones', 'inv_fabricacion_calendarios', 'inv_fabricacion_centros'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
    }
};
