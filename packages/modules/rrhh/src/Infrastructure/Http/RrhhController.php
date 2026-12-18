<?php

namespace Aitrol\Rrhh\Infrastructure\Http;

use Aitrol\Clientes\Domain\ValueObjects\TipoIdentificacion;
use Aitrol\Rrhh\Application\AsientosNomina;
use Aitrol\Rrhh\Application\DatosRrhh;
use Aitrol\Rrhh\Application\GestionPersonal;
use Aitrol\Rrhh\Application\Nomina;
use App\Models\Persona;
use Illuminate\Database\Query\Builder;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Storage;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use Illuminate\View\View;
use stdClass;
use Symfony\Component\HttpFoundation\StreamedResponse;

final readonly class RrhhController
{
    public function __construct(private DatosRrhh $datos, private GestionPersonal $gestion, private Nomina $nominas) {}

    public function index(Request $request): View
    {
        $seccion = $request->route('seccion');
        $flujo = config('rrhh.procesos.'.$seccion, []);
        $filtros = $request->validate(['q' => ['nullable', 'string', 'max:100']]);

        if (in_array($seccion, ['panel', 'reportes'], true)) {
            return view('rrhh::panel', ['seccion' => $seccion, 'indicadores' => $this->indicadores()]);
        }

        [$consulta, $busqueda] = match ($seccion) {
            'nomina' => [$this->datos->tabla('rh_nominas'), ['periodo']],
            'roles' => [$this->datos->tabla('rh_roles')->join('rh_nominas as n', 'n.id', '=', 'rh_roles.id_nomina')
                ->select('rh_roles.*', 'n.periodo', 'n.estado'), ['rh_roles.empleado', 'n.periodo']],
            'contratos' => [$this->gestion->consulta($seccion)->join('rh_empleados as e', 'e.id', '=', 'rh_contratos.id_empleado')
                ->select('rh_contratos.*', 'e.nombre as empleado'), ['e.nombre', 'rh_contratos.tipo']],
            'empleados' => [$this->gestion->consulta($seccion), ['nombre', 'codigo']],
            default => [$this->gestion->consulta($seccion)->leftJoin('rh_empleados as e', 'e.id', '=', 'rh_procesos.id_empleado')
                ->select('rh_procesos.*', 'e.nombre as empleado'), ['rh_procesos.titulo', 'e.nombre']],
        };
        if ($seccion === 'prestamos') {
            $busqueda = [...$busqueda, 'e.identificacion', 'rh_procesos.estado'];
            $cuotas = DB::table('rh_procesos as c')->whereColumn('c.id_prestamo', 'rh_procesos.id')
                ->whereColumn('c.id_empresa', 'rh_procesos.id_empresa')->whereColumn('c.id_sucursal', 'rh_procesos.id_sucursal')
                ->whereColumn('c.id_empleado', 'rh_procesos.id_empleado')->whereIn('c.seccion', ['novedades', 'cobros'])->where('c.tipo', 'cuota');
            $capital = (clone $cuotas)->selectRaw('coalesce(sum(c.importe), 0)');
            $consulta->selectSub((clone $capital)->where(fn ($q) => $q->whereNotNull('c.id_nomina')->orWhere('c.seccion', 'cobros')), 'descontado')
                ->selectSub($cuotas->selectRaw('coalesce(sum(c.interes_cuota), 0)')->whereNotNull('c.id_nomina'), 'interes_pagado')
                ->selectSub($capital->where('c.seccion', 'novedades')->whereNull('c.id_nomina')->whereIn('c.estado', ['pendiente', 'aprobado']), 'programado')
                ->selectSub(DB::table('co_asientos')->whereColumn('id_empresa', 'rh_procesos.id_empresa')
                    ->whereColumn('id_origen', 'rh_procesos.id')->where('origen', 'rrhh.prestamo')->select('numero'), 'asiento');
        }
        if (isset($filtros['q'])) {
            $consulta->where(function (Builder $q) use ($busqueda, $filtros, $seccion): void {
                if ($seccion === 'prestamos' && preg_match('/^\d{1,7}(?:[.,]\d{1,2})?$/D', $filtros['q'])) {
                    $q->orWhere('rh_procesos.importe', DatosRrhh::centavos(str_replace(',', '.', $filtros['q'])));
                    if (ctype_digit($filtros['q'])) {
                        $q->orWhere('rh_procesos.id', $filtros['q']);
                    }
                }
                foreach ($busqueda as $campo) {
                    $q->orWhereLike($campo, '%'.$filtros['q'].'%');
                }
            });
        }
        $registros = $consulta->orderByDesc($consulta->from.'.id')->paginate(25)->appends($filtros);

        return view('rrhh::index', compact('seccion', 'flujo', 'registros', 'filtros'));
    }

    public function formulario(Request $request): View
    {
        $seccion = $request->route('seccion');
        $id = $request->route('registro');
        $registro = $id === null ? null : $this->datos->registro($this->gestion->consulta($seccion), (int) $id);
        abort_if(isset($registro->tasa_anual_pb), 409, 'La cuota pertenece a un plan. Resuélvela en Novedades.');
        if ($seccion === 'empleados' && isset($registro->id_persona)) {
            $persona = Persona::find($registro->id_persona);
            if ($persona !== null && $persona->id_tipo_identificacion !== null) {
                $registro->tipo_identificacion = TipoIdentificacion::desdeCatalogo((int) $persona->id_tipo_identificacion)->value;
                $registro->nombre = $persona->nombreCompleto();
                foreach (array_keys(Persona::COMPONENTES_NOMBRE) as $campo) {
                    $registro->{$campo} = $persona->{$campo};
                }
            }
        }
        $soloEstado = $seccion === 'conceptos' && $registro?->estado === 'aprobado';
        if ($registro && isset(config('rrhh.procesos')[$seccion]) && $seccion !== 'organizacion' && ! $soloEstado) {
            abort_unless($registro->estado === 'pendiente', 409, 'El registro ya fue resuelto.');
        }
        $campos = $soloEstado ? [] : $this->campos($seccion, $registro);

        return view('rrhh::formulario', compact('seccion', 'registro', 'campos', 'soloEstado'));
    }

    public function detalle(Request $request): View
    {
        $seccion = $request->route('seccion');
        $registro = $this->datos->registro($this->gestion->consulta($seccion), (int) $request->route('registro'));
        $campos = [];
        foreach ($this->campos($seccion, $registro) as $clave => $campo) {
            if (($valor = $registro->{$clave} ?? null) === null) {
                continue;
            }
            if ($clave === 'id_ciudad') {
                $ubicacion = DB::table('ciudades')->join('provincias', 'provincias.id', '=', 'ciudades.id_provincia')
                    ->join('paises', 'paises.id', '=', 'provincias.id_pais')->where('ciudades.id', $valor)
                    ->first(['ciudades.nombre as ciudad', 'provincias.nombre as provincia', 'paises.nombre as pais']);
                $campos[$campo[0]] = $ubicacion ? implode(', ', (array) $ubicacion) : '';

                continue;
            }
            $campos[$campo[0]] = match (true) {
                $campo[1] === 'select' => $campo[3][$valor] ?? $valor,
                in_array($clave, ['importe', 'sueldo'], true) => 'USD '.DatosRrhh::importe((int) $valor),
                default => $valor,
            };
        }
        if ($seccion === 'novedades' && $registro->tipo === 'cuota') {
            $campos['Interés'] = 'USD '.DatosRrhh::importe($registro->interes_cuota);
            $campos['Descuento total'] = 'USD '.DatosRrhh::importe($registro->importe + $registro->interes_cuota);
            $campos['Autorización'] = $registro->autorizacion_descuento ?? '';
        }
        if (isset($registro->estado) && $seccion !== 'organizacion') {
            $campos['Estado'] = config('rrhh.procesos.'.$seccion.'.estados.'.$registro->estado, ucfirst($registro->estado));
        }
        if (in_array($seccion, ['conceptos', 'organizacion'], true)) {
            $campos['Activación'] = $registro->activo ? 'Activo' : 'Inactivo';
        }

        if ($seccion === 'prestamos' && $registro->estado === 'aprobado') {
            unset($campos['Importe (USD)']);
            $pagos = $this->datos->pagosPrestamo($registro->id)->where('id_empleado', $registro->id_empleado)
                ->select('rh_procesos.*')->selectRaw('COALESCE((SELECT n.cerrada_at FROM rh_nominas n WHERE n.id=rh_procesos.id_nomina AND n.id_empresa=rh_procesos.id_empresa AND n.id_sucursal=rh_procesos.id_sucursal), rh_procesos.created_at) AS cierre')
                ->selectSub(DB::table('rh_procesos as b')->where('b.seccion', 'decimos')
                    ->whereColumn('b.id', 'rh_procesos.id_beneficio')->whereColumn('b.id_empleado', 'rh_procesos.id_empleado')
                    ->whereColumn('b.id_empresa', 'rh_procesos.id_empresa')->whereColumn('b.id_sucursal', 'rh_procesos.id_sucursal')
                    ->select('b.tipo'), 'beneficio')
                ->orderBy('cierre')->orderBy('id')->get();
            $saldo = (int) $registro->importe;
            foreach ($pagos as $pago) {
                $saldo -= $pago->importe;
                $pago->saldo = $saldo;
            }
            $interesPagado = $pagos->sum('interes_cuota');

            return view('rrhh::detalle-prestamo', [
                'titulo' => config('rrhh.secciones.prestamos.0'), 'volver' => route('rrhh.prestamos.index'),
                'accionUrl' => route('rrhh.prestamos.cuotas', $registro->id), 'accionWorkspace' => 'rrhh.prestamos.'.$registro->id.'.cuotas',
                'accionTexto' => 'Plan de cuotas',
            ] + compact('campos', 'registro', 'pagos', 'saldo', 'interesPagado'));
        }

        return view('partials.detalle-ficha-simple', [
            'titulo' => config('rrhh.secciones.'.$seccion.'.0'), 'volver' => route('rrhh.'.$seccion.'.index'), 'campos' => $campos,
            'fotoUrl' => $seccion === 'empleados' && ! empty($registro->foto) ? route('rrhh.empleados.foto', $registro->id) : null,
            'archivosFicha' => $seccion === 'empleados' ? collect(json_decode($registro->documentos ?? '[]', true) ?? [])->map(fn (array $archivo) => ['nombre' => $archivo['nombre'], 'url' => route('rrhh.empleados.documento', [$registro->id, $archivo['id']])])->all() : [],
        ]);
    }

    public function foto(int $registro): StreamedResponse
    {
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $registro);
        $ruta = $empleado->foto ?? '';
        $disco = Storage::disk('local');
        abort_unless(preg_match('#\Arrhh/fotos/[A-Za-z0-9_-]+\.(?:jpe?g|png|webp)\z#Di', $ruta) && $disco->exists($ruta), 404);

        return $disco->response($ruta, headers: ['Cache-Control' => 'private, no-store', 'X-Content-Type-Options' => 'nosniff']);
    }

    public function documento(int $registro, string $archivo): StreamedResponse
    {
        $empleado = $this->datos->registro($this->datos->tabla('rh_empleados'), $registro);
        $documento = collect(json_decode($empleado->documentos ?? '[]', true) ?? [])->firstWhere('id', $archivo);
        abort_unless($documento && preg_match('#\Arrhh/empleados/[A-Za-z0-9_-]+\.(?:pdf|jpe?g|png)\z#Di', $documento['ruta'] ?? ''), 404);
        $disco = Storage::disk('local');
        abort_unless($disco->exists($documento['ruta']), 404);

        return $disco->download($documento['ruta'], $documento['nombre'], ['Cache-Control' => 'private, no-store', 'X-Content-Type-Options' => 'nosniff']);
    }

    public function guardar(Request $request): RedirectResponse|JsonResponse
    {
        $seccion = $request->route('seccion');
        if ($seccion === 'conceptos' && $request->route('registro') !== null && $request->boolean('solo_estado')) {
            $datos = $request->validate(['activo' => ['required', 'boolean']]);
            $this->gestion->cambiarActivoConcepto((int) $request->route('registro'), (bool) $datos['activo']);

            return $this->resultado($request, 'Estado actualizado.', 'rrhh.conceptos.index');
        }
        $flujo = config('rrhh.procesos.'.$seccion, []);
        $importe = ['required', 'regex:/^\d{1,7}(?:\.\d{1,2})?$/', 'numeric', 'gt:0'];
        $fecha = ['required', 'date_format:Y-m-d'];
        $reglas = match ($seccion) {
            'empleados' => [
                'codigo' => ['nullable', 'regex:/^[A-Za-z0-9_-]{1,30}$/'], 'nombre' => ['nullable', 'string', 'max:160'],
                ...array_intersect_key(Persona::reglasPerfil(), Persona::COMPONENTES_NOMBRE),
                'primer_nombre' => [...Persona::reglasPerfil()['primer_nombre'], 'required_without:nombre'],
                'tipo_identificacion' => ['nullable', Rule::enum(TipoIdentificacion::class)],
                'identificacion' => ['nullable', 'string', 'max:40'], 'correo' => ['nullable', 'email', 'max:150'],
                'ingreso' => ['nullable', 'date_format:Y-m-d'], 'salida' => ['nullable', 'date_format:Y-m-d'],
                'id_departamento' => ['nullable', 'integer', 'min:1'], 'id_cargo' => ['nullable', 'integer', 'min:1'],
                'id_ciudad' => ['nullable', 'integer', 'exists:ciudades,id'], 'direccion' => ['nullable', 'string', 'max:250'],
                'telefono' => ['nullable', 'string', 'max:40'], 'correo_personal' => ['nullable', 'email', 'max:150'],
                'nivel_estudios' => ['nullable', Rule::in(array_keys(config('rrhh.niveles_estudio')))],
                'profesion' => ['nullable', 'string', 'max:160'], 'institucion_formacion' => ['nullable', 'string', 'max:160'],
                'formacion_adicional' => ['nullable', 'string', 'max:3000'],
                'foto' => ['nullable', 'image', 'mimes:jpg,jpeg,png,webp', 'max:3072'],
            ],
            'contratos' => [
                'id_empleado' => ['required', 'integer', 'min:1'], 'tipo' => ['required', 'string', 'max:40'],
                'inicio' => $fecha, 'fin' => ['nullable', 'date_format:Y-m-d', 'after_or_equal:inicio'],
                'sueldo' => $importe, 'horas_semanales' => ['required', 'numeric', 'decimal:0,2', 'between:1,168'],
            ],
            'nomina' => ['periodo' => ['required', 'date_format:Y-m', 'regex:/^20\d{2}-/']],
            default => [
                'titulo' => ['required', 'string', 'max:160'], 'tipo' => ['required', Rule::in(array_keys($flujo['tipos']))],
                'detalle' => ['nullable', 'string', 'max:3000'],
                ...(! empty($flujo['empleado']) ? ['id_empleado' => ['required', 'integer', 'min:1']] : []),
                ...(isset($flujo['fecha']) ? ['inicio' => $fecha] : []),
                ...(isset($flujo['fin']) ? ['fin' => [$seccion === 'permisos' ? 'required' : 'nullable', 'date_format:Y-m-d', 'after_or_equal:inicio']] : []),
                ...(isset($flujo['importe']) ? ['importe' => $importe] : []),
                ...(isset($flujo['cantidad']) ? ['cantidad' => $seccion === 'saldos-vacaciones'
                    ? ['required', 'integer', 'between:1,100']
                    : ['required', 'numeric', 'decimal:0,2', 'between:0,100']] : []),
                ...($seccion === 'novedades' ? ['id_prestamo' => ['exclude_unless:tipo,cuota', 'required', 'integer', 'min:1']] : []),
            ],
        };
        if ($seccion === 'conceptos') {
            $reglas['importe'] = ['exclude_unless:tipo,ingreso-fijo,descuento-fijo', ...$importe];
            $reglas['cantidad'] = ['exclude_unless:tipo,ingreso-porcentual,descuento-porcentual', 'required', 'numeric', 'decimal:0,2', 'gt:0', 'max:100'];
        }
        if (in_array($seccion, ['conceptos', 'organizacion'], true)) {
            $reglas['activo'] = ['sometimes', 'boolean'];
        }
        $categorias = $seccion === 'empleados' ? array_merge(...array_values(config('rrhh.documentos_empleado'))) : [];
        foreach ($categorias as $categoria => $etiqueta) {
            $reglas['adjuntos_'.$categoria] = ['nullable', 'array', 'max:5'];
            $reglas['adjuntos_'.$categoria.'.*'] = ['file', 'mimes:pdf,jpg,jpeg,png', 'max:8192'];
        }
        $mensajes = $seccion === 'empleados' ? [
            'primer_nombre.required_without' => 'Ingresa el primer nombre del empleado.',
            'primer_nombre.required_with' => 'Ingresa el primer nombre para completar los nombres y apellidos.',
            'codigo.regex' => 'El código de empleado admite letras, números, guiones o guiones bajos.',
            'correo.email' => 'Ingresa un correo de trabajo válido.',
            'correo_personal.email' => 'Ingresa un correo personal válido.',
            'ingreso.date_format' => 'Selecciona una fecha de ingreso válida.',
            'salida.date_format' => 'Selecciona una fecha de salida válida.',
            'foto.image' => 'Selecciona una fotografía JPG, PNG o WebP de hasta 3 MB.',
            'foto.mimes' => 'Selecciona una fotografía JPG, PNG o WebP.',
            'foto.max' => 'La foto del empleado no puede superar 3 MB.',
        ] : [];
        $atributos = [];
        if ($seccion === 'empleados') {
            $atributos = [
                'codigo' => 'código de empleado', 'nombre' => 'nombre completo', 'primer_nombre' => 'primer nombre',
                'segundo_nombre' => 'segundo nombre', 'primer_apellido' => 'primer apellido', 'segundo_apellido' => 'segundo apellido',
                'tipo_identificacion' => 'tipo de identificación', 'identificacion' => 'identificación', 'correo' => 'correo de trabajo',
                'ingreso' => 'fecha de ingreso', 'salida' => 'fecha de salida', 'id_departamento' => 'departamento', 'id_cargo' => 'cargo',
                'id_ciudad' => 'ciudad', 'direccion' => 'dirección residencial', 'telefono' => 'teléfono personal', 'correo_personal' => 'correo personal',
                'nivel_estudios' => 'nivel de estudios', 'profesion' => 'profesión o especialidad', 'institucion_formacion' => 'institución de formación',
                'formacion_adicional' => 'estudios adicionales y capacitaciones', 'foto' => 'foto del empleado',
            ];
            foreach ($categorias as $categoria => $etiqueta) {
                $atributos['adjuntos_'.$categoria] = $etiqueta;
                $atributos['adjuntos_'.$categoria.'.*'] = $etiqueta;
            }
        }
        $datos = $request->validate($reglas, $mensajes, $atributos);
        $foto = $datos['foto'] ?? null;
        unset($datos['foto']);
        $adjuntos = [];
        foreach ($categorias as $categoria => $etiqueta) {
            $campo = 'adjuntos_'.$categoria;
            if (! empty($datos[$campo])) {
                $adjuntos[$categoria] = $datos[$campo];
            }
            unset($datos[$campo]);
        }
        if (array_sum(array_map('count', $adjuntos)) > 5) {
            throw ValidationException::withMessages(['adjuntos' => 'Selecciona hasta cinco documentos por registro.']);
        }
        if ($seccion === 'conceptos') {
            $datos += ['importe' => null, 'cantidad' => null];
        }
        if ($seccion === 'nomina') {
            $id = $this->nominas->abrir($datos['periodo']);

            return $this->resultado($request, 'Nómina preparada para revisión.', 'rrhh.nomina.show', [$id]);
        }
        $this->gestion->guardar($seccion, $request->route('registro') === null ? null : (int) $request->route('registro'), $datos, $adjuntos, $foto);

        return $this->resultado($request, 'Registro guardado.', 'rrhh.'.$seccion.'.index');
    }

    public function estado(Request $request): RedirectResponse|JsonResponse
    {
        $seccion = $request->route('seccion');
        $id = (int) $request->route('registro');
        if ($seccion === 'nomina') {
            $datos = $request->validate([
                'estado' => ['required', 'in:cerrar,pagar,devengar,contabilizar_pago,reabrir'],
                'motivo' => ['exclude_unless:estado,reabrir', 'required', 'string', 'max:160'],
                'banco' => 'nullable|integer',
                'fecha_pago' => 'nullable|date_format:Y-m-d',
                'gasto' => 'nullable|integer',
                'otros' => 'nullable|integer',
                'intereses' => 'nullable|integer',
                'sueldos' => 'nullable|integer',
                'referencia' => ['exclude_unless:estado,pagar', 'required', 'string', 'max:80'],
            ]);
            $this->nominas->cambiarEstado($id, $datos['estado'], $datos['referencia'] ?? null, $datos);

            return $this->resultado($request, 'Estado de nómina actualizado.', 'rrhh.nomina.show', [$id]);
        }
        $datos = $request->validate(['estado' => ['required', 'in:aprobado,rechazado']]);
        $this->gestion->resolver($seccion, $id, $datos['estado']);

        return $this->resultado($request, 'Registro resuelto.', 'rrhh.'.$seccion.'.index');
    }

    private function resultado(Request $request, string $mensaje, string $ruta, array $parametros = []): RedirectResponse|JsonResponse
    {
        return $request->expectsJson()
            ? response()->json(['message' => $mensaje])
            : to_route($ruta, $parametros)->with('status', $mensaje);
    }

    public function nomina(int $registro, AsientosNomina $diario): View
    {
        $nomina = $this->datos->registro($this->datos->tabla('rh_nominas'), $registro);
        $roles = $this->datos->tabla('rh_roles')->where('id_nomina', $registro)->orderBy('empleado')->orderBy('id')->paginate(30);

        $cuentas = $diario->cuentas();
        $devengo = $diario->buscar('rrhh.nomina', $registro);
        $pago = $diario->buscar('rrhh.pago', $registro);
        $neto = $this->datos->tabla('rh_roles')->where('id_nomina', $registro)->sum('neto');

        $reaperturas = $this->datos->tabla('rh_reaperturas')->leftJoin('co_asientos as j', fn ($join) => $join->on('j.id_empresa', '=', 'rh_reaperturas.id_empresa')
            ->on('j.id_origen', '=', 'rh_reaperturas.id')->where('j.origen', 'rrhh.reapertura'))
            ->where('rh_reaperturas.id_nomina', $registro)->orderByDesc('rh_reaperturas.id')
            ->get(['rh_reaperturas.id as revision', 'rh_reaperturas.motivo', 'rh_reaperturas.creado_por', 'rh_reaperturas.created_at', 'j.id', 'j.numero']);

        return view('rrhh::nomina', compact('nomina', 'roles', 'cuentas', 'devengo', 'pago', 'neto', 'reaperturas'));
    }

    public function rol(int $registro): View
    {
        $rol = $this->datos->registro($this->datos->tabla('rh_roles'), $registro);
        $nomina = $this->datos->registro($this->datos->tabla('rh_nominas'), (int) $rol->id_nomina);
        $lineas = json_decode($rol->lineas, true, 512, JSON_THROW_ON_ERROR);

        return view('rrhh::rol', compact('rol', 'nomina', 'lineas'));
    }

    public function exportar(int $registro): StreamedResponse
    {
        $nomina = $this->datos->registro($this->datos->tabla('rh_nominas'), $registro);
        abort_if($nomina->estado === 'borrador', 409);
        $consulta = $this->datos->tabla('rh_roles')->where('id_nomina', $registro);

        return response()->streamDownload(function () use ($consulta): void {
            $salida = fopen('php://output', 'w');
            fwrite($salida, "\xEF\xBB\xBF");
            fputcsv($salida, ['Empleado', 'Ingresos', 'Descuentos', 'Neto'], ';', '"', '');
            foreach ($consulta->lazyById() as $rol) {
                $nombre = preg_match('/^\s*[=+\-@]|^[\t\r\n]/u', $rol->empleado) ? "'".$rol->empleado : $rol->empleado;
                fputcsv($salida, [$nombre, DatosRrhh::importe($rol->ingresos), DatosRrhh::importe($rol->descuentos), DatosRrhh::importe($rol->neto)], ';', '"', '');
            }
            fclose($salida);
        }, 'nomina-'.substr($nomina->periodo, 0, 7).'.csv', ['Content-Type' => 'text/csv; charset=UTF-8']);
    }

    private function campos(string $seccion, ?stdClass $registro = null): array
    {
        $empleado = fn (): array => ['Empleado', 'select', true, $this->datos->tabla('rh_empleados')->orderBy('nombre')->pluck('nombre', 'id')];
        $organizacion = fn (string $tipo, ?int $asignado) => $this->datos->procedimientos('organizacion')->where('tipo', $tipo)
            ->where(fn (Builder $query) => $query->where('activo', true)->when($asignado !== null, fn (Builder $opciones) => $opciones->orWhere('id', $asignado)))
            ->orderBy('titulo')->pluck('titulo', 'id');
        $flujo = config('rrhh.procesos.'.$seccion, []);

        return match ($seccion) {
            'empleados' => [
                'tipo_identificacion' => ['Tipo de identificación', 'select', false,
                    collect(TipoIdentificacion::cases())->mapWithKeys(fn (TipoIdentificacion $tipo): array => [$tipo->value => $tipo->etiqueta()])],
                'identificacion' => ['Identificación', 'text', false],
                'primer_nombre' => ['Primer nombre', 'text', false], 'segundo_nombre' => ['Segundo nombre', 'text', false],
                'primer_apellido' => ['Primer apellido', 'text', false], 'segundo_apellido' => ['Segundo apellido', 'text', false],
                'codigo' => ['Código de empleado', 'text', false], 'correo' => ['Correo de trabajo', 'email', false],
                'nombre' => ['Nombre completo', 'text', false],
                'ingreso' => ['Fecha de ingreso', 'date', false], 'salida' => ['Fecha de salida', 'date', false],
                'id_departamento' => ['Departamento', 'select', false, $organizacion('departamento', $registro?->id_departamento)],
                'id_cargo' => ['Cargo', 'select', false, $organizacion('cargo', $registro?->id_cargo)],
                'id_ciudad' => ['Ubicación', 'ubicacion', false], 'direccion' => ['Dirección residencial', 'text', false],
                'telefono' => ['Teléfono personal', 'tel', false], 'correo_personal' => ['Correo personal', 'email', false],
                'nivel_estudios' => ['Nivel de estudios', 'select', false, config('rrhh.niveles_estudio')],
                'profesion' => ['Profesión o especialidad', 'text', false], 'institucion_formacion' => ['Institución de formación', 'text', false],
                'formacion_adicional' => ['Estudios adicionales y capacitaciones', 'textarea', false],
            ],
            'contratos' => [
                'id_empleado' => $empleado(), 'tipo' => ['Modalidad contractual', 'text', true],
                'inicio' => ['Inicio del contrato', 'date', true], 'fin' => ['Fin del contrato', 'date', false],
                'sueldo' => ['Sueldo bruto mensual (USD)', 'number', true], 'horas_semanales' => ['Horas semanales', 'number', true],
            ],
            'nomina' => ['periodo' => ['Mes de nómina', 'month', true]],
            default => [
                'titulo' => ['Descripción breve', 'text', true], 'tipo' => ['Tipo', 'select', true, $flujo['tipos']],
                ...(! empty($flujo['empleado']) ? ['id_empleado' => $empleado()] : []),
                ...(isset($flujo['fecha']) ? ['inicio' => [$flujo['fecha'], 'date', true]] : []),
                ...(isset($flujo['fin']) ? ['fin' => [$flujo['fin'], 'date', $seccion === 'permisos']] : []),
                ...(isset($flujo['cantidad']) ? ['cantidad' => [$flujo['cantidad'], 'number', $seccion !== 'conceptos']] : []),
                ...(isset($flujo['importe']) ? ['importe' => ['Importe (USD)', 'number', $seccion !== 'conceptos']] : []),
                ...($seccion === 'novedades' ? ['id_prestamo' => ['Préstamo o anticipo (solo para cuotas)', 'select', false,
                    $this->datos->procedimientos('prestamos')->where('estado', 'aprobado')->orderBy('titulo')->pluck('titulo', 'id')]] : []),
                'detalle' => ['Notas', 'textarea', false],
            ],
        };
    }

    private function indicadores(): array
    {
        $indicadores = [
            'empleados' => ['Empleados activos', fn (): int => $this->datos->tabla('rh_empleados')->where('ingreso', '<=', today()->toDateString())
                ->where(fn (Builder $q) => $q->whereNull('salida')->orWhere('salida', '>=', today()->toDateString()))->count()],
            'contratos' => ['Contratos que vencen en 30 días', fn (): int => $this->datos->tabla('rh_contratos')->whereBetween('fin', [today()->toDateString(), today()->addDays(30)->toDateString()])->count()],
            'permisos' => ['Permisos por aprobar', fn (): int => $this->datos->procedimientos('permisos')->where('estado', 'pendiente')->count()],
            'asistencia' => ['Registros de asistencia del mes', fn (): int => $this->datos->procedimientos('asistencia')->whereBetween('inicio', [today()->startOfMonth()->toDateString(), today()->endOfMonth()->toDateString()])->count()],
            'reclutamiento' => ['Vacantes abiertas', fn (): int => $this->datos->procedimientos('reclutamiento')->where('tipo', 'vacante')->where('estado', 'pendiente')->count()],
            'nomina' => ['Nóminas por cerrar', fn (): int => $this->datos->tabla('rh_nominas')->where('estado', 'borrador')->count()],
        ];

        return collect($indicadores)->filter(fn (array $indicador, string $seccion): bool => Gate::allows('permiso', ['rrhh.'.$seccion.'.index', 'leer']))
            ->map(fn (array $indicador): array => [$indicador[0], $indicador[1]()])->all();
    }
}
