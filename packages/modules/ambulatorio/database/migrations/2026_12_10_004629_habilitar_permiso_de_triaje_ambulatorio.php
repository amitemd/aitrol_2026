<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    public function up(): void
    {
        DB::table('permisos')->insertOrIgnoreUsing(
            ['id_empresa', 'opcion', 'accion'],
            DB::table('erp_empresas')->select('id')->selectRaw('? as opcion, ? as accion', ['ambulatorio.triaje', 'escribir']),
        );
    }

    public function down(): void
    {
        DB::table('permisos')->where('opcion', 'ambulatorio.triaje')->where('accion', 'escribir')->delete();
    }
};
