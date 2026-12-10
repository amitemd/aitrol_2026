<?php

namespace Aitrol\Ambulatorio\Infrastructure\Persistence;

use Aitrol\Ambulatorio\Domain\FlujoAmbulatorio;
use App\Models\Persona;
use App\Models\User;
use App\Services\Accesos;
use App\Services\EmpresaActiva;
use App\Services\PerfilClinicoPersona;
use Illuminate\Contracts\Pagination\LengthAwarePaginator;
use Illuminate\Contracts\Pagination\Paginator;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Carbon;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;
use stdClass;

final class ConsultasAmbulatorias
{
    public function __construct(private EmpresaActiva $empresa, private Accesos $accesos, private PerfilClinicoPersona $perfilClinico) {}

    private function turnos(): Builder
    {
        return DB::table('amb_turnos as t')->where('t.id_empresa', $this->empresa->id());
    }

    private function agenda(): Builder
    {
        return $this->turnos()
            ->join('amb_pacientes as pa', function ($join): void {
                $join->on('pa.id', '=', 't.id_paciente')->on('pa.id_empresa', '=', 't.id_empresa');
            })
            ->join('personas as p', 'p.id', '=', 'pa.id_persona')
            ->join('users as u', 'u.id', '=', 't.id_profesional')
            ->select('t.*', 'p.identificacion', 'p.nombre', 'p.apellido', 'p.fecha_nacimiento', 'u.name as profesional');
    }

    public function listado(array $filtros, bool $laboratorio): LengthAwarePaginator
    {
        $agenda = $this->agenda();
        if ($laboratorio) {
            $agenda->whereExists(fn (Builder $query) => $query->from('amb_registros as orden')
                ->leftJoin('amb_registros as resultado', function ($join): void {
                    $join->on('resultado.id_orden', '=', 'orden.id')->on('resultado.id_turno', '=', 'orden.id_turno')
                        ->where('resultado.tipo', 'resultado_lab')->where('resultado.incompleto', false);
                })
                ->whereColumn('orden.id_turno', 't.id')->where('orden.tipo', 'orden_lab')->whereNull('resultado.id'));
        } else {
            $agenda->where('t.inicio', '>=', $filtros['desde'].' 00:00:00')
                ->where('t.inicio', '<', Carbon::parse($filtros['hasta'])->addDay()->toDateString().' 00:00:00');
        }

        foreach (['tipo', 'estado', 'id_profesional', 'especialidad', 'seguro'] as $campo) {
            if (filled($filtros[$campo] ?? null)) {
                $agenda->where('t.'.$campo, $filtros[$campo]);
            }
        }
        if (filled($filtros['amb_documento'] ?? null)) {
            $agenda->where('p.identificacion', $filtros['amb_documento']);
        }
        $terminos = preg_split('/\s+/u', $filtros['amb_paciente'] ?? '', -1, PREG_SPLIT_NO_EMPTY) ?: [];
        foreach (array_unique($terminos) as $termino) {
            $patron = '%'.strtr($termino, ['!' => '!!', '%' => '!%', '_' => '!_']).'%';
            $agenda->where(fn (Builder $paciente) => $paciente
                ->whereRaw("LOWER(p.nombre) LIKE LOWER(?) ESCAPE '!'", [$patron])
                ->orWhereRaw("LOWER(p.apellido) LIKE LOWER(?) ESCAPE '!'", [$patron]));
        }
        foreach (['amb_nombre' => 'p.nombre', 'amb_apellido' => 'p.apellido'] as $filtro => $columna) {
            if (filled($filtros[$filtro] ?? null)) {
                $agenda->whereLike($columna, '%'.$filtros[$filtro].'%');
            }
        }

        return $agenda->orderBy('t.inicio')->orderBy('t.id')->paginate(20);
    }

    public function conteos(string $hoy): Collection
    {
        return $this->turnos()->where('t.inicio', '>=', $hoy.' 00:00:00')
            ->where('t.inicio', '<', Carbon::parse($hoy)->addDay()->toDateString().' 00:00:00')
            ->selectRaw('t.estado, count(*) as total')->groupBy('t.estado')->pluck('total', 'estado');
    }

    public function pendientesLaboratorio(): int
    {
        return $this->turnos()->join('amb_registros as r', 'r.id_turno', '=', 't.id')
            ->leftJoin('amb_registros as resultado', function ($join): void {
                $join->on('resultado.id_orden', '=', 'r.id')->on('resultado.id_turno', '=', 'r.id_turno')
                    ->where('resultado.tipo', 'resultado_lab')->where('resultado.incompleto', false);
            })
            ->where('r.tipo', 'orden_lab')->whereNull('resultado.id')->count();
    }

    public function ficha(int $turno): ?stdClass
    {
        return $this->agenda()->where('t.id', $turno)
            ->leftJoin('ciudades as ciudad', 'ciudad.id', '=', 'p.id_ciudad')
            ->addSelect('p.email', 'p.telefono', 'p.celular', 'p.direccion', 'ciudad.nombre as ciudad',
                'p.urbanizacion', 'p.etapa', 'p.manzana', 'p.villa', 'p.referencia')->first();
    }

    public function resumenHistoria(int $paciente, int $turno): Collection
    {
        $cobertura = FlujoAmbulatorio::TARJETAS['cobertura'][2];
        $resumen = $this->historico($paciente)
            ->where(fn (Builder $consulta) => $consulta->where('t.id', $turno)->orWhereNotIn('r.tipo', $cobertura))
            ->selectRaw('r.tipo, count(*) as total, max(r.id) as ultimo')->groupBy('r.tipo');

        return DB::table('amb_registros as registro')->joinSub($resumen, 'resumen', 'resumen.ultimo', '=', 'registro.id')
            ->leftJoin('users as autor', 'autor.id', '=', 'registro.id_usuario')
            ->get(['registro.id', 'registro.tipo', 'registro.contenido', 'registro.created_at', 'autor.name as autor', 'resumen.total'])
            ->keyBy('tipo');
    }

    public function contextoFicha(int $turno): ?stdClass
    {
        return $this->turnos()->where('t.id', $turno)
            ->first(['t.id', 't.id_paciente', 't.id_profesional', 't.estado', 't.tipo', 't.seguro']);
    }

    public function alergias(int $paciente): ?array
    {
        $alergias = $this->historico($paciente)->where('r.tipo', 'alergias')->orderByDesc('r.id')->value('r.contenido');

        return $alergias === null ? null : Crypt::decrypt($alergias);
    }

    public function antecedentes(int $paciente, ?string $categoria = null): Collection
    {
        $ultimos = $this->historico($paciente)->whereNotNull('r.categoria_antecedente')
            ->when($categoria !== null, fn (Builder $query) => $query->where('r.categoria_antecedente', $categoria))
            ->groupBy('r.categoria_antecedente')->selectRaw('max(r.id)');

        return DB::table('amb_registros')->whereIn('id', $ultimos)
            ->get(['id', 'categoria_antecedente', 'contenido'])->keyBy('categoria_antecedente')
            ->map(fn (stdClass $fila): array => ['revision' => (int) $fila->id, 'contenido' => Crypt::decrypt($fila->contenido)]);
    }

    public function ultimoTriaje(int $paciente): ?stdClass
    {
        $registro = $this->historico($paciente)->where('r.tipo', 'triaje')
            ->join('users as autor', 'autor.id', '=', 'r.id_usuario')
            ->orderByDesc('r.id')->first(['r.contenido', 'r.id_turno', 'r.created_at', 'autor.name as autor']);
        if ($registro !== null) {
            $registro->contenido = Crypt::decrypt($registro->contenido);
        }

        return $registro;
    }

    public function buscarCie10(array $palabras, string $codigo, int $pagina): Paginator
    {
        return DB::table('amb_cie10')->where(function (Builder $query) use ($palabras, $codigo): void {
            if (preg_match('/^[A-Z][0-9]{1,2}(?:\.[A-Z0-9]{0,2})?$/D', $codigo)) {
                $query->where('codigo', 'like', $codigo.'%');
            }
            $query->orWhere(function (Builder $texto) use ($palabras): void {
                foreach ($palabras as $palabra) {
                    $texto->where('busqueda', 'like', '%'.$palabra.'%');
                }
            });
        })->orderByRaw('CASE WHEN codigo = ? THEN 0 ELSE 1 END', [$codigo])
            ->orderBy('codigo')->simplePaginate(25, ['codigo', 'descripcion'], 'page', $pagina);
    }

    public function describirCie10(array $codigos): Collection
    {
        return DB::table('amb_cie10')->whereIn('codigo', $codigos)->pluck('descripcion', 'codigo');
    }

    public function buscarMedicamentos(string $termino, int $pagina): Paginator
    {
        $empresa = $this->empresa->id();
        $locales = DB::table('inv_productos')->where('id_empresa', $empresa)->where('activo', true)
            ->whereNull('id_vademecum')->whereRaw('UPPER(categoria) = ?', ['MEDICAMENTOS'])
            ->whereLike('nombre', '%'.$termino.'%')
            ->selectRaw('id, nombre, ? as fuente, codigo as referencia, descripcion as presentacion, null as concentracion, null as forma, null as laboratorio, 0 as prioridad', ['producto']);
        $vademecum = DB::table('amb_vademecum as m')->where('m.vigente', true)
            ->where(fn (Builder $query) => $query->whereNull('m.fin_comercializacion')->orWhere('m.fin_comercializacion', '>', today()->toDateString()))
            ->whereNotExists(fn (Builder $query) => $query->from('inv_productos as p')->where('p.id_empresa', $empresa)
                ->whereColumn('p.id_vademecum', 'm.id')->where('p.activo', false));
        foreach (preg_split('/\s+/', $termino, -1, PREG_SPLIT_NO_EMPTY) as $palabra) {
            $alternativa = match ($palabra) {
                'PARACE', 'PARACETAMOL' => 'ACETAMINOPHEN',
                'ACETAMINOFEN', 'ACETAMINOPHEN' => 'PARACETAMOL',
                default => $palabra,
            };
            $vademecum->where(fn (Builder $query) => $query->whereLike('m.nombre', '%'.$palabra.'%')
                ->orWhereLike('m.generico', '%'.$alternativa.'%')->orWhereLike('m.generico', '%'.$palabra.'%')
                ->orWhereLike('m.referencia', $palabra.'%'));
        }
        $vademecum->selectRaw("m.id, m.nombre, m.fuente, m.referencia, m.presentacion, m.concentracion, m.forma, m.laboratorio, CASE WHEN m.fuente = 'IECED' THEN 1 ELSE 2 END as prioridad");

        return DB::query()->fromSub($locales->unionAll($vademecum), 'medicamentos')
            ->orderBy('prioridad')->orderBy('nombre')->orderBy('id')->simplePaginate(20, ['*'], 'page', $pagina);
    }

    public function registros(int $paciente, array $tipos, ?int $exceptoTurno = null, ?int $soloTurno = null): Paginator
    {
        return $this->consultaRegistros($paciente, $tipos)
            ->when($exceptoTurno !== null, fn (Builder $consulta): Builder => $consulta->where('r.id_turno', '<>', $exceptoTurno))
            ->when($soloTurno !== null, fn (Builder $consulta): Builder => $consulta->where('r.id_turno', $soloTurno))
            ->simplePaginate(15)->through($this->leerRegistro(...));
    }

    public function recetaDelTurno(int $paciente, int $turno): Collection
    {
        return $this->consultaRegistros($paciente, ['receta'])->where('r.id_turno', $turno)
            ->get()->map($this->leerRegistro(...));
    }

    public function consultaDelTurno(int $paciente, int $turno): array
    {
        $contenido = $this->historico($paciente)->where('r.id_turno', $turno)->where('r.tipo', 'consulta')
            ->orderByDesc('r.id')->value('r.contenido');

        return $contenido === null ? [] : Crypt::decrypt($contenido);
    }

    public function datosClinicos(int $paciente): array
    {
        $empresa = $this->empresa->id();
        $persona = DB::table('amb_pacientes')->where('id_empresa', $empresa)->where('id', $paciente)->value('id_persona');
        if ($persona === null) {
            return ['datos' => [], 'revision' => 0];
        }
        $perfil = $this->perfilClinico->leer($empresa, (int) $persona);
        $datos = [];
        foreach (PerfilClinicoPersona::CAMPOS_AMBULATORIO as $campo => $clave) {
            $datos[$clave] = $perfil['datos'][$campo] ?? null;
        }

        return ['datos' => $datos, 'revision' => $perfil['revision']];
    }

    public function coberturaDelTurno(int $paciente, int $turno): array
    {
        $registros = $this->historico($paciente)->where('r.id_turno', $turno);
        $cobertura = (clone $registros)->where('r.tipo', 'cobertura')->orderByDesc('r.id')->first(['r.id', 'r.contenido']);
        $conteos = $registros->selectRaw('r.tipo, count(*) as total')->groupBy('r.tipo')->pluck('total', 'tipo');

        return ['datos' => $cobertura === null ? [] : Crypt::decrypt($cobertura->contenido), 'conteos' => $conteos, 'revision' => (int) ($cobertura->id ?? 0)];
    }

    public function visitas(int $paciente): Paginator
    {
        return $this->agenda()->where('t.id_paciente', $paciente)
            ->orderByDesc('t.inicio')->orderByDesc('t.id')->simplePaginate(10, ['*'], 'visitas');
    }

    private function consultaRegistros(int $paciente, array $tipos): Builder
    {
        return $this->historico($paciente)->when($tipos !== [], fn (Builder $consulta) => $consulta->whereIn('r.tipo', $tipos))
            ->join('users as autor', 'autor.id', '=', 'r.id_usuario')
            ->leftJoin('amb_registros as resultado', function ($join): void {
                $join->on('resultado.id_orden', '=', 'r.id')->on('resultado.id_turno', '=', 'r.id_turno')
                    ->where('resultado.incompleto', false);
            })
            ->leftJoin('amb_adjuntos as adjunto_resultado', 'adjunto_resultado.id_registro', '=', 'resultado.id')
            ->leftJoin('amb_adjuntos as adjunto', 'adjunto.id_registro', '=', 'r.id')
            ->leftJoin('amb_registros as procedimiento', function ($join): void {
                $join->on('procedimiento.id', '=', 'r.id_procedimiento')->on('procedimiento.id_turno', '=', 'r.id_turno');
            })
            ->orderByDesc('r.id')->select('r.*', 'autor.name as autor', 'resultado.id as id_resultado', 't.inicio as inicio_turno',
                'resultado.tipo as tipo_resultado', 'resultado.contenido as contenido_resultado', 'adjunto_resultado.id_registro as id_adjunto_resultado',
                'adjunto.id_registro as id_adjunto', 'adjunto.mime as adjunto_mime', 'procedimiento.contenido as procedimiento');
    }

    private function leerRegistro(stdClass $registro): stdClass
    {
        $registro->contenido = Crypt::decrypt($registro->contenido);
        $registro->procedimiento = $registro->procedimiento === null ? null : Crypt::decrypt($registro->procedimiento)['amb_titulo'];
        $registro->resultadoLab = $registro->tipo === 'orden_lab' && $registro->tipo_resultado === 'resultado_lab'
            ? Crypt::decrypt($registro->contenido_resultado) : null;

        return $registro;
    }

    public function ordenesPendientes(int $turno): Collection
    {
        return $this->turnos()->where('t.id', $turno)->join('amb_registros as orden', 'orden.id_turno', '=', 't.id')
            ->whereIn('orden.tipo', FlujoAmbulatorio::RESULTADOS)
            ->leftJoin('amb_registros as resultado', 'resultado.id_orden', '=', 'orden.id')
            ->whereNull('resultado.id')->orderByDesc('orden.id')
            ->get(['orden.id', 'orden.tipo', 'orden.contenido'])
            ->each(function (stdClass $orden): void {
                $orden->titulo = Crypt::decrypt($orden->contenido)['amb_titulo'];
            });
    }

    public function procedimientos(int $turno): Collection
    {
        return $this->turnos()->where('t.id', $turno)->join('amb_registros as p', 'p.id_turno', '=', 't.id')
            ->where('p.tipo', 'procedimiento')->orderByDesc('p.id')->get(['p.id', 'p.contenido'])
            ->map(fn (stdClass $fila): array => ['id' => $fila->id, 'titulo' => Crypt::decrypt($fila->contenido)['amb_titulo']]);
    }

    public function bitacora(int $turno): Collection
    {
        return $this->turnos()->where('t.id', $turno)->join('amb_transiciones as b', 'b.id_turno', '=', 't.id')
            ->join('users as u', 'u.id', '=', 'b.id_usuario')
            ->orderBy('b.id')->get(['b.estado', 'b.created_at', 'b.detalle', 'u.name'])
            ->each(function (stdClass $evento): void {
                $evento->detalle = $evento->detalle === null ? null : Crypt::decrypt($evento->detalle);
            });
    }

    public function proximos(int $paciente, int $turno): Paginator
    {
        return $this->consultaProximos($paciente, $turno)->simplePaginate(15);
    }

    public function proximaVisita(int $paciente, int $turno): ?stdClass
    {
        return $this->consultaProximos($paciente, $turno)->first();
    }

    private function consultaProximos(int $paciente, int $turno): Builder
    {
        return $this->agenda()->where('t.id_paciente', $paciente)->where('t.id', '!=', $turno)
            ->where('t.inicio', '>=', now(config('auditoria.zona_horaria'))->toDateTimeString())
            ->whereIn('t.estado', ['agendado', 'confirmado', 'espera'])->orderBy('t.inicio')->orderBy('t.id');
    }

    public function adjunto(int $turno, int $registro): ?stdClass
    {
        return $this->turnos()->where('t.id', $turno)
            ->join('amb_registros as r', 'r.id_turno', '=', 't.id')->where('r.id', $registro)->where('r.incompleto', false)
            ->join('amb_adjuntos as a', 'a.id_registro', '=', 'r.id')->first(['a.mime', 'a.contenido']);
    }

    public function profesionales(): Collection
    {
        return User::query()->where('users.id_empresa', $this->empresa->id())->where('users.activo', true)
            ->leftJoin('amb_catalogos_agenda as especialidad', function ($join): void {
                $join->on('especialidad.id', '=', 'users.id_especialidad_ambulatoria')
                    ->on('especialidad.id_empresa', '=', 'users.id_empresa')->where('especialidad.campo', 'especialidad');
            })
            ->orderBy('users.name')->get(['users.id', 'users.name', 'users.id_empresa', 'users.is_admin', 'especialidad.nombre as especialidad_ambulatoria'])
            ->filter(fn (User $usuario): bool => $this->esClinico($usuario));
    }

    public function persona(int $tipo, string $documento): ?Persona
    {
        return Persona::query()->leftJoin('ciudades as ciudad', 'ciudad.id', '=', 'personas.id_ciudad')
            ->where('personas.id_tipo_identificacion', $tipo)->where('personas.identificacion', $documento)
            ->first(['personas.*', 'ciudad.nombre as ciudad']);
    }

    public function responsable(User $usuario, stdClass $turno): bool
    {
        return $usuario->is_admin || (int) $turno->id_profesional === (int) $usuario->id;
    }

    private function historico(int $paciente): Builder
    {
        return $this->turnos()->where('t.id_paciente', $paciente)
            ->join('amb_registros as r', 'r.id_turno', '=', 't.id')->where('r.incompleto', false);
    }

    public function esClinico(User $usuario): bool
    {
        return $this->accesos->permite($usuario, 'ambulatorio.index', 'leer')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'leer')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'escribir')
            && $this->accesos->permite($usuario, 'ambulatorio.ficha', 'actualizar');
    }
}
