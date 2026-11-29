<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('hosp_emergencia_eventos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_movimiento')->constrained('hosp_movimientos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->string('tipo', 16);
            $table->string('fase', 16);
            $table->unsignedTinyInteger('nivel')->nullable();
            $table->longText('contenido');
            $table->timestamp('created_at');
            $table->index(['id_movimiento', 'id'], 'hosp_emergencia_cronologia');
            $table->unique(['id_movimiento', 'id_usuario', 'clave'], 'hosp_emergencia_envio_unico');
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('hosp_emergencia_eventos');
    }
};
