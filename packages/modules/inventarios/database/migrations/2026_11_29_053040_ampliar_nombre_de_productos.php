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
        Schema::table('inv_productos', function (Blueprint $table): void {
            $table->string('nombre', 255)->change();
        });
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        if (DB::table('inv_productos')->select('nombre')->cursor()->contains(fn (object $producto): bool => mb_strlen($producto->nombre) > 160)) {
            throw new RuntimeException('Hay nombres de productos de más de 160 caracteres. Acórtalos antes de revertir esta migración.');
        }

        Schema::table('inv_productos', function (Blueprint $table): void {
            $table->string('nombre', 160)->change();
        });
    }
};
