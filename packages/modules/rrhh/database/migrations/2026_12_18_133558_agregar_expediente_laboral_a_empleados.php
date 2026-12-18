<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('rh_empleados', function (Blueprint $table): void {
            $table->foreignId('id_ciudad')->nullable()->constrained('ciudades')->restrictOnDelete();
            $table->string('direccion', 250)->nullable();
            $table->string('telefono', 40)->nullable();
            $table->string('correo_personal', 150)->nullable();
            $table->string('nivel_estudios', 25)->nullable();
            $table->string('profesion', 160)->nullable();
            $table->string('institucion_formacion', 160)->nullable();
            $table->text('formacion_adicional')->nullable();
            $table->json('documentos')->nullable();
        });
    }

    public function down(): void
    {
        Schema::table('rh_empleados', function (Blueprint $table): void {
            $table->dropConstrainedForeignId('id_ciudad');
            $table->dropColumn(['direccion', 'telefono', 'correo_personal', 'nivel_estudios', 'profesion', 'institucion_formacion', 'formacion_adicional', 'documentos']);
        });
    }
};
