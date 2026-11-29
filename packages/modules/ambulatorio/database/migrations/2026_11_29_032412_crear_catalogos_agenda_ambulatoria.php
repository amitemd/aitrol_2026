<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('amb_catalogos_agenda', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('id_empresa')->constrained('erp_empresas')->restrictOnDelete();
            $table->string('campo', 18);
            $table->string('nombre', 100);
            $table->char('clave_nombre', 64);
            $table->boolean('es_quirofano')->default(false);
            $table->timestamps();
            $table->unique(['id_empresa', 'campo', 'clave_nombre'], 'amb_catalogo_nombre_unico');
        });

        DB::table('amb_turnos')->select('id', 'id_empresa', 'consultorio', 'seguro', 'especialidad')
            ->chunkById(300, function ($turnos): void {
                $filas = [];
                $fecha = now();
                foreach ($turnos as $turno) {
                    foreach (['consultorio', 'seguro', 'especialidad'] as $campo) {
                        $nombre = trim($turno->{$campo} ?? '');
                        if ($nombre !== '') {
                            $filas[] = [
                                'id_empresa' => $turno->id_empresa, 'campo' => $campo, 'nombre' => $nombre,
                                'clave_nombre' => hash('sha256', mb_strtolower($nombre)),
                                'es_quirofano' => $campo === 'consultorio' && preg_match('/quirofano|quirófano/iu', $nombre) === 1,
                                'created_at' => $fecha, 'updated_at' => $fecha,
                            ];
                        }
                    }
                }
                if ($filas !== []) {
                    DB::table('amb_catalogos_agenda')->insertOrIgnore($filas);
                }
            });

        $padre = DB::table('menu')->whereIn('nombre', ['Configuración', 'Configuraciones generales'])->whereNull('padre_id')->value('id');
        DB::table('menu')->insert([
            'padre_id' => $padre, 'nombre' => 'Catálogos de Ambulatorio', 'icono' => 'bi-list-check',
            'ruta' => 'configuracion.catalogos-ambulatorio.index', 'orden' => 95, 'created_at' => now(), 'updated_at' => now(),
        ]);
        DB::table('erp_empresas')->select('id')->chunkById(100, function ($empresas): void {
            $filas = [];
            foreach ($empresas as $empresa) {
                foreach (['leer', 'escribir'] as $accion) {
                    $filas[] = ['id_empresa' => $empresa->id, 'opcion' => 'configuracion.catalogos-ambulatorio.index', 'accion' => $accion];
                }
            }
            DB::table('permisos')->insertOrIgnore($filas);
        });
    }

    public function down(): void
    {
        DB::table('menu')->where('ruta', 'configuracion.catalogos-ambulatorio.index')->delete();
        Schema::dropIfExists('amb_catalogos_agenda');
    }
};
