<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('inv_guias_remision', function (Blueprint $table): void {
            $table->id();
            $table->unsignedBigInteger('id_empresa');
            $table->unsignedBigInteger('id_operacion');
            $table->foreign(['id_empresa', 'id_operacion'], 'inv_guias_operacion_fk')
                ->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $table->unique(['id_empresa', 'id_operacion'], 'inv_guias_operacion_unica');
            $table->foreignId('id_usuario')->nullable()->constrained('users')->nullOnDelete();
            $table->string('direccion_origen', 255);
            $table->string('direccion_destino', 255);
            $table->string('transportista', 160);
            $table->string('identificacion_transportista', 30);
            $table->string('placa', 20);
            $table->date('fecha_inicio');
            $table->date('fecha_fin');
            $table->string('ruta', 255);
            $table->timestamps();
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('inv_guias_remision');
    }
};
