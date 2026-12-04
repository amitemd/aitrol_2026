# Comparación de rendimiento

Todavía no hay una medición controlada comparable entre Laravel y Rust. No se han calculado porcentajes de mejora.

Para comparar, usa el mismo conjunto de datos, la misma máquina y los mismos permisos. Fija la concurrencia, el tamaño de lote, el tiempo de calentamiento y el número de repeticiones. Registra p50, p95, p99, rendimiento, errores, uso de CPU, memoria y conexiones. Comprueba que ambas respuestas y sus efectos coincidan antes de interpretar los tiempos.

Casos iniciales de medición: arranque del panel, búsqueda Select2 por código y nombre, importación con inventario inicial y consulta de agenda.
