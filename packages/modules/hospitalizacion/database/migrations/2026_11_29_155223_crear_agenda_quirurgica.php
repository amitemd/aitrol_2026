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
        Schema::create('hosp_quirofanos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->string('nombre', 60);
            $table->unique(['id_empresa', 'nombre']);
        });
        Schema::create('hosp_cirugias', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->foreignId('id_estancia')->constrained('hosp_estancias')->restrictOnDelete();
            $table->foreignId('id_quirofano')->constrained('hosp_quirofanos')->restrictOnDelete();
            $table->foreignId('id_cirujano')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_anestesia')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->dateTime('inicio');
            $table->dateTime('fin');
            $table->unsignedSmallInteger('preparacion');
            $table->unsignedSmallInteger('duracion');
            $table->unsignedSmallInteger('limpieza');
            $table->string('prioridad', 16);
            $table->string('estado', 16);
            $table->longText('contenido');
            $table->unique(['id_empresa', 'clave']);
            $table->index(['id_empresa', 'inicio']);
        });
        Schema::create('hosp_cirugia_eventos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_cirugia')->constrained('hosp_cirugias')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('tipo', 20);
            $table->longText('detalle');
            $table->timestamp('created_at');
        });

        DB::table('erp_empresas')->select('id')->chunkById(100, function ($empresas): void {
            $filas = [];
            foreach ($empresas as $empresa) {
                foreach (['leer', 'escribir', 'actualizar'] as $accion) {
                    $filas[] = ['id_empresa' => $empresa->id, 'opcion' => 'hospitalizacion.servicios.odontologia', 'accion' => $accion];
                }
            }
            DB::table('permisos')->insertOrIgnore($filas);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('hosp_cirugia_eventos');
        Schema::dropIfExists('hosp_cirugias');
        Schema::dropIfExists('hosp_quirofanos');
    }
};
