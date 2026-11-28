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
        Schema::table('inv_importaciones', function (Blueprint $table) {
            $table->string('formato', 4)->nullable();
            $table->json('preparacion')->nullable();
            $table->timestamp('confirmada_en')->nullable();
            $table->foreignId('id_bodega_apertura')->nullable()->constrained('inv_bodegas')->restrictOnDelete();
            $table->foreignId('id_cuenta_apertura')->nullable()->constrained('co_cuentas')->restrictOnDelete();
            $table->unsignedInteger('ingresos_iniciales')->default(0);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('inv_importaciones', function (Blueprint $table) {
            $table->dropConstrainedForeignId('id_bodega_apertura');
            $table->dropConstrainedForeignId('id_cuenta_apertura');
            $table->dropColumn(['formato', 'preparacion', 'confirmada_en', 'ingresos_iniciales']);
        });
    }
};
