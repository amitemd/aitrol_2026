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
        Schema::create('pr_proyectos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->foreignId('id_cliente')->nullable()->constrained('erp_clientes')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_centro_costo');
            $tabla->foreignId('id_responsable')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->string('codigo', 30);
            $tabla->string('nombre', 160);
            $tabla->string('descripcion', 500)->nullable();
            $tabla->date('inicio');
            $tabla->date('fin')->nullable();
            $tabla->string('estado', 20)->default('borrador');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'codigo'], 'pr_proyecto_codigo');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_proyecto_clave');
            $tabla->unique(['id_empresa', 'id'], 'pr_proyecto_empresa_id');
            $tabla->unique(['id_empresa', 'id_centro_costo'], 'pr_proyecto_centro');
            $tabla->unique(['id_empresa', 'id_sucursal', 'id'], 'pr_proyecto_sucursal_id');
            $tabla->index(['id_empresa', 'id_sucursal', 'estado'], 'pr_proyecto_estado');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'pr_proyecto_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_centro_costo'], 'pr_proyecto_centro_fk')->references(['id_empresa', 'id'])->on('co_centros_costos')->restrictOnDelete();
        });

        Schema::create('pr_recursos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_empleado');
            $tabla->unsignedBigInteger('costo_hora');
            $tabla->unsignedBigInteger('tarifa_hora');
            $tabla->unsignedSmallInteger('minutos_dia');
            $tabla->boolean('activo')->default(true);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_proyecto', 'id_empleado'], 'pr_recurso_empleado');
            $tabla->unique(['id_empresa', 'id_proyecto', 'id'], 'pr_recurso_ambito');
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_proyecto'], 'pr_recurso_proyecto')->references(['id_empresa', 'id_sucursal', 'id'])->on('pr_proyectos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_empleado'], 'pr_recurso_empleado_fk')->references(['id_empresa', 'id_sucursal', 'id'])->on('rh_empleados')->restrictOnDelete();
        });

        Schema::create('pr_tareas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_recurso')->nullable();
            $tabla->unsignedBigInteger('id_predecesora')->nullable();
            $tabla->string('nombre', 160);
            $tabla->string('descripcion', 500)->nullable();
            $tabla->date('inicio');
            $tabla->date('fin');
            $tabla->unsignedInteger('minutos_previstos')->default(0);
            $tabla->unsignedSmallInteger('avance')->default(0);
            $tabla->string('estado', 20)->default('pendiente');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_tarea_clave');
            $tabla->unique(['id_empresa', 'id_proyecto', 'id'], 'pr_tarea_ambito');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_tarea_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_recurso'], 'pr_tarea_recurso')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_recursos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_predecesora'], 'pr_tarea_predecesora')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_tareas')->restrictOnDelete();
        });

        Schema::create('pr_presupuestos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedInteger('version');
            $tabla->unsignedBigInteger('ingresos')->default(0);
            $tabla->unsignedBigInteger('materiales')->default(0);
            $tabla->unsignedBigInteger('mano_obra')->default(0);
            $tabla->unsignedBigInteger('servicios')->default(0);
            $tabla->unsignedBigInteger('otros')->default(0);
            $tabla->string('estado', 20)->default('borrador');
            $tabla->string('observacion', 500)->nullable();
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('aprobado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('aprobado_at')->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'id_proyecto', 'version'], 'pr_presupuesto_version');
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_presupuesto_clave');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_presupuesto_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
        });

        Schema::create('pr_tiempos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->unsignedBigInteger('id_tarea');
            $tabla->unsignedBigInteger('id_recurso');
            $tabla->date('fecha');
            $tabla->unsignedSmallInteger('minutos');
            $tabla->unsignedBigInteger('costo_hora');
            $tabla->unsignedBigInteger('tarifa_hora');
            $tabla->unsignedBigInteger('costo');
            $tabla->boolean('facturable')->default(false);
            $tabla->unsignedBigInteger('importe_facturable')->default(0);
            $tabla->string('descripcion', 500);
            $tabla->string('estado', 20)->default('pendiente');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_empresa', 'clave_operacion'], 'pr_tiempo_clave');
            $tabla->index(['id_empresa', 'id_recurso', 'fecha'], 'pr_tiempo_recurso_fecha');
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_tarea'], 'pr_tiempo_tarea')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_tareas')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_proyecto', 'id_recurso'], 'pr_tiempo_recurso')->references(['id_empresa', 'id_proyecto', 'id'])->on('pr_recursos')->restrictOnDelete();
        });

        Schema::create('pr_eventos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_proyecto');
            $tabla->string('entidad', 24);
            $tabla->unsignedBigInteger('id_entidad');
            $tabla->string('accion', 24);
            $tabla->string('motivo', 250)->nullable();
            $tabla->json('datos')->nullable();
            $tabla->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id_proyecto', 'id'], 'pr_evento_historia');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'pr_evento_proyecto')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
        });

        Schema::table('com_documentos', function (Blueprint $tabla): void {
            $tabla->unsignedBigInteger('id_proyecto')->nullable();
            $tabla->index(['id_empresa', 'id_proyecto', 'tipo', 'fecha'], 'com_documento_proyecto');
            $tabla->foreign(['id_empresa', 'id_proyecto'], 'com_documento_proyecto_fk')->references(['id_empresa', 'id'])->on('pr_proyectos')->restrictOnDelete();
        });

        DB::table('erp_empresas')->select('id')->chunkById(500, function ($empresas): void {
            $permisos = [];
            foreach ($empresas as $empresa) {
                foreach (['leer', 'escribir', 'actualizar', 'eliminar'] as $accion) {
                    $permisos[] = ['id_empresa' => $empresa->id, 'opcion' => 'proyectos.index', 'accion' => $accion];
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
        Schema::table('com_documentos', function (Blueprint $tabla): void {
            $tabla->dropForeign('com_documento_proyecto_fk');
            $tabla->dropIndex('com_documento_proyecto');
            $tabla->dropColumn('id_proyecto');
        });
        foreach (['pr_eventos', 'pr_tiempos', 'pr_presupuestos', 'pr_tareas', 'pr_recursos', 'pr_proyectos'] as $tabla) {
            Schema::dropIfExists($tabla);
        }
        DB::table('permisos')->where('opcion', 'proyectos.index')->delete();
    }
};
