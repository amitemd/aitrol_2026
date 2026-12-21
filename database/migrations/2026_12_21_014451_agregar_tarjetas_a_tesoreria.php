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
        Schema::table('cb_cuentas', function (Blueprint $table): void {
            $table->string('tipo', 20)->change();
            $table->unsignedBigInteger('id_cuenta_bancaria')->nullable();
            $table->unsignedBigInteger('id_cuenta_pasivo')->nullable();
            $table->unsignedBigInteger('limite_credito')->nullable();
            $table->foreign(['id_empresa', 'id_cuenta_bancaria'], 'cb_tarjeta_banco_fk')
                ->references(['id_empresa', 'id'])->on('cb_cuentas')->restrictOnDelete();
            $table->foreign(['id_empresa', 'id_cuenta_pasivo'], 'cb_tarjeta_pasivo_fk')
                ->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $table->unique(['id_empresa', 'id_cuenta_pasivo'], 'cb_tarjeta_pasivo_unico');
            $table->index(['id_empresa', 'id_cuenta_bancaria'], 'cb_tarjeta_banco_idx');
        });

        Schema::table('cb_operaciones', function (Blueprint $table): void {
            $table->unsignedBigInteger('id_tarjeta_debito')->nullable();
            $table->foreign(['id_empresa', 'id_tarjeta_debito'], 'cb_operacion_tarjeta_fk')
                ->references(['id_empresa', 'id'])->on('cb_cuentas')->restrictOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('cb_cuentas')->whereIn('tipo', ['tarjeta_credito', 'tarjeta_debito'])->exists()) {
            throw new RuntimeException('Existen tarjetas registradas. No se puede retirar su esquema sin conservar sus movimientos.');
        }

        Schema::table('cb_operaciones', function (Blueprint $table): void {
            $table->dropForeign('cb_operacion_tarjeta_fk');
            $table->dropColumn('id_tarjeta_debito');
        });
        Schema::table('cb_cuentas', function (Blueprint $table): void {
            $table->dropForeign('cb_tarjeta_banco_fk');
            $table->dropForeign('cb_tarjeta_pasivo_fk');
            $table->dropUnique('cb_tarjeta_pasivo_unico');
            $table->dropIndex('cb_tarjeta_banco_idx');
            $table->dropColumn(['id_cuenta_bancaria', 'id_cuenta_pasivo', 'limite_credito']);
            $table->string('tipo', 10)->change();
        });
    }
};
