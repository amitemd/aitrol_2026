# Paridad visual

Laravel carga su inicializador de Select2 desde `public/selectores.js`. El panel, el acceso y las pantallas clínicas de Rust usan los mismos recursos de Select2. Las vistas nativas entregan el valor actual y solicitan opciones por AJAX. Los catálogos de base consultan al escribir y las listas pequeñas se consultan al abrir.

Rust sirve jQuery y Select2 desde el directorio público de la aplicación. Los catálogos dinámicos de menos de 20 registros se muestran al abrir el campo. Desde 20 registros se solicita un término de búsqueda y se devuelven páginas de hasta 20 resultados.

| Flujo | Evidencia disponible | Comparación pendiente |
| --- | --- | --- |
| Plantillas contables y revisión de importación | Consulta paginada y HTML con bodega principal seleccionada. | Capturas de categorías, cuentas, búsqueda vacía y error de confirmación. |
| Ficha de cliente | El desplegable se ancla al diálogo y conserva la identificación elegida. | Navegación de teclado, formato responsive y enfoque al reabrir después de un error. |
| Acceso y panel | Recursos compartidos, idioma, año, sucursal y tipo de gráfico con AJAX. | Comparación del login y dashboard en claro y oscuro. |
| Trazabilidad de ventas y compras | Se probó en el navegador el modal de una misma venta sintética en Laravel y Rust. Ambos abrieron contraídos a 736 px y, al desplegar, crecieron a 1168 px y mostraron las mismas cinco ramas y seis flechas en el ancho de escritorio probado. Rust volvió a 736 px al contraer. El resumen de inventario vuelve a ocupar una línea. | Comparar los tamaños móviles y los casos de compra y conciliación en navegador. |
| Ambulatorio | Plantillas nativas con Select2 y búsqueda por empresa en el motor actual. | Flujos completos de agenda y diálogo con PostgreSQL. |

Compara escritorio, laptop, tablet y móvil con los mismos datos. Fija idioma, resolución, escalado, fechas y estado de animación antes de capturar. El aspecto visual sigue pendiente de verificación con ambos sistemas ejecutándose.

Con Playwright disponible en el entorno de pruebas, el comparador guarda capturas y conteos de píxeles distintos en cuatro resoluciones:

```text
node rust/comparar-pantallas.mjs http://127.0.0.1:8000 http://127.0.0.1:8086 /clientes /ruta/a/evidencias
```

Entrega las sesiones de prueba con las variables `AITROL_LARAVEL_STORAGE_STATE` y `AITROL_RUST_STORAGE_STATE` apuntando a archivos privados de Playwright. El último argumento opcional abre un diálogo mediante un selector CSS. `AITROL_PLAYWRIGHT_MODULE` permite usar una instalación externa de Playwright. Revisa las capturas antes de clasificar cambios de píxeles como regresiones.
