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
        Schema::create('crm_oportunidades', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->foreign(['id_empresa', 'id_sucursal'], 'crm_oportunidad_sucursal')->references(['id_empresa', 'id'])->on('erp_sucursales')->restrictOnDelete();
            $tabla->unique(['id_empresa', 'id_sucursal', 'id'], 'crm_oportunidad_ambito');
            $tabla->foreignId('id_cliente')->nullable()->constrained('erp_clientes')->restrictOnDelete();
            $tabla->foreignId('id_responsable')->constrained('users')->restrictOnDelete();
            $tabla->string('titulo', 120);
            $tabla->string('prospecto', 160)->nullable();
            $tabla->string('contacto', 120)->nullable();
            $tabla->string('correo', 150)->nullable();
            $tabla->string('telefono', 40)->nullable();
            $tabla->string('origen', 20)->default('otro');
            $tabla->unsignedBigInteger('importe')->default(0);
            $tabla->string('etapa', 20)->default('prospecto');
            $tabla->unsignedTinyInteger('probabilidad')->default(10);
            $tabla->date('fecha_prevista')->nullable();
            $tabla->string('notas', 500)->nullable();
            $tabla->timestamp('cerrada_at')->nullable();
            $tabla->string('motivo_cierre', 250)->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('actualizado_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id_sucursal', 'etapa', 'fecha_prevista'], 'crm_oportunidades_busqueda');
        });
        Schema::create('crm_actividades', function (Blueprint $tabla): void {
            $tabla->id();
            $tabla->unsignedBigInteger('id_empresa');
            $tabla->unsignedBigInteger('id_sucursal');
            $tabla->unsignedBigInteger('id_oportunidad');
            $tabla->foreign(['id_empresa', 'id_sucursal', 'id_oportunidad'], 'crm_actividad_oportunidad')->references(['id_empresa', 'id_sucursal', 'id'])->on('crm_oportunidades')->restrictOnDelete();
            $tabla->string('tipo', 20);
            $tabla->date('fecha');
            $tabla->string('descripcion', 250);
            $tabla->string('resultado', 500)->nullable();
            $tabla->timestamp('completada_at')->nullable();
            $tabla->foreignId('creado_por')->constrained('users')->restrictOnDelete();
            $tabla->foreignId('completada_por')->nullable()->constrained('users')->restrictOnDelete();
            $tabla->timestamps();
            $tabla->index(['id_empresa', 'id_sucursal', 'fecha', 'completada_at'], 'crm_actividades_agenda');
        });
        if (! DB::table('menu')->where('ruta', 'clientes.crm')->exists()) {
            $padre = DB::table('menu')->where('ruta', 'clientes.index')->orderBy('id')->value('padre_id');
            DB::table('menu')->insert(['padre_id' => $padre, 'nombre' => 'CRM y oportunidades', 'ruta' => 'clientes.crm', 'icono' => 'bi-funnel', 'orden' => 15, 'activo' => true, 'created_at' => now(), 'updated_at' => now()]);
        }
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        DB::table('menu')->where('ruta', 'clientes.crm')->delete();
        Schema::dropIfExists('crm_actividades');
        Schema::dropIfExists('crm_oportunidades');
    }
};
