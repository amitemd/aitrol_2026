<?php

namespace Aitrol\Ambulatorio\Infrastructure\Persistence;

use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use Aitrol\Ambulatorio\Domain\ReglaAmbulatoria;
use Aitrol\Ambulatorio\Domain\RepositorioAmbulatorio;
use Aitrol\Ambulatorio\Domain\TurnoAmbulatorio;
use App\Models\Persona;
use App\Services\PerfilClinicoPersona;
use Closure;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

final class RepositorioAmbulatorioSql implements RepositorioAmbulatorio
{
    public function __construct(private PerfilClinicoPersona $perfilClinico) {}

    public function transaccion(Closure $operacion): mixed
    {
        return DB::transaction($operacion, 5);
    }

    public function bloquearRecursos(int $empresa, array $recursos): void
    {
        $recursos = array_unique($recursos);
        sort($recursos, SORT_STRING);

        foreach ($recursos as $recurso) {
            $clave = ['id_empresa' => $empresa, 'recurso' => $recurso];
            // El upsert toma un bloqueo exclusivo incluso cuando la fila de coordinación ya existe.
            DB::table('amb_recursos_agenda')->upsert($clave, ['id_empresa', 'recurso'], ['recurso']);
        }
    }

    public function paciente(int $empresa, array $datos): ?int
    {
        $documento = ['id_tipo_identificacion' => $datos['tipo_documento'], 'identificacion' => $datos['amb_documento']];
        $editar = (bool) ($datos['editar_persona'] ?? false);
        $campos = [
            'amb_nombre' => 'nombre', 'amb_apellido' => 'apellido', 'amb_nacimiento' => 'fecha_nacimiento',
            'amb_telefono' => 'telefono', 'amb_celular' => 'celular', 'amb_email' => 'email',
            'amb_direccion' => 'direccion', 'amb_urbanizacion' => 'urbanizacion', 'amb_etapa' => 'etapa',
            'amb_manzana' => 'manzana', 'amb_villa' => 'villa', 'amb_referencia' => 'referencia',
        ];
        $filiacion = [];
        foreach (array_intersect_key($datos, $campos) as $campo => $valor) {
            $filiacion[$campos[$campo]] = $valor;
        }

        $persona = Persona::query()->where($documento)->when($editar, fn ($consulta) => $consulta->lockForUpdate())->first();
        if ($persona === null) {
            if (blank($filiacion['nombre'] ?? null)) {
                return null;
            }
            $persona = Persona::buscarOCrearConBloqueo($documento, $filiacion);
        } elseif ($editar) {
            $persona->fill($filiacion);
            if ($persona->isDirty()) {
                $persona->save();
            }
        }

        $vinculo = ['id_empresa' => $empresa, 'id_persona' => $persona->id];
        $paciente = DB::table('amb_pacientes')->where($vinculo)->value('id');

        return (int) ($paciente ?? DB::table('amb_pacientes')->insertGetId($vinculo + [
            'created_at' => now(), 'updated_at' => now(),
        ]));
    }

    public function documentoPaciente(int $empresa, int $paciente): array
    {
        return (array) DB::table('amb_pacientes as a')->join('personas as p', 'p.id', '=', 'a.id_persona')
            ->where('a.id_empresa', $empresa)->where('a.id', $paciente)
            ->first(['p.id_tipo_identificacion as tipo_documento', 'p.identificacion as amb_documento']);
    }

    public function reserva(int $empresa, int $actor, string $clave): ?string
    {
        return $this->turnos($empresa)->where('id_creador', $actor)->where('clave_reserva', $clave)->value('huella_reserva');
    }

    public function cruce(int $empresa, int $paciente, array $horario, ?int $excepto = null): bool
    {
        $intervalo = $this->turnos($empresa)->when($excepto !== null, fn (Builder $q) => $q->where('id', '!=', $excepto))
            ->whereNotIn('estado', ['cancelado', 'ausente'])
            ->where('inicio', '<', $horario['fin'])->where('fin', '>', $horario['inicio']);
        if ((clone $intervalo)->where('id_profesional', $horario['id_profesional'])->exists()
            || (clone $intervalo)->where('id_paciente', $paciente)->exists()) {
            return true;
        }

        $sala = TurnoAmbulatorio::sala($horario['consultorio'] ?? null);

        return $sala !== null && $intervalo->whereNotNull('consultorio')->select('id', 'consultorio')->lazyById()
            ->contains(fn (object $turno): bool => TurnoAmbulatorio::sala($turno->consultorio) === $sala);
    }

    public function crearTurno(int $empresa, int $actor, int $paciente, array $datos): int
    {
        return DB::table('amb_turnos')->insertGetId(Arr::only($datos, [
            'id_profesional', 'inicio', 'fin', 'tipo', 'consultorio', 'especialidad', 'seguro', 'clave_reserva', 'huella_reserva', 'cortesia',
        ]) + [
            'id_empresa' => $empresa, 'id_creador' => $actor, 'id_paciente' => $paciente,
            'estado' => 'agendado', 'created_at' => now(), 'updated_at' => now(),
        ]);
    }

    public function turno(int $empresa, int $id, bool $bloquear = false): ?TurnoAmbulatorio
    {
        $fila = $this->turnos($empresa)->where('id', $id)->when($bloquear, fn (Builder $q) => $q->lockForUpdate())->first();

        return $fila === null ? null : new TurnoAmbulatorio(
            (int) $fila->id, (int) $fila->id_profesional, (int) $fila->id_paciente,
            $fila->estado, $fila->tipo, $fila->consultorio, (int) $fila->revision, $fila->inicio, $fila->fin,
        );
    }

    public function actualizarTurno(int $empresa, TurnoAmbulatorio $turno, array $cambios): void
    {
        $this->turnos($empresa)->where('id', $turno->id)->update($cambios + [
            'updated_at' => now(), 'revision' => $turno->revision + 1,
        ]);
    }

    public function bitacora(int $turno, int $actor, string $estado, ?array $detalle = null): void
    {
        DB::table('amb_transiciones')->insert([
            'id_turno' => $turno, 'id_usuario' => $actor, 'estado' => $estado, 'created_at' => now(),
            'detalle' => $detalle === null ? null : Crypt::encrypt($detalle),
        ]);
    }

    public function tieneRegistro(int $turno, string $tipo): bool
    {
        return $this->registros($turno)->where('tipo', $tipo)->where('incompleto', false)->exists();
    }

    public function ultimaNota(int $turno, int $actor, string $tipo, ?string $clave = null): ?array
    {
        $nota = $this->registros($turno)->where('id_usuario', $actor)->where('tipo', $tipo)
            ->when($clave !== null, fn (Builder $consulta) => $consulta->where('clave', $clave))
            ->whereNotNull('revision_nota')->orderByDesc('id')->first();

        return $nota === null ? null : [
            'clave' => $nota->clave,
            'revision' => (int) $nota->revision_nota,
            'contenido' => Crypt::decrypt($nota->contenido),
            'incompleto' => (bool) $nota->incompleto,
        ];
    }

    public function medicamentoParaReceta(int $empresa, int $actor, string $opcion, bool $vincularProducto): array
    {
        [$origen, $id] = explode(':', $opcion, 2);
        $productos = DB::table('inv_productos')->where('id_empresa', $empresa);
        if ($origen === 'producto') {
            $producto = (clone $productos)->where('id', $id)->where('activo', true)
                ->whereRaw('UPPER(categoria) = ?', ['MEDICAMENTOS'])->first(['id', 'nombre']);
            if ($producto === null) {
                throw new ReglaAmbulatoria('amb_medicamento', 'Selecciona un medicamento disponible en tu empresa.');
            }

            return ['nombre' => $producto->nombre, 'referencia' => '', 'producto' => (int) $producto->id];
        }

        $medicamento = DB::table('amb_vademecum')->where('id', $id)->where('vigente', true)
            ->where(fn ($query) => $query->whereNull('fin_comercializacion')->orWhere('fin_comercializacion', '>', today()->toDateString()))->first();
        if ($medicamento === null) {
            throw new ReglaAmbulatoria('amb_medicamento', 'Selecciona un medicamento disponible en el vademécum.');
        }
        $referencia = $medicamento->fuente.' '.$medicamento->referencia;
        $ficha = ['nombre' => $this->nombreMedicamento($medicamento), 'referencia' => $referencia, 'producto' => null,
            'presentacion' => $medicamento->presentacion, 'composicion' => $medicamento->composicion,
            'concentracion' => $medicamento->concentracion, 'generico' => $medicamento->generico,
            'comercial' => $medicamento->comercial, 'laboratorio' => $medicamento->laboratorio,
            'forma' => $medicamento->forma, 'via' => $medicamento->via, 'atc' => $medicamento->atc];
        if (! $vincularProducto) {
            return $ficha;
        }

        $producto = (clone $productos)->where('id_vademecum', $id)->first(['id', 'activo']);
        if ($producto === null) {
            $categoria = $this->categoriaMedicamentos($empresa);
            $producto = (clone $productos)->where('id_vademecum', $id)->lockForUpdate()->first(['id', 'activo']);
            if ($producto === null) {
                $datos = [
                    'id_empresa' => $empresa, 'id_vademecum' => $id, 'id_categoria' => $categoria->id, 'categoria' => $categoria->nombre,
                    'codigo' => 'MED-'.$medicamento->fuente.'-'.$medicamento->referencia,
                    'nombre' => Str::limit($ficha['nombre'], 160, ''), 'descripcion' => Str::limit(
                        implode(' · ', array_filter([$medicamento->composicion, $medicamento->presentacion, $referencia])), 500, ''),
                    'unidad' => 'Unidad', 'tipo_producto' => 'producto', 'id_usuario_creacion' => $actor,
                    'created_at' => now(), 'updated_at' => now(),
                ];
                $ficha['producto'] = (int) DB::table('inv_productos')->insertGetId($datos);

                return $ficha;
            }
        }
        if (! $producto->activo) {
            throw new ReglaAmbulatoria('amb_medicamento', 'El producto vinculado está inactivo en tu empresa.');
        }
        $ficha['producto'] = (int) $producto->id;

        return $ficha;
    }

    private function nombreMedicamento(object $medicamento): string
    {
        $concentracion = $medicamento->concentracion;

        return $concentracion === '' || str_contains(Str::upper($medicamento->nombre), Str::upper($concentracion))
            ? $medicamento->nombre
            : $medicamento->nombre.' · '.$concentracion;
    }

    private function categoriaMedicamentos(int $empresa): object
    {
        $this->bloquearRecursos($empresa, ['categoria:medicamentos']);
        $categorias = DB::table('inv_categorias')->where('id_empresa', $empresa);
        $categoria = (clone $categorias)->whereRaw('UPPER(nombre) = ?', ['MEDICAMENTOS'])->orderBy('id')->lockForUpdate()->first();
        if ($categoria !== null) {
            if (! $categoria->activo) {
                throw new ReglaAmbulatoria('amb_medicamento', 'Activa la categoría MEDICAMENTOS en Inventarios.');
            }

            return $categoria;
        }

        $plantilla = DB::table('inv_plantillas_contables')->where('id_empresa', $empresa)->where('activo', true)
            ->whereRaw('UPPER(nombre) = ?', ['MEDICAMENTOS'])->orderBy('id')->value('id');
        $id = DB::table('inv_categorias')->insertGetId([
            'id_empresa' => $empresa, 'codigo' => 'MEDICAMENTOS', 'nombre' => 'MEDICAMENTOS', 'id_plantilla_contable' => $plantilla,
            'created_at' => now(), 'updated_at' => now(),
        ]);

        return $categorias->where('id', $id)->first();
    }

    public function guardarNota(int $turno, int $actor, string $tipo, string $clave, int $revision, array $contenido, bool $incompleto): void
    {
        $datos = ['contenido' => Crypt::encrypt($contenido), 'revision_nota' => $revision, 'incompleto' => $incompleto];
        if ($revision === 1) {
            DB::table('amb_registros')->insert($datos + [
                'id_turno' => $turno, 'id_usuario' => $actor, 'tipo' => $tipo, 'clave' => $clave, 'created_at' => now(),
            ]);

            return;
        }

        $this->registros($turno)->where('id_usuario', $actor)->where('tipo', $tipo)->where('clave', $clave)->update($datos);
    }

    public function actualizarDatosClinicos(int $empresa, int $paciente, int $actor, array $contenido): bool
    {
        $persona = DB::table('amb_pacientes')->where('id_empresa', $empresa)->where('id', $paciente)->value('id_persona');
        $datos = [];
        foreach (PerfilClinicoPersona::CAMPOS_AMBULATORIO as $campo => $clave) {
            $datos[$campo] = $contenido[$clave] ?? null;
        }

        return $persona !== null && $this->perfilClinico->guardar($empresa, (int) $persona, $actor, $datos, (int) ($contenido['amb_revision_datos_clinicos'] ?? -1));
    }

    public function revisionCobertura(int $turno): int
    {
        return (int) $this->registros($turno)->where('tipo', 'cobertura')->max('id');
    }

    public function retirarReceta(int $turno, int $registro, int $actor, bool $administrador): void
    {
        $consulta = $this->registros($turno)->where('id', $registro)
            ->whereIn('tipo', ['receta', FlujoAmbulatorio::RECETA_ELIMINADA])
            ->when(! $administrador, fn (Builder $consulta): Builder => $consulta->where('id_usuario', $actor));
        $receta = $consulta->first(['tipo', 'contenido']);
        if ($receta === null) {
            throw new ReglaAmbulatoria(ReglaAmbulatoria::NO_ENCONTRADO, 'El medicamento no está disponible en esta receta.');
        }
        if ($receta->tipo === FlujoAmbulatorio::RECETA_ELIMINADA) {
            return;
        }

        $contenido = Crypt::decrypt($receta->contenido);
        $contenido['eliminacion'] = ['id_usuario' => $actor, 'fecha' => now()->toIso8601String()];
        $consulta->update(['tipo' => FlujoAmbulatorio::RECETA_ELIMINADA, 'incompleto' => true, 'contenido' => Crypt::encrypt($contenido)]);
    }

    public function registroPrevio(int $turno, int $actor, string $clave): ?array
    {
        $registro = $this->registros($turno)->where('clave', $clave)->where('id_usuario', $actor)
            ->leftJoin('amb_adjuntos as adjunto', 'adjunto.id_registro', '=', 'amb_registros.id')
            ->first(['amb_registros.*', 'adjunto.huella']);

        return $registro === null ? null : [
            'tipo' => $registro->tipo,
            'orden' => $registro->id_orden === null ? null : (int) $registro->id_orden,
            'procedimiento' => $registro->id_procedimiento === null ? null : (int) $registro->id_procedimiento,
            'contenido' => Crypt::decrypt($registro->contenido),
            'adjunto' => $registro->huella,
        ];
    }

    public function ordenPendiente(int $turno, int $orden, string $tipo): bool
    {
        return $this->pertenece($turno, $orden, $tipo)
            && ! $this->registros($turno)->where('id_orden', $orden)->exists();
    }

    public function pertenece(int $turno, int $registro, string $tipo): bool
    {
        return $this->registros($turno)->where('id', $registro)->where('tipo', $tipo)->exists();
    }

    public function revisionAntecedente(int $empresa, int $paciente, string $categoria): int
    {
        return (int) DB::table('amb_turnos as t')->join('amb_registros as r', 'r.id_turno', '=', 't.id')
            ->where('t.id_empresa', $empresa)->where('t.id_paciente', $paciente)
            ->where('r.categoria_antecedente', $categoria)->max('r.id');
    }

    public function crearRegistro(int $turno, int $actor, string $tipo, array $contenido, ?int $orden, string $clave, ?array $adjunto, ?int $procedimiento, ?string $categoria = null): void
    {
        $registro = DB::table('amb_registros')->insertGetId([
            'id_turno' => $turno, 'id_usuario' => $actor, 'tipo' => $tipo, 'id_orden' => $orden,
            'id_procedimiento' => $procedimiento, 'categoria_antecedente' => $categoria,
            'clave' => $clave, 'contenido' => Crypt::encrypt($contenido), 'created_at' => now(),
        ]);
        if ($adjunto !== null) {
            DB::table('amb_adjuntos')->insert([
                'id_registro' => $registro, 'mime' => $adjunto['mime'],
                'huella' => hash('sha256', $adjunto['bytes']),
                'contenido' => Crypt::encryptString(base64_encode($adjunto['bytes'])),
            ]);
        }
    }

    private function turnos(int $empresa): Builder
    {
        return DB::table('amb_turnos')->where('id_empresa', $empresa);
    }

    private function registros(int $turno): Builder
    {
        return DB::table('amb_registros')->where('id_turno', $turno);
    }
}
