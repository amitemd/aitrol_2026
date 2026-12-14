<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('hosp_dispensaciones', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_solicitud')->nullable()->unique()->constrained('hosp_solicitudes')->restrictOnDelete();
            $table->foreignId('id_registro')->nullable()->unique()->constrained('amb_registros')->restrictOnDelete();
            $table->foreignId('id_bodega')->constrained('inv_bodegas')->restrictOnDelete();
            $table->foreignId('id_producto')->constrained('inv_productos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->unsignedBigInteger('cantidad_milesimas');
            $table->string('destino', 16);
            $table->text('recepcion');
            $table->timestamp('created_at');
        });
    }

    public function down(): void
    {
        if (DB::table('hosp_dispensaciones')->exists()) {
            throw new RuntimeException('Conserva el historial de entregas con una migración de corrección.');
        }

        Schema::dropIfExists('hosp_dispensaciones');
    }
};
