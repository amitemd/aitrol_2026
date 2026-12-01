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
        Schema::table('inv_operaciones', function (Blueprint $table): void {
            $table->unsignedBigInteger('id_traslado_original')->nullable();
            $table->foreign(['id_empresa', 'id_traslado_original'], 'inv_operacion_traslado_original_fk')
                ->references(['id_empresa', 'id'])->on('inv_operaciones')->restrictOnDelete();
            $table->index(['id_empresa', 'id_traslado_original'], 'inv_operaciones_traslado_original_idx');
            $table->string('estado_recepcion', 24)->nullable();
            $table->string('observacion_recepcion', 250)->nullable();
            $table->timestamp('recibido_at')->nullable();
            $table->foreignId('id_receptor')->nullable()->constrained('users')->nullOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('inv_operaciones', function (Blueprint $table): void {
            $table->dropForeign('inv_operacion_traslado_original_fk');
            $table->dropIndex('inv_operaciones_traslado_original_idx');
            $table->dropConstrainedForeignId('id_receptor');
            $table->dropColumn(['id_traslado_original', 'estado_recepcion', 'observacion_recepcion', 'recibido_at']);
        });
    }
};
