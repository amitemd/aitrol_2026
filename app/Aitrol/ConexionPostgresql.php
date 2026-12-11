<?php

namespace App\Aitrol;

use Illuminate\Database\PostgresConnection;
use Illuminate\Database\Schema\PostgresBuilder;

class ConexionPostgresql extends PostgresConnection
{
    public function getSchemaBuilder(): PostgresBuilder
    {
        if ($this->schemaGrammar === null) {
            $this->useDefaultSchemaGrammar();
        }

        return new class($this) extends PostgresBuilder
        {
            public function hasTable(mixed $table): bool
            {
                if (parent::hasTable($table)) {
                    return true;
                }

                [$schema, $nombre] = $this->parseSchemaAndTable($table);

                return (int) $this->connection->scalar(
                    "SELECT (coalesce(obj_description(to_regclass(format('%I.%I', coalesce(CAST(? AS text), current_schema()::text), CAST(? AS text))), 'pg_class'), '') = ?)::int",
                    [$schema, $this->connection->getTablePrefix().$nombre, 'Aitrol: nombres fisicos v1'],
                ) === 1;
            }
        };
    }
}
