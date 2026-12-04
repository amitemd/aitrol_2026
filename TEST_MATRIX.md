# Matriz de pruebas

| Prueba | Alcance | Evidencia |
| --- | --- | --- |
| Selectores HTTP | Búsqueda por etiqueta, sesión de períodos y catálogo inexistente | Prueba del router nativo con solicitudes loopback. |
| Catálogos de inventario | Bodega principal, paginación, cuentas de patrimonio y aislamiento de empresa | Integración con tablas temporales PostgreSQL. |
| Contabilización de apertura | Producto, existencias, kárdex, asiento y fallo intermedio | Integración con tablas temporales PostgreSQL. |
| Select2 y modales | Configuración AJAX, foco y destrucción | Contrato JavaScript simulado. La comparación visual en navegador sigue pendiente. |
| Paridad Laravel y Rust | Códigos HTTP, contenido, permisos, documentos y efectos secundarios | Pendiente por flujo. |
| Concurrencia | Secuenciales, reservas, asignación de camas y reintentos | Pendiente con dos o más solicitudes simultáneas. |

Las pruebas de batería Rust se ejecutan con `cargo test --locked --offline --manifest-path rust/Cargo.toml`. Las pruebas ignoradas que requieren un motor externo se habilitan individualmente en perfiles de prueba.
