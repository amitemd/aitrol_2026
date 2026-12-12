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
        Schema::create('amb_medicaciones', function (Blueprint $table) {
            $table->id();
            $table->foreignId('id_paciente')->constrained('amb_pacientes')->restrictOnDelete();
            $table->uuid('clave');
            $table->unique(['id_paciente', 'clave']);
        });

        Schema::create('amb_medicacion_cambios', function (Blueprint $table) {
            $table->id();
            $table->foreignId('id_medicacion')->constrained('amb_medicaciones')->restrictOnDelete();
            $table->foreignId('id_turno')->constrained('amb_turnos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('estado', 12);
            $table->longText('contenido');
            $table->timestamp('created_at');
            $table->index(['id_medicacion', 'id']);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('amb_medicacion_cambios');
        Schema::dropIfExists('amb_medicaciones');
    }
};
