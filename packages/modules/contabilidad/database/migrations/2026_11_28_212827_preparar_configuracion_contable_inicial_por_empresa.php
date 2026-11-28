<?php

use App\Services\ConfiguracionContableInicial;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        $auxiliares = [
            '1.01.04.05' => ['Retenciones tributarias recibidas', 'activo', '1.01.04'],
            '1.01.06' => ['Cuenta transitoria de tesorería', 'activo', '1.01'],
            '1.02.01.08' => ['Activos fijos de uso general', 'activo', '1.02.01'],
            '1.02.02.06' => ['Depreciación acumulada de activos de uso general', 'activo', '1.02.02'],
            '2.01.01.06' => ['Mercadería recibida por facturar', 'pasivo', '2.01.01'],
            '2.01.01.07' => ['Obligaciones por adquisición de activos', 'pasivo', '2.01.01'],
            '2.01.03.06' => ['Retenciones tributarias por pagar', 'pasivo', '2.01.03'],
            '5.01.05' => ['Diferencias de precio en compras', 'gasto', '5.01'],
        ];
        $filas = [];
        foreach ($auxiliares as $codigo => [$nombre, $clase, $padre]) {
            $filas[] = ['codigo' => $codigo, 'nombre' => $nombre, 'clase' => $clase, 'codigo_padre' => $padre,
                'auxiliar' => true, 'efectivo' => false];
        }
        DB::table('co_plan_cuentas_plantilla')->insertOrIgnore($filas);

        $configuracion = app(ConfiguracionContableInicial::class);
        DB::table('erp_empresas')->whereNull('deleted_at')->where('activo', true)->select('id')
            ->chunkById(100, function ($empresas) use ($configuracion): void {
                foreach ($empresas as $empresa) {
                    $configuracion->preparar((int) $empresa->id);
                }
            });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        // Las cuentas y configuraciones pueden estar en uso por operaciones ya contabilizadas.
    }
};
