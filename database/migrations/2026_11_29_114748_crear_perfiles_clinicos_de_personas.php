<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('persona_perfiles_clinicos', function (Blueprint $table): void {
            $table->foreignId('id_empresa')->constrained('erp_empresas');
            $table->foreignId('id_persona')->constrained('personas');
            $table->foreignId('id_usuario')->constrained('users');
            $table->longText('contenido');
            $table->unsignedBigInteger('revision');
            $table->timestamps();
            $table->primary(['id_empresa', 'id_persona'], 'persona_perfil_clinico_pk');
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('persona_perfiles_clinicos');
    }
};
