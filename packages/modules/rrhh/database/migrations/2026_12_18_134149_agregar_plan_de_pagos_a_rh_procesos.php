<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('rh_procesos', function (Blueprint $table): void {
            // El importe histórico sigue representando exclusivamente el capital en centavos.
            $table->unsignedBigInteger('interes_cuota')->default(0);
            $table->unsignedInteger('tasa_anual_pb')->nullable();
            $table->string('autorizacion_descuento', 120)->nullable();
            $table->index(['id_empresa', 'id_sucursal', 'id_prestamo', 'id_nomina'], 'rh_cuotas_prestamo');
        });
    }

    public function down(): void
    {
        Schema::table('rh_procesos', function (Blueprint $table): void {
            $table->dropIndex('rh_cuotas_prestamo');
            $table->dropColumn(['interes_cuota', 'tasa_anual_pb', 'autorizacion_descuento']);
        });
    }
};
