<?php

namespace App\Services;

use Aitrol\Contabilidad\Infrastructure\Queries\ReportesContables;
use Carbon\CarbonImmutable;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;

final readonly class VickyAcciones
{
    public function __construct(private EmpresaActiva $empresa, private ReportesContables $contabilidad) {}

    public function responder(string $pregunta): ?array
    {
        $texto = Str::lower(Str::ascii($pregunta));
        if (preg_match('/\basientos?(?: contables?)? (?:no cuadrad[oa]s?|descuadrad[oa]s?|sin cuadrar|que no cuadran)\b/', $texto)
            || preg_match('/\b(?:verifica|revisa|comprueba)\b.{0,45}\basientos?\b.{0,22}\bcuadran\b/', $texto)) {
            return $this->descuadres();
        }
        if (preg_match('/\A[¿?\s]*(?:(?:dame|muestra|muestrame|consulta|quiero ver|abre) (?:un |el )?)?estado de resultados?(?: (?:del ano(?: \d{4}| pasado| anterior)?|de \d{4}|de este ano))?[?.!\s]*\z/', $texto)) {
            return $this->resultados($texto);
        }
        if (preg_match('/\A[¿?\s]*(?:cuantos usuarios (?:tengo|hay)(?: actualmente)?)[?.!\s]*\z/', $texto)) {
            Gate::authorize('administrar-configuracion');
            $cantidad = DB::table('users')->where('id_empresa', $this->empresa->id())->count();

            return ['respuesta' => "Usuarios de la empresa activa: {$cantidad}."];
        }
        if (preg_match('/\A[¿?\s]*(?:cuantas personas (?:tengo|hay)(?: actualmente)?)[?.!\s]*\z/', $texto)) {
            Gate::authorize('administrar-personas');
            $empresa = $this->empresa->id();
            $vinculos = DB::table('erp_clientes')->where('id_empresa', $empresa)->whereNull('deleted_at')->select('id_persona')
                ->union(DB::table('erp_proveedores')->where('id_empresa', $empresa)->whereNull('deleted_at')->select('id_persona'))
                ->union(DB::table('amb_pacientes')->where('id_empresa', $empresa)->select('id_persona'))
                ->union(DB::table('hosp_estancias')->where('id_empresa', $empresa)->select('id_persona'))
                ->union(DB::table('users')->where('id_empresa', $empresa)->whereNotNull('id_persona')->select('id_persona'));
            $cantidad = DB::query()->fromSub($vinculos, 'personas_empresa')->count();

            return ['respuesta' => "Personas vinculadas a la empresa activa: {$cantidad}."];
        }
        if (preg_match('/\A[¿?\s]*(?:(?:redacta|prepara|escribe|envia|enviar|redactar|preparar|mandar|manda) (?:un )?)correo(?: electronico)?[?.!\s]*\z/', $texto)) {
            abort_unless(config('services.vicky.correo'), 403, 'El envío de correo desde Vicky está deshabilitado.');
            Gate::authorize('administrar-configuracion');

            return ['respuesta' => 'Escribe el destinatario, el asunto y el mensaje. Revisa el contenido antes de confirmar el envío.', 'componer_correo' => true];
        }
        if (! preg_match('/\A(?:quiero )?(?:(?:busca|buscar|localiza|localizar|edita|editar|actualiza|actualizar)(?: a)?(?: (?:la direcci[oó]n|el domicilio|el correo|el tel[eé]fono) de)?|cambia (?:la direcci[oó]n|el domicilio) de) (?:el |la |al |del |un |una )?(paciente|persona|usuario|proveedor|cliente)(?:\s+(.+))?\z/iu', trim($pregunta, " \t\r\n?.!"), $partes)) {
            return null;
        }
        $tipo = Str::lower($partes[1]);
        if ($tipo === 'persona') {
            Gate::authorize('administrar-personas');
        }
        $consulta = trim($partes[2] ?? '');
        $editar = preg_match('/\b(?:edita|editar|actualiza|actualizar|cambia)\b/', $texto) === 1;
        if ($consulta === '') {
            return ['respuesta' => 'Indica el nombre o la identificación en la misma pregunta. Por ejemplo, «Editar proveedor seguido de su identificación».'];
        }

        $destinos = collect($tipo === 'persona' ? ['cliente', 'proveedor', 'usuario', 'paciente'] : [$tipo])
            ->flatMap(fn (string $entidad): array => $this->buscar($entidad, $consulta, $editar, $tipo === 'persona'))
            ->take(5)->values()->all();
        if ($destinos === []) {
            return ['respuesta' => 'No encontré una ficha accesible con esos datos en la empresa activa. Prueba con la identificación exacta.'];
        }

        return ['respuesta' => $editar
            ? 'Elige la ficha, ingresa los datos nuevos en el formulario y confirma con Guardar.'
            : 'Elige la ficha que quieres consultar.',
            'sugerencias' => $destinos];
    }

    public function capacidades(): string
    {
        $opciones = ['Orientarte sobre módulos de Aitrol y abrir las pantallas que tienes autorizadas.'];
        $reportes = [];
        foreach (['ventas' => 'ventas', 'compras' => 'compras', 'banco' => 'bancos', 'cobrar' => 'cuentas por cobrar', 'pagar' => 'cuentas por pagar'] as $tipo => $nombre) {
            if (Gate::allows('permiso', [VickyReportes::PERMISOS[$tipo], 'leer'])) {
                $reportes[] = $nombre;
            }
        }
        if ($reportes !== []) {
            $opciones[] = 'Consultar informes de '.implode(', ', $reportes).'.';
        }
        if (Gate::allows('permiso', [VickyReportes::PERMISOS['pagar'], 'leer'])) {
            $opciones[] = 'Consultar tu deuda pendiente con proveedores. Prueba «¿Cuánto debo en total?» o «¿Cuánto le debo a Proveedor Ejemplo?». También puedes pedir «Quiero registrar un pago a un proveedor» para abrir el flujo.';
        }
        if (Gate::allows('permiso', ['contabilidad.asientos.index', 'leer'])) {
            $opciones[] = 'Verificar asientos descuadrados y mostrar la diferencia entre Debe y Haber.';
        }
        if (Gate::allows('permiso', ['contabilidad.reportes.estado-resultados', 'leer'])) {
            $opciones[] = 'Consultar el estado de resultados del año.';
        }
        if (Gate::allows('permiso', ['clientes.lista', 'leer']) || Gate::allows('permiso', ['proveedores.lista', 'leer'])) {
            $opciones[] = 'Buscar clientes o proveedores y abrir sus fichas según tus permisos.';
        }
        if (config('services.vicky.pacientes') && Gate::allows('permiso', ['pacientes.reportes', 'leer'])) {
            $opciones[] = 'Contar los pacientes de la empresa activa.';
        }
        if (Gate::allows('permiso', ['ambulatorio.ficha', 'escribir'])) {
            $opciones[] = 'Abrir la ficha del paciente para actualizar contacto y domicilio cuando te corresponde la atención.';
        }
        if (Gate::allows('administrar-configuracion')) {
            $opciones[] = 'Buscar usuarios de la empresa y abrir su ficha.';
            if (config('services.vicky.correo')) {
                $opciones[] = 'Preparar y enviar un correo una vez que confirmes el destinatario y el mensaje.';
            }
        }

        return "Puedo ayudarte con estas opciones:\n\n- ".implode("\n- ", $opciones);
    }

    private function descuadres(): array
    {
        Gate::authorize('permiso', ['contabilidad.asientos.index', 'leer']);
        $filas = DB::table('co_asientos as asiento')
            ->join('co_lineas as linea', function ($union): void {
                $union->on('linea.id_asiento', '=', 'asiento.id')->on('linea.id_empresa', '=', 'asiento.id_empresa');
            })
            ->where('asiento.id_empresa', $this->empresa->id())
            ->select('asiento.id', 'asiento.numero', 'asiento.fecha')
            ->selectRaw('SUM(linea.debe) AS debe, SUM(linea.haber) AS haber')
            ->groupBy('asiento.id', 'asiento.numero', 'asiento.fecha')
            ->havingRaw('SUM(linea.debe) <> SUM(linea.haber)')
            ->orderByDesc('asiento.fecha')->orderByDesc('asiento.numero')->limit(51)->get();
        if ($filas->isEmpty()) {
            return ['respuesta' => 'No encontré asientos con diferencia entre Debe y Haber en la empresa activa.'];
        }
        $asientos = $filas->take(50);
        $formato = static fn (int $centavos): string => number_format($centavos / 100, 2, '.', '');

        return [
            'respuesta' => ($filas->count() > 50 ? "Muestro los 50 asientos descuadrados más recientes.\n\n" : "Encontré {$filas->count()} asientos descuadrados.\n\n")
                ."1. Abre el asiento y compara sus partidas con el documento de origen.\n2. Revisa importes faltantes, duplicados y partidas en el lado equivocado.\n3. Si corresponde corregirlo, usa la operación autorizada de Contabilidad y verifica que Debe y Haber coincidan.",
            'reporte' => [
                'titulo' => 'Asientos descuadrados',
                'columnas' => ['Asiento', 'Fecha', 'Debe USD', 'Haber USD', 'Debe menos Haber USD'],
                'filas' => $asientos->map(fn (object $asiento): array => [
                    (string) $asiento->numero, (string) $asiento->fecha, $formato((int) $asiento->debe), $formato((int) $asiento->haber),
                    $formato((int) $asiento->debe - (int) $asiento->haber),
                ])->all(),
                'origen' => 'base_datos_autorizada',
            ],
            'sugerencias' => $asientos->take(5)->map(fn (object $asiento): array => $this->destino(
                'Ver asiento '.$asiento->numero,
                'contabilidad.asientos.index',
                modalidad: route('contabilidad.asientos.show', ['registro' => $asiento->id]),
            ))->all(),
        ];
    }

    private function resultados(string $texto): array
    {
        $ruta = 'contabilidad.reportes.estado-resultados';
        Gate::authorize('permiso', [$ruta, 'leer']);
        $hoy = CarbonImmutable::now('America/Guayaquil');
        $anio = preg_match('/\b(\d{4})\b/', $texto, $partes) ? (int) $partes[1]
            : $hoy->year - (int) preg_match('/\b(?:pasado|anterior)\b/', $texto);
        abort_unless($anio >= 1900 && $anio <= 2100, 422, 'Indica un año entre 1900 y 2100.');
        $filtros = ['desde' => "{$anio}-01-01", 'hasta' => $anio === $hoy->year ? $hoy->toDateString() : "{$anio}-12-31"];
        $totales = $this->contabilidad->consulta('estado-resultados', $filtros)['totales'];

        return [
            'respuesta' => "Estado de resultados del {$filtros['desde']} al {$filtros['hasta']} en USD.",
            'reporte' => [
                'titulo' => 'Estado de resultados',
                'columnas' => ['Concepto', 'USD'],
                'filas' => collect(['ingresos' => 'Ingresos', 'gastos' => 'Gastos', 'resultado' => 'Resultado'])
                    ->map(fn (string $titulo, string $clave): array => [$titulo, number_format((int) $totales[$clave] / 100, 2, '.', '')])->values()->all(),
                'origen' => 'base_datos_autorizada',
            ],
            'destino' => $this->destino('Ver estado de resultados completo', $ruta, $filtros),
        ];
    }

    private function buscar(string $tipo, string $texto, bool $editar, bool $opcional): array
    {
        $modulo = $tipo === 'proveedor' ? 'proveedores' : $tipo.'s';
        $autorizado = match ($tipo) {
            'usuario' => Gate::allows('administrar-configuracion'),
            'paciente' => Gate::allows('permiso', ['ambulatorio.index', 'leer'])
                && Gate::allows('permiso', ['ambulatorio.ficha', 'leer'])
                && (! $editar || Gate::allows('permiso', ['ambulatorio.ficha', 'escribir'])),
            default => Gate::allows('permiso', [$modulo.'.lista', 'leer'])
                && (! $editar || Gate::allows('permiso', [$modulo.'.lista', 'actualizar'])),
        };
        if (! $autorizado) {
            abort_unless($opcional, 403, 'Tu usuario no tiene permiso para esa ficha.');

            return [];
        }

        $empresa = $this->empresa->id();
        $tabla = match ($tipo) {
            'usuario' => 'users',
            'paciente' => 'amb_pacientes',
            default => 'erp_'.$modulo,
        };
        $nombre = $tipo === 'usuario' ? 'ficha.name'
            : "TRIM(CONCAT(persona.nombre, ' ', COALESCE(persona.apellido, '')))";
        $consulta = DB::table($tabla.' as ficha')
            ->leftJoin('personas as persona', 'persona.id', '=', 'ficha.id_persona')
            ->where('ficha.id_empresa', $empresa)->select('ficha.id')->selectRaw($nombre.' as etiqueta');
        if (in_array($tipo, ['cliente', 'proveedor'], true)) {
            $consulta->whereNull('ficha.deleted_at');
        }
        $patron = '%'.strtr(Str::lower($texto), ['!' => '!!', '%' => '!%', '_' => '!_']).'%';
        $consulta->where(function (Builder $query) use ($patron, $texto, $nombre, $tipo): void {
            $query->where('persona.identificacion', $texto)->orWhereRaw("LOWER({$nombre}) LIKE ? ESCAPE '!'", [$patron]);
            if ($tipo === 'usuario') {
                $query->orWhere('ficha.email', $texto);
            }
        });
        if ($tipo === 'paciente') {
            $turnos = DB::table('amb_turnos')->where('id_empresa', $empresa)->whereColumn('id_paciente', 'ficha.id')->orderByDesc('inicio')->orderByDesc('id');
            if (! auth()->user()->is_admin) {
                $turnos->where('id_profesional', auth()->id());
            }
            $consulta->addSelect(['turno' => $turnos->select('id')->limit(1)]);
        }

        return $consulta->orderBy('etiqueta')->orderBy('ficha.id')->limit(5)->get()
            ->filter(fn (object $fila): bool => $tipo !== 'paciente' || $fila->turno !== null)
            ->map(function (object $fila) use ($tipo, $modulo, $editar): array {
                $titulo = ucfirst($tipo).' · '.$fila->etiqueta;
                if ($tipo === 'paciente') {
                    return $this->destino($titulo, 'ambulatorio.ficha', ['turno' => $fila->turno] + ($editar ? ['contacto' => 1] : []), directo: true);
                }
                $base = $tipo === 'usuario' ? 'configuracion.usuarios' : $modulo;

                return $this->destino($titulo, $base.'.index', modalidad: route($base.($editar ? '.edit' : '.show'), [$tipo => $fila->id]));
            })->values()->all();
    }

    private function destino(string $titulo, string $ruta, array $parametros = [], ?string $modalidad = null, bool $directo = false): array
    {
        return ['titulo' => $titulo, 'ruta' => $ruta, 'url' => route($ruta, $parametros), 'modal' => $modalidad, 'directo' => $directo];
    }
}
