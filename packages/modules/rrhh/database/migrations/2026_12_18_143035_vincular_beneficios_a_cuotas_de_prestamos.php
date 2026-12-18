<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('rh_procesos', function (Blueprint $table): void {
            $table->foreignId('id_beneficio')->nullable()->constrained('rh_procesos')->restrictOnDelete();
            $table->index(['id_empresa', 'id_sucursal', 'id_beneficio'], 'rh_abono_beneficio');
        });
    }

    public function down(): void
    {
        Schema::table('rh_procesos', function (Blueprint $table): void {
            $table->dropIndex('rh_abono_beneficio');
            $table->dropConstrainedForeignId('id_beneficio');
        });
    }
};
