<?php

declare(strict_types=1);

use Dotenv\Dotenv;

require dirname(__DIR__).'/vendor/autoload.php';

function conexion(string $motor, string $host, string $puerto, string $base, string $usuario, string $clave): PDO
{
    if (! in_array($host, ['127.0.0.1', '::1', 'localhost'], true)
        || ! ctype_digit($puerto) || (int) $puerto < 1 || (int) $puerto > 65535
        || ! preg_match('/\A[a-zA-Z0-9_-]+\z/', $base)) {
        throw new RuntimeException("Configuración local de {$motor} inválida.");
    }
    $opciones = $motor === 'pgsql' ? 'connect_timeout=3' : 'charset=utf8mb4';
    try {
        return new PDO("{$motor}:host={$host};port={$puerto};dbname={$base};{$opciones}", $usuario, $clave, [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
        ]);
    } catch (PDOException) {
        throw new RuntimeException("No se pudo conectar a {$motor}. Revisa el servicio y las credenciales.");
    }
}

function columnas(PDO $db, bool $postgres): array
{
    $ambito = $postgres ? "'public'" : 'DATABASE()';
    $identidad = $postgres
        ? "CASE WHEN c.is_identity = 'YES' OR c.column_default LIKE 'nextval(%' THEN 1 ELSE 0 END"
        : "CASE WHEN c.extra LIKE '%auto_increment%' THEN 1 ELSE 0 END";
    $tipo = $postgres
        ? 'c.data_type'
        : "CASE WHEN c.column_type = 'tinyint(1)' THEN 'boolean' ELSE c.data_type END";
    $filas = $db->query("SELECT c.table_name, c.column_name, {$tipo}, c.is_nullable, {$identidad},
        c.character_maximum_length, c.numeric_precision, c.numeric_scale, c.column_default
        FROM information_schema.columns c JOIN information_schema.tables t
          ON t.table_schema = c.table_schema AND t.table_name = c.table_name
        WHERE c.table_schema = {$ambito} AND t.table_type = 'BASE TABLE'
        ORDER BY c.table_name, c.ordinal_position")->fetchAll(PDO::FETCH_NUM);
    $tablas = [];
    foreach ($filas as [$tabla, $columna, $tipo, $nullable, $identidad, $longitud, $precision, $escala, $valor]) {
        $tablas[$tabla][$columna] = [
            'tipo' => $tipo,
            'nullable' => $nullable === 'YES',
            'identidad' => (int) $identidad === 1,
            'longitud' => $longitud === null ? null : (int) $longitud,
            'precision' => $precision === null ? null : (int) $precision,
            'escala' => $escala === null ? null : (int) $escala,
            'tiene_default' => $valor !== null,
        ];
    }

    return $tablas;
}

function tiposCompatibles(string $maria, string $postgres): bool
{
    return in_array($postgres, match ($maria) {
        'bigint' => ['bigint', 'numeric'],
        'int', 'mediumint' => ['integer', 'bigint', 'numeric'],
        'smallint', 'tinyint' => ['smallint', 'integer', 'bigint', 'numeric'],
        'decimal' => ['numeric'],
        'double' => ['double precision'],
        'float' => ['real', 'double precision'],
        'varchar' => ['character varying', 'text', 'uuid'],
        'char' => ['character', 'character varying', 'text', 'uuid'],
        'tinytext', 'mediumtext', 'longtext', 'text' => ['text', 'character varying', 'json', 'jsonb'],
        'json' => ['json', 'jsonb'],
        'blob', 'tinyblob', 'mediumblob', 'longblob', 'binary', 'varbinary' => ['bytea'],
        'datetime', 'timestamp' => ['timestamp without time zone', 'timestamp with time zone'],
        'time' => ['time without time zone', 'time with time zone'],
        'enum' => ['character varying', 'text', 'USER-DEFINED'],
        default => [$maria],
    }, true);
}

function diferencias(array $origen, array $destino): array
{
    $hallazgos = [];
    foreach ($origen as $tabla => $columnas) {
        if (! isset($destino[$tabla])) {
            $hallazgos[] = "Falta la tabla {$tabla}.";
            continue;
        }
        foreach ($columnas as $columna => $fuente) {
            $nombre = "{$tabla}.{$columna}";
            $copia = $destino[$tabla][$columna] ?? null;
            if ($copia === null) {
                $hallazgos[] = "Falta la columna {$nombre}.";
                continue;
            }
            if (! tiposCompatibles($fuente['tipo'], $copia['tipo'])) {
                $hallazgos[] = "Tipo de {$nombre}: {$fuente['tipo']} → {$copia['tipo']}.";
            }
            if ($fuente['nullable'] && ! $copia['nullable']) {
                $hallazgos[] = "{$nombre} admite NULL en el origen y es obligatoria en el destino.";
            }
            if ($fuente['identidad'] && ! $copia['identidad']) {
                $hallazgos[] = "{$nombre} requiere una identidad o secuencia.";
            }
            if ($fuente['longitud'] !== null && $copia['longitud'] !== null
                && $fuente['longitud'] > $copia['longitud']) {
                $hallazgos[] = "{$nombre} admite menos caracteres en el destino.";
            }
            if ($fuente['tipo'] === 'decimal' && $copia['tipo'] === 'numeric' && $copia['precision'] !== null
                && ($fuente['escala'] > $copia['escala']
                    || $fuente['precision'] - $fuente['escala'] > $copia['precision'] - $copia['escala'])) {
                $hallazgos[] = "{$nombre} admite menos dígitos enteros o decimales en el destino.";
            }
        }
        foreach (array_diff_key($destino[$tabla], $columnas) as $columna => $copia) {
            if (! $copia['nullable'] && ! $copia['tiene_default'] && ! $copia['identidad']) {
                $hallazgos[] = "{$tabla}.{$columna} es obligatoria en el destino y no tiene valor en el origen.";
            }
        }
    }

    return $hallazgos;
}

function verificar(array $argumentos): int
{
    if (in_array('--help', $argumentos, true)) {
        echo "Uso: php -d extension=pdo_pgsql rust/verificar-postgresql.php [--solo-origen] [archivo-env]\n";
        echo "Destino local por PGHOST, PGPORT, PGDATABASE, PGUSER y PGPASSWORD.\n";

        return 0;
    }
    $archivos = array_values(array_diff($argumentos, ['--solo-origen']));
    if (count($archivos) > 1 || (isset($archivos[0]) && str_starts_with($archivos[0], '--'))) {
        throw new RuntimeException('Argumentos inválidos. Usa --help.');
    }
    $archivo = $archivos[0] ?? dirname(__DIR__).'/.env';
    $contenido = is_file($archivo) ? file_get_contents($archivo) : false;
    if ($contenido === false) {
        throw new RuntimeException('No se pudo leer el archivo de configuración de MariaDB.');
    }
    try {
        $config = Dotenv::parse($contenido);
    } catch (Dotenv\Exception\InvalidFileException) {
        throw new RuntimeException('El archivo de configuración de MariaDB no es válido.');
    }
    if (! in_array($config['DB_CONNECTION'] ?? '', ['mysql', 'mariadb'], true)) {
        throw new RuntimeException('El archivo de origen debe configurar MariaDB o MySQL.');
    }
    foreach (['DB_URL', 'DB_SOCKET', 'MYSQL_ATTR_SSL_CA'] as $clave) {
        if (! in_array($config[$clave] ?? '', ['', 'null'], true)) {
            throw new RuntimeException("La comprobación requiere MariaDB por TCP local sin {$clave}.");
        }
    }
    $origen = conexion('mysql', $config['DB_HOST'] ?? '127.0.0.1', $config['DB_PORT'] ?? '3306',
        $config['DB_DATABASE'] ?? '', $config['DB_USERNAME'] ?? '', $config['DB_PASSWORD'] ?? '');
    $origen->exec('START TRANSACTION READ ONLY');
    $fuente = columnas($origen, false);
    if ($fuente === []) {
        throw new RuntimeException('El origen no tiene tablas visibles para esta cuenta.');
    }
    printf("Origen MariaDB: %d tablas, %d columnas.\n", count($fuente), array_sum(array_map('count', $fuente)));
    if (in_array('--solo-origen', $argumentos, true)) {
        return 0;
    }
    $base = getenv('PGDATABASE') ?: '';
    $usuario = getenv('PGUSER') ?: '';
    if ($base === '' || $usuario === '') {
        throw new RuntimeException('Define PGDATABASE y PGUSER para indicar el destino PostgreSQL.');
    }
    $clave = getenv('PGPASSWORD');
    $destino = conexion('pgsql', getenv('PGHOST') ?: '127.0.0.1', getenv('PGPORT') ?: '5432',
        $base, $usuario, $clave === false ? '' : $clave);
    $destino->exec('BEGIN READ ONLY');
    $objetivo = columnas($destino, true);
    printf("Destino PostgreSQL: %d tablas, %d columnas.\n", count($objetivo), array_sum(array_map('count', $objetivo)));
    $hallazgos = diferencias($fuente, $objetivo);
    foreach ($hallazgos as $hallazgo) {
        echo $hallazgo.PHP_EOL;
    }
    if ($hallazgos !== []) {
        return 2;
    }
    echo "Coinciden las tablas y columnas revisadas. Faltan validar restricciones, datos y consultas de Aitrol.\n";

    return 0;
}

if (realpath($_SERVER['SCRIPT_FILENAME'] ?? '') === __FILE__) {
    try {
        exit(verificar(array_slice($argv, 1)));
    } catch (PDOException) {
        fwrite(STDERR, "Falló la consulta de metadatos de la base.\n");
        exit(1);
    } catch (RuntimeException $error) {
        fwrite(STDERR, $error->getMessage().PHP_EOL);
        exit(1);
    }
}
