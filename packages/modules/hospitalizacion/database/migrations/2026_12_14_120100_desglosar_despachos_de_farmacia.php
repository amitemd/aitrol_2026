<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('hosp_dispensaciones', function (Blueprint $table): void {
            $table->unsignedBigInteger('cantidad_prescrita_milesimas')->nullable();
        });
        Schema::table('hosp_consumos', function (Blueprint $table): void {
            $table->unsignedBigInteger('cantidad_pauta_milesimas')->nullable();
        });

        Schema::create('hosp_dispensacion_despachos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_dispensacion')->constrained('hosp_dispensaciones')->restrictOnDelete();
            $table->foreignId('id_bodega')->constrained('inv_bodegas')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->unique(['id_dispensacion', 'clave'], 'hosp_despacho_clave_unica');
            $table->unsignedBigInteger('cantidad_milesimas');
            $table->string('lote', 80);
            $table->date('vencimiento');
            $table->text('recepcion');
            $table->foreignId('id_receptor')->nullable()->constrained('users')->restrictOnDelete();
            $table->timestamp('recibido_at')->nullable();
            $table->text('observacion_recepcion')->nullable();
            $table->timestamp('created_at');
        });
        Schema::create('hosp_despacho_devoluciones', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_despacho')->constrained('hosp_dispensacion_despachos')->restrictOnDelete();
            $table->foreignId('id_usuario')->constrained('users')->restrictOnDelete();
            $table->uuid('clave');
            $table->unique(['id_despacho', 'clave'], 'hosp_devolucion_clave_unica');
            $table->unsignedBigInteger('cantidad_milesimas');
            $table->text('motivo');
            $table->timestamp('created_at');
            $table->foreignId('id_receptor')->nullable()->constrained('users')->restrictOnDelete();
            $table->timestamp('recibido_at')->nullable();
        });
    }

    public function down(): void
    {
        if (DB::table('hosp_dispensacion_despachos')->exists()) {
            throw new RuntimeException('Conserva el historial de despachos de Farmacia.');
        }

        Schema::dropIfExists('hosp_despacho_devoluciones');
        Schema::dropIfExists('hosp_dispensacion_despachos');
        Schema::table('hosp_dispensaciones', function (Blueprint $table): void {
            $table->dropColumn('cantidad_prescrita_milesimas');
        });
        Schema::table('hosp_consumos', function (Blueprint $table): void {
            $table->dropColumn('cantidad_pauta_milesimas');
        });
    }
};
