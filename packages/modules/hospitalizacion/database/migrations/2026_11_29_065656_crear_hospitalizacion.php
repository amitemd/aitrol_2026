<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('hosp_camas', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->string('unidad', 24);
            $table->string('habitacion', 40);
            $table->string('codigo', 30);
            $table->string('estado', 16);
            $table->timestamps();
            $table->unique(['id_empresa', 'unidad', 'habitacion', 'codigo'], 'hosp_cama_ubicacion_unica');
            $table->index(['id_empresa', 'estado']);
        });

        Schema::create('hosp_estancias', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->foreignId('id_persona')->constrained('personas')->restrictOnDelete();
            $table->foreignId('id_persona_activa')->nullable()->constrained('personas')->restrictOnDelete();
            $table->foreignId('id_cama')->nullable()->constrained('hosp_camas')->restrictOnDelete();
            $table->foreignId('id_ingreso')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_responsable')->nullable()->constrained('users')->restrictOnDelete();
            $table->foreignId('id_egreso')->nullable()->constrained('users')->restrictOnDelete();
            $table->string('unidad', 24);
            $table->string('procedencia', 24);
            $table->string('egreso', 24)->nullable();
            $table->string('sexo_registrado', 1)->nullable();
            $table->longText('grupo_sanguineo')->nullable();
            $table->longText('motivo');
            $table->longText('resumen_alta')->nullable();
            $table->timestamp('ingreso_at');
            $table->timestamp('egreso_at')->nullable();
            $table->timestamps();
            $table->unique(['id_empresa', 'id_persona_activa'], 'hosp_persona_activa_unica');
            $table->unique('id_cama');
            $table->index(['id_empresa', 'egreso_at', 'id']);
            $table->index(['id_empresa', 'unidad', 'egreso_at', 'id'], 'hosp_censo_unidad');
        });

        Schema::create('hosp_movimientos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->foreignId('cama_anterior')->nullable()->constrained('hosp_camas')->restrictOnDelete();
            $table->foreignId('cama_destino')->nullable()->constrained('hosp_camas')->restrictOnDelete();
            $table->string('unidad', 24);
            $table->string('tipo', 15);
            $table->timestamp('created_at');
            $table->index(['id_estancia', 'id']);
        });

        Schema::create('hosp_solicitudes', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->string('area', 24);
            $table->string('estado', 16);
            $table->string('prioridad', 16);
            $table->longText('contenido');
            $table->timestamps();
            $table->index(['id_estancia', 'area', 'estado', 'id'], 'hosp_solicitudes_estancia');
            $table->unique(['id_estancia', 'id_usuario', 'clave'], 'hosp_solicitudes_clave_unica');
        });

        Schema::create('hosp_solicitud_eventos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_solicitud')->constrained('hosp_solicitudes')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('estado', 16);
            $table->longText('detalle')->nullable();
            $table->timestamp('created_at');
            $table->index(['id_solicitud', 'id'], 'hosp_solicitud_eventos_historial');
        });

        DB::table('menu')->insert([
            'nombre' => 'Hospitalización', 'icono' => 'bi-hospital', 'ruta' => 'hospitalizacion.index',
            'orden' => 19, 'created_at' => now(), 'updated_at' => now(),
        ]);

        $opciones = array_filter(array_keys(config('accesos')), fn (string $opcion): bool => str_starts_with($opcion, 'hospitalizacion.'));
        DB::table('erp_empresas')->select('id')->chunkById(50, function ($empresas) use ($opciones): void {
            $filas = [];
            foreach ($empresas as $empresa) {
                foreach ($opciones as $opcion) {
                    foreach (['leer', 'escribir', 'actualizar'] as $accion) {
                        $filas[] = ['id_empresa' => $empresa->id, 'opcion' => $opcion, 'accion' => $accion];
                    }
                }
            }
            DB::table('permisos')->insertOrIgnore($filas);
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('hosp_solicitud_eventos');
        Schema::dropIfExists('hosp_solicitudes');
        Schema::dropIfExists('hosp_movimientos');
        Schema::dropIfExists('hosp_estancias');
        Schema::dropIfExists('hosp_camas');
        DB::table('menu')->where('ruta', 'hospitalizacion.index')->delete();
    }
};
