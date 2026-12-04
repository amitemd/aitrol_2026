# Paridad de bases de datos

Laravel define el esquema en `database/migrations` y en las migraciones de `packages/modules`. Rust consume el esquema existente con `rust/src/persistencia.rs` y el adaptador libpq de `rust/src/postgresql.rs`. El perfil `rust/postgresql.env.example` documenta cómo configurar PostgreSQL sin incluir credenciales.

| Área | Evidencia y trabajo pendiente |
| --- | --- |
| Catálogos y apertura de inventario | La prueba con tablas temporales verificó búsqueda, claves de empresa, kárdex, existencias, equilibrio del asiento y rollback. |
| Clínica | El código actual usa conexiones y consultas de MariaDB. Queda revisar fechas, transacciones, bloqueos y conversión de filas para PostgreSQL. |
| Esquema PostgreSQL | Auditar tabla por tabla, incluyendo índices, reglas de unicidad, secuencias, restricciones y datos previos a cada cambio. |
| Transferencia histórica | El preparador de esquema no es un migrador de datos. Falta la herramienta independiente con lectura desde origen, checkpoints, validación y ajuste de secuencias. |

Prepara el esquema equivalente en artefactos revisables. Reserva las pruebas de esquema para bases efímeras creadas exclusivamente para la verificación.
