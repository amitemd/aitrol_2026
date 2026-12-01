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
        $movimientos = DB::table('menu')->where('ruta', 'inventarios.movimientos.index')->first(['padre_id', 'orden']);
        if ($movimientos === null || DB::table('menu')->where('ruta', 'inventarios.transferencias.index')->exists()) {
            return;
        }

        DB::table('menu')->insert([
            'padre_id' => $movimientos->padre_id,
            'nombre' => 'Transferencias y guías de remisión',
            'ruta' => 'inventarios.transferencias.index',
            'icono' => 'bi-truck',
            'orden' => $movimientos->orden + 1,
            'created_at' => now(),
            'updated_at' => now(),
        ]);
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        // Se conservan las personalizaciones del menú.
    }
};
