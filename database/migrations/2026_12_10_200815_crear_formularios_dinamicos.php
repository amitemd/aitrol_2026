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
        Schema::create('formularios_dinamicos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->string('titulo', 120);
            $tabla->json('campos');
            $tabla->unsignedInteger('revision')->default(1);
            $tabla->unsignedInteger('revision_probada')->nullable();
            $tabla->foreignId('probado_por')->nullable()->constrained('users')->nullOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id']);
        });
        Schema::create('formularios_versiones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_formulario')->constrained('formularios_dinamicos')->restrictOnDelete();
            $tabla->unsignedInteger('revision');
            $tabla->string('titulo', 120);
            $tabla->json('campos');
            $tabla->foreignId('publicado_por')->nullable()->constrained('users')->nullOnDelete();
            $tabla->timestamp('publicado_at');
            $tabla->unique(['id_formulario', 'revision']);
        });
        Schema::create('formularios_respuestas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_version')->constrained('formularios_versiones')->restrictOnDelete();
            $tabla->foreignId('id_usuario')->nullable()->constrained('users')->nullOnDelete();
            $tabla->char('clave', 64)->unique();
            $tabla->longText('contenido');
            $tabla->timestamp('created_at');
        });

        foreach (['disenador-formularios.index', 'formularios-dinamicos.index'] as $opcion) {
            foreach (['leer', 'escribir', 'actualizar'] as $accion) {
                DB::table('permisos')->insertOrIgnoreUsing(['id_empresa', 'opcion', 'accion'],
                    DB::table('erp_empresas')->select('id')->selectRaw('? as opcion, ? as accion', [$opcion, $accion]));
            }
        }

        DB::table('menu')->insert([
            ['ruta' => 'disenador-formularios.index', 'nombre' => 'Diseñador de formularios', 'icono' => 'bi-ui-checks-grid', 'padre_id' => null, 'orden' => 93, 'solo_administrador' => false, 'created_at' => now(), 'updated_at' => now()],
            ['ruta' => 'formularios-dinamicos.index', 'nombre' => 'Formularios publicados', 'icono' => 'bi-card-checklist', 'padre_id' => null, 'orden' => 94, 'solo_administrador' => false, 'created_at' => now(), 'updated_at' => now()],
        ]);
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('formularios_dinamicos')->exists()) {
            throw new RuntimeException('La reversión borraría formularios. Conserva el esquema y aplica una corrección nueva.');
        }

        DB::table('menu')->whereIn('ruta', ['disenador-formularios.index', 'formularios-dinamicos.index'])->delete();
        DB::table('permisos')->whereIn('opcion', ['disenador-formularios.index', 'formularios-dinamicos.index'])->delete();
        Schema::dropIfExists('formularios_respuestas');
        Schema::dropIfExists('formularios_versiones');
        Schema::dropIfExists('formularios_dinamicos');
    }
};
