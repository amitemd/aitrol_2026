<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('amb_recursos_agenda', function (Blueprint $table): void {
            $table->foreignId('id_empresa')->constrained('erp_empresas')->cascadeOnDelete();
            $table->string('recurso', 74);
            $table->primary(['id_empresa', 'recurso']);
        });

        Schema::table('amb_turnos', function (Blueprint $table): void {
            $table->uuid('clave_reserva')->nullable();
            $table->string('huella_reserva', 64)->nullable();
            $table->unsignedInteger('revision')->default(1);
            $table->boolean('cortesia')->default(false);
            $table->unique(['id_empresa', 'id_creador', 'clave_reserva'], 'amb_turnos_reserva_unica');
            $table->index(['id_empresa', 'fin'], 'amb_turnos_fin_index');
        });

        Schema::table('amb_transiciones', function (Blueprint $table): void {
            $table->text('detalle')->nullable();
        });

        Schema::create('amb_recursos_clinicos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('tipo', 24);
            $table->string('nombre', 160);
            $table->text('detalle');
            $table->unsignedInteger('revision')->default(1);
            $table->timestamps();
            $table->index(['id_empresa', 'tipo', 'nombre']);
        });

        Schema::create('amb_adjuntos', function (Blueprint $table): void {
            $table->foreignId('id_registro')->primary()->constrained('amb_registros')->restrictOnDelete();
            $table->string('mime', 32);
            $table->string('huella', 64);
            $table->mediumText('contenido');
        });

        Schema::table('amb_registros', function (Blueprint $table): void {
            $table->foreignId('id_procedimiento')->nullable()->constrained('amb_registros')->restrictOnDelete();
        });
    }

    public function down(): void
    {
        Schema::table('amb_registros', function (Blueprint $table): void {
            $table->dropConstrainedForeignId('id_procedimiento');
        });
        Schema::dropIfExists('amb_adjuntos');
        Schema::dropIfExists('amb_recursos_clinicos');
        Schema::table('amb_transiciones', function (Blueprint $table): void {
            $table->dropColumn('detalle');
        });
        Schema::table('amb_turnos', function (Blueprint $table): void {
            $table->dropUnique('amb_turnos_reserva_unica');
            $table->dropIndex('amb_turnos_fin_index');
            $table->dropColumn(['clave_reserva', 'huella_reserva', 'revision', 'cortesia']);
        });
        Schema::dropIfExists('amb_recursos_agenda');
    }
};
