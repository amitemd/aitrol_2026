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
        Schema::table('users', function (Blueprint $table): void {
            $table->foreignId('id_especialidad_ambulatoria')->nullable()
                ->constrained('amb_catalogos_agenda', 'id', 'users_especialidad_amb_fk')->nullOnDelete();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        Schema::table('users', function (Blueprint $table): void {
            $table->dropForeign('users_especialidad_amb_fk');
            $table->dropColumn('id_especialidad_ambulatoria');
        });
    }
};
