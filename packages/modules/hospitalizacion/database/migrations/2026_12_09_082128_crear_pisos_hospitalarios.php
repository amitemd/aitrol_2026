<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('hosp_pisos', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->string('nombre', 40);
            $table->unsignedSmallInteger('orden')->default(0);
            $table->timestamps();
            $table->unique(['id_empresa', 'nombre'], 'hosp_piso_nombre_unico');
            $table->unique(['id_empresa', 'id'], 'hosp_piso_empresa_id');
        });

        Schema::table('hosp_habitaciones', function (Blueprint $table): void {
            $table->unsignedBigInteger('id_piso')->nullable();
            $table->index(['id_empresa', 'id_piso'], 'hosp_habitacion_piso_idx');
            $table->foreign(['id_empresa', 'id_piso'], 'hosp_habitacion_piso_fk')
                ->references(['id_empresa', 'id'])->on('hosp_pisos')->restrictOnDelete();
        });
    }

    public function down(): void
    {
        Schema::table('hosp_habitaciones', function (Blueprint $table): void {
            $table->dropForeign('hosp_habitacion_piso_fk');
            $table->dropIndex('hosp_habitacion_piso_idx');
            $table->dropColumn('id_piso');
        });

        Schema::dropIfExists('hosp_pisos');
    }
};
