# Estado de la migración

## Inventario inicial

La copia de trabajo contiene Laravel 13 en la raíz, Rust en `rust/` y los recursos de ambos en `public/`. El respaldo `aitrol_2026 - copia` se conserva aparte. Comparé sus archivos de rutas, vistas y código con la copia activa. Las rutas de entrada y de consola y las vistas coinciden. Hay diferencias posteriores en servicios de acceso, panel, clientes, proveedores, configuración y una migración de identidades. El inventario reproducible toma el Laravel de la copia activa y registra el respaldo como referencia histórica.

| Medida | Resultado |
| --- | --- |
| Módulos con paquete Laravel | 12, además de los flujos transversales de autenticación, administración, auditoría e integraciones. |
| Acciones HTTP registradas por Laravel | 1.010 entradas de `route:list`. El inventario de funciones no HTTP continúa. |
| Recursos localizados | 281 entradas API, 44 controladores en las carpetas HTTP revisadas, 219 vistas Blade, 100 archivos de migración, 2 jobs en `app/Jobs` y 52 archivos de pruebas Laravel en disco. |
| Registros nativos de Rust | 120 pares de método y patrón, incluyendo HEAD y rutas de soporte propias. |
| Candidatos automáticos a equivalencia | 60 de 1.010 entradas de Laravel, un 5,94 % de cobertura estructural. |
| Estado de los candidatos | 47 parciales y 13 bloqueados en PostgreSQL por el adaptador clínico de MariaDB. |
| Entradas sin coincidencia automática | 950. Incluyen posibles alias, rutas pendientes y entradas de framework por clasificar. |
| Ruta nativa verificada en esta sesión | Un patrón de catálogos fijos. Se comprobaron resultados HTTP 200, 401 y 404. |
| Verificación diferencial completa | 0 de 1.010 entradas. El porcentaje de implementación funcional queda pendiente de evaluar por flujo. |
| Comparaciones visuales completas | 0. El comparador queda preparado para ejecutarse con las dos instancias y datos equivalentes. |

El inventario módulo por módulo y método por método está en [MIGRATION_PARITY_MATRIX.md](MIGRATION_PARITY_MATRIX.md). [ROUTE_PARITY.md](ROUTE_PARITY.md) documenta cómo regenerarlo y los alias revisados.

### Procesos fuera del router

| Elemento Laravel | Punto de partida nativo |
| --- | --- |
| `ImportarProductos` y `ImportarPersonas` | Módulo nativo `configuracion/importaciones`. Quedan por verificar colas, reinicio y reanudación. |
| `aitrol:facturas-programar` y mantenimiento programado | Identificados en `routes/console.php` y `bootstrap`. Sus equivalentes nativos quedan pendientes de auditoría. |
| `ImportarVademecum` | Comando identificado en `app/Console/Commands`. Falta comprobar su equivalente y la persistencia clínica PostgreSQL. |
| Almacenamiento y servicios | Discos privados y públicos, S3 configurable, correo, SRI y Vicky identificados por configuración o referencias de código. Falta probar las integraciones con perfiles aislados. |

## Cambios verificados en esta sesión

- Las 13 declaraciones HTML de `select` nativas tienen proveedor AJAX y se inicializan mediante Select2. Se agregaron los catálogos de opciones fijas y se preservaron los valores actuales y las elecciones guardadas.
- La URL Laravel de preferencias del panel y el formulario de entrada en la raíz ya tienen un handler nativo. Sus pruebas diferenciales quedan pendientes.
- Pasaron 36 pruebas Rust ejecutadas por defecto, la prueba PostgreSQL de catálogos y apertura y el chequeo de sintaxis de JavaScript. Las pruebas con bases externas conservan sus requisitos de aislamiento.
- Los catálogos pesados ya consultan por empresa y texto y mantienen la paginación. La identificación se distingue por etiqueta y la consulta de período requiere sesión.

## Bloqueos y siguiente entrega

El entorno local carece de la instalación de Playwright para ejecutar la comparación. Los handlers clínicos se registran en Rust, pero su persistencia MariaDB bloquea la verificación frente a PostgreSQL. Los efectos contables, documentos e integraciones que faltan por cotejar tienen sus matrices de apoyo.

La próxima entrega debe probar en ambos runtimes el inicio de sesión, el cambio de contexto y el guardado de preferencias, incluyendo respuestas de acceso denegado y los datos finales de dos empresas. Ejecutar después el comparador de Select2 en el panel y en el modal de edición de cliente.
