<?php

declare(strict_types=1);

use Dotenv\Dotenv;
use Dotenv\Exception\InvalidFileException;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\Hash;
use Symfony\Component\Console\Helper\QuestionHelper;
use Symfony\Component\Console\Input\ArgvInput;
use Symfony\Component\Console\Output\ConsoleOutput;
use Symfony\Component\Console\Question\Question;

$raiz = dirname(__DIR__);
require $raiz.'/vendor/autoload.php';

try {
    $argumentos = array_slice($argv, 1);
    $aplicar = in_array('--aplicar', $argumentos, true);
    $fresh = in_array('--fresh', $argumentos, true);
    $estado = in_array('--estado', $argumentos, true);
    $opcionesAdmin = array_values(array_filter($argumentos, fn (string $argumento): bool => str_starts_with($argumento, '--superadmin=')));
    $opcionesBorrado = array_values(array_filter($argumentos, fn (string $argumento): bool => str_starts_with($argumento, '--confirmar-borrado=')));
    $archivos = array_values(array_diff($argumentos, ['--aplicar', '--fresh', '--estado', ...$opcionesAdmin, ...$opcionesBorrado]));
    if (count($archivos) !== 1 || count($opcionesAdmin) > 1 || count($opcionesBorrado) > 1
        || ($opcionesBorrado !== [] && ! $fresh) || ($fresh && ! $aplicar)
        || ($estado && $aplicar) || ($opcionesAdmin !== [] && ! $aplicar)) {
        throw new RuntimeException('Uso: php rust/preparar-esquema-postgresql.php <perfil> [--estado | --aplicar [--fresh [--confirmar-borrado=base]] [--superadmin=correo]]');
    }
    $correo = isset($opcionesAdmin[0]) ? strtolower(trim(substr($opcionesAdmin[0], strlen('--superadmin=')))) : null;
    if ($correo !== null && (strlen($correo) > 255 || ! filter_var($correo, FILTER_VALIDATE_EMAIL))) {
        throw new RuntimeException('Indica un correo válido para el superadministrador inicial.');
    }
    if (! in_array('pgsql', PDO::getAvailableDrivers(), true)) {
        throw new RuntimeException('Activa pdo_pgsql con php -d extension=pdo_pgsql.');
    }
    $archivo = $archivos[0];
    $contenido = is_file($archivo) ? file_get_contents($archivo) : false;
    if ($contenido === false) {
        throw new RuntimeException('No se pudo leer el perfil de PostgreSQL.');
    }
    try {
        $perfil = Dotenv::parse($contenido);
    } catch (InvalidFileException) {
        throw new RuntimeException('El perfil de PostgreSQL tiene un formato inválido.');
    }
    $host = $perfil['DB_HOST'] ?? '';
    $puerto = $perfil['DB_PORT'] ?? '5432';
    $base = $perfil['DB_DATABASE'] ?? '';
    $usuario = $perfil['DB_USERNAME'] ?? '';
    $ssl = $perfil['DB_SSLMODE'] ?? 'prefer';
    if (($perfil['DB_CONNECTION'] ?? '') !== 'pgsql' || ! in_array($base, ['aitrol', 'aitrol_pruebas'], true)
        || ! in_array($host, ['127.0.0.1', '::1'], true)
        || ! ctype_digit($puerto) || (int) $puerto < 1 || (int) $puerto > 65535
        || $usuario === '' || ! in_array($ssl, ['disable', 'prefer', 'require', 'verify-ca', 'verify-full'], true)) {
        throw new RuntimeException('La preparación requiere un perfil PostgreSQL local para la base aitrol o aitrol_pruebas.');
    }
    $confirmacionBorrado = $opcionesBorrado[0] ?? null;
    if ($fresh && ($base !== 'aitrol_pruebas' || $confirmacionBorrado !== null)
        && $confirmacionBorrado !== "--confirmar-borrado={$base}") {
        throw new RuntimeException("El borrado completo requiere --confirmar-borrado={$base}, tal como figura en el perfil.");
    }
    $clave = $perfil['DB_PASSWORD'] ?? '';
    $db = new PDO("pgsql:host={$host};port={$puerto};dbname={$base};sslmode={$ssl};connect_timeout=3", $usuario, $clave);
    $conexion = $db->query("SELECT current_database(), to_regclass('public.users') IS NOT NULL")->fetch(PDO::FETCH_NUM);
    printf("PostgreSQL %s:%s, base %s. Tabla public.users %s.\n", $host, $puerto, $conexion[0], $conexion[1] ? 'presente' : 'pendiente');
    if (! $aplicar && ! $estado) {
        exit(0);
    }
    $variables = [
        'DB_CONNECTION' => 'pgsql',
        'DB_URL' => 'null',
        'DB_HOST' => $host,
        'DB_PORT' => $puerto,
        'DB_DATABASE' => $base,
        'DB_USERNAME' => $usuario,
        'DB_PASSWORD' => $clave,
        'DB_SSLMODE' => $ssl,
        'APP_CONFIG_CACHE' => sys_get_temp_dir().'/aitrol-pg-config-'.bin2hex(random_bytes(12)).'.php',
    ];
    foreach ($variables as $nombre => $valor) {
        putenv("{$nombre}={$valor}");
        $_ENV[$nombre] = $_SERVER[$nombre] = $valor;
    }
    define('LARAVEL_START', microtime(true));
    $app = require $raiz.'/bootstrap/app.php';
    if ($correo !== null) {
        $app->make(Kernel::class)->bootstrap();
        $entrada = new ArgvInput([$argv[0]]);
        $salida = new ConsoleOutput;
        $preguntas = new QuestionHelper;
        $preguntar = function (string $mensaje) use ($entrada, $salida, $preguntas): ?string {
            $pregunta = (new Question($mensaje))->setHidden(true)->setHiddenFallback(false)->setTrimmable(false);
            $respuesta = $preguntas->ask($entrada, $salida, $pregunta);

            return is_string($respuesta) ? rtrim($respuesta, "\r\n") : null;
        };
        $inicial = $preguntar('Contraseña inicial del superadministrador: ');
        $confirmacion = $preguntar('Repite la contraseña inicial: ');
        if ($inicial === null || $inicial !== $confirmacion || ! mb_check_encoding($inicial, 'UTF-8')
            || mb_strlen($inicial) < 12 || strlen($inicial) > 72 || str_contains($inicial, "\0")) {
            throw new RuntimeException('Las contraseñas deben coincidir y tener al menos 12 caracteres y hasta 72 bytes.');
        }
        $app->make('config')->set([
            'auth.superadmin.email' => $correo,
            'auth.superadmin.password_hash' => Hash::driver('bcrypt')->make($inicial),
            'auth.superadmin.empresa_id' => null,
        ]);
        unset($inicial, $confirmacion);
    }
    $comando = match (true) {
        $estado => 'migrate:status',
        $fresh => 'migrate:fresh',
        default => 'migrate',
    };
    $opciones = [$argv[0], $comando, '--database=pgsql', '--no-interaction'];
    if ($aplicar) {
        $opciones[] = '--force';
    }
    $resultado = $app->handleCommand(new ArgvInput($opciones));
    if ($resultado === 0 && $correo !== null) {
        $verificar = $db->prepare('SELECT id FROM public.users WHERE email = ? AND activo AND is_admin AND is_admin_global');
        $verificar->execute([$correo]);
        if ($verificar->fetchColumn() === false) {
            throw new RuntimeException('La cuenta no quedó habilitada como superadministrador. Verifica si la migración inicial ya se había ejecutado.');
        }
        printf("Superadministrador activo: %s.\n", $correo);
    }
    exit($resultado);
} catch (PDOException) {
    fwrite(STDERR, "No se pudo comprobar la base PostgreSQL. Revisa el servicio y el perfil.\n");
    exit(1);
} catch (RuntimeException $error) {
    fwrite(STDERR, $error->getMessage().PHP_EOL);
    exit(1);
}
