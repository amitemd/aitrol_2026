<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('co_consolidaciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_matriz')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->string('codigo', 40)->unique();
            $tabla->string('nombre', 160);
            $tabla->string('moneda', 3)->default('USD');
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
        });
        Schema::create('co_consolidacion_entidades', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_grupo')->constrained('co_consolidaciones')->restrictOnDelete();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->unsignedInteger('participacion');
            $tabla->date('desde');
            $tabla->date('hasta')->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'id_empresa'], 'consol_entidad_unica');
        });
        Schema::create('co_consolidacion_cuentas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_grupo')->constrained('co_consolidaciones')->restrictOnDelete();
            $tabla->string('codigo', 40);
            $tabla->string('nombre', 160);
            $tabla->string('clase', 15);
            $tabla->boolean('efectivo')->default(false);
            $tabla->boolean('conversion')->default(false);
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'id'], 'consol_cuenta_ambito');
            $tabla->unique(['id_grupo', 'codigo'], 'consol_cuenta_codigo');
        });
        Schema::create('co_consolidacion_mapeos', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_grupo');
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_cuenta');
            $tabla->unsignedBigInteger('id_consolidada');
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'id_empresa', 'id_cuenta'], 'consol_mapeo_unico');
            $tabla->foreign(['id_grupo', 'id_empresa'], 'consol_mapeo_entidad')->references(['id_grupo', 'id_empresa'])->on('co_consolidacion_entidades')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_cuenta'], 'consol_mapeo_local')->references(['id_empresa', 'id'])->on('co_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_consolidada'], 'consol_mapeo_cuenta')->references(['id_grupo', 'id'])->on('co_consolidacion_cuentas')->restrictOnDelete();
        });
        Schema::create('co_consolidacion_tasas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_grupo')->constrained('co_consolidaciones')->restrictOnDelete();
            $tabla->date('fecha');
            $tabla->unsignedBigInteger('tasa');
            $tabla->string('fuente', 160);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'fecha'], 'consol_tasa_unica');
        });
        Schema::create('co_consolidacion_ajustes', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_grupo')->constrained('co_consolidaciones')->restrictOnDelete();
            $tabla->date('fecha');
            $tabla->string('concepto', 250);
            $tabla->string('tipo', 30);
            $tabla->string('flujo', 20)->nullable();
            $tabla->unsignedBigInteger('total');
            $tabla->unsignedBigInteger('id_reversa_de')->nullable();
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'id'], 'consol_ajuste_ambito');
            $tabla->unique(['id_grupo', 'id_reversa_de'], 'consol_ajuste_reversa_unica');
            $tabla->unique(['id_grupo', 'clave_operacion'], 'consol_ajuste_clave');
            $tabla->index(['id_grupo', 'fecha'], 'consol_ajuste_fecha');
            $tabla->foreign(['id_grupo', 'id_reversa_de'], 'consol_ajuste_reversa')->references(['id_grupo', 'id'])->on('co_consolidacion_ajustes')->restrictOnDelete();
        });
        Schema::create('co_consolidacion_partidas', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_grupo');
            $tabla->unsignedBigInteger('id_ajuste');
            $tabla->unsignedBigInteger('id_cuenta');
            $tabla->unsignedBigInteger('id_empresa')->nullable();
            $tabla->unsignedBigInteger('debe');
            $tabla->unsignedBigInteger('haber');
            $tabla->unique(['id_grupo', 'id'], 'consol_partida_ambito');
            $tabla->foreign(['id_grupo', 'id_ajuste'], 'consol_partida_ajuste')->references(['id_grupo', 'id'])->on('co_consolidacion_ajustes')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_cuenta'], 'consol_partida_cuenta')->references(['id_grupo', 'id'])->on('co_consolidacion_cuentas')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_empresa'], 'consol_partida_entidad')->references(['id_grupo', 'id_empresa'])->on('co_consolidacion_entidades')->restrictOnDelete();
        });
        Schema::create('co_consolidacion_conciliaciones', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_grupo');
            $tabla->unsignedBigInteger('id_ajuste');
            $tabla->unsignedBigInteger('id_empresa_debe');
            $tabla->unsignedBigInteger('id_empresa_haber');
            $tabla->foreignId('id_linea_debe')->constrained('co_lineas')->restrictOnDelete();
            $tabla->foreignId('id_linea_haber')->constrained('co_lineas')->restrictOnDelete();
            $tabla->unsignedBigInteger('importe_usd');
            $tabla->foreign(['id_grupo', 'id_ajuste'], 'consol_concilia_ajuste')->references(['id_grupo', 'id'])->on('co_consolidacion_ajustes')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_empresa_debe'], 'consol_concilia_debe')->references(['id_grupo', 'id_empresa'])->on('co_consolidacion_entidades')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_empresa_haber'], 'consol_concilia_haber')->references(['id_grupo', 'id_empresa'])->on('co_consolidacion_entidades')->restrictOnDelete();
            $tabla->foreign(['id_empresa_debe', 'id_linea_debe'], 'consol_concilia_debe_linea')->references(['id_empresa', 'id'])->on('co_lineas')->restrictOnDelete();
            $tabla->foreign(['id_empresa_haber', 'id_linea_haber'], 'consol_concilia_haber_linea')->references(['id_empresa', 'id'])->on('co_lineas')->restrictOnDelete();
            $tabla->index(['id_grupo', 'id_linea_debe'], 'consol_concilia_linea_debe');
            $tabla->index(['id_grupo', 'id_linea_haber'], 'consol_concilia_linea_haber');
        });
        Schema::create('co_consolidacion_cierres', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_grupo')->constrained('co_consolidaciones')->restrictOnDelete();
            $tabla->date('desde');
            $tabla->date('hasta');
            $tabla->string('moneda', 3);
            $tabla->string('estado', 20)->default('borrador');
            $tabla->uuid('clave_operacion');
            $tabla->string('huella', 64);
            $tabla->string('huella_datos', 64);
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('publicado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamp('publicado_at')->nullable();
            $tabla->timestamps();
            $tabla->unique(['id_grupo', 'id'], 'consol_cierre_ambito');
            $tabla->unique(['id_grupo', 'clave_operacion'], 'consol_cierre_clave');
        });
        Schema::create('co_consolidacion_detalles', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_grupo');
            $tabla->unsignedBigInteger('id_cierre');
            $tabla->unsignedBigInteger('id_empresa')->nullable();
            $tabla->unsignedBigInteger('id_asiento')->nullable();
            $tabla->foreignId('id_linea')->nullable()->constrained('co_lineas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_partida')->nullable();
            $tabla->unsignedBigInteger('id_cuenta');
            $tabla->string('codigo', 40);
            $tabla->string('nombre', 160);
            $tabla->string('clase', 15);
            $tabla->boolean('efectivo');
            $tabla->unsignedInteger('participacion');
            $tabla->date('fecha');
            $tabla->string('tipo', 20);
            $tabla->string('flujo', 20)->nullable();
            $tabla->unsignedBigInteger('tasa_apertura')->nullable();
            $tabla->unsignedBigInteger('tasa_cierre')->nullable();
            $tabla->unsignedBigInteger('tasa_movimiento')->nullable();
            $tabla->bigInteger('saldo_usd')->nullable();
            $tabla->bigInteger('apertura');
            $tabla->bigInteger('movimiento');
            $tabla->bigInteger('cierre');
            $tabla->foreign(['id_grupo', 'id_cierre'], 'consol_detalle_cierre')->references(['id_grupo', 'id'])->on('co_consolidacion_cierres')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_empresa'], 'consol_detalle_entidad')->references(['id_grupo', 'id_empresa'])->on('co_consolidacion_entidades')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_asiento'], 'consol_detalle_asiento')->references(['id_empresa', 'id'])->on('co_asientos')->restrictOnDelete();
            $tabla->foreign(['id_empresa', 'id_linea'], 'consol_detalle_linea')->references(['id_empresa', 'id'])->on('co_lineas')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_partida'], 'consol_detalle_partida')->references(['id_grupo', 'id'])->on('co_consolidacion_partidas')->restrictOnDelete();
            $tabla->foreign(['id_grupo', 'id_cuenta'], 'consol_detalle_cuenta')->references(['id_grupo', 'id'])->on('co_consolidacion_cuentas')->restrictOnDelete();
            $tabla->index(['id_grupo', 'id_cierre', 'id_cuenta'], 'consol_detalle_idx');
        });
    }

    public function down(): void
    {
        foreach (['detalles', 'cierres', 'conciliaciones', 'partidas', 'ajustes', 'tasas', 'mapeos', 'cuentas', 'entidades'] as $tabla) {
            Schema::dropIfExists('co_consolidacion_'.$tabla);
        }
        Schema::dropIfExists('co_consolidaciones');
    }
};
