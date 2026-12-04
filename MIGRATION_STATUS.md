# Estado de la migración

## Inventario inicial

La copia de trabajo contiene Laravel 13 en la raíz, Rust en `rust/` y los recursos de ambos en `public/`. El respaldo `aitrol_2026 - copia` se conserva aparte. Comparé sus archivos de rutas, vistas y código con la copia activa. Las rutas de entrada y de consola y las vistas coinciden. Hay diferencias posteriores en servicios de acceso, panel, clientes, proveedores, configuración y una migración de identidades. El inventario reproducible toma el Laravel de la copia activa y registra el respaldo como referencia histórica.

| Medida | Resultado |
| --- | --- |
| Módulos con paquete Laravel | 12, además de los flujos transversales de autenticación, administración, auditoría e integraciones. |
| Acciones HTTP registradas por Laravel | 1.010 entradas de `route:list`. El inventario de funciones no HTTP continúa. |
| Recursos localizados | 281 entradas API, 44 controladores en las carpetas HTTP revisadas, 219 vistas Blade, 100 archivos de migración, 2 jobs en `app/Jobs` y 52 archivos de pruebas Laravel en disco. |
| Registros nativos de Rust | 139 pares de método y patrón, incluyendo HEAD y rutas de soporte propias. |
| Candidatos automáticos a equivalencia | 71 de 1.010 entradas de Laravel, un 7,03 % de cobertura estructural. |
| Estado de los candidatos | 58 parciales y 13 bloqueados en PostgreSQL por el adaptador clínico de MariaDB. |
| Entradas sin coincidencia automática | 939. Incluyen posibles alias, rutas pendientes y entradas de framework por clasificar. |
| Evidencia reciente | Servicio de los archivos locales de Select2, umbral de 20, contrato JSON del bloqueo y aislamiento de sucursales y preferencias en PostgreSQL. |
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

## Cambios de la entrega de selectores y contexto

- Las 13 declaraciones HTML de `select` nativas tienen proveedor AJAX y se inicializan mediante Select2. Se agregaron los catálogos de opciones fijas y se preservaron los valores actuales y las elecciones guardadas.
- La URL Laravel de preferencias del panel y el formulario de entrada en la raíz ya tienen un handler nativo. Sus pruebas diferenciales quedan pendientes.
- Rust sirve jQuery 3.7.1 y Select2 4.0.13 desde el origen de Aitrol. La apertura sin texto devuelve el catálogo cuando tiene menos de 20 opciones. Desde 20 se pide escribir y la búsqueda devuelve hasta 20 resultados por página.
- El panel envía a la pantalla de contexto cuando debe elegirse una sucursal. La validación rechaza sucursales ajenas. La ruta de Laravel acepta solicitudes de formulario y JSON.
- El menú admite el orden vacío para restablecer solo la preferencia del usuario en su empresa. El bloqueo de credenciales devuelve JSON con el campo de error y el tiempo de espera.
- Pasaron 39 pruebas nativas y las dos integraciones PostgreSQL con tablas temporales. Las pruebas comprueban la entrega de los archivos locales, la apertura con 19 y 20 opciones, la contabilización de inventario y el restablecimiento aislado del menú.
- La línea base de Laravel se ejecutó en SQLite en memoria. Pasaron 6 de 12 pruebas de contexto y menú. Las seis fallas incluyen aserciones de menú y paginación y un documento de prueba que omite forma de pago e IVA.

## Bloqueos y siguiente entrega

El entorno local carece de la instalación de Playwright para ejecutar la comparación. Los handlers clínicos se registran en Rust, pero su persistencia MariaDB bloquea la verificación frente a PostgreSQL. Los efectos contables, documentos e integraciones que faltan por cotejar tienen sus matrices de apoyo.

### Sucursales, acceso y documentos fiscales

- Rust registra las seis entradas de Laravel para listar, crear, consultar y editar sucursales. La escritura protege el código `PRINCIPAL`, valida el par establecimiento y punto de emisión y mantiene la unicidad y la auditoría por empresa.
- El flujo comercial dirige a Configuración inicial o a Contexto operativo cuando corresponde. El cierre de configuración exige una sucursal seleccionada y todos los pasos requeridos.
- El detalle nativo lee la clave y el ambiente registrados, muestra el estado SRI persistido y recupera la serie de compras históricas cuyo número guardado es la clave. El cálculo nativo admite factura `01` y retención `07` y se cotejó con el dígito verificador de Laravel.
- La suite general de Rust pasó 43 pruebas. En PostgreSQL descartable también pasaron las integraciones de sucursales, contexto, alta inicial, importación y el flujo HTTP con dos empresas. Ese flujo verificó inicio de sesión, elección de sucursal, panel, consulta de facturas, compras y retenciones, además del bloqueo comercial sin sucursal o con configuración pendiente.
- Pasaron cinco pruebas de referencia de Laravel en SQLite en memoria, incluida la generación del XML ATS de retención con secuencial propio. Las respuestas del SRI de esa prueba se simularon localmente.
- La emisión de facturas de venta y retenciones sigue pendiente en Rust. Requiere reservar el secuencial dentro de la misma transacción del documento y conservar sus efectos en inventario, cartera y contabilidad. También faltan la importación y validación completa de XML de compras, el XML de retenciones, la firma y la autorización en ambiente de pruebas.
- La comparación visual y el cotejo completo de los mensajes HTTP de autenticación continúan pendientes.

### Compra manual y contabilización

- Rust sirve el formulario, los selectores y la escritura en las rutas web de Laravel. El guardado comprueba el usuario, la empresa, la sucursal, el período, el proveedor, la serie y la clave opcional del proveedor. Conserva la forma de pago, los días de crédito, la aritmética decimal de las líneas y el IVA del catálogo para las compras con serie.
- Una sola transacción guarda el documento y sus líneas, registra las entradas de mercadería en la bodega principal de la empresa, actualiza el costo promedio y el kárdex, y genera el asiento cuando la contabilización está activa y vigente. El asiento queda vinculado al documento y se exige un período abierto y cuentas auxiliares de la empresa.
- En PostgreSQL descartable, la prueba de una compra de USD 43,00 confirmó débitos de USD 20,00 a inventario, USD 20,00 a la cuenta del servicio y USD 3,00 a IVA, con un crédito de USD 43,00 a proveedores. También verificó documentos duplicados, proveedor ajeno, costo promedio y reversión ante regla contable faltante y período cerrado.
- La prueba HTTP verificó formulario, guardado, respuesta ante duplicado, consulta del documento y bloqueo del guardado sin sucursal. Pasaron 44 pruebas generales de Rust y dos pruebas Laravel de referencia para la compra manual, serie, clave del proveedor y bodega principal.
- Las compras importadas por XML, el cotejo con recepciones, las devoluciones y las anulaciones conservan sus flujos en Laravel. La validación visual diferencial y la paridad completa de la API con token están pendientes.
