<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('amb_pacientes', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->foreignId('id_persona')->constrained('personas')->restrictOnDelete();
            $table->unique(['id_empresa', 'id_persona']);
            $table->timestamps();
        });

        Schema::create('amb_turnos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->foreignId('id_paciente')->constrained('amb_pacientes')->restrictOnDelete();
            $table->foreignId('id_profesional')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_creador')->constrained('users')->restrictOnDelete();
            $table->dateTime('inicio');
            $table->dateTime('fin');
            $table->string('tipo', 20);
            $table->string('estado', 20);
            $table->string('consultorio', 80)->nullable();
            $table->string('especialidad', 100)->nullable();
            $table->string('seguro', 100)->nullable();
            $table->timestamps();
            $table->index(['id_empresa', 'inicio']);
            $table->index(['id_empresa', 'id_profesional', 'inicio']);
            $table->index(['id_empresa', 'id_paciente', 'inicio']);
        });

        Schema::create('amb_transiciones', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_turno')->constrained('amb_turnos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('estado', 20);
            $table->timestamp('created_at');
        });

        Schema::create('amb_registros', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_turno')->constrained('amb_turnos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_orden')->nullable()->constrained('amb_registros')->restrictOnDelete();
            $table->string('tipo', 30);
            $table->uuid('clave');
            $table->longText('contenido');
            $table->timestamp('created_at');
            $table->index(['id_turno', 'tipo', 'id']);
            $table->unique('id_orden');
            $table->unique(['id_turno', 'id_usuario', 'clave'], 'amb_registros_guardado_unico');
        });

        DB::table('menu')->insert([
            'nombre' => 'Ambulatorio', 'icono' => 'bi-heart-pulse', 'ruta' => 'ambulatorio.index',
            'orden' => 18, 'created_at' => now(), 'updated_at' => now(),
        ]);
        DB::table('erp_empresas')->select('id')->chunkById(100, function ($empresas): void {
            $permisos = [];
            foreach ($empresas as $empresa) {
                foreach (['ambulatorio.index', 'ambulatorio.ficha'] as $opcion) {
                    foreach (['leer', 'escribir', 'actualizar'] as $accion) {
                        $permisos[] = ['id_empresa' => $empresa->id, 'opcion' => $opcion, 'accion' => $accion];
                    }
                }
            }
            DB::table('permisos')->insertOrIgnore($permisos);
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('amb_registros');
        Schema::dropIfExists('amb_transiciones');
        Schema::dropIfExists('amb_turnos');
        Schema::dropIfExists('amb_pacientes');
        DB::table('menu')->where('ruta', 'ambulatorio.index')->delete();
    }
};
