<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        DB::transaction(function (): void {
            DB::table('co_plan_cuentas_plantilla')->insertOrIgnore([
                'codigo' => '3.03',
                'nombre' => 'Saldos iniciales por conciliar',
                'clase' => 'patrimonio',
                'codigo_padre' => '3',
                'auxiliar' => true,
                'efectivo' => false,
            ]);

            $fecha = now();
            $cuentas = DB::table('co_cuentas as padre')
                ->join('erp_empresas as empresa', 'empresa.id', '=', 'padre.id_empresa')
                ->join('co_plan_cuentas_plantilla as plantilla', 'plantilla.codigo_padre', '=', 'padre.codigo')
                ->where('plantilla.codigo', '3.03')->whereColumn('padre.clase', 'plantilla.clase')
                ->where('padre.auxiliar', false)->whereNull('empresa.deleted_at')
                ->select('padre.id_empresa', 'padre.id', 'plantilla.codigo', 'plantilla.nombre', 'plantilla.clase', 'plantilla.auxiliar', 'plantilla.efectivo')
                ->selectRaw('?, ?, ?', [true, $fecha, $fecha]);

            DB::table('co_cuentas')->insertOrIgnoreUsing([
                'id_empresa', 'id_padre', 'codigo', 'nombre', 'clase', 'auxiliar', 'efectivo', 'activo', 'created_at', 'updated_at',
            ], $cuentas);
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        // Un asiento de apertura puede estar usando esta cuenta.
    }
};
