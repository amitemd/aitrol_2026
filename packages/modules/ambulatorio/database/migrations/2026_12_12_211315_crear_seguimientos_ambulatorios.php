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
        Schema::create('amb_seguimientos', function (Blueprint $table) {
            $table->id();
            $table->foreignId('id_registro')->constrained('amb_registros')->restrictOnDelete();
            $table->foreignId('id_responsable')->constrained('users')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->string('estado', 24);
            $table->string('prioridad', 12);
            $table->date('vencimiento')->nullable();
            $table->longText('contenido')->nullable();
            $table->timestamp('created_at');
            $table->index(['id_registro', 'id']);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::dropIfExists('amb_seguimientos');
    }
};
