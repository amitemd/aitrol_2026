<?php

declare(strict_types=1);

use Dotenv\Dotenv;
use Dotenv\Exception\InvalidFileException;
use Symfony\Component\Console\Input\ArgvInput;

$raiz = dirname(__DIR__);
require $raiz.'/vendor/autoload.php';

try {
    $argumentos = array_slice($argv, 1);
    $aplicar = in_array('--aplicar', $argumentos, true);
    $fresh = in_array('--fresh', $argumentos, true);
    $estado = in_array('--estado', $argumentos, true);
    $archivos = array_values(array_diff($argumentos, ['--aplicar', '--fresh', '--estado']));
    if (count($archivos) !== 1 || ($fresh && ! $aplicar) || ($estado && $aplicar)) {
        throw new RuntimeException('Uso: php rust/preparar-esquema-postgresql.php <perfil> [--estado | --aplicar [--fresh]]');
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
    if ($fresh && $base !== 'aitrol_pruebas') {
        throw new RuntimeException('El borrado completo solo está habilitado para aitrol_pruebas.');
    }
    $clave = $perfil['DB_PASSWORD'] ?? '';
    $db = new PDO("pgsql:host={$host};port={$puerto};dbname={$base};sslmode={$ssl};connect_timeout=3", $usuario, $clave);
    $conexion = $db->query("SELECT current_database(), to_regclass('public.users') IS NOT NULL")->fetch(PDO::FETCH_NUM);
    $db = null;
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
    $comando = match (true) {
        $estado => 'migrate:status',
        $fresh => 'migrate:fresh',
        default => 'migrate',
    };
    $opciones = [$argv[0], $comando, '--database=pgsql', '--no-interaction'];
    if ($aplicar) {
        $opciones[] = '--force';
    }
    exit($app->handleCommand(new ArgvInput($opciones)));
} catch (PDOException) {
    fwrite(STDERR, "No se pudo comprobar la base PostgreSQL. Revisa el servicio y el perfil.\n");
    exit(1);
} catch (RuntimeException $error) {
    fwrite(STDERR, $error->getMessage().PHP_EOL);
    exit(1);
}
