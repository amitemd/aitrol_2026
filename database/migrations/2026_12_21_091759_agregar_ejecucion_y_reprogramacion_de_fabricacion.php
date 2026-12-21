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
        Schema::table('inv_fabricacion_ruta_orden', function (Blueprint $tabla): void {
            $tabla->string('estado', 20)->default('pendiente');
            $tabla->unsignedBigInteger('segundos_reales')->default(0);
            $tabla->timestamp('inicio_real')->nullable();
            $tabla->timestamp('fin_real')->nullable();
            $tabla->timestamp('ultimo_inicio')->nullable();
            $tabla->index(['id_empresa', 'id_centro', 'estado'], 'inv_fab_operacion_estado');
        });

        Schema::create('inv_fabricacion_eventos_operacion', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->unsignedBigInteger('id_centro');
            $tabla->unsignedBigInteger('id_operacion');
            $tabla->string('tipo', 20);
            $tabla->string('motivo', 250)->nullable();
            $tabla->unsignedBigInteger('segundos');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('registrado_at');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_evento_op_clave');
            $tabla->index(['id_empresa', 'id_orden', 'id_operacion', 'id'], 'inv_fab_evento_op_historia');
            $tabla->foreign(['id_empresa', 'id_orden', 'id_centro', 'id_operacion'], 'inv_fab_evento_op_fk')->references(['id_empresa', 'id_orden', 'id_centro', 'id'])->on('inv_fabricacion_ruta_orden')->restrictOnDelete();
        });

        Schema::create('inv_fabricacion_reprogramaciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_orden');
            $tabla->date('fecha_anterior');
            $tabla->date('fecha_nueva');
            $tabla->string('motivo', 250);
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $tabla->timestamp('registrado_at');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'inv_fab_reprog_clave');
            $tabla->unique(['id_empresa', 'id_orden', 'id'], 'inv_fab_reprog_ambito');
            $tabla->foreign(['id_empresa', 'id_orden'], 'inv_fab_reprog_orden_fk')->references(['id_empresa', 'id'])->on('inv_fabricacion_ordenes')->restrictOnDelete();
        });

        Schema::table('inv_fabricacion_reservas', function (Blueprint $tabla): void {
            $tabla->boolean('vigente')->default(true);
            $tabla->unsignedBigInteger('id_reprogramacion')->nullable();
            $tabla->foreign(['id_empresa', 'id_orden', 'id_reprogramacion'], 'inv_fab_reserva_reprog_fk')->references(['id_empresa', 'id_orden', 'id'])->on('inv_fabricacion_reprogramaciones')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('inv_fabricacion_reservas', function (Blueprint $tabla): void {
            $tabla->dropForeign('inv_fab_reserva_reprog_fk');
            $tabla->dropColumn(['vigente', 'id_reprogramacion']);
        });
        Schema::dropIfExists('inv_fabricacion_reprogramaciones');
        Schema::dropIfExists('inv_fabricacion_eventos_operacion');
        Schema::table('inv_fabricacion_ruta_orden', function (Blueprint $tabla): void {
            $tabla->dropIndex('inv_fab_operacion_estado');
            $tabla->dropColumn(['estado', 'segundos_reales', 'inicio_real', 'fin_real', 'ultimo_inicio']);
        });
    }
};
