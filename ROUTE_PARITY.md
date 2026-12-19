# Paridad de rutas

El [inventario de rutas](outputs/paridad-rutas-auditoria.md) se genera con `php artisan route:list --json` y los registros del router nativo. La comparación reconoce patrones con diferentes nombres de parámetros, los HEAD de los GET y los métodos pendientes de cada entrada. Registra además los middleware Laravel y distingue los resultados de pruebas por flujo. Las rutas de desarrollador y framework quedan en el inventario hasta que se revise su alcance.

En Windows, desde la raíz del repositorio:

```powershell
python rust/auditar-paridad.py --php C:/tools/php84/php.exe
python rust/auditar-paridad.py --php C:/tools/php84/php.exe --check
```

| Ruta Laravel | Rust | Evidencia y pendiente |
| --- | --- | --- |
| `POST /` | `POST /` y `POST /login` | Ambas entradas llaman al autenticador nativo. Pendiente comparar respuestas de autenticación válida, fallida y vencida. |
| `PUT /panel/preferencias` | Ruta original y alias `PUT /dashboard/preferencias` | Reutiliza el guardado nativo y el frontend usa la ruta original. Pendiente cotejar errores y estados HTTP. |
| `GET /configuraciones/contexto-operativo` | Ruta original | Pantalla de selección con la plantilla de acceso y búsqueda AJAX. Cuando se debe elegir sucursal, el panel envía a esta ruta. |
| `POST /configuraciones/contexto-operativo` | Ruta original y alias `POST /contexto` | Acepta formulario y JSON, rechaza la sucursal de otra empresa y conserva año y sucursal en la sesión. |
| `PUT /menu/preferencias` | Ruta original | Devuelve el orden efectivo en JSON. Una lista vacía elimina la preferencia del usuario en la empresa actual. |
| `/configuraciones/sucursales` | Listado, detalle, alta y edición en las URL de Laravel | Empresa y administrador de la sesión, serie única, código principal protegido y auditoría de creación o modificación. Pendiente cotejo visual y de errores HTML. |
| Detalle de facturas, compras y retenciones | Lectura de metadatos fiscales y referencia de asiento guardados | Clave, ambiente, último estado SRI y número de asiento cuando existe. |
| `GET /compras/documentos/crear`, `GET /compras/documentos/opciones/{catalogo}` y `POST /compras/documentos` | Compra manual con formulario, selectores y guardado | Proveedor y productos de la empresa, serie y clave, bodega principal, kárdex y asiento transaccional verificados en PostgreSQL. Pendientes cotejo, devoluciones, anulaciones y API con token. |
| `POST /compras/documentos/importar-xml`, `POST /compras/documentos` y `GET /compras/documentos/{id}/xml` | Vista previa, confirmación y descarga de un archivo XML de compra | Se conserva el XML con sus importes, IVA, pagos y clave. La carga nativa utiliza JSON con sesión. Quedan pendientes la consulta al SRI por clave y el cotejo con recepciones. |
| `GET /compras/ordenes-compra/{orden}/recepciones` y `POST /compras/ordenes-compra/{orden}/recepciones/facturar` | Consultar saldos y cotejar factura XML con recepciones parciales | Se conserva el saldo parcialmente facturable, se registran las aplicaciones y se cancela la cuenta transitoria sin duplicar el inventario. Pendientes la creación nativa de recepciones, la facturación manual en esta ruta y la API con token. |
| `GET /compras/documentos/{id}/devoluciones` y `POST /compras/documentos/{id}/devoluciones` | Historial y devolución de una compra cotejada | Vigencia, saldo por recepción, nota de crédito, salida de la bodega original y asiento. |
| `GET /compras/notas-credito/{id}` y `GET /compras/notas-credito/{id}/anular` y `POST /compras/notas-credito/{id}/anular` | Detalle y anulación de notas de crédito por devolución | La reversión repone las unidades al costo de la salida, revierte el asiento y conserva el historial. |
| `GET /compras/documentos/{id}/anular` y `POST /compras/documentos/{id}/anular` | Anulación de compras cotejadas | Bloqueo por pagos, notas, retenciones o activos capitalizados. Reversión del asiento y liberación de las cantidades aplicadas. |
| `GET /ventas/documentos/crear`, `GET /ventas/documentos/opciones/{catalogo}` y `POST /ventas/documentos` | Formulario de venta y guardado con sesión | Generación de clave y secuencial, IVA vigente, salidas de existencias y asiento verificados en PostgreSQL descartable. Pendientes alta del cliente desde Personas, recurrencia, firma y API con token. |
| `GET /ventas/documentos/{id}/anular` y `POST /ventas/documentos/{id}/anular` | Confirmación y anulación local de factura de venta | Se cotejaron el estado, la reposición en bodega y la reversión contable. Las facturas firmadas o enviadas siguen el flujo tributario. |
| `GET /compras/retenciones/crear`, `GET /compras/retenciones/opciones/{catalogo}`, `GET /compras/retenciones/catalogo` y `POST /compras/retenciones` | Generar retención sobre una compra manual o importada | Búsqueda por sucursal, catálogo por fecha, bases e importes a partir de la factura de sustento, clave 07, XML ATS y asiento automático según configuración. La retención sobre compras importadas usa los códigos de IVA del XML. Sigue pendiente la API con token. |
| `GET /compras/retenciones/{id}/xml`, `GET /compras/retenciones/{id}/anular` y `POST /compras/retenciones/{id}/anular` | Descargar XML y anular retención local | El documento queda con motivo y actor de anulación y el asiento correspondiente se revierte. Las retenciones firmadas o enviadas requieren el flujo tributario. |
| `/configuraciones/importaciones/productos` | Rutas nativas de carga, historial, plantilla, revisión y confirmación | La integración PostgreSQL verifica el asiento de apertura y reversión del lote por fallo. |
| `/ambulatorio`, `/hospital` y rutas clínicas nativas | Accesos del menú de usuario, agenda y turnos, tablero hospitalario y consulta de camas y censos | PostgreSQL y MariaDB. La paridad de historia clínica, recetas, admisión, traslados, egresos, Emergencia y Cirugía sigue pendiente. |

El fallback con Laravel configurado se excluye del conteo nativo. Los patrones existentes solamente prueban el registro. Conserva las diferencias de middleware, métodos, redirecciones y esquemas JSON en las revisiones por flujo.

El Laravel actual puede delegar directorios, credenciales, permisos y preferencias a un binario mediante las banderas `AITROL_RUST_*` de `config/app.php`. Desactívalas en el perfil aislado que se use como referencia PHP para evitar que una comparación mida el mismo motor dos veces.
