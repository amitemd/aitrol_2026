<?php

declare(strict_types=1);

use Dotenv\Dotenv;
use Symfony\Component\Console\Helper\QuestionHelper;
use Symfony\Component\Console\Input\ArgvInput;
use Symfony\Component\Console\Output\ConsoleOutput;
use Symfony\Component\Console\Question\Question;

require dirname(__DIR__).'/vendor/autoload.php';

try {
    if ($argc !== 3 || ! filter_var($argv[2], FILTER_VALIDATE_EMAIL)) {
        throw new RuntimeException('Uso: php -d extension=pdo_pgsql restablecer-clave-postgresql.php <perfil> <correo>');
    }
    $archivo = $argv[1];
    $contenido = is_file($archivo) ? file_get_contents($archivo) : false;
    if ($contenido === false) {
        throw new RuntimeException('No se pudo leer el perfil PostgreSQL.');
    }
    try {
        $perfil = Dotenv::parse($contenido);
    } catch (\Dotenv\Exception\InvalidFileException) {
        throw new RuntimeException('El perfil de PostgreSQL tiene un formato inválido.');
    }
    $host = $perfil['DB_HOST'] ?? '';
    $puerto = $perfil['DB_PORT'] ?? '';
    $ssl = $perfil['DB_SSLMODE'] ?? 'prefer';
    if (($perfil['DB_CONNECTION'] ?? '') !== 'pgsql' || ($perfil['DB_DATABASE'] ?? '') !== 'aitrol_pruebas'
        || ! in_array($host, ['127.0.0.1', '::1'], true)
        || ! ctype_digit($puerto) || (int) $puerto < 1 || (int) $puerto > 65535
        || ! in_array($ssl, ['disable', 'prefer', 'require', 'verify-ca', 'verify-full'], true)) {
        throw new RuntimeException('Usa el perfil PostgreSQL local de aitrol_pruebas.');
    }
    $db = new PDO("pgsql:host={$host};port={$puerto};dbname=aitrol_pruebas;sslmode={$ssl};connect_timeout=3",
        $perfil['DB_USERNAME'] ?? '', $perfil['DB_PASSWORD'] ?? '');
    $buscar = $db->prepare('SELECT id FROM public.users WHERE lower(email) = lower(?) AND activo LIMIT 2');
    $buscar->execute([$argv[2]]);
    $ids = $buscar->fetchAll(PDO::FETCH_COLUMN);
    if (count($ids) !== 1) {
        throw new RuntimeException('El correo debe corresponder a una sola cuenta activa de Aitrol.');
    }
    $entrada = new ArgvInput;
    $salida = new ConsoleOutput;
    $preguntas = new QuestionHelper;
    $nueva = $preguntas->ask($entrada, $salida, (new Question('Nueva clave de Aitrol: '))->setHidden(true)->setHiddenFallback(false)->setTrimmable(false));
    $confirmar = $preguntas->ask($entrada, $salida, (new Question('Repite la clave: '))->setHidden(true)->setHiddenFallback(false)->setTrimmable(false));
    // La utilidad de entrada oculta de Windows agrega un salto de línea a su salida.
    $nueva = is_string($nueva) ? rtrim($nueva, "\r\n") : $nueva;
    $confirmar = is_string($confirmar) ? rtrim($confirmar, "\r\n") : $confirmar;
    if (is_string($nueva) && ! mb_check_encoding($nueva, 'UTF-8')) {
        throw new RuntimeException('La terminal devolvió una clave con codificación incompatible. Usa una clave con letras, números y símbolos ASCII.');
    }
    if (! is_string($nueva) || $nueva !== $confirmar || mb_strlen($nueva) < 12 || strlen($nueva) > 72 || str_contains($nueva, "\0")) {
        throw new RuntimeException('Las claves deben coincidir y tener al menos 12 caracteres y como máximo 72 bytes.');
    }
    $hash = password_hash($nueva, PASSWORD_BCRYPT);
    $db->beginTransaction();
    $actualizar = $db->prepare('UPDATE public.users SET password = ?, debe_cambiar_clave = FALSE, remember_token = NULL,
        updated_at = CURRENT_TIMESTAMP WHERE id = ? AND lower(email) = lower(?) AND activo RETURNING email');
    $actualizar->execute([$hash, $ids[0], $argv[2]]);
    $correo = $actualizar->fetchColumn();
    if (! is_string($correo)) {
        throw new RuntimeException('La cuenta cambió durante el restablecimiento. Verifica el correo y vuelve a intentarlo.');
    }
    if ($db->query("SELECT to_regclass('public.password_reset_tokens') IS NOT NULL")->fetchColumn()) {
        $borrar = $db->prepare('DELETE FROM public.password_reset_tokens WHERE lower(email) = lower(?)');
        $borrar->execute([$correo]);
    }
    $db->commit();
    echo "Clave de Aitrol actualizada. Ya puedes iniciar sesión con la nueva clave.\n";
} catch (PDOException) {
    fwrite(STDERR, "PostgreSQL no pudo completar el restablecimiento. Revisa el servicio y el perfil.\n");
    exit(1);
} catch (RuntimeException $error) {
    fwrite(STDERR, $error->getMessage().PHP_EOL);
    exit(1);
}
