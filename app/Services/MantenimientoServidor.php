<?php

namespace App\Services;

use App\Models\User;
use Dotenv\Dotenv;
use Dotenv\Exception\InvalidFileException;
use Illuminate\Contracts\Process\ProcessResult;
use Illuminate\Database\Connection;
use Illuminate\Database\Query\Builder;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Process\Exceptions\ProcessTimedOutException;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Process;
use LogicException;
use RuntimeException;
use Symfony\Component\Console\Output\OutputInterface;
use Throwable;

final class MantenimientoServidor
{
    public const SERVICIO_RUST = 'aitrol-rust.service';

    public const POSTGRESQL_REQUERIDO = 'Esta acción requiere la conexión PostgreSQL de Aitrol. Revisa DB_CONNECTION o AITROL_CONFIG_NATIVA.';

    private const RECEPTOR_REINICIO = 'aitrol-rust-reiniciar.path';

    public const ACCIONES = [
        'git' => ['Desplegar desde Git', 'Actualiza desde la rama configurada, limpia las cachés de Laravel y aplica las migraciones pendientes en PostgreSQL.', 'bi-git'],
        'migrar' => ['Aplicar migraciones', 'Ejecuta las migraciones pendientes en PostgreSQL.', 'bi-database-up'],
        'estadisticas' => ['Actualizar estadísticas de PostgreSQL', 'Actualiza las estadísticas de las tablas de Aitrol para optimizar las consultas.', 'bi-lightning-charge'],
        'cache' => ['Vaciar caché de aplicación', 'Elimina los valores de la caché predeterminada.', 'bi-eraser'],
        'config' => ['Limpiar configuración', 'Elimina la configuración compilada.', 'bi-sliders'],
        'rutas' => ['Limpiar rutas', 'Elimina las rutas compiladas.', 'bi-signpost-split'],
        'vistas' => ['Limpiar vistas', 'Elimina las vistas Blade compiladas.', 'bi-layout-text-window'],
        'limpiar' => ['Limpiar cachés de Laravel', 'Limpia configuración, rutas, eventos y vistas.', 'bi-arrow-repeat'],
        'optimizar' => ['Optimizar Laravel', 'Compila configuración, rutas, eventos y vistas.', 'bi-lightning-charge'],
    ];

    public function __construct(
        private readonly string $directorioReinicio = '/var/lib/aitrol-mantenimiento',
        private readonly string $directorioSystemd = '/run/systemd/system',
        private readonly string $archivoEstado = '/run/aitrol-rust-estado/estado.ini',
        private readonly ?string $archivoTrabajador = null,
    ) {}

    private function informeRust(): EstadoServicioRust
    {
        return new EstadoServicioRust($this->archivoTrabajador ?? storage_path('framework/aitrol-rust.json'));
    }

    private function estadoTrabajador(): ?array
    {
        if (! $this->disponible('reiniciar')) {
            return null;
        }
        $informe = $this->informeRust()->leer();

        return $informe && $this->colaDisponible() ? $informe : null;
    }

    /** @return array{estado: string, color: string, disponible: bool, pendiente: bool, nota: string} */
    public function servicioRust(): array
    {
        $informe = $this->estadoTrabajador();
        $canal = $informe['canal'] ?? null;
        $porCola = in_array($canal, ['listo', 'pendiente'], true);
        if ($porCola) {
            $unidad = ['ActiveState' => $informe['estado']];
            $problema = null;
            $indirecto = false;
        } else {
            [$unidad, $receptor, $indirecto] = $this->estadoReinicio();
            $problema = $this->problemaReinicio($unidad, $receptor);
            if ($problema && $informe) {
                $unidad ??= ['ActiveState' => $informe['estado']];
                $problema = match ($canal) {
                    'permisos' => 'El trabajador no puede escribir en /var/lib/aitrol-mantenimiento. Actualiza los permisos con bootstrap/instalar-mantenimiento-vps.sh.',
                    'receptor' => 'El servidor necesita activar aitrol-rust-reiniciar.path. Revisa bootstrap/instalar-mantenimiento-vps.sh.',
                    default => 'Comprueba que aitrol-rust.service esté instalado y que systemd informe su estado.',
                };
            }
        }
        $disponible = $problema === null;
        $pendiente = $canal === 'pendiente' || @file_exists($this->archivoReinicio());
        [$estado, $color] = match (true) {
            ($unidad['LoadState'] ?? null) === 'not-found' => ['Servicio sin instalar', 'warning'],
            ($unidad['ActiveState'] ?? null) === 'active' => ['Activo', 'success'],
            ($unidad['ActiveState'] ?? null) === 'reloading' => ['Recargando', 'primary'],
            ($unidad['ActiveState'] ?? null) === 'failed' => ['Fallido', 'danger'],
            ($unidad['ActiveState'] ?? null) === 'activating' => ['Iniciando', 'primary'],
            ($unidad['ActiveState'] ?? null) === 'deactivating' => ['Deteniéndose', 'primary'],
            ($unidad['ActiveState'] ?? null) === 'inactive' => ['Detenido', 'warning'],
            default => ['Estado no disponible', 'secondary'],
        };
        $nota = match (true) {
            $pendiente => 'Hay un reinicio en curso o pendiente.',
            ! $disponible => $problema,
            $porCola => 'El servicio de mantenimiento verificará el reinicio.',
            $indirecto => 'Estado publicado por el servidor cada 10 segundos.',
            default => '',
        };

        return compact('estado', 'color', 'disponible', 'pendiente', 'nota');
    }

    public function solicitarReinicio(User $usuario): bool
    {
        $canal = $this->estadoTrabajador()['canal'] ?? null;
        abort_if($canal === 'pendiente' || @file_exists($this->archivoReinicio()), 409, 'Ya hay una solicitud de reinicio pendiente.');
        if ($canal === 'listo') {
            $this->encolar('reiniciar', $usuario);

            return true;
        }
        abort_if($this->estado()['ocupado'], 409, 'Ya hay una acción de mantenimiento en curso.');
        [$unidad, $receptor] = $this->estadoReinicio();
        $problema = $this->problemaReinicio($unidad, $receptor);
        abort_if($problema !== null, 503, $problema);
        $this->crearSolicitud($usuario);

        return false;
    }

    private function crearSolicitud(User $usuario): void
    {
        $ruta = $this->archivoReinicio();
        $solicitud = @fopen($ruta, 'xb');
        if ($solicitud === false) {
            clearstatcache(true, $ruta);
            abort_if(file_exists($ruta) || is_link($ruta), 409, 'Ya hay una solicitud de reinicio pendiente.');
            abort(503, 'El servidor no pudo registrar la solicitud de reinicio de Rust.');
        }
        fclose($solicitud);

        rescue(fn () => logger()->info('Solicitud de reinicio de Aitrol Rust.', ['id_usuario' => $usuario->id]), report: false);
    }

    private function archivoReinicio(): string
    {
        return $this->directorioReinicio.'/reiniciar';
    }

    /** @return array{0: ?array, 1: ?array, 2: bool} */
    private function estadoReinicio(): array
    {
        $unidad = $this->estadoUnidad(self::SERVICIO_RUST);
        $receptor = $this->estadoUnidad(self::RECEPTOR_REINICIO);
        if ($unidad !== null && $receptor !== null) {
            return [$unidad, $receptor, false];
        }

        clearstatcache(true, $this->archivoEstado);
        $fecha = @filemtime($this->archivoEstado);
        $ahora = time();
        if ($fecha === false || $fecha > $ahora || $ahora - $fecha > 30
            || ! is_file($this->archivoEstado) || is_link($this->archivoEstado)) {
            return [$unidad, $receptor, false];
        }

        $contenido = @file_get_contents($this->archivoEstado, false, null, 0, 1025);
        $estado = $contenido !== false && strlen($contenido) <= 1024
            ? @parse_ini_string($contenido, true, INI_SCANNER_RAW) : false;
        if (! isset($estado['servicio']['LoadState'], $estado['servicio']['ActiveState'],
            $estado['receptor']['LoadState'], $estado['receptor']['ActiveState'])) {
            return [$unidad, $receptor, false];
        }

        return [$unidad ?? $estado['servicio'], $receptor ?? $estado['receptor'], true];
    }

    private function problemaReinicio(?array $unidad, ?array $receptor): ?string
    {
        if ($unidad === null || $receptor === null) {
            return 'Sin estado reciente de Rust. Revisa aitrol-mantenimiento.timer y aitrol-rust-estado.timer en el servidor. Si faltan, utiliza bootstrap/instalar-mantenimiento-vps.sh.';
        }
        if (($unidad['LoadState'] ?? '') !== 'loaded') {
            return 'systemd no tiene cargado aitrol-rust.service.';
        }
        if (($receptor['LoadState'] ?? '') !== 'loaded') {
            return 'Falta cargar aitrol-rust-reiniciar.path en systemd.';
        }
        if (($receptor['ActiveState'] ?? '') !== 'active') {
            return 'aitrol-rust-reiniciar.path está instalado, pero no está activo.';
        }
        if (! @is_dir($this->directorioReinicio) || ! @is_writable($this->directorioReinicio)) {
            return 'La cuenta de PHP necesita acceso de escritura a la carpeta de solicitudes de reinicio.';
        }

        return null;
    }

    /** @return array<string, string>|null */
    private function estadoUnidad(string $unidad, bool $identificar = false): ?array
    {
        if (! @is_dir($this->directorioSystemd) || ! function_exists('proc_open')) {
            return null;
        }

        try {
            $propiedad = '--property=LoadState,ActiveState'.($identificar ? ',InvocationID' : '');
            $resultado = Process::timeout(3)->run(['/usr/bin/systemctl', '--no-pager', 'show', $propiedad, $unidad]);
            $estado = [];
            foreach (explode("\n", trim($resultado->output())) as $linea) {
                if (str_contains($linea, '=')) {
                    [$campo, $valor] = explode('=', $linea, 2);
                    $estado[$campo] = $valor;
                }
            }

            return isset($estado['LoadState'], $estado['ActiveState']) ? $estado : null;
        } catch (RuntimeException) {
            return null;
        }
    }

    public function disponible(string $accion): bool
    {
        return (bool) config('mantenimiento.habilitado') && ($accion !== 'git' || config('mantenimiento.git'));
    }

    public function usaPostgresql(): bool
    {
        return DB::connection()->getDriverName() === 'pgsql';
    }

    public function estado(): array
    {
        if (! $this->colaDisponible()) {
            return ['ocupado' => false, 'estados' => [], 'colaDisponible' => false];
        }
        $this->expirar();
        $tabla = $this->tabla();
        $ultimas = $this->tabla()->selectRaw('max(id)')->groupBy('accion');

        return [
            'colaDisponible' => true,
            'ocupado' => (clone $tabla)->where('bloqueo', 1)->exists(),
            'estados' => $tabla->whereIn('id', $ultimas)->get([
                'accion', 'estado', 'detalle', 'iniciado_at', 'finalizado_at',
            ])->keyBy('accion')->all(),
        ];
    }

    public function registrar(string $accion, User $usuario): int
    {
        abort_unless(isset(self::ACCIONES[$accion]), 404);
        abort_unless($this->disponible($accion), 403, 'Esta acción está deshabilitada en el servidor.');
        abort_if(in_array($accion, ['migrar', 'git', 'estadisticas'], true) && ! $this->usaPostgresql(), 503, self::POSTGRESQL_REQUERIDO);
        abort_unless($this->colaDisponible(), 503, 'Aplica la migración inicial de la cola antes de usar Mantenimiento web.');

        return $this->encolar($accion, $usuario);
    }

    private function encolar(string $accion, User $usuario): int
    {
        $this->expirar();

        try {
            return (int) $this->tabla()->insertGetId([
                'accion' => $accion, 'id_usuario' => $usuario->id, 'estado' => 'pendiente', 'bloqueo' => 1,
                'detalle' => 'En espera del servicio de mantenimiento del servidor.', 'created_at' => now(), 'updated_at' => now(),
            ]);
        } catch (UniqueConstraintViolationException) {
            abort(409, 'Ya hay una acción de mantenimiento en curso.');
        }
    }

    /** @return array{id: int, detalle: string}|null */
    public function procesarPendiente(): ?array
    {
        $this->configurarPerfilPostgresql();
        try {
            $this->expirar();
            $id = $this->tabla()->where('bloqueo', 1)->where('estado', 'pendiente')->value('id');
            if ($id === null || ($detalle = $this->ejecutar((int) $id)) === null) {
                return null;
            }

            return ['id' => (int) $id, 'detalle' => $detalle];
        } finally {
            rescue(fn () => $this->publicarEstadoRust());
        }
    }

    private function publicarEstadoRust(): void
    {
        if (! $this->disponible('reiniciar') || ! @is_dir($this->directorioSystemd)) {
            return;
        }
        clearstatcache();
        $unidad = $this->estadoUnidad(self::SERVICIO_RUST, true);
        $receptor = $this->estadoUnidad(self::RECEPTOR_REINICIO);
        $canal = match (true) {
            ! $this->unidadVerificable($unidad) => 'unidad',
            ($receptor['LoadState'] ?? '') !== 'loaded' || ($receptor['ActiveState'] ?? '') !== 'active' => 'receptor',
            $this->problemaReinicio($unidad, $receptor) !== null => 'permisos',
            @file_exists($this->archivoReinicio()) || @is_link($this->archivoReinicio()) => 'pendiente',
            default => 'listo',
        };
        $this->informeRust()->publicar($unidad['ActiveState'] ?? 'unknown', $canal);
    }

    private function unidadVerificable(?array $unidad): bool
    {
        return ($unidad['LoadState'] ?? '') === 'loaded'
            && (in_array($unidad['ActiveState'] ?? '', ['inactive', 'failed'], true)
                || (($unidad['ActiveState'] ?? '') === 'active' && preg_match('/^[0-9a-f]{32}$/Di', $unidad['InvocationID'] ?? '')));
    }

    private function reiniciarDesdeCola(User $usuario, int $id): ?string
    {
        $anterior = $this->estadoUnidad(self::SERVICIO_RUST, true);
        $problema = $this->problemaReinicio($anterior, $this->estadoUnidad(self::RECEPTOR_REINICIO));
        if ($problema !== null || ! $this->unidadVerificable($anterior)) {
            return $problema ?? 'Espera a que systemd informe un estado estable y el identificador del servicio.';
        }
        $this->paso($id, 'Reinicio solicitado. Verificando que Aitrol Rust vuelva a estar activo.');
        $this->crearSolicitud($usuario);
        $limite = hrtime(true) + 90_000_000_000;
        do {
            usleep(500000);
            clearstatcache();
            $actual = $this->estadoUnidad(self::SERVICIO_RUST, true);
            if (! @file_exists($this->archivoReinicio()) && $this->unidadVerificable($actual)
                && $actual['ActiveState'] === 'active' && $actual['InvocationID'] !== ($anterior['InvocationID'] ?? null)) {
                return null;
            }
        } while (hrtime(true) < $limite);

        return 'No se pudo confirmar el reinicio. Revisa aitrol-rust.service y aitrol-rust-reiniciar.service antes de reintentar.';
    }

    public function migrarPostgresql(OutputInterface $salida, ?string $destino = null): int
    {
        $conexion = $this->conexionPostgresql($destino);
        $opciones = ['--database' => $conexion->getName(), '--force' => true, '--no-interaction' => true];

        return $conexion->transaction(function () use ($conexion, $opciones, $salida): int {
            if (! $conexion->scalar('SELECT pg_try_advisory_xact_lock(617241103192)')) {
                throw new RuntimeException('AITROL_MIGRACION_EN_CURSO');
            }
            $conexion->statement("SET LOCAL lock_timeout = '15s'");
            $conexion->statement("SET LOCAL statement_timeout = '360s'");
            if (! $conexion->scalar("SELECT to_regclass('aitrol_datos.sis_mapa_nombres') IS NOT NULL")) {
                $this->aplicarMigraciones($opciones, $salida);

                return 0;
            }
            $migrador = app('migrator');
            $archivos = $migrador->getMigrationFiles([...$migrador->paths(), database_path('migrations')]);
            $aplicadas = $conexion->table('public.migrations')->pluck('migration')->all();
            if (array_diff(array_keys($archivos), $aplicadas) === []) {
                $salida->writeln('No hay migraciones pendientes.');

                return 0;
            }
            $restaurar = file_get_contents(base_path('rust/restaurar-nombres-postgresql.sql'));
            $reenmascarar = file_get_contents(base_path('rust/nombres-fisicos-postgresql.sql'));
            if ($restaurar === false || $reenmascarar === false) {
                throw new RuntimeException('AITROL_MIGRACION_ARCHIVOS');
            }

            $conexion->unprepared($restaurar);
            $this->aplicarMigraciones($opciones, $salida);
            $conexion->unprepared($reenmascarar);

            return 0;
        });
    }

    public function estadoMigracionesPostgresql(OutputInterface $salida, ?string $destino = null): int
    {
        $conexion = $this->conexionPostgresql($destino);

        return Artisan::call('migrate:status', ['--database' => $conexion->getName(), '--no-interaction' => true], $salida);
    }

    private function conexionPostgresql(?string $destino): Connection
    {
        $this->configurarPerfilPostgresql();
        $conexion = DB::connection();
        if ($conexion->getDriverName() !== 'pgsql') {
            throw new LogicException('AITROL_MIGRACION_DESTINO: este comando requiere PostgreSQL.');
        }
        if ($destino !== null && ! hash_equals($this->destinoPostgresql($conexion), $destino)) {
            throw new RuntimeException('AITROL_MIGRACION_DESTINO');
        }

        return $conexion;
    }

    /** @param array{--database: string, --force: bool, --no-interaction: bool} $opciones */
    private function aplicarMigraciones(array $opciones, OutputInterface $salida): void
    {
        if (Artisan::call('migrate', $opciones, $salida) !== 0) {
            throw new RuntimeException('AITROL_MIGRACION_FALLIDA');
        }
    }

    private function destinoPostgresql(Connection $conexion): string
    {
        $identidad = $conexion->scalar("SELECT concat_ws('|', current_database(), inet_server_addr(), inet_server_port())");

        return hash('sha256', $identidad);
    }

    private function configurarPerfilPostgresql(): void
    {
        // Rust usa el perfil explícito o el .env, independientemente de la caché de Laravel.
        $perfilExplicito = getenv('AITROL_CONFIG_NATIVA');
        $explicito = $perfilExplicito !== false && $perfilExplicito !== '';
        if (! $explicito && app()->environment('testing')) {
            return;
        }
        $archivo = $explicito ? $perfilExplicito : base_path('.env');
        $contenido = is_file($archivo) ? file_get_contents($archivo) : false;
        if ($contenido === false) {
            if ($explicito) {
                throw new RuntimeException('No se pudo leer AITROL_CONFIG_NATIVA para Mantenimiento.');
            }

            return;
        }
        try {
            $perfil = Dotenv::parse($contenido);
        } catch (InvalidFileException) {
            throw new RuntimeException('El perfil de conexión para Mantenimiento tiene un formato inválido.');
        }
        if (! $explicito && ($perfil['DB_CONNECTION'] ?? '') !== 'pgsql') {
            return;
        }
        $host = $perfil['DB_HOST'] ?? '';
        $puerto = $perfil['DB_PORT'] ?? '5432';
        $base = $perfil['DB_DATABASE'] ?? '';
        $usuario = $perfil['DB_USERNAME'] ?? '';
        $ssl = $perfil['DB_SSLMODE'] ?? 'prefer';
        if (($perfil['DB_CONNECTION'] ?? '') !== 'pgsql' || ! in_array($host, ['127.0.0.1', '::1'], true)
            || ! ctype_digit($puerto) || (int) $puerto < 1 || (int) $puerto > 65535
            || $base === '' || $usuario === '' || ! in_array($ssl, ['disable', 'prefer', 'require', 'verify-ca', 'verify-full'], true)
            || ! in_array($perfil['DB_URL'] ?? '', ['', 'null'], true)) {
            throw new RuntimeException('Mantenimiento requiere los parámetros de conexión PostgreSQL del perfil nativo local.');
        }
        config([
            'database.default' => 'pgsql',
            'database.connections.pgsql' => [
                'driver' => 'pgsql', 'url' => null, 'host' => $host, 'port' => $puerto,
                'database' => $base, 'username' => $usuario, 'password' => $perfil['DB_PASSWORD'] ?? '',
                'charset' => 'utf8', 'search_path' => 'public', 'sslmode' => $ssl, 'prefix' => '',
            ],
        ]);
        DB::purge('pgsql');
    }

    /** @return array<string, string> */
    private function entornoPostgresql(Connection $conexion): array
    {
        return [
            'DB_CONNECTION' => 'pgsql', 'DB_URL' => (string) ($conexion->getConfig('url') ?: '(null)'),
            'DB_HOST' => (string) $conexion->getConfig('host'), 'DB_PORT' => (string) ($conexion->getConfig('port') ?? '5432'),
            'DB_DATABASE' => $conexion->getDatabaseName(), 'DB_USERNAME' => (string) $conexion->getConfig('username'),
            'DB_PASSWORD' => (string) $conexion->getConfig('password'),
            'DB_SSLMODE' => (string) ($conexion->getConfig('sslmode') ?? 'prefer'),
        ];
    }

    private function ejecutar(int $id): ?string
    {
        $ejecucion = $this->tabla()->where('id', $id);
        if ((clone $ejecucion)->where('estado', 'pendiente')->update([
            'estado' => 'ejecutando', 'iniciado_at' => now(), 'updated_at' => now(),
        ]) !== 1) {
            return null;
        }

        try {
            $registro = (clone $ejecucion)->first();
            $usuario = User::query()->where('activo', true)->find($registro->id_usuario);
            $detalle = match (true) {
                $usuario === null || ! Gate::forUser($usuario)->allows('administrar-servidor') => 'El usuario ya no tiene autorización para ejecutar esta acción.',
                ! $this->disponible($registro->accion) => 'Esta acción fue deshabilitada antes de ejecutarse.',
                in_array($registro->accion, ['migrar', 'estadisticas'], true) && ! $this->usaPostgresql() => self::POSTGRESQL_REQUERIDO,
                $registro->accion === 'reiniciar' => $this->reiniciarDesdeCola($usuario, $id),
                $registro->accion === 'git' => $this->actualizarGit($id),
                $registro->accion === 'estadisticas' => $this->actualizarEstadisticas($id),
                default => $this->artisan($id, $this->comandos($registro->accion)),
            };
        } catch (Throwable $error) {
            rescue(fn () => logger()->warning('La ejecución de mantenimiento se interrumpió.', [
                'ejecucion' => $id, 'tipo' => $error::class,
            ]), report: false);
            $detalle = function_exists('proc_open')
                ? 'El proceso se interrumpió o superó el tiempo de espera. Revisa el servidor antes de reintentar.'
                : 'El PHP CLI tiene proc_open deshabilitado y no puede iniciar comandos.';
        }

        $detalleExito = match ($registro->accion ?? null) {
            'reiniciar' => 'Reinicio verificado. Aitrol Rust está activo.',
            'git' => 'Despliegue completado. Cachés de Laravel limpias y migraciones de PostgreSQL aplicadas.',
            'migrar' => 'Migraciones de PostgreSQL aplicadas.',
            'estadisticas' => 'Estadísticas de PostgreSQL actualizadas.',
            default => 'Acción completada.',
        };
        $ejecucion->where('estado', 'ejecutando')->update([
            'estado' => $detalle === null ? 'correcto' : 'fallido', 'bloqueo' => null,
            'detalle' => $detalle ?? $detalleExito, 'finalizado_at' => now(), 'updated_at' => now(),
        ]);

        return $detalle ?? $detalleExito;
    }

    private function actualizarEstadisticas(int $id): ?string
    {
        $this->paso($id, 'Analizando las tablas de PostgreSQL con el motor Rust.');
        try {
            $resultado = app(MotorRust::class)->estadisticasPostgresql();
        } catch (ProcessTimedOutException) {
            return 'El análisis de PostgreSQL superó el tiempo permitido. Revisa los bloqueos o la actividad de la base.';
        } catch (RuntimeException) {
            return 'No se pudo iniciar el ejecutable de Aitrol Rust para actualizar las estadísticas.';
        }
        if ($resultado->successful()) {
            return null;
        }
        $detalle = trim($resultado->errorOutput());
        if (str_contains($detalle, 'Uso: aitrol esquema-postgresql')) {
            return 'Actualiza el ejecutable de Aitrol Rust para habilitar el análisis de PostgreSQL.';
        }
        if (str_starts_with($detalle, 'No se pudo analizar la tabla ')) {
            return mb_substr($detalle, 0, 250);
        }

        return 'Rust no pudo actualizar las estadísticas de PostgreSQL. Comprueba el perfil local, el esquema y los permisos.';
    }

    private function actualizarGit(int $id): ?string
    {
        $remoto = (string) config('mantenimiento.remoto');
        $rama = (string) config('mantenimiento.rama');
        if (! preg_match('/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/D', $remoto)
            || ! preg_match('|^[a-zA-Z0-9][a-zA-Z0-9._/-]*$|D', $rama)) {
            return 'La rama o el remoto configurados para el despliegue no son válidos.';
        }

        $this->paso($id, 'Comprobando el repositorio y la rama.');
        $raiz = $this->git(['rev-parse', '--show-toplevel']);
        if ($raiz->failed()) {
            $salida = $this->salidaProceso($raiz);

            return match (true) {
                str_contains($salida, 'dubious ownership') => 'Git bloqueó el repositorio por su propietario. Comprueba la cuenta del servicio de mantenimiento.',
                str_contains($salida, 'not a git repository') => 'Git no encontró el repositorio. Comprueba la ruta y la lectura de .git con la cuenta de despliegue.',
                $this->permisoDenegado($salida) => 'La cuenta de despliegue no tiene permiso para abrir el repositorio Git.',
                $raiz->exitCode() === 127, str_contains($salida, 'command not found') => 'Git no está disponible en el PATH del servicio de mantenimiento.',
                default => 'Git no pudo determinar la raíz del repositorio desde el servicio de mantenimiento.',
            };
        }
        $directorio = realpath(trim($raiz->output()));
        if ($directorio === false || $directorio !== realpath(base_path())) {
            return 'La carpeta de la aplicación debe ser la raíz del repositorio Git.';
        }
        $actual = $this->git(['symbolic-ref', '--quiet', '--short', 'HEAD']);
        if (! $actual->successful() || trim($actual->output()) !== $rama) {
            return 'La rama activa del servidor debe coincidir con la rama de despliegue.';
        }
        if (! $this->git(['remote', 'get-url', $remoto])->successful()) {
            return 'El remoto configurado no existe en este repositorio.';
        }
        $cambios = $this->git(['status', '--porcelain', '--untracked-files=normal']);
        if (! $cambios->successful() || trim($cambios->output()) !== '') {
            return 'El repositorio tiene cambios locales o Git no pudo comprobarlos.';
        }
        if (! $this->usaPostgresql()) {
            return self::POSTGRESQL_REQUERIDO;
        }

        $this->paso($id, 'Descargando la revisión remota.');
        $fetch = $this->git(['fetch', '--no-tags', $remoto, 'refs/heads/'.$rama], 90);
        if (! $fetch->successful()) {
            return 'Git no pudo descargar la rama. Revisa la conectividad y la credencial de lectura del servidor.';
        }
        $revision = trim($this->git(['rev-parse', '--verify', 'FETCH_HEAD^{commit}'])->output());
        if (! preg_match('/\A(?:[0-9a-f]{40}|[0-9a-f]{64})\z/', $revision)
            || ! $this->git(['merge-base', '--is-ancestor', 'HEAD', $revision])->successful()) {
            return 'La actualización no es de avance rápido. Revisa las revisiones de la rama local y remota.';
        }
        $dependencias = $this->git(['diff', '--name-only', 'HEAD', $revision, '--', 'composer.json', 'composer.lock', 'package.json', 'package-lock.json']);
        if (! $dependencias->successful() || trim($dependencias->output()) !== '') {
            return 'La revisión cambia las dependencias o no se pudo comprobarlas. Usa el procedimiento de despliegue que instala dependencias y genera los recursos.';
        }

        $this->paso($id, 'Aplicando la actualización de avance rápido.');
        if (! $this->git(['merge', '--ff-only', '--no-edit', $revision], 90)->successful()) {
            return 'Git descargó la revisión, pero no pudo aplicarla. Revisa permisos y el estado del repositorio.';
        }

        return $this->artisan($id, [...$this->comandos('limpiar'), ...$this->comandos('migrar')], 'El código se actualizó. ');
    }

    private function git(array $argumentos, int $tiempo = 15): ProcessResult
    {
        return Process::path(base_path())->env([
            'GIT_TERMINAL_PROMPT' => '0', 'GCM_INTERACTIVE' => 'Never',
        ])->timeout($tiempo)->run(['git', ...$argumentos]);
    }

    private function artisan(int $id, array $comandos, string $prefijo = ''): ?string
    {
        $conexion = DB::connection();
        $entorno = $this->usaPostgresql() ? $this->entornoPostgresql($conexion) : [];
        foreach ($comandos as $comando) {
            $migracionPostgresql = $comando === 'migrate';
            $paso = $migracionPostgresql ? 'aplicar migraciones de PostgreSQL' : 'ejecutar '.$comando;
            $this->paso($id, $migracionPostgresql ? 'Aplicando migraciones de PostgreSQL.' : 'Ejecutando '.$comando.'.');
            $argumentos = [(string) config('mantenimiento.php'), base_path('artisan'), $migracionPostgresql ? 'aitrol:mantenimiento-migrar-postgresql' : $comando, '--no-interaction', '--no-ansi'];
            if ($migracionPostgresql) {
                $argumentos[] = '--force';
                $argumentos[] = '--destino='.$this->destinoPostgresql($conexion);
            }
            try {
                $resultado = Process::path(base_path())->env($entorno)->timeout($comando === 'migrate' ? 420 : 35)->run($argumentos);
            } catch (ProcessTimedOutException) {
                return $prefijo.'Se agotó el tiempo al '.$paso.'. Revisa el registro de aitrol-mantenimiento.service.';
            }
            if ($resultado->failed()) {
                $salida = $this->salidaProceso($resultado);
                $causa = match (true) {
                    $comando === 'migrate' && str_contains($salida, 'aitrol_empresa_inicial') => 'La migración requiere configurar AITROL_EMPRESA_INICIAL con la empresa que recibirá los registros anteriores.',
                    str_contains($salida, 'aitrol_migracion_destino') => 'El proceso de migraciones se conectó a otra base. Revisa AITROL_CONFIG_NATIVA y la configuración compilada de Laravel.',
                    str_contains($salida, 'aitrol_migracion_en_curso') => 'Hay otra migración de PostgreSQL en curso.',
                    str_contains($salida, 'aitrol_migracion_archivos') => 'Faltan los archivos SQL de compatibilidad del esquema PostgreSQL.',
                    str_contains($salida, 'lock timeout'), str_contains($salida, 'sqlstate[55p03]') => 'PostgreSQL no pudo obtener el bloqueo para modificar el esquema.',
                    str_contains($salida, 'statement timeout') => 'Una operación de la migración superó el tiempo permitido por PostgreSQL.',
                    str_contains($salida, 'could not find driver') => 'Al PHP CLI le falta el controlador de la base de datos.',
                    str_contains($salida, 'readonly database'), str_contains($salida, 'read-only database') => 'La base SQLite está en modo de solo lectura para el servicio de mantenimiento.',
                    str_contains($salida, 'tempnam()') => 'La cuenta de mantenimiento no pudo crear archivos temporales en el directorio de caché.',
                    str_contains($salida, 'sqlstate') && str_contains($salida, 'access denied') => 'La base de datos rechazó la conexión o los permisos del usuario configurado.',
                    str_contains($salida, 'bootstrap/cache') && (str_contains($salida, 'must be present and writable') || $this->permisoDenegado($salida)) => 'La cuenta de mantenimiento necesita escritura en bootstrap/cache.',
                    str_contains($salida, 'storage/framework') && $this->permisoDenegado($salida) => 'La cuenta de mantenimiento necesita escritura en storage/framework.',
                    str_contains($salida, 'storage/logs') && $this->permisoDenegado($salida) => 'La cuenta de mantenimiento necesita escritura en storage/logs.',
                    str_contains($salida, 'could not open input file') => 'El PHP CLI no pudo abrir el archivo artisan desde la carpeta de la aplicación.',
                    $resultado->exitCode() === 127, str_contains($salida, 'command not found') => 'PHP CLI no está disponible. Comprueba AITROL_PHP_CLI.',
                    str_contains($salida, 'sqlstate') => 'La base de datos devolvió un error. Comprueba el estado de las migraciones con el PHP CLI del servidor.',
                    $this->permisoDenegado($salida) => 'El servicio recibió un error de permisos. Comprueba el ejecutable, los archivos de Laravel y el contexto de SELinux.',
                    default => 'Reproduce el comando con la cuenta del servicio de mantenimiento.',
                };

                return $prefijo.'Falló '.$comando.' con código '.$resultado->exitCode().'. '.$causa;
            }
        }

        return null;
    }

    private function salidaProceso(ProcessResult $resultado): string
    {
        return strtolower(str_replace('\\', '/', $resultado->errorOutput()."\n".$resultado->output()));
    }

    private function permisoDenegado(string $salida): bool
    {
        return str_contains($salida, 'permission denied') || str_contains($salida, 'operation not permitted');
    }

    private function comandos(string $accion): array
    {
        return match ($accion) {
            'migrar' => ['migrate'],
            'cache' => ['cache:clear'],
            'config' => ['config:clear'],
            'rutas' => ['route:clear'],
            'vistas' => ['view:clear'],
            'limpiar' => ['config:clear', 'route:clear', 'event:clear', 'view:clear'],
            'optimizar' => ['config:cache', 'event:cache', 'route:cache', 'view:cache'],
            default => throw new LogicException('Acción de mantenimiento desconocida.'),
        };
    }

    private function paso(int $id, string $detalle): void
    {
        $this->tabla()->where('id', $id)->where('estado', 'ejecutando')->update(['detalle' => $detalle, 'updated_at' => now()]);
    }

    private function expirar(): void
    {
        foreach ([
            ['pendiente', 'created_at', 2, 'El servicio de mantenimiento no recogió la solicitud. Comprueba que aitrol-mantenimiento.timer esté activo.'],
            ['ejecutando', 'iniciado_at', 20, 'El servicio de mantenimiento no terminó a tiempo. Revisa su registro antes de reintentar.'],
        ] as [$estado, $columna, $minutos, $detalle]) {
            $this->tabla()->where('bloqueo', 1)->where('estado', $estado)->where($columna, '<', now()->subMinutes($minutos))->update([
                'estado' => 'fallido', 'bloqueo' => null, 'detalle' => $detalle, 'finalizado_at' => now(), 'updated_at' => now(),
            ]);
        }
    }

    private function tabla(): Builder
    {
        return DB::table('ejecuciones_mantenimiento');
    }

    private function colaDisponible(): bool
    {
        $conexion = DB::connection();

        return $this->usaPostgresql()
            ? (bool) $conexion->scalar("SELECT to_regclass('public.ejecuciones_mantenimiento') IS NOT NULL")
            : $conexion->getSchemaBuilder()->hasTable('ejecuciones_mantenimiento');
    }
}
