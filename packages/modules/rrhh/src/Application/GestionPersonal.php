<?php

namespace Aitrol\Rrhh\Application;

use Aitrol\Clientes\Domain\ValueObjects\IdentificacionFiscal;
use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use App\Models\Persona;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;
use Illuminate\Validation\ValidationException;
use InvalidArgumentException;

final readonly class GestionPersonal
{
    public function __construct(private DatosRrhh $datos) {}

    public function guardar(string $seccion, ?int $registro, array $campos, array $adjuntos = [], ?UploadedFile $foto = null): void
    {
        $nuevos = [];
        $fotoAnterior = null;
        try {
            $this->datos->transaccion(function () use ($seccion, $registro, $campos, $adjuntos, $foto, &$nuevos, &$fotoAnterior): void {
                $consulta = $this->consulta($seccion);
                $actual = $registro === null ? null : $this->datos->registro(clone $consulta, $registro);
                abort_if(isset($actual->tasa_anual_pb), 409, 'La cuota pertenece a un plan. Resuélvela en Novedades.');
                if (isset(config('rrhh.procesos')[$seccion]) && $seccion !== 'organizacion') {
                    abort_if($actual !== null && $actual->estado !== 'pendiente', 409, 'El registro ya fue resuelto.');
                }

                if (isset($campos['id_empleado'])) {
                    $this->datos->registro($this->datos->tabla('rh_empleados'), (int) $campos['id_empleado']);
                }
                $campos = match ($seccion) {
                    'empleados' => $this->empleado($campos, $registro, $actual),
                    'contratos' => $this->contrato($campos, $registro, $actual?->id_empleado),
                    default => $this->proceso($seccion, $campos, $registro),
                };
                if ($seccion === 'empleados' && $foto !== null) {
                    $ruta = $foto->store('rrhh/fotos', 'local');
                    if (! $ruta) {
                        throw new \RuntimeException('No se pudo guardar la foto del empleado.');
                    }
                    $nuevos[] = $ruta;
                    $fotoAnterior = $actual?->foto;
                    $campos['foto'] = $ruta;
                }
                if ($seccion === 'empleados' && $adjuntos !== []) {
                    $documentos = json_decode($actual?->documentos ?? '[]', true, flags: JSON_THROW_ON_ERROR) ?? [];
                    foreach ($adjuntos as $categoria => $archivos) {
                        foreach ($archivos as $archivo) {
                            $ruta = $archivo->store('rrhh/empleados', 'local');
                            if (! $ruta) {
                                throw new \RuntimeException('No se pudo guardar el documento del empleado.');
                            }
                            $nuevos[] = $ruta;
                            $documentos[] = [
                                'id' => (string) Str::uuid(), 'categoria' => $categoria,
                                'nombre' => Str::limit(preg_replace('/[\x00-\x1F\x7F\/\\\\]/u', '', $archivo->getClientOriginalName()) ?: 'Documento', 180, ''),
                                'ruta' => $ruta, 'fecha' => now()->toDateString(), 'cargado_por' => auth()->id(),
                            ];
                        }
                    }
                    $campos['documentos'] = json_encode($documentos, JSON_THROW_ON_ERROR);
                }
                if ($registro === null) {
                    $this->datos->insertar($consulta->from, $campos);

                    return;
                }
                $consulta->where('id', $registro)->update($campos + ['updated_at' => now()]);
            }, $adjuntos === [] && $foto === null ? 3 : 1);
        } catch (\Throwable $error) {
            Storage::disk('local')->delete($nuevos);

            throw $error;
        }
        if ($fotoAnterior && preg_match('#\Arrhh/fotos/[A-Za-z0-9_-]+\.(?:jpe?g|png|webp)\z#Di', $fotoAnterior)) {
            Storage::disk('local')->delete($fotoAnterior);
        }
    }

    public function consulta(string $seccion): Builder
    {
        return match ($seccion) {
            'empleados' => $this->datos->tabla('rh_empleados'),
            'contratos' => $this->datos->tabla('rh_contratos'),
            default => $this->datos->procedimientos($seccion),
        };
    }

    public function resolver(string $seccion, int $registro, string $estado): void
    {
        $this->datos->transaccion(function () use ($seccion, $registro, $estado): void {
            $consulta = $this->datos->procedimientos($seccion);
            $actual = $this->datos->registro(clone $consulta, $registro);
            abort_unless($actual->estado === 'pendiente', 409, 'El registro ya fue resuelto.');
            if ($estado === 'aprobado') {
                $this->validarMesAbierto($seccion, $actual->inicio);
                if ($seccion === 'novedades' && $actual->tipo === 'cuota' && $actual->id_beneficio !== null) {
                    $origen = $this->datos->procedimientos('decimos')->where('id', $actual->id_beneficio)
                        ->whereIn('tipo', ['decimo-tercero', 'decimo-cuarto', 'utilidades', 'vacaciones-pago', 'beneficio'])
                        ->where('estado', 'aprobado')->whereNull('id_nomina')->where('id_empleado', $actual->id_empleado)
                        ->where('inicio', $actual->inicio)->where('importe', '>=', $actual->importe);
                    if (! $origen->exists()) {
                        throw ValidationException::withMessages(['estado' => 'Aprueba primero el beneficio del empleado. Si cambió la fecha o el importe ya no alcanza, rechaza el abono y solicita otro.']);
                    }
                }
                if ($seccion === 'novedades' && $actual->tipo === 'cuota' && $actual->id_beneficio === null && $actual->tasa_anual_pb === 0
                    && $this->datos->procedimientos('novedades')->where('id_prestamo', $actual->id_prestamo)->whereNotNull('id_beneficio')
                        ->whereNull('id_nomina')->whereIn('estado', ['pendiente', 'aprobado'])->where('inicio', '<', substr($actual->inicio, 0, 7).'-01')->exists()) {
                    throw ValidationException::withMessages(['estado' => 'Resuelve el abono de un mes anterior antes de aprobar esta cuota.']);
                }
                if ($seccion === 'novedades' && $actual->tipo === 'cuota' && $actual->tasa_anual_pb > 0) {
                    $prestamo = $this->datos->registro($this->datos->procedimientos('prestamos'), $actual->id_prestamo);
                    $cuotas = $this->datos->procedimientos('novedades')->where('tipo', 'cuota')->where('id_prestamo', $prestamo->id);
                    $saldo = $prestamo->importe - $this->datos->pagosPrestamo($prestamo->id)->sum('importe');
                    if ($cuotas->whereNull('id_nomina')->where('inicio', '<', $actual->inicio)
                        ->where(fn ($q) => $q->whereNull('id_beneficio')->orWhere('inicio', '<', substr($actual->inicio, 0, 7).'-01'))
                        ->whereIn('estado', ['pendiente', 'aprobado'])->exists()
                        || intdiv($saldo * $actual->tasa_anual_pb + 60000, 120000) !== (int) $actual->interes_cuota) {
                        throw ValidationException::withMessages(['estado' => 'Revisa las cuotas anteriores y el saldo antes de aprobar el interés de este mes.']);
                    }
                }
            }
            if ($estado === 'aprobado' && $seccion === 'permisos') {
                $aprobados = $this->datos->procedimientos('permisos')->where('id_empleado', $actual->id_empleado)->where('estado', 'aprobado');
                $cruce = (clone $aprobados)->where('inicio', '<=', $actual->fin)->where('fin', '>=', $actual->inicio)->exists();
                if ($cruce) {
                    throw ValidationException::withMessages(['estado' => 'Ya existe un permiso aprobado que coincide con estas fechas.']);
                }
                if ($actual->tipo === 'vacaciones') {
                    $dias = fn (string $desde, string $hasta): int => (int) CarbonImmutable::parse($desde)->diffInDays(CarbonImmutable::parse($hasta)) + 1;
                    $disponibles = (int) $this->datos->procedimientos('saldos-vacaciones')
                        ->where('id_empleado', $actual->id_empleado)->where('estado', 'aprobado')->where('inicio', '<=', $actual->inicio)->sum('cantidad');
                    $reservados = $aprobados->where('tipo', 'vacaciones')->get(['inicio', 'fin'])
                        ->sum(fn ($item): int => $dias($item->inicio, $item->fin));
                    if ($dias($actual->inicio, $actual->fin) > $disponibles - $reservados) {
                        throw ValidationException::withMessages(['estado' => 'Los días solicitados superan el saldo de vacaciones disponible.']);
                    }
                }
            }
            $consulta->where('id', $registro)->update([
                'estado' => $estado, 'resuelto_por' => auth()->id(), 'resuelto_at' => now(), 'updated_at' => now(),
            ]);
        });
    }

    public function cambiarActivoConcepto(int $registro, bool $activo): void
    {
        $this->datos->transaccion(function () use ($registro, $activo): void {
            $consulta = $this->datos->procedimientos('conceptos');
            $actual = $this->datos->registro(clone $consulta, $registro);
            abort_unless($actual->estado === 'aprobado', 409, 'El concepto debe estar aprobado.');
            $consulta->where('id', $registro)->update(['activo' => $activo, 'updated_at' => now()]);
        });
    }

    private function empleado(array $campos, ?int $registro, ?\stdClass $actual): array
    {
        $ingreso = $campos['ingreso'] ?? $actual?->ingreso;
        $salida = array_key_exists('salida', $campos) ? $campos['salida'] : $actual?->salida;
        if ($salida !== null && $ingreso === null) {
            throw ValidationException::withMessages(['ingreso' => 'Registra la fecha de ingreso antes de indicar una fecha de salida.']);
        }
        if ($salida !== null && $salida < $ingreso) {
            throw ValidationException::withMessages(['salida' => 'La fecha de salida debe ser igual o posterior al ingreso.']);
        }
        $campos['ingreso'] = $ingreso;
        $componentes = Persona::normalizarNombre(array_intersect_key($campos, Persona::COMPONENTES_NOMBRE));
        $campos = array_diff_key($campos, Persona::COMPONENTES_NOMBRE);
        if (isset($componentes['nombres'])) {
            $campos['nombre'] = trim($componentes['nombres'].' '.($componentes['apellidos'] ?? ''));
            if (mb_strlen($campos['nombre']) > 160) {
                throw ValidationException::withMessages(['primer_nombre' => 'El nombre completo admite hasta 160 caracteres.']);
            }
            $campos += array_intersect_key($componentes, Persona::COMPONENTES_NOMBRE);
        } elseif ($actual && $campos['nombre'] !== $actual->nombre) {
            $campos += array_fill_keys(array_keys(Persona::COMPONENTES_NOMBRE), null);
        }
        $campos['codigo'] = Str::upper($campos['codigo'] ?? $actual?->codigo ?? '');
        if ($campos['codigo'] === '') {
            $campos['codigo'] = $this->datos->codigoEmpleadoAutomatico();
        }
        if ($this->datos->codigoEmpleadoOcupado($campos['codigo'], $registro)) {
            throw ValidationException::withMessages(['codigo' => 'El código ya está asignado en esta empresa.']);
        }
        foreach (['id_departamento' => 'departamento', 'id_cargo' => 'cargo'] as $campo => $tipo) {
            if (isset($campos[$campo])) {
                $catalogo = $this->datos->registro($this->datos->procedimientos('organizacion')->where('tipo', $tipo), (int) $campos[$campo]);
                if (! $catalogo->activo && (int) ($actual?->{$campo} ?? 0) !== (int) $catalogo->id) {
                    throw ValidationException::withMessages([$campo => 'Selecciona una opción activa.']);
                }
            }
        }

        $numero = array_key_exists('identificacion', $campos) ? $campos['identificacion'] : $actual?->identificacion;
        $identificacion = strtoupper(trim($numero ?? ''));
        $tipo = TipoIdentificacion::tryFrom($campos['tipo_identificacion'] ?? '') ?? match (true) {
            preg_match('/\A[0-9]{10}\z/', $identificacion) === 1 => TipoIdentificacion::Cedula,
            preg_match('/\A[0-9]{13}\z/', $identificacion) === 1 => TipoIdentificacion::Ruc,
            preg_match('/\A[A-Z0-9][A-Z0-9-]{0,29}\z/', $identificacion) === 1 => TipoIdentificacion::Pasaporte,
            default => null,
        };
        unset($campos['tipo_identificacion']);

        if ($tipo !== null && $identificacion !== '') {
            try {
                $documento = new IdentificacionFiscal($tipo, $identificacion);
            } catch (InvalidArgumentException $error) {
                throw ValidationException::withMessages(['identificacion' => $error->getMessage()]);
            }
            $persona = Persona::buscarOCrearConBloqueo([
                'id_tipo_identificacion' => $tipo->idCatalogo(), 'identificacion' => $documento->numero,
            ], ['nombre' => $campos['nombre']]);
            if (isset($componentes['nombres'])) {
                $persona->fill(array_intersect_key($componentes, Persona::COMPONENTES_NOMBRE) + [
                    'nombre' => $componentes['nombres'], 'apellido' => $componentes['apellidos'],
                ])->save();
            } elseif ($persona->nombreCompleto() !== $campos['nombre']) {
                $persona->fill(['nombre' => $campos['nombre'], 'apellido' => null])->save();
            }
            $campos = array_replace($campos, $persona->only(array_keys(Persona::COMPONENTES_NOMBRE)));
            $campos['identificacion'] = $documento->numero;
            $campos['id_persona'] = $persona->id;
        } elseif (array_key_exists('identificacion', $campos)) {
            $campos['id_persona'] = null;
        }

        return $campos;
    }

    private function contrato(array $campos, ?int $registro, ?int $empleadoAnterior): array
    {
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), (int) $campos['id_empleado']);
        abort_if($empleadoAnterior !== null && $empleadoAnterior !== $empleado->id, 409, 'El titular del contrato no puede cambiar.');
        if ($empleado->ingreso === null) {
            throw ValidationException::withMessages(['id_empleado' => 'Completa la fecha de ingreso del empleado antes de registrar un contrato.']);
        }
        if ($campos['inicio'] < $empleado->ingreso || ($empleado->salida && $campos['inicio'] > $empleado->salida)) {
            throw ValidationException::withMessages(['inicio' => 'La fecha inicial debe estar dentro de la relación laboral.']);
        }
        $cruce = $this->datos->tabla('rh_contratos')->where('id_empleado', $empleado->id)
            ->when($registro !== null, fn (Builder $q) => $q->where('id', '<>', $registro))
            ->when($campos['fin'] ?? null, fn (Builder $q, string $fin) => $q->where('inicio', '<=', $fin))
            ->where(fn (Builder $q) => $q->whereNull('fin')->orWhere('fin', '>=', $campos['inicio']))->exists();
        if ($cruce) {
            throw ValidationException::withMessages(['inicio' => 'Las fechas se superponen con otro contrato del empleado.']);
        }
        $campos['sueldo'] = DatosRrhh::centavos($campos['sueldo']);

        return $campos;
    }

    private function proceso(string $seccion, array $campos, ?int $registro): array
    {
        $this->validarMesAbierto($seccion, $campos['inicio'] ?? null);
        $campos['seccion'] = $seccion;
        $campos['id_prestamo'] = $seccion === 'novedades' && $campos['tipo'] === 'cuota' ? ($campos['id_prestamo'] ?? null) : null;
        if ($campos['id_prestamo'] !== null) {
            $prestamo = $this->datos->procedimientos('prestamos')->where('estado', 'aprobado')
                ->where('id_empleado', $campos['id_empleado'])->where('inicio', '<=', $campos['inicio']);
            $titular = $this->datos->registro($prestamo, (int) $campos['id_prestamo']);
            $ocupado = $this->datos->movimientosPrestamo($titular->id)
                ->whereIn('estado', ['pendiente', 'aprobado'])->where('id', '<>', $registro ?? 0)->sum('importe');
            if ($ocupado + DatosRrhh::centavos($campos['importe']) > $titular->importe) {
                throw ValidationException::withMessages(['importe' => 'Las cuotas superan el capital disponible.']);
            }
        }
        if (isset($campos['importe'])) {
            $campos['importe'] = DatosRrhh::centavos($campos['importe']);
        }

        return $campos;
    }

    private function validarMesAbierto(string $seccion, ?string $fecha): void
    {
        if (in_array($seccion, ['novedades', 'decimos'], true)
            && $this->datos->tabla('rh_nominas')->where('periodo', substr((string) $fecha, 0, 7).'-01')
                ->whereIn('estado', ['cerrada', 'pagada'])->exists()) {
            throw ValidationException::withMessages(['inicio' => 'La nómina de este mes ya fue cerrada.']);
        }
    }
}
