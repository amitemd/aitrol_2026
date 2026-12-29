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

## Hoja de ruta de producto ERP y migración nativa · 18 de diciembre de 2026

El objetivo es ofrecer un ERP ecuatoriano para comercio, distribución, servicios y salud, con los controles financieros y operativos comparados en [COMPARATIVO_ERP_MUNDIAL.md](COMPARATIVO_ERP_MUNDIAL.md). Laravel 13 se conserva como referencia ejecutable de los flujos existentes. Los nuevos flujos se desarrollan en Rust y usan esquema, contabilidad, permisos y catálogos compartidos.

La [matriz de madurez actualizada](COMPARATIVO_MADUREZ_ERP.md) evalúa 23 capacidades frente a Odoo, SAP, Dynamics, Acumatica, Oracle, Contífico, NetSuite y ERPNext. Incorpora una hoja de ruta con criterios de cierre para cotizaciones de proveedor, WMS, POS, CRM, automatización, consolidación y fabricación. Las órdenes y solicitudes ya comparten el diseño de captura de Compras. Se añadieron las referencias de precios históricos, el centro de seguimiento de abastecimiento y la generación de cotizaciones vinculadas a oportunidades.

Compras incorpora una lista unificada de facturas y liquidaciones con filtros de comprobante y destino económico, clasificación de inventario, materia prima de recetas, activos vinculados, gastos, compras mixtas y acceso a los comprobantes existentes. La regresión HTTP aprobó tanto en el esquema PostgreSQL de referencia como en la instalación nativa con nombres físicos.

Se incorporó la evaluación de proveedores basada en órdenes, recepciones y facturas vigentes. El informe mide completitud y tiempo hasta la primera recepción para orientar la selección de proveedores, y está disponible desde Reportes de Compras y Seguimiento de Abastecimiento. El comparador de ofertas registra las condiciones y precios, reserva el presupuesto mediante una adjudicación independiente y vincula el proveedor ganador con la orden resultante. Los acuerdos marco de compra incorporan cantidades, precios pactados, vigencia y liberaciones parciales con control del saldo. Las invitaciones externas, revisiones de oferta y contrato, acuerdos por valor, descuentos escalonados y evaluación contra fechas pactadas continúan como hitos de compras avanzadas.

### Línea base de migración

La auditoría del 18 de diciembre registró 1.027 entradas Laravel, inicialmente 694 con coincidencia estructural de URI y método en Axum y 333 sin coincidencia. Se reparó el generador para reconocer las rutas electrónicas, tributarias y comerciales construidas dinámicamente. Con las últimas consultas comerciales y reportes API el inventario actual registra 769 coincidencias y 258 entradas sin coincidencia automática, con 1.530 pares de métodos y patrones Rust (incluidos HEAD y destinos adicionales). El conteo inicia la comprobación funcional. [Inventario detallado](outputs/paridad-rutas-auditoria.md).

La muestra administrativa PHP obtuvo 50 de 60 casos aprobados (nueve fallos y un error), con SQLite descartable. Hay que revalidar los diez escenarios de la sección de pruebas del comparativo. El inventario de pruebas de Rust debe ejecutarse de forma independiente y las escrituras deben contrastarse con una base descartable del mismo esquema.

### Backlog priorizado y criterios de aceptación

**Frente operativo actual.** Completar primero la verificación de órdenes y solicitudes a página completa, las cuotas y liquidaciones de empleados, las rutas de retención y guía, y las notas de débito electrónicas. El siguiente cierre fiscal requiere emisión de liquidaciones de compra (03), retención sobre ese sustento, cartera y pago, RIDE y anulación fiscal de notas de débito, y firma y validación XSD íntegramente nativas. En nómina siguen el cálculo normativo de finiquito, el acta SUT, la conciliación del préstamo, el pago y el asiento. Estos cierres requieren pruebas de escrituras, permisos, bases descartables y servicios SRI simulados.

| Etapa | Entrega | Referencia | Condición de cierre | Estado inicial |
| --- | --- | --- | --- | --- |
| P0 | Auditoría reproducible de rutas, permisos, contratos JSON, interfaz y efectos en BD | SAP, Dynamics | Cada entrada es nativa y tiene evidencia por flujo o una decisión documentada para rutas de framework/desarrollo | Inventario recuperado, verificación pendiente |
| P0 | Aprobación de solicitudes y presupuestos, conversión a órdenes y liberación del compromiso | SAP | Reserva y compromiso exactos al corte, revisión independiente, aislamiento, rechazo/anulación y ausencia de duplicación | Implementado en Rust; HTTP/BD MariaDB y PostgreSQL aprobados, cotejo visual y diferencial con Laravel pendiente |
| P0 | Completar APIs de Compras, Ventas, Caja y bancos, Activos fijos, Inventarios, RR. HH., Tributario, Configuración, clientes y proveedores | Dynamics, Odoo | Contratos de API v1 y permisos/alcances verificados frente a Laravel; reintentos sin duplicados | Parcial. Catálogos de Inventarios y solicitudes de Compras incorporados y comprobados en MariaDB |
| P0 | Cerrar flujos web de documentos, catálogos, ajustes, conciliación, cartera e importaciones | Odoo, Contífico | Casos de punta a punta que incluyen escrituras, asiento, stock, descarga y reversión | Parcial |
| P0 | Validar y firmar XML SRI nativamente, completar historial, rechazo, emisión en pruebas y reintentos | Contífico, Odoo | Independencia de PHP CLI para operación fiscal, validación XSD, equivalencia de firma y referencia criptográfica, y pruebas con servicios simulados | Motor nativo con los seis comprobantes autorizados por el SRI real en certificación, consulta de vigencia, RIDE y conciliación fiscal. Pendientes validación productiva y casos fiscales especiales. |
| P0 | Aplicar/validar esquema e instalación, soporte de datos históricos y migraciones sin PHP en ejecución | SAP | Base descartable nueva restaurable, actualización histórica comprobada y relaciones/secuencias conciliadas | Parcial |
| P0 | Cierre financiero guiado, reconciliación de auxiliares y mayor; reparar los diez casos PHP de referencia | SAP | Cuentas conciliadas y cierre íntegro, pruebas reproducibles en ambos motores | Parcial |
| P0 | Seguridad de acceso directo, archivos, cookies, recuperación de acceso, auditoría y permisos por empresa | SAP, Dynamics | Prueba de dos empresas, perfiles sensibles, recuperación y restauración | Parcial |
| P1 | Punto de venta táctil con caja, turnos, múltiples medios de pago y devolución | Contífico, Odoo | Venta, stock, SRI, asiento, cobro y arqueo consistentes, reintentos seguros | Núcleo integrado en Rust con caja, ventas, cobros mixtos, referencias externas, resumen del turno, devolución, reembolso, tickets 58/80 mm, arranque sin conexión, recuperación supervisada, liquidaciones parciales/agrupadas de adquirentes, reembolsos compensados, contracargos confirmados y expedientes de disputa con evidencia, plazos, resolución y reversión vinculada a contabilidad. Pendiente validación de dispositivos y proveedores de pagos físicos. |
| P1 | Pedido de venta, reserva, preparación, entrega parcial, factura, cobro | Odoo, SAP | Cantidad, costo y estado de todos los documentos conciliados y vinculados | Pendiente |
| P1 | Lotes, números de serie, vencimientos, FEFO, conteo cíclico, reposición y mermas | Odoo, SAP, Dynamics, Oracle, Acumatica | Trazabilidad por unidad/lote, retiro y reversión con kárdex consistente; reposición según demanda, plazo, seguridad y compras abiertas | Reposición por sucursal y disponibilidad WMS integrada, con lotes, series, FEFO, conteos, ajuste y reversión. Pendientes aceptación en almacén, dispositivos físicos y carga. |
| P1 | Oportunidades, actividades, cotizaciones y cobros | Odoo, Dynamics 365, SAP, Oracle, Acumatica, Contífico | Seguir cada documento desde la oportunidad hasta la liquidación del saldo | Integrado en Rust para productos con gestión de almacén. Pendientes aceptación electrónica del cliente, productos y servicios mixtos y API pública de pedidos. |
| P1 | Campañas de seguimiento | Odoo, Dynamics 365 | Seleccionar oportunidades, asignar tareas y medir su resultado sin duplicar actividades | El CRM permite filtrar y revisar lotes de hasta 100 oportunidades. Pendientes automatización por eventos, consentimiento y gestión de bajas por canal. |
| P1 | Portales de cliente, proveedor y contador; tablero de pendientes por rol | Odoo, Contífico, Dynamics | Identidad, acceso a documentos, estados de cuenta y tareas por empresa | Parcial |
| P1 | Salud. Completar paridad de Ambulatorio y Hospitalización, medicación segura, resultados y expediente | Aitrol, comparativo hospitalario | Atención integral, cuenta por pagador, datos clínicos cifrados, validación de permisos y circulación de documentos | Parcial |
| P2 | Fabricación ligera, listas de materiales, órdenes, consumos, desperdicio, calidad y MRP | Odoo, SAP, Dynamics | Producción y costeo conciliados con inventario y contabilidad | Integrada en escenarios verificados. Recetas, órdenes, planificación multinivel, compras programadas con recepciones parciales, centros, jornadas, capacidad, ejecución, inspección, consumos e ingresos parciales, costos reales de conversión, merma, cierre y reversión contable verificados. Pendientes aceptación en planta, carga y trazabilidad de lotes y series del WMS. |
| P2 | Multimoneda, revaluación, intercompañía y consolidación, planificación financiera | SAP, Dynamics | Saldos convertidos, diferencias y eliminaciones conciliados | Parcial. Consolidación multiempresa, moneda de presentación y presupuestos financieros por cuenta y centro de costos con ejecución real y comparación interanual. Pendientes operación y revaluación de divisas, dimensión de sucursal y planificación financiera avanzada. |
| P2 | Proyectos, servicios, mantenimiento preventivo, evaluación de proveedores y RR. HH. ampliado | Odoo, SAP, Dynamics, Acumatica, Oracle | Costos, trabajo, contratos y responsables relacionados con el ERP | Parcial. Evaluación de proveedores con compras, completitud de órdenes y duración hasta primera recepción incorporada. |
| P2 | Integraciones, webhooks, BI, flujos y aprobación configurable, Vicky con referencias y confirmación | Dynamics, SAP | Contratos, permisos, trazas, reintentos y respuestas verificables con fuentes de datos autorizadas | Parcial |
| P3 | Calidad operativa: carga, concurrencia, observabilidad, recuperación, despliegue y aceptación | SAP, Dynamics | p50/p95/p99, errores, aislamiento, recuperación, respaldo y piloto aceptado | Pendiente |

### Frentes pendientes de coincidencia HTTP

El inventario generado permite dividir las 258 entradas aún sin coincidencia automática por módulo. Cada fila remite al detalle de rutas y controladores en el [inventario HTTP](outputs/paridad-rutas-auditoria.md). La última entrega incorpora 16 entradas de Compras y 14 de Ventas, incluidas consultas de documentos, creación de órdenes y reportes.

| Frente | API v1 | Web/otras | Total | Siguiente alcance de comprobación |
| --- | ---: | ---: | ---: | --- |
| Ventas | 17 | 28 | 45 | Escrituras de cotizaciones, documentos, recurrencias, cobro, firma fiscal, ajustes y retenciones |
| Tributario | 40 | 1 | 41 | Preparación, transiciones, exportación, nómina anual y constancias con token y equivalencia de importes |
| Compras | 14 | 11 | 25 | Escrituras de documentos, recepciones, devoluciones y retenciones, cotejo y anulaciones API |
| Caja y bancos | 38 | 0 | 38 | API de cuentas, movimientos, transferencias, cierres, extractos, conciliación y reversas |
| Activos fijos | 34 | 0 | 34 | API de catálogos, activos, mantenimiento, adquisiciones, depreciación y reportes |
| Inventarios | 10 | 3 | 13 | API de existencias, movimientos, ajustes, kárdex y exportaciones, con contabilización y trazabilidad |
| Hospitalización | 0 | 11 | 11 | Revisar formularios, permisos, firma/impresión y transiciones clínicas equivalentes |
| Proveedores | 11 | 0 | 11 | Cartera, documentos, reportes y pagos mediante API |
| Usuarios | 5 | 0 | 5 | API de administración y generación/reenvío de invitaciones |
| Configuraciones | 0 | 4 | 4 | Completar formularios, dependencias y opciones pendientes |
| Ambulatorio | 0 | 4 | 4 | Verificar ficha, permisos, archivos, recuperación y alias nativos |
| Clientes | 4 | 0 | 4 | Completar cartera, documentos y API |
| Transversales y framework | 0 | 23 | 23 | Recuperación de contraseña, acceso, sesiones, auditoría, asistente, recursos estáticos y alias |
| **Total** | **173** | **85** | **258** | Diferencias estructurales a revisar, migrar o justificar por flujo |


### Orden de ejecución

1. Completar progresivamente P0 por módulo. Cada incorporación actualiza la matriz de paridad y el estado con evidencia HTTP, base de datos e interfaz donde corresponda.
2. Incorporar P1 con los servicios nativos financieros, fiscales y de inventario ya estabilizados.
3. Introducir P2 con migraciones compatibles y escenarios de consolidación, fabricación e integración.
4. Validar P3 sobre datos equivalentes y una instalación descartable antes de cambiar el motor operativo.

### Definición de migración completa

- Inventario reproducible con todas las entradas de negocio cubiertas y los destinos de framework/desarrollo evaluados según su uso.
- Mismas reglas, validaciones, permisos, interfaz esencial, documentos, escrituras relacionadas y efectos contables que la referencia en casos existentes.
- API, tareas, colas, importaciones, recursos, documentos fiscales y clínicos ejecutables en Rust sin necesidad de Laravel o PHP en la instalación operativa.
- Instalación nueva, actualización de datos históricos, respaldo y recuperación verificados en bases descartables.
- Ausencia de accesos cruzados y escrituras duplicadas en la matriz de pruebas acordada; resultados correctos bajo concurrencia.
- Pruebas de aceptación, rendimiento y recuperación medidas antes de sustituir el motor operativo.

El estado de cada entrega se revisará contra estos criterios y se registrará en [MIGRATION_STATUS.md](MIGRATION_STATUS.md) y [MIGRATION_PARITY_MATRIX.md](MIGRATION_PARITY_MATRIX.md).

## Orden de ejecución vigente y condiciones para alcanzar 10/10

El cierre de cada frente requiere funcionalidad integrada, permisos y aislamiento de empresas, pruebas de movimientos y sus reversiones cuando corresponda, interfaz utilizable y evidencia reproducible de su operación. Las actividades de homologación externa y de aceptación en una instalación real deben contar con evidencia del entorno correspondiente. Se continuará con el siguiente frente tras cerrar los requisitos verificables del anterior y documentar las dependencias externas pendientes.

| Orden | Frente | Condiciones pendientes de cierre |
| --- | --- | --- |
| 1 | Migración a Rust | Paridad estructural de las 1.070 entradas históricas, Ambulatorio servido por Rust e instalación/restablecimiento nativos contrastados con la referencia. Cola de mantenimiento, importaciones persistentes, programación de recurrencias, respaldo y recuperación de la base y consola de menú, usuarios y GeoNames verificados en PostgreSQL descartable. Registro de las 143 migraciones de referencia, probado desde las revisiones 1, 2, 3, 10, 19, 40, 50, 74, 76, 83, 85, 92, 115, 133, 134, 135, 136, 137, 139, 141 y 142, con datos contables, clínicos, identidad, inventario, tenencia, configuración personalizada y operaciones de fabricación. Respaldo integral de base y archivos privados verificado en dos clústeres descartables. 24 regresiones de negocio, administración y salud aprobadas en PostgreSQL, incluidas las opciones de menú, contexto operativo y contabilidad. Completar cotejo funcional y visual de extremo a extremo, rendimiento, seguridad y aceptación operativa. |
| 2 | Integración SRI | Seis comprobantes certificados en ambiente de pruebas. Guías de custodia externa por consignación sin ICE, exhibición, demostración y documento aduanero verificadas con inventario y asiento en PostgreSQL. Liquidaciones de compra integradas en el cálculo preliminar de IVA y el papel ATS. Reembolso de gastos nacionales a empleados con comprobantes originales autorizados, XML 1.1.0, asiento, pago, reversión, RIDE y ATS verificado sobre PostgreSQL con firma sintética y SRI simulado. Completar otros sustentos y supuestos especiales, su certificación externa, comprobaciones de conciliación y aceptación operativa. |
| 3 | POS | Terminal por HTTPS con arranque sin conexión, catálogo y cola cifrados, acceso local, constancia provisional, existencias reservadas y sincronización idempotente probados en PostgreSQL y Edge. Conciliación supervisada de ventas de efectivo de turnos cerrados y anteriores. Capturas de tarjeta por cobrar al adquirente, liquidaciones parciales y agrupadas, comisiones, deducciones sustentadas, abono neto, conciliación y reversión, cancelación de captura, reembolso bancario y compensado de notas de crédito, contracargos y expedientes previos al débito con evidencia, plazos, resolución y reapertura verificados en PostgreSQL con permisos, aislamiento, idempotencia, partida doble y reportes. Completar integración y certificación de proveedores de pago, pruebas físicas de impresión y dispositivos, certificación de los casos fiscales históricos y aceptación operativa. |
| 4 | MRP | Planificación multinivel por fecha y bodega, rendimiento, merma, producción prevista, compras programadas con recepciones parciales, capacidad, ejecución real y reprogramación auditada. Consumos e ingresos parciales, asignación de mano de obra e indirectos desde partidas contables, calidad acumulada, cierre con producción en proceso en cero, reversiones y control contable verificados en PostgreSQL. Requisitos funcionales del frente implementados. Trazabilidad y disponibilidad WMS integradas. Pendientes aceptación en planta y prueba de carga. |
| 5 | Proyectos | Expedientes, tareas, responsables, dependencias, recursos, capacidad, presupuestos versionados, tiempos aprobados, documentos comerciales, compromisos, factura de horas con XML, asignación de costos reales, entrega y devolución de materiales, asientos y rentabilidad por centro de costo verificados en PostgreSQL. Requisitos funcionales implementados. Pendientes aceptación operativa y pruebas de carga. |
| 6 | WMS | Ubicaciones, lotes y series, caducidades, calidad y cuarentena, recepción, reubicación, FEFO, devolución, pedidos y reservas, escaneo de preparación, empaque, despacho parcial y total con factura y conciliación de stock y partida doble verificados en PostgreSQL. Conteos cíclicos, ajuste, reversión contable y disponibilidad en MRP y reposición verificados. Cierre funcional en los escenarios probados. Pendientes dispositivos físicos, carga y aceptación. |
| 7 | BI y consolidación financiera | Consolidación nativa por grupos, perímetro y participación, correspondencias de cuentas, moneda de presentación con tasas históricas, eliminaciones parciales, ajustes y reversiones, cinco estados y publicación controlada. La planificación financiera incorpora presupuesto mensual por cuenta y centro, revisiones, aprobación, ejecución real y comparación interanual con exportación. Pendientes BI por sucursal, operación y revaluación de divisas y escenarios avanzados de consolidación. |
| 8 | Comercio electrónico y portales | Catálogo publicado, carrito, pedidos, cobro seguro, pedidos e inventario sincronizados, portales de clientes y proveedores, acceso segregado y trazabilidad de las operaciones. |

La auditoría del 21 de diciembre de 2026 registra 2.233 pares nativos y 1.070 de 1.071 entradas históricas coincidentes. La entrada restante, `/_boost/browser-logs`, pertenece a las herramientas de desarrollo. La paridad HTTP de negocio alcanza 1.070/1.070 coincidencias estructurales. El cierre funcional y operativo de la migración continúa.
