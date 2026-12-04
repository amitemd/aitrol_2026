# Fases de migración de Aitrol

| Fase | Entrega y condición para cerrarla |
| --- | --- |
| 0 | Inventariar rutas, acciones, dependencias, catálogos, trabajos e integraciones. Revisar candidatos y alias. |
| 1 | Alinear PostgreSQL, contexto, sesión, autenticación, permisos, rutas de entrada y recursos. |
| 2 | Comparar layout, dashboard, navegación, formularios, Select2 y diálogos con las mismas condiciones. |
| 3 | Completar altas y cambios de usuarios, roles, empresas, sucursales, personas y sus permisos. |
| 4 | Verificar contabilidad, caja, bancos, cierres, conciliaciones y estados de cuenta con los mismos movimientos en ambos sistemas. |
| 5 | Completar ventas, compras, devoluciones, retenciones e inventario. Confirmar transacciones, anulaciones y trazabilidad de punta a punta. |
| 6 | Completar consultas y escrituras clínicas sobre PostgreSQL. Verificar permisos, agendas, recepciones, camas y documentos. |
| 7 | Comparar exportaciones, impresiones, documentos y servicios externos de prueba. |
| 8 | Verificar colas, reintentos, cancelación, recuperación y tareas programadas. |
| 9 | Preparar la transferencia histórica con relaciones, secuencias, lotes, reanudación y cotejo de resultados. |
| 10 | Completar auditoría HTTP, visual y de efectos de negocio por ruta. |
| 11 | Medir sobre datos equivalentes y ejecutar pruebas de concurrencia y aislamiento. |
| 12 | Revisar el despliegue y obtener la aceptación antes de sustituir Laravel. |

La matriz generada inicia la fase 0. La siguiente entrega debe revisar la entrada, el contexto de sucursal y las preferencias del panel, con las mismas sesiones y datos de dos empresas en entornos aislados.
