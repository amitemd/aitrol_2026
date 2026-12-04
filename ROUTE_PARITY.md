# Paridad de rutas

La matriz se genera con `php artisan route:list --json` y los registros del router nativo. La comparación reconoce patrones con diferentes nombres de parámetros y los HEAD de los GET. Las rutas de desarrollador y framework quedan en el inventario hasta que se revise su alcance.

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
| `GET /compras/documentos/crear`, `GET /compras/documentos/opciones/{catalogo}` y `POST /compras/documentos` | Compra manual con formulario, selectores y guardado | Proveedor y productos de la empresa, serie y clave, bodega principal, kárdex y asiento transaccional verificados en PostgreSQL. Pendientes XML, cotejo, devoluciones, anulaciones y API con token. |
| `/configuraciones/importaciones/productos` | Rutas nativas de carga, historial, plantilla, revisión y confirmación | La integración PostgreSQL verifica el asiento de apertura y reversión del lote por fallo. |
| `/ambulatorio` y `/hospital` | Rutas nativas con acceso condicionado | Los handlers clínicos requieren MariaDB. Pendiente trasladar su persistencia a PostgreSQL. |

El fallback con Laravel configurado se excluye del conteo nativo. Los patrones existentes solamente prueban el registro. Conserva las diferencias de middleware, métodos, redirecciones y esquemas JSON en las revisiones por flujo.

El Laravel actual puede delegar directorios, credenciales, permisos y preferencias a un binario mediante las banderas `AITROL_RUST_*` de `config/app.php`. Desactívalas en el perfil aislado que se use como referencia PHP para evitar que una comparación mida el mismo motor dos veces.
