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
        Schema::table('inv_guias_remision', function (Blueprint $table) {
            $table->string('numero_sri', 17)->nullable();
            $table->char('clave_acceso', 49)->nullable();
            $table->string('estado_sri', 30)->nullable();
            $table->longText('xml_generado')->nullable();
            $table->longText('xml_firmado')->nullable();
            $table->longText('xml_autorizado')->nullable();
            $table->text('mensajes_sri')->nullable();
            $table->unique(['id_empresa', 'numero_sri'], 'inv_guias_numero_sri_unico');
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('inv_guias_remision', function (Blueprint $table) {
            $table->dropUnique('inv_guias_numero_sri_unico');
            $table->dropColumn(['numero_sri', 'clave_acceso', 'estado_sri', 'xml_generado', 'xml_firmado', 'xml_autorizado', 'mensajes_sri']);
        });
    }
};
