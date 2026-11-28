<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        Schema::table('erp_empresas', function (Blueprint $table) {
            $table->boolean('configuracion_inicial_pendiente')->default(false);
        });

        $empresas = DB::table('erp_empresas')->whereNull('deleted_at');
        foreach (['co_asientos', 'com_documentos', 'inv_operaciones', 'cb_operaciones', 'af_activos', 'rh_nominas'] as $tabla) {
            $empresas->whereNotExists(DB::table($tabla)->select('id')->whereColumn('id_empresa', 'erp_empresas.id'));
        }
        $empresas->update(['configuracion_inicial_pendiente' => true]);
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('erp_empresas', function (Blueprint $table) {
            $table->dropColumn('configuracion_inicial_pendiente');
        });
    }
};
