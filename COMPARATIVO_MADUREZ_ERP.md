# Aitrol 2026 · Comparativo de capacidades y madurez ERP

## Evaluación funcional · 29 de diciembre de 2026

**Aitrol alcanza 38 de 46 puntos (8,26/10).** En el corte anterior obtuvo 36 (7,83/10). La diferencia procede del enlace entre oportunidad, cotización y pedido de almacén (+1) y de las campañas internas de seguimiento comercial (+1). De las 23 capacidades, 17 tienen un flujo integrado, cuatro son parciales y dos quedan pendientes.

[Abrir la matriz interactiva, filtrar diferencias e imprimir o exportar a CSV](outputs/comparativo-erp-aitrol-2026.html)

| Solución | Puntos de 46 | Nota sobre 10 | Puntos que Aitrol aún debe cubrir en los rubros donde el referente tiene ventaja |
| --- | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 8 |
| Microsoft Dynamics 365 | 44 | 9,57 | 8 |
| Acumatica | 41 | 8,91 | 7 |
| SAP | 41 | 8,91 | 6 |
| Oracle Fusion Cloud | 41 | 8,91 | 6 |
| Aitrol 2026 | 38 | 8,26 | — |
| Siigo Contífico | 23 | 5,00 | 2 |

Cada capacidad tiene el mismo peso. Un flujo integrado o documentado suma dos puntos, una cobertura parcial o complementaria suma uno y una función pendiente o sin evidencia suficiente suma cero. La nota es la suma multiplicada por 10 y dividida por 46. Para calcular la última columna se suman solo las diferencias a favor del referente en cada capacidad. Por ejemplo, Contífico obtiene menos puntos totales, pero aventaja a Aitrol en portales y API según esta matriz.

Las notas externas conservan la evaluación documental del 18 de diciembre, incluida su selección de aplicaciones complementarias. El 29 se contrastaron las seis prácticas siguientes en las fuentes de cada fabricante. Las notas son estimaciones internas. No se instalaron los seis productos ni se evaluaron licencias, costos, rendimiento bajo carga o soporte. La comparación favorece la amplitud de módulos. No mide la idoneidad de cada producto para una empresa concreta de Ecuador.

### Qué se tomó de cada sistema

| Referencia consultada | Práctica | Aplicación en Aitrol Rust |
| --- | --- | --- |
| [Odoo 19](https://www.odoo.com/documentation/19.0/applications/marketing/marketing_automation.html) | Filtros de audiencia y actividades de campaña | Selección por etapa, origen, responsable y fecha prevista. El equipo revisa la lista antes de programar. |
| [Microsoft Dynamics 365 Sales](https://learn.microsoft.com/en-us/dynamics365/sales/create-quick-campaign-using-app-marketing-sales) | Creación de actividades por destinatario | Una tarea de agenda por oportunidad, con resultado, responsable y conteos de cumplimiento. |
| [Acumatica](https://beacon.acumatica.com/r/Customer-Relationship-Management-Guide/CRM-Introduction-to-Customer-Relationship-Management) | Conversión de cotización comercial en pedido | El vendedor abre un borrador de pedido con cliente, cantidades y precios tomados de la propuesta. |
| [SAP Sales Cloud](https://help.sap.com/docs/sap-cloud-for-customer/solution-guide-for-sap-sales-cloud/sales-quote-document-flow) | Documentos relacionados con una cotización | Desde la oportunidad se puede abrir el pedido y cada factura vinculada al despacho. |
| [Oracle CPQ](https://docs.oracle.com/en/cloud/saas/configure-price-quote/faicp/get-started-with-quotes-and-orders.html) | Revisión de cotizaciones y pedidos | El sistema valida la revisión vigente al crear y al confirmar. Impide sustituir la propuesta con un pedido activo. |
| [Siigo Contífico](https://contifico.portaldeclientes.siigo.ec/basedeconocimiento/consultar-cotizaciones-tipo-cliente/) | Seguimiento de proformas de cliente y facturación | La ficha muestra el estado de la cotización, el saldo y el cobro autorizado desde la factura. |

El flujo integrado se circunscribe a cotizaciones cuyos productos están habilitados para gestión de almacén. La confirmación del pedido sigue en manos del operador. Los servicios y documentos mixtos requieren su flujo comercial habitual. Las campañas generan tareas internas para un máximo de 100 oportunidades por ejecución. El resultado de la oportunidad se muestra como seguimiento, sin atribuir la venta a la campaña.

### Qué falta para los ocho puntos restantes

| Prioridad | Capacidad | Brecha | Criterio para cerrar la brecha |
| --- | --- | ---: | --- |
| 1 | Portales de clientes y proveedores | 2 | Cada contraparte puede consultar sus documentos y saldos, aceptar propuestas y descargar comprobantes con pruebas de aislamiento entre empresas. |
| 1 | API e integraciones | 1 | Contratos versionados de pedido, despacho y cobro, eventos reintentables y pruebas de compatibilidad y duplicados. |
| 2 | Comercio electrónico | 2 | Carrito, precio y existencias por bodega, pago confirmado, factura, despacho y devolución conciliada de extremo a extremo. |
| 2 | Automatización comercial | 1 | Secuencias con disparadores, consentimiento, bajas, límites de contacto y medición por canal. |
| 2 | Multimoneda y consolidación | 1 | Operaciones en divisas, diferencias de cambio, revaluación, reversión y cierre conciliado. |
| 3 | Analítica y automatización | 1 | Indicadores por sucursal, escenarios y navegación al documento que permita cuadrar cada importe con el mayor. |

Para evaluar la implantación internacional se necesitan además ensayos de carga con volúmenes reales, recuperación desde respaldos, aceptación de usuarios y validación fiscal por jurisdicción. Esas pruebas quedan fuera del índice.

## Historial de evaluaciones

Las cifras y los gráficos de los apartados siguientes corresponden a cortes anteriores.

## Planificación financiera e inteligencia empresarial

Aitrol incorpora en Rust escenarios presupuestarios anuales por cuenta auxiliar y centro de costos, importes mensuales, aprobación con permisos, revisiones de planes aprobados, comparación contra el diario y los mismos meses del ejercicio anterior, análisis de desviaciones, indicadores y exportación CSV. Las pruebas HTTP en PostgreSQL con nombres lógicos y físicos aprobaron; también la actualización y la instalación desde cero de la revisión 144. El criterio de inteligencia empresarial continúa parcial hasta completar el análisis contable por sucursal y las dimensiones y escenarios avanzados. Se mantiene la calificación documentada de **36/46 puntos (7,83/10)**.

## Mejora de Compras · 21 de diciembre de 2026

Aitrol integra facturas y liquidaciones en una lista común de Compras, con permisos de documento, clasificación por destino, compras mixtas, paginación y acceso a sus documentos y asientos originales. Esta mejora profundiza la capacidad de compras a pago, que ya tenía dos puntos. La valoración global se mantiene en **36/46 (7,83/10)**.

## Avance de consolidación financiera · 21 de diciembre de 2026

Se incorporaron grupos multiempresa, plan de cuentas consolidado, equivalencias, eliminaciones intercompañía parciales, ajustes y reversiones, moneda de presentación y estados consolidados auditables. La prueba HTTP de PostgreSQL verificó los balances USD y EUR y la participación no controladora. La calificación funcional global se mantiene en **36/46 puntos (7,83/10)**. El criterio de multiempresa, multimoneda y consolidación sigue parcial mientras se completan la operación financiera en divisas, revaluaciones y escenarios avanzados. El criterio de inteligencia empresarial y planificación financiera también sigue parcial.

## Calificación actual · gestión de almacenes · 21 de diciembre de 2026

Aitrol completa el criterio funcional de WMS con ubicación y trazabilidad por lote y serie, FEFO, calidad, preparación, reservas, despacho, conteos cíclicos, ajustes y reversiones contables, y disponibilidad en planificación y reposición. La regresión integral de PostgreSQL aprobó en 64,90 s. El índice cuenta con 16 capacidades integradas, cuatro parciales y tres pendientes.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 22,2 % | 10 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 22,7 % | 10 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 23,3 % | 10 |
| SAP | 41 | 8,91 | 89,1 % | 19,5 % | 8 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 19,5 % | 8 |
| Acumatica | 41 | 8,91 | 89,1 % | 22,0 % | 9 |
| ERPNext | 41 | 8,91 | 89,1 % | 17,1 % | 7 |
| **Aitrol 2026** | **36** | **7,83** | **78,3 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 8,7 % | 2 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **21,7 %** | **10** |

[Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html) · [Gráfico actualizado](outputs/estado-erp-grafico.png) · [Hoja de ruta](MIGRATION_ROADMAP.md). Se conserva la evaluación documentada de los referentes. La cobertura funcional y la madurez de implantación se verifican con criterios diferenciados.

## Calificación actual · proyectos y rentabilidad · 21 de diciembre de 2026

Aitrol completa el criterio funcional de proyectos con planificación de tareas, capacidad, presupuestos, horas, facturación, contabilización de costos reales, consumo y devolución de materiales y rentabilidad conciliada con el centro de costo. La regresión PostgreSQL aprobó en 24,89 s. El índice alcanza 15 capacidades integradas, cinco parciales y tres pendientes sobre la misma escala de 46 puntos.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 24,4 % | 11 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 25,0 % | 11 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 25,6 % | 11 |
| SAP | 41 | 8,91 | 89,1 % | 22,0 % | 9 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 22,0 % | 9 |
| Acumatica | 41 | 8,91 | 89,1 % | 24,4 % | 10 |
| ERPNext | 41 | 8,91 | 89,1 % | 19,5 % | 8 |
| **Aitrol 2026** | **35** | **7,61** | **76,1 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 8,7 % | 2 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **23,9 %** | **11** |

[Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html) · [Gráfico actualizado](outputs/estado-erp-grafico.png) · [Hoja de ruta](MIGRATION_ROADMAP.md). El índice de cobertura funcional conserva las evaluaciones documentadas de los referentes. La madurez operativa exige aceptación y pruebas de carga.

## Evaluación anterior · producción parcial y costos reales · 21 de diciembre de 2026

Aitrol completa el criterio de fabricación en la escala de cobertura funcional con consumo parcial, capacidad y ejecución, asignación de costos reales de mano de obra e indirectos, ingresos de productos terminados, control acumulado de calidad, cierre de producción en proceso y reversiones conciliadas con inventario y contabilidad. La regresión PostgreSQL aprobó en 50,82 s. El sistema cuenta con 14 capacidades integradas, cinco parciales y cuatro pendientes. Se conserva la valoración documentada de los ocho referentes y se recalculan las brechas sobre los mismos 46 puntos posibles.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 28,9 % | 13 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 29,5 % | 13 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 30,2 % | 13 |
| SAP | 41 | 8,91 | 89,1 % | 26,8 % | 11 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 26,8 % | 11 |
| Acumatica | 41 | 8,91 | 89,1 % | 29,3 % | 12 |
| ERPNext | 41 | 8,91 | 89,1 % | 24,4 % | 10 |
| **Aitrol 2026** | **33** | **7,17** | **71,7 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 8,7 % | 2 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **28,3 %** | **13** |

[Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html) · [Gráfico de cobertura y brecha](outputs/estado-erp-grafico.png) · [Hoja de ruta](MIGRATION_ROADMAP.md). La puntuación mide alcance funcional verificado. La madurez de implantación incluye aceptación operativa, carga y los controles pendientes documentados en cada frente.

## Actualización de fabricación · 21 de diciembre de 2026

Aitrol incorporó el plan MRP multinivel por fecha, bodega y material con cálculo de subensambles, rendimiento, merma, saldo proyectado y acceso directo a las propuestas de fabricación y compra. Añadió órdenes de compra programadas, saldo de recepción parcial, reprogramación auditada y consideración del estado de aprobación. Los centros de trabajo disponen de calendario por sucursal, operaciones de receta, reserva de capacidad sin solapamientos, reprogramación y control del tiempo real de ejecución. La regresión nativa PostgreSQL verificó dos niveles y dos bodegas, recepciones posteriores, secuencias de trabajo, aislamiento, movimientos y conservación de la partida doble. El frente de fabricación conserva su punto parcial hasta completar producción parcial y costos de conversión. La calificación comparable se mantiene en 32 de 46 puntos (6,96/10).

## Actualización del POS · 21 de diciembre de 2026

La capacidad POS ya evaluada incorpora arranque sin conexión, recuperación supervisada de ventas y liquidación bancaria de cobros por tarjeta con conciliación, comisiones, deducciones sustentadas, reversiones y reembolsos vinculados a notas de crédito. Los nuevos ajustes permiten reembolsos parciales compensados y contracargos confirmados con su principal, comisiones, cartera y débitos bancarios, además del seguimiento de disputas con plazos, evidencia, resolución y reapertura vinculados a la captura original. Se validaron la partida doble y los efectos en el estado de situación financiera y flujo de caja sobre PostgreSQL descartable. Se mantienen los 32 puntos de 46 (6,96/10) de la matriz comparativa porque estas mejoras profundizan una capacidad que ya tenía los dos puntos de cobertura. La madurez operativa completa requiere los casos pendientes identificados en la [hoja de ruta](MIGRATION_ROADMAP.md).

## Evaluación anterior sobre 10 · Fabricación y MRP

Corte al 20 de diciembre de 2026, hora de Ecuador. Se mantienen los 23 criterios y 46 puntos posibles. La nueva fabricación nativa suma un punto al incorporar recetas versionadas, órdenes, necesidades de materiales por bodega, inspección de calidad, consumo valorizado, merma y reversión contable. El nivel integrado requiere capacidad, recursos, costo de conversión, entregas parciales y planificación multinivel. Se conserva la evaluación documentada del 18 de diciembre de los referentes.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 31,1 % | 14 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 31,8 % | 14 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 32,6 % | 14 |
| SAP | 41 | 8,91 | 89,1 % | 29,3 % | 12 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 29,3 % | 12 |
| Acumatica | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| ERPNext | 41 | 8,91 | 89,1 % | 26,8 % | 11 |
| **Aitrol 2026** | **32** | **6,96** | **69,6 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 8,7 % | 2 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **30,4 %** | **14** |

Aitrol cuenta con 13 capacidades integradas, seis parciales y cuatro pendientes. La prueba de fabricación aprobó con inventario y partida doble, incluidos costo del producto terminado, merma extraordinaria, reversión y reintentos. Esta calificación representa alcance funcional documentado sobre la misma escala de las entregas previas. Las referencias de fabricación son las [listas de materiales de Odoo](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/basic_setup/bill_configuration.html), la [finalización de órdenes de Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/supply-chain/production-control/report-production-orders-as-finished), la [planificación de producción de Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/supply-chain/master-planning/planning-optimization/production-planning) y la [descripción de alcance de SAP Cloud ERP](https://help.sap.com/doc/7c9e0bbbd1664c2581b2038a1c7ae4b3/2608.500/en-US/FSD_CE2608.pdf#page=133).

[Gráfico estadístico actualizado](outputs/estado-erp-grafico.png) · [Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html).

## Calificación actual sobre 10 · certificación SRI y punto de venta

Corte al 20 de diciembre de 2026, hora de Ecuador. Se mantienen los 23 criterios y 46 puntos posibles. Aitrol acredita dos puntos en fiscalidad electrónica tras recibir autorización real del SRI de certificación para los seis tipos de comprobantes, y dos puntos en el núcleo funcional del POS por la cobertura de caja, ventas, inventario, cobros, referencias de terminal, devolución, reembolso, tickets y recuperación de ventas ante cortes de red. La conexión directa con un adquirente específico, el arranque sin red y la prueba de dispositivos físicos forman parte de la validación operativa y ampliaciones del POS. Se conserva la evaluación documentada del 18 de diciembre para los ocho referentes.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 33,3 % | 15 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 34,1 % | 15 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 34,9 % | 15 |
| SAP | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| Acumatica | 41 | 8,91 | 89,1 % | 34,1 % | 14 |
| ERPNext | 41 | 8,91 | 89,1 % | 29,3 % | 12 |
| **Aitrol 2026** | **31** | **6,74** | **67,4 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 13,0 % | 3 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **32,6 %** | **15** |

El índice pasa de 29/46 a 31/46, con 13 capacidades integradas, cinco parciales y cinco pendientes. Seis comprobantes del SRI real de pruebas obtuvieron autorización y se generaron sus RIDE. Se validó la contingencia del POS en Edge y los registros y saldos asociados en PostgreSQL descartable. La evidencia fiscal se conserva en el directorio de homologación local y en el estado de migración.

[Gráfico estadístico actualizado](outputs/estado-erp-grafico.png) · [Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html).


## Calificación sobre 10 · punto de venta y recepción fiscal

Corte de Aitrol al 20 de diciembre de 2026. Se conserva la evaluación documentada del 18 de diciembre de los ocho referentes y la misma escala de 23 capacidades, con dos puntos para flujo integrado, uno para parcial y cero para pendiente. El POS minorista de Aitrol pasa de cero a un punto por la primera versión operativa con caja abierta, inventario, pagos combinados, factura y contabilidad. La fiscalidad incorpora seis comprobantes emitidos, cuatro categorías recibidas, consulta oficial de vigencia, conciliación de anulaciones, RIDE de retenciones, guías de devolución y distribución contable parcial. Conserva un punto en esta escala hasta verificar la operación con el SRI real y completar los casos fiscales especializados.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 37,8 % | 17 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 36,4 % | 16 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 37,2 % | 16 |
| SAP | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| Acumatica | 41 | 8,91 | 89,1 % | 34,1 % | 14 |
| ERPNext | 41 | 8,91 | 89,1 % | 31,7 % | 13 |
| **Aitrol 2026** | **29** | **6,30** | **63,0 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 21,7 % | 5 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **37,0 %** | **17** |

La integración HTTP en PostgreSQL descartable comprobó la venta de USD 12,50, los cobros de USD 5,00 y USD 7,50, el cambio de USD 5,00, la salida valorizada de inventario, las dos formas de pago del XML, el reintento idempotente y el equilibrio de los asientos. También comprobó la recepción de una nota de crédito por USD 5,00, su asiento contra la factura, la descarga, la autorización simulada y el aislamiento de ambas empresas. La segunda iteración añade consumidor final, historial, ticket imprimible, devolución con nota fiscal aplicada y reembolso por caja y banco. Se mantiene la calificación parcial de POS, con contingencia sin conexión, terminales e impresoras físicas y validación operativa pendientes.

[Gráfico estadístico](outputs/estado-erp-grafico.png) · [Matriz interactiva](outputs/comparativo-erp-aitrol-2026.html).

Corte de evaluación: 18 de diciembre de 2026. Referentes: Odoo 19, SAP Business One y SAP Cloud ERP, Microsoft Dynamics 365, Acumatica, Oracle Fusion Cloud y Siigo Contífico.

## Calificación sobre 10 · reposición planificada

[Gráfico estadístico](outputs/estado-erp-grafico.png) · [Matriz interactiva y catálogo combinado](outputs/comparativo-erp-aitrol-2026.html).

Se mantiene el catálogo de 23 capacidades, con un máximo de 46 puntos. La calificación sobre 10 equivale a puntos obtenidos ÷ 46 × 10. Aitrol incorpora la reposición por sucursal y producto, con reglas de mínimos, objetivo, seguridad, plazo y múltiplos, consumo de 30, 60 o 90 días, compras confirmadas y pendientes, generación controlada de órdenes con permisos y trazabilidad. Por ello, la capacidad de previsión y reposición pasa de parcial a integrada en el índice funcional.

| ERP | Puntos de 46 | Calificación sobre 10 | Cobertura | Brecha relativa de Aitrol | Puntos faltantes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Odoo | 45 | 9,78 | 97,8 % | 40,0 % | 18 |
| Microsoft Dynamics 365 | 44 | 9,57 | 95,7 % | 38,6 % | 17 |
| Oracle NetSuite | 43 | 9,35 | 93,5 % | 39,5 % | 17 |
| SAP | 41 | 8,91 | 89,1 % | 34,1 % | 14 |
| Oracle Fusion | 41 | 8,91 | 89,1 % | 34,1 % | 14 |
| Acumatica | 41 | 8,91 | 89,1 % | 36,6 % | 15 |
| ERPNext | 41 | 8,91 | 89,1 % | 34,1 % | 14 |
| **Aitrol 2026** | **28** | **6,09** | **60,9 %** | — | — |
| Siigo Contífico | 23 | 5,00 | 50,0 % | 26,1 % | 6 |
| **Catálogo combinado de ocho referentes** | **46** | **10,00** | **100 %** | **39,1 %** | **18** |

Aitrol avanza de 5,87 a 6,09 sobre 10, con once capacidades integradas, seis parciales y seis pendientes. La distancia al mejor alcance combinado es de 3,91 puntos sobre 10. El índice compara cobertura documentada. La madurez de implantación, escalabilidad, disponibilidad, rendimiento y experiencia de uso requiere mediciones específicas.

El nuevo plan aplica consumo histórico de salidas de inventario, excluyendo ajustes, traslados, el día en curso y ventas anuladas. Calcula la demanda durante el plazo mediante el promedio del intervalo elegido y el punto de pedido como máximo del mínimo configurado y la suma de seguridad y demanda durante el plazo. Los pedidos pendientes reducen nuevas solicitudes, y el múltiplo redondea la cantidad sugerida. La orden se genera mediante confirmación del operador y las aprobaciones existentes. Quedan pendientes la previsión estacional, las fechas estimadas de llegada y la automatización de reposición sin intervención. Referencias: [Odoo 19](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/warehouses_storage/replenishment/reordering_rules.html), [Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/supply-chain/master-planning/safety-stock-journal), [Oracle](https://docs.oracle.com/en/cloud/saas/supply-chain-and-manufacturing/26a/faurp/policy-assignment-sets.html), [Acumatica](https://beacon.acumatica.com/r/Implementation-Guide/Implementing-Order-Management/Replenishment-for-Stock-Items/Configuration-of-Replenishment-Demand-Forecast-Model).

## Evaluación anterior: acuerdos marco y objetivo de catálogo combinado

[Consultar gráfico actualizado](outputs/estado-erp-grafico.png) · [Explorar matriz interactiva](outputs/comparativo-erp-aitrol-2026.html).

La capacidad de acuerdos marco pasa de pendiente a integrada en Laravel y Rust. Comprende captura de proveedor, productos y cantidades negociadas, precios e impuestos pactados, vigencia, activación y cierre, generación parcial de órdenes, control del saldo disponible, historial bidireccional y reglas existentes de aprobación de compras. El rechazo o la anulación de una orden libera las cantidades. Permanecen pendientes los contratos por valor, escalas de precio, modificaciones versionadas y colaboración externa.

| Referente | Puntos de 46 | Cobertura funcional | Puntos faltantes | Brecha relativa | Capacidades por alcanzar |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Aitrol 2026** | **27** | **58,7 %** | — | — | — |
| Odoo | 45 | 97,8 % | 19 | 42,2 % | 13 |
| Dynamics 365 | 44 | 95,7 % | 18 | 40,9 % | 12 |
| Oracle NetSuite | 43 | 93,5 % | 18 | 41,9 % | 12 |
| SAP | 41 | 89,1 % | 15 | 36,6 % | 12 |
| Oracle Fusion | 41 | 89,1 % | 15 | 36,6 % | 12 |
| Acumatica | 41 | 89,1 % | 16 | 39,0 % | 12 |
| ERPNext | 41 | 89,1 % | 15 | 36,6 % | 11 |
| Siigo Contífico | 23 | 50,0 % | 6 | 26,1 % | 5 |
| **Catálogo combinado de los ocho referentes** | **46** | **100 %** | **19** | **41,3 %** | **13** |

El catálogo combinado toma el mejor puntaje documentado en cada una de las 23 capacidades entre los ocho referentes. Aitrol pasa de 25/46 (54,3 %) a 27/46 (58,7 %), un incremento de 4,3 puntos porcentuales sobre la misma base. Tiene diez capacidades integradas, siete parciales y seis pendientes. La paridad funcional del catálogo combinado requeriría recuperar los 19 puntos restantes. Alcanzarla permitirá efectuar una evaluación detallada de automatización, rendimiento, facilidad de uso, escalabilidad y especialización ecuatoriana.

Se corrigieron las calificaciones anteriores de Acumatica, NetSuite y ERPNext en acuerdos marco de uno a dos puntos al confirmar su liberación de órdenes en documentación oficial. Se mantienen todas las demás evaluaciones de los referentes. Fuentes: [Odoo](https://www.odoo.com/documentation/18.0/applications/inventory_and_mrp/purchase/manage_deals/blanket_orders.html), [Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/supply-chain/procurement/purchase-agreements), [SAP](https://help.sap.com/doc/e2048712f0ab45e791e6d15ba5e20c68/2020/en-US/FSD_OP2020_latest.pdf#page=146), [Oracle](https://docs.oracle.com/en/cloud/saas/procurement/25d/oaprc/blanket-purchase-agreement-lines.html), [Acumatica](https://beacon.acumatica.com/r/Order-Management-Guide/Processing-Blanket-Purchase-Orders), [NetSuite](https://docs.oracle.com/en/cloud/saas/netsuite/ns-online-help/section_4077867135.html) y [ERPNext](https://docs.frappe.io/erpnext/blanket-order).

## Evaluación anterior de 23 capacidades · cotizaciones generadas desde CRM

[Consultar gráfico de brechas](outputs/estado-erp-grafico.png) y [reporte interactivo](outputs/comparativo-erp-aitrol-2026.html).

Aitrol incorpora la captura de cotizaciones desde la oportunidad en Laravel y Rust. Conserva el cliente, permite consultar productos o registrar servicios manuales, registra vigencia y condiciones, calcula totales, identifica las revisiones, rechaza duplicados por referencia de operación y conserva la relación entre oportunidad y cotización en ambas vistas. La primera cotización mueve un prospecto o una oportunidad calificada a Propuesta. El pedido y la facturación vinculados permanecen pendientes, por lo cual la nueva capacidad recibe un punto de dos.

| Referente | Puntos de 46 | Cobertura funcional | Puntos faltantes frente al referente | Brecha relativa | Capacidades por alcanzar |
| --- | ---: | ---: | ---: | ---: | ---: |
| **Aitrol 2026** | **25** | **54,3 %** | — | — | — |
| Odoo | 45 | 97,8 % | 21 | 46,7 % | 14 |
| Dynamics 365 | 44 | 95,7 % | 20 | 45,5 % | 13 |
| Oracle NetSuite | 42 | 91,3 % | 19 | 45,2 % | 13 |
| SAP | 41 | 89,1 % | 17 | 41,5 % | 13 |
| Oracle Fusion | 41 | 89,1 % | 17 | 41,5 % | 13 |
| Acumatica | 40 | 87,0 % | 17 | 42,5 % | 13 |
| ERPNext | 40 | 87,0 % | 16 | 40,0 % | 12 |
| Siigo Contífico | 23 | 50,0 % | 6 | 26,1 % | 5 |

La escala conserva los 22 renglones anteriores y agrega «Oportunidad → cotización → pedido». En el catálogo de 46 puntos la base anterior se recalcula en 24/46 (52,2 %), frente a los 25/46 (54,3 %) de esta entrega. El incremento sin redondear equivale a 2,2 puntos porcentuales y se distribuye en nueve capacidades integradas, siete parciales y siete pendientes. Los comparativos anteriores mantienen sus propios denominadores. La brecha por referente se calcula mediante la suma de diferencias positivas por capacidad sobre el total de puntos del referente. Los puntajes reflejan alcance funcional y requieren mediciones adicionales de operación y madurez.

Fuentes del nuevo criterio: [Odoo](https://www.odoo.com/documentation/19.0/applications/sales/crm/acquire_leads/send_quotes.html), [Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/sales/create-edit-quote-sales), [SAP](https://help.sap.com/doc/278d9aa12f914fe9a005cbe3d08db61e/CLOUD/en-US/C4C-ERPviaHCI-E2E-Guide.pdf#page=145), [Acumatica](https://www.acumatica.com/media/2021/05/Q2C_Quote_To_Cash-PB-DST_RET-20240229.pdf#page=2), [Oracle CPQ](https://docs.oracle.com/en/cloud/saas/configure-price-quote/faicp/create-and-update-a-quote-for-an-opportunity.html), [NetSuite](https://docs.oracle.com/en/cloud/saas/netsuite/ns-online-help/section_N1067079.html), [ERPNext](https://docs.frappe.io/erpnext/quotation) y [Contífico](https://contifico.com/planes/). Para Contífico se documentan las proformas, con cobertura parcial del ciclo evaluado.

## Evaluación histórica de 22 capacidades · CRM y agenda

[Abrir reporte gráfico y comparativo interactivo](outputs/comparativo-erp-aitrol-2026.html).

La escala ampliada separa cotizaciones de proveedores de acuerdos marco, CRM de campañas, y agrega planificación de demanda y comercio electrónico. Cada capacidad vale de cero a dos puntos. El máximo es 44. Se incorporaron Oracle NetSuite y ERPNext como referentes adicionales. El cero indica una brecha o evidencia pública insuficiente para el producto o edición evaluados. La comparación mide alcance funcional documentado, no madurez de implantación ni calidad de servicio.

El CRM de Aitrol incorpora oportunidades vinculadas a clientes o prospectos, responsable, origen, importe, cierre previsto, probabilidad por etapa, previsión ponderada, agenda consolidada de pendientes, vencimientos y completadas, historial, búsqueda, filtros y cierre ganado/perdido. Las oportunidades y actividades se limitan a empresa y sucursal, con permisos de lectura, escritura y actualización, y conservan la evidencia de cada transición. El catálogo de clientes se reutiliza. La conversión a cotización o pedido, las campañas y la colaboración externa permanecen como siguientes ampliaciones.

| Referente | Puntos de 44 | Cobertura del catálogo evaluado | Puntos que faltan a Aitrol frente al referente | Brecha relativa | Capacidades por alcanzar |
| --- | ---: | ---: | ---: | ---: | ---: |
| **Aitrol 2026** | **24** | **54,5 %** | — | — | — |
| Odoo | 43 | 97,7 % | 20 | 46,5 % | 13 |
| SAP | 39 | 88,6 % | 16 | 41,0 % | 12 |
| Dynamics 365 | 42 | 95,5 % | 19 | 45,2 % | 12 |
| Acumatica | 38 | 86,4 % | 16 | 42,1 % | 12 |
| Oracle Fusion | 39 | 88,6 % | 16 | 41,0 % | 12 |
| Siigo Contífico | 22 | 50,0 % | 6 | 27,3 % | 5 |
| Oracle NetSuite | 40 | 90,9 % | 18 | 45,0 % | 12 |
| ERPNext | 38 | 86,4 % | 15 | 39,5 % | 11 |

Con esta misma escala, Aitrol pasa de 22/44 a 24/44 con el CRM de oportunidades y actividades, un avance de 4,5 puntos porcentuales. Posee 9 capacidades integradas, 6 parciales y 7 pendientes. Para cada competidor, la brecha suma únicamente las diferencias positivas por capacidad y se divide por los puntos del referente. Esto reporta las carencias específicas aun cuando Aitrol obtiene ventajas en otras áreas. En Contífico, por ejemplo, destacan fiscalidad local y POS.

El reporte incluye matriz de las 22 capacidades, gráficos, filtros por ERP, ventajas y brechas, fuentes oficiales y hoja de ruta. Los objetivos prioritarios son completar el reconocimiento contable de liquidaciones laborales y SRI nativo, conectar CRM con cotizaciones y pedidos, acuerdos con proveedores, WMS/FEFO, demanda y reposición, POS, proyectos, fabricación y portales. La localización ecuatoriana de las suites internacionales depende de confirmación por producto, edición y socio.

Referencias adicionales de esta evaluación: [NetSuite](https://www.netsuite.com/portal/products.shtml), [ERPNext](https://erpnext.com/whitepapers/unified-platform-for-your-business), [Odoo CRM](https://www.odoo.com/documentation/19.0/applications/sales/crm/performance/win_loss.html), [Dynamics 365](https://learn.microsoft.com/en-us/dynamics365/sales/qualify-lead-convert-opportunity-sales), [SAP Sales](https://www.sap.com/products/s4hana-erp/features/sales.html), [Contífico](https://contifico.com/planes/). Las demás referencias se enlazan dentro del reporte gráfico. SAVA continúa sin puntuación hasta disponer de evidencia vigente suficiente.

## Evaluación anterior con 18 capacidades

## 1. Estado general

Aitrol tiene un núcleo administrativo integrado para empresas ecuatorianas, con especialización en salud. Destacan el control financiero, compras presupuestadas, recepción y cotejo de facturas, inventarios, cuentas por cobrar y pagar, nómina, activos y continuidad entre la operación clínica y los registros administrativos. Su mayor distancia frente a los ERP internacionales está en fabricación, comercio minorista, planificación de cadena de suministro, gestión comercial y colaboración con proveedores.

La evaluación asigna el mismo peso a 18 capacidades. Cada una recibe 2 puntos cuando se identifica un flujo integrado, 1 cuando existe una capacidad parcial o complementaria y 0 cuando existe una brecha o la evidencia consultada resulta insuficiente. El máximo es 36 puntos. Los tramos de cobertura funcional son inicial (menos de 40 %), base funcional (40–59 %), núcleo amplio (60–79 %) y catálogo extenso (80–100 %). Este índice propio ordena prioridades de producto. La oferta de los competidores se evalúa según sus documentos públicos y la de Aitrol según su código, rutas y pruebas disponibles. Capacidad funcional, escala de producción, rendimiento, facilidad de uso, seguridad certificada y cumplimiento normativo requieren mediciones distintas.

| Producto | Integradas (2) | Parciales (1) | Brecha o evidencia insuficiente (0) | Puntos / 36 | Cobertura | Estado |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| **Aitrol 2026** | 7 | 7 | 4 | 21 | **58,3 %** | Base funcional con núcleo administrativo probado en escenarios seleccionados |
| Odoo 19 | 17 | 1 | 0 | 35 | 97,2 % | Catálogo extenso |
| SAP B1 / Cloud ERP | 15 | 2 | 1 | 32 | 88,9 % | Catálogo extenso, empresarial |
| Microsoft Dynamics 365 | 16 | 2 | 0 | 34 | 94,4 % | Catálogo extenso, empresarial |
| Acumatica | 15 | 1 | 2 | 31 | 86,1 % | Catálogo extenso, distribución y proyectos |
| Oracle Fusion Cloud | 15 | 1 | 2 | 31 | 86,1 % | Catálogo extenso, empresarial |
| Siigo Contífico | 6 | 9 | 3 | 21 | 58,3 % | Base funcional con especialización ecuatoriana |

La brecha de Aitrol en este índice es de 14 puntos frente a Odoo, 11 frente a SAP, 13 frente a Dynamics, y 10 frente a Acumatica y Oracle. Frente a Contífico coincide la puntuación total, con ventajas y carencias diferentes en cada capacidad. Las suites internacionales agrupan aplicaciones y ediciones que pueden tener licencias separadas. Para SAP, Microsoft y Oracle se evalúa el conjunto de productos relacionados que ofrecen las capacidades consultadas.

El avance de abastecimiento es medible dentro de la misma escala general. Aitrol ya integra internamente seis de ocho procesos de compras evaluados aquí (75 %). La escala general mantiene 21 puntos mientras quedan pendientes los acuerdos/contratos y la colaboración externa, que forman parte de la capacidad ampliada de proveedores.

| Proceso de compras | Situación de Aitrol |
| --- | --- |
| Solicitud y presupuesto | Integrado |
| Registro de ofertas recibidas | Integrado en Rust |
| Comparación y adjudicación con reserva | Integrado en Rust |
| Orden y aprobación | Integrado |
| Recepción y cotejo de factura | Integrado |
| Evaluación del proveedor | Integrado |
| Acuerdos y contratos marco | Pendiente |
| Invitación, negociación y colaboración por portal | Pendiente |

SAVA, incluido en la [evaluación anterior](COMPARATIVO_ERP_MUNDIAL.md), tiene evidencia histórica de distribución ecuatoriana. Su cobertura actual queda indeterminada hasta contar con documentación vigente suficiente para calificar las 18 capacidades.

### Avance del 18 de diciembre de 2026 en RR. HH. y localización fiscal

| Capacidad | Aitrol en esta entrega |
| --- | --- |
| Ficha laboral | Alta en una pestaña completa y conservación de la relación con persona, empresa y sucursal. |
| Préstamos | Plan mensual del principal, cuotas pendientes de revisión y aplicación a nómina. |
| Terminación laboral | Preparación del finiquito, revisión independiente y control de fecha de salida. Pendientes las reglas por causal, el acta SUT y el pago. |
| Documentos ecuatorianos | Rutas de retenciones y guías; emisión y recepción de notas de débito; consulta de liquidaciones de compra. Pendiente la emisión de liquidaciones nuevas. |

El puntaje global permanece en 21/36. RR. HH. ya tenía dos puntos y la localización ecuatoriana conserva un punto hasta completar la cobertura fiscal y la independencia del motor PHP de firma y validación. La cobertura estructural actual de rutas Rust es 76,1 % (788 de 1.036), una métrica diferente de la madurez funcional de producto.

## 2. Matriz de capacidades

| Capacidad | Aitrol | Odoo | SAP | Dynamics | Acumatica | Oracle | Contífico |
| --- | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: |
| 1. Contabilidad, tesorería y bancos | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| 2. Localización fiscal ecuatoriana | 1 | 2 | 0 | 1 | 0 | 0 | 2 |
| 3. Compras, recepción, factura y pago | 2 | 2 | 2 | 2 | 2 | 2 | 1 |
| 4. Solicitudes, presupuesto y aprobaciones | 2 | 1 | 2 | 2 | 2 | 2 | 0 |
| 5. Cotizaciones de proveedores, comparación y contratos | 1 | 2 | 2 | 2 | 2 | 2 | 0 |
| 6. Ventas, facturación, cartera y cobros | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| 7. Inventario, bodegas, kárdex y valoración | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| 8. Almacén avanzado, lotes, serial y FEFO | 1 | 2 | 2 | 2 | 2 | 2 | 1 |
| 9. Fabricación, MRP y calidad | 0 | 2 | 2 | 2 | 2 | 2 | 1 |
| 10. CRM, oportunidades y campañas | 1 | 2 | 2 | 2 | 2 | 1 | 1 |
| 11. Punto de venta minorista | 0 | 2 | 1 | 2 | 0 | 0 | 2 |
| 12. RR. HH. y nómina | 2 | 2 | 2 | 1 | 1 | 2 | 1 |
| 13. Activos y mantenimiento | 2 | 2 | 2 | 2 | 2 | 2 | 1 |
| 14. Gestión de proyectos, tiempos y rentabilidad | 0 | 2 | 2 | 2 | 2 | 2 | 0 |
| 15. Multiempresa, consolidación y multimoneda | 1 | 2 | 2 | 2 | 2 | 2 | 1 |
| 16. Analítica, automatización e IA | 1 | 2 | 2 | 2 | 2 | 2 | 1 |
| 17. APIs e integraciones | 1 | 2 | 2 | 2 | 2 | 2 | 2 |
| 18. Portal y colaboración de terceros | 0 | 2 | 1 | 2 | 2 | 2 | 1 |
| **Total** | **21** | **35** | **32** | **34** | **31** | **31** | **21** |

La puntuación fiscal de Aitrol refleja la firma y validación pendientes de migrar completamente a Rust. En SAP, Oracle y Acumatica se requiere confirmar la localización ecuatoriana exacta de cada edición y sus complementos. Dynamics Business Central documenta una cobertura por socio. Los ceros de POS de Acumatica y Oracle reflejan que el alcance evaluado requiere verificar una caja minorista integrada de la edición concreta. La oferta de Oracle CX se considera parcialmente en CRM. La nota de Odoo en presupuesto de compras reconoce aprobaciones y gestión analítica, con verificación pendiente de un bloqueo equivalente al de Aitrol por centro, sucursal y ejercicio. La clínica integrada de Aitrol se evalúa aparte en el [comparativo hospitalario](COMPARATIVO_HOSPITALIZACION.md).

Evidencia local: [módulos Rust](rust/src/modulos/), [módulos Laravel](packages/modules/), [matriz de paridad](MIGRATION_PARITY_MATRIX.md), [estado de migración](MIGRATION_STATUS.md), [inventario HTTP](outputs/paridad-rutas-auditoria.md) y [comparativo anterior](COMPARATIVO_ERP_MUNDIAL.md).

## 3. Comparación individual y prácticas incorporadas

| Referente | Fortaleza que puede aportar | Función disponible en Aitrol | Siguiente ampliación de la práctica |
| --- | --- | --- | --- |
| **Odoo** | RFQ, comparación de ofertas, conexión entre inventario y compras; aplicaciones especializadas de CRM, POS y MRP. | Ofertas por proveedor y solicitud con precios de cada partida, vigencia, plazo y condiciones, comparación de totales y adjudicación enlazada a la orden; historial de precios y reposición por mínimos. | Envío y recepción de RFQ desde un portal, anexos y revisiones versionadas de las ofertas; CRM y POS integrados. |
| **SAP** | Control de adquisiciones, segregación de funciones, trazabilidad, planificación y control financiero. | Reserva y compromiso presupuestario, revisión independiente, reversa, indicadores de saldo y estados, bandeja de revisión y adjudicación con reserva al precio aceptado. | Matriz de aprobación por monto, centro y rol; acuerdos marco, análisis de desviaciones de precio y MRP. |
| **Dynamics 365** | Espacios de trabajo por rol, procesos de adquisición, excepciones y automatización. | Centro de seguimiento de abastecimiento con indicadores, cantidades, pendientes por recibir y facturar y enlaces a los procesos. | Alertas por vencimiento y responsable, escalaciones, delegados, paneles por rol y automatización de tareas. |
| **Acumatica** | Control de pedidos y distribución, requisiciones y coordinación con almacenes. | Solicitudes y órdenes integradas al presupuesto, saldo estimado en captura, recepción parcial, reposición considerando pedidos por recibir y evaluación de recepción por proveedor. | WMS con escaneo, ubicaciones y olas, órdenes de distribución, seguimiento de entregas contra fechas acordadas. |
| **Oracle** | Sourcing estratégico, control de gasto, negociación, acuerdos, indicadores y colaboración de proveedores. | Registro de ofertas, adjudicación única documentada, bloqueo del proveedor adjudicado y evaluación con importe ordenado/facturado, completitud y plazo de recepción. | Rondas de negociación, contratos, categorías de gasto, evaluación contractual y portal de autoservicio. |
| **Contífico** | Operación ecuatoriana sencilla, facturación electrónica, proformas y caja. | Experiencia homogénea de captura, detalle de líneas y resumen lateral de Compras en órdenes y solicitudes, más servicios contables y reportes existentes. | Cerrar firma nativa, simplificar onboarding contable e implementar POS integrado con caja, inventario y comprobantes SRI. |

### Fuentes y alcance de cada referente

- **Odoo 19** documenta la gestión de solicitudes de cotización, alternativas, inventario, nómina y localización de Ecuador. [RFQ](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/purchase/manage_deals/rfq.html), [alternativas y licitaciones](https://www.odoo.com/documentation/18.0/applications/inventory_and_mrp/purchase/manage_deals/calls_for_tenders.html), [aplicaciones](https://www.odoo.com/es_ES/page/all-apps), [nómina](https://www.odoo.com/documentation/19.0/applications/hr/payroll.html), [Ecuador](https://www.odoo.com/documentation/19.0/es_419/applications/finance/accounting/customer_invoices/electronic_invoicing/ecuador.html).
- **SAP** incluye en Business One finanzas y operación de pymes y en Cloud ERP alcance corporativo de adquisiciones, abastecimiento, proyectos, producción y control. [Business One](https://www.sap.com/products/erp/business-one/features.html), [Cloud ERP](https://www.sap.com/products/erp.html), [guía de compras S/4HANA](https://help.sap.com/doc/0fcc5ce29eab45d88a729c1f5b6e6fac/2502/en-US/PurchasingGuidePro.pdf#page=10).
- **Microsoft Dynamics 365** integra productos especializados. Se consideraron Business Central, Finance, Supply Chain Management y los módulos conexos de ventas, comercio y proyectos. [Aplicaciones](https://www.microsoft.com/en-us/dynamics-365/what-is-dynamics-365), [Business Central](https://www.microsoft.com/en-us/dynamics-365/products/business-central), [Supply Chain](https://www.microsoft.com/en-us/dynamics-365/products/supply-chain-management), [aprobación de solicitudes](https://learn.microsoft.com/en-us/dynamics365/supply-chain/procurement/purchase-requisitions-workflow), [países y localizaciones](https://learn.microsoft.com/en-us/dynamics365/business-central/dev-itpro/compliance/apptest-countries-and-translations/).
- **Acumatica** reúne finanzas, distribución, fabricación, proyectos, gestión de pedidos y portal de clientes. Sus requisiciones respaldan la planificación del comprador. [Familias de productos](https://www.acumatica.com/cloud-erp-software/), [distribución](https://www.acumatica.com/cloud-erp-software/distribution-management/), [fabricación](https://www.acumatica.com/resources/manufacturing-erp-software/), [gestión financiera](https://www.acumatica.com/cloud-erp-software/financial-management/), [requisiciones](https://beacon.acumatica.com/r/Order-Management-Guide/Processing-Purchase-Requests-and-Requisitions/Purchase-Requests-and-Requisitions-General-Information).
- **Oracle** ofrece la suite Fusion ERP, SCM y aplicaciones HCM relacionadas. Sourcing cubre solicitudes, negociación, contratos y autoservicio. NetSuite constituye una referencia adicional de su oferta para empresas medianas. [ERP](https://www.oracle.com/erp/), [Procurement](https://www.oracle.com/erp/procurement/), [guía de Procurement](https://docs.oracle.com/en/cloud/saas/procurement/25c/fainp/about-oracle-fusion-cloud-procurement.html), [SCM](https://www.oracle.com/scm/), [HCM](https://www.oracle.com/human-capital-management/), [NetSuite](https://docs.oracle.com/en/cloud/saas/netsuite/ns-online-help/section_N129046.html).
- **Siigo Contífico** ofrece funciones de contabilidad, gestión fiscal, POS, cartera, inventario y herramientas de colaboración según el plan ecuatoriano. [Planes](https://www.siigo.com/ec/planes/), [funcionalidades](https://www.siigo.com/ec/blog/tecnologia-e-innovacion/funcionalidades-de-contifico/), [POS](https://www.siigo.com/ec/sistema-punto-de-venta/).

## 4. Entrega nativa de compras

| Mejora | Implementación HTTP y diseño |
| --- | --- |
| Captura homogénea de órdenes y solicitudes | Formularios Rust con la misma hoja `factura-venta.css`, cabecera, secciones, líneas y resumen lateral de Compras. Selector Select2 y diseño adaptable ya utilizado en Aitrol. |
| Control de importes | Subtotal, IVA, total de línea y total del documento actualizados en la captura. En solicitudes, saldo proyectado y advertencia por insuficiencia. La reserva sigue aplicándose en la aprobación. |
| Referencias históricas | `GET /compras/ordenes-compra/historial-precios/{producto}`. Última línea vigente por proveedor, fecha, número de compra y precio unitario. Solo para la empresa y sucursal activas, con permisos de escritura de órdenes y lectura de facturas. |
| Seguimiento | `GET /compras/seguimiento` y `GET /api/v1/compras/seguimiento`. Presupuesto, reservas, compromisos, saldo, documentos por estado y colas operativas acumuladas. La API requiere alcance `compras:leer`. |
| Navegación y revisión | Enlaces desde Compras, Órdenes, Solicitudes y Presupuestos. Listados y detalle de solicitudes y bandeja de aprobación comparten elementos visuales del módulo. |
| Evaluación de proveedores | `GET /compras/reportes/proveedores` y `GET /api/v1/compras/reportes/proveedores`. Importe ordenado y facturado bruto, cantidad de órdenes/facturas, recepciones completas, parciales y pendientes, porcentaje recibido por completo y días promedio hasta primera recepción. Búsqueda, paginación, ámbito de empresa/sucursal y ejercicio; permiso de reportes y alcance `compras:leer`. |
| Cotización competitiva | `GET/POST /compras/solicitudes/{id}/ofertas` y sus equivalentes API v1, más adjudicación. Precio por partida y proveedor, referencia, vigencia, plazo y condiciones. Selección documentada por revisor independiente, reserva al importe adjudicado y conversión únicamente al proveedor ganador. La actualización aditiva del esquema está preparada para el procedimiento de instalación de Aitrol. |
| Consultas API migradas | Listado y detalle en los doce registros de Compras y Ventas, creación directa de orden de compra, reportes y CSV de ambos módulos y reporte de compras pendientes. Total de 30 entradas de referencia Laravel incorporadas al router Rust (más las rutas adicionales del comparador). |

La referencia de precios proviene de compras reales existentes dentro del ámbito consultado. Las nuevas cotizaciones registran ofertas recibidas por el comprador y reservan el importe adjudicado con revisión independiente. Las invitaciones externas, rondas de negociación y contratos quedan programados. Los indicadores son de operación interna y los valores monetarios se calculan en centavos, con lectura consistente de los registros. Los pendientes de recepción y facturación incluyen órdenes vigentes de todos los ejercicios y aparecen solo con el permiso de reportes.

El consumo de indicadores mediante API acepta `id_sucursal` y `periodo` como parámetros de consulta. El resultado `data` contiene `periodo`, `presupuesto` (monto, reservado, comprometido y saldo), `solicitudes` y `ordenes` (cantidad y total por estado), más `pendientes_acumulados` (por recibir y por facturar, o `null` sin permiso de reportes). Los importes se expresan como cadenas decimales USD. Se aplican los permisos y el alcance del token de las API de Compras existentes.

La evaluación de proveedores acepta `id_sucursal`, `periodo`, `q` (nombre o identificación del proveedor) y `page`. Su respuesta incluye `data` con 25 proveedores por página, `total`, `current_page`, `last_page` y `resumen` de la selección completa. Los indicadores de recepción se devuelven por orden, preservando la comparabilidad cuando hay productos con unidades distintas. Las órdenes con recepción física inexistente no generan un plazo medido y las facturas anuladas quedan fuera de la estadística. La valoración de proveedores se mantiene en el nivel parcial de la matriz hasta completar negociación, contratos y evaluación contra plazos acordados.

### Estadísticas técnicas de Aitrol

| Indicador verificado | Resultado |
| --- | ---: |
| Inventario de entradas Laravel | 1.027 |
| Coincidencias estructurales de método y URI | 769 (74,9 %) |
| Entradas Laravel sin coincidencia automática | 258 (25,1 %) |
| Pares Rust de método y patrón, incluidas variantes | 1.530 |
| Casos ordinarios del binario Rust aprobados | 139 |
| Casos de la biblioteca Rust aprobados | 5 |
| Integraciones de compras, proveedores e inventarios con MariaDB y PostgreSQL descartables | 2 aprobadas |
| Fallos en las pruebas Rust ejecutadas en esta entrega | 0 |
| Integraciones especiales pendientes de reejecución | 26 |

Las integraciones comprobaron en ambos motores las capturas, referencias de precio, controles de autorización, reserva de USD 69 frente a USD 100, saldo disponible de USD 31, conversión y saldo liberado a USD 100, así como las cantidades pendientes de recepción. También verificaron la evaluación de proveedores con USD 50 facturados, una orden completa, una parcial y una sin recibir (33,33 % recibidas por completo y 3,0 días de plazo medio en el escenario sintético). La prueba del HTML verifica el contrato de componentes. Queda por contrastar la presentación directa en navegador. Las coincidencias de rutas inician el cotejo y los resultados de prueba se limitan a sus escenarios.

## 5. Hoja de ruta priorizada

Los siguientes hitos se ordenan por dependencia y valor transversal para comercio y salud. La evidencia de aceptación especifica la condición de cierre.

| Prioridad | Entrega | Referencias | Criterio de aceptación |
| --- | --- | --- | --- |
| P0 · Migración y estabilidad | Cerrar las rutas Laravel pendientes, validar pruebas administrativas históricas y reemplazar la firma/XSD que usa PHP CLI. | Contífico, SAP | Pruebas diferenciales por flujo en MariaDB y PostgreSQL, firma y validación nativas con fixtures, resultados contables equivalentes. |
| P1 · Compras | Comparador, adjudicación y orden vinculada incorporados. Completar RFQ enviada a proveedores, anexos, revisión versionada y aprobaciones por niveles. | Odoo, Oracle, SAP | Tres ofertas evaluadas por precio/plazo, ganador autorizado, vínculo único y reserva presupuestaria consistente; después, ciclo de invitación y revisiones auditadas. |
| P1 · Abastecimiento | Lotes, caducidad, FEFO, seriales, escaneo, ubicación y alertas; evaluación de entregas de proveedores. | Acumatica, SAP | Recepción, traslado, despacho y devolución conservan trazabilidad, cantidad y costo en ambas bases. Indicadores reales de puntualidad y entrega completa. |
| P1 · POS ecuatoriano | Sesiones por caja, catálogo táctil, cobro mixto, factura electrónica y devolución. | Contífico, Odoo, Dynamics | Cierre conciliado por medio de pago, kárdex y asientos coherentes, contingencia fiscal comprobada. |
| P2 · CRM y autoservicio | Oportunidades, actividades por responsable, pipeline, portal de pedidos, facturas y cotizaciones. | Odoo, Dynamics, Oracle | El prospecto se convierte en cliente y venta sin duplicados. Sesiones de terceros aisladas y permisos mínimos. |
| P2 · Automatización | Aprobadores por centro/monto, recordatorios y escalación, paneles de excepción y exportación. | Dynamics, SAP | Reintentos idempotentes, historial de decisión, avisos configurables y métricas por responsable. |
| P2 · Consolidación y proyectos | Multiempresa con moneda funcional, asientos intercompañía y eliminaciones; proyectos y costos. | SAP, Acumatica, Oracle | Consolidado reproducible, eliminación cuadrada y rentabilidad comparada con presupuesto. |
| P3 · Industria | Listas de materiales, planificación de necesidades, producción, merma, reproceso y calidad. | Odoo, SAP, Oracle | Explosión de materiales, planificación, consumo, ingreso de terminado y costo conciliado. |
| P3 · Operación empresarial | Indicadores de rendimiento, concurrencia, contingencia, recuperación y seguridad operativa. | Todos | Medición bajo carga acordada, restauración de respaldo y validación de autorización en una operación piloto. |

El [plan nativo de migración](MIGRATION_ROADMAP.md) y la [matriz de paridad](MIGRATION_PARITY_MATRIX.md) contienen los hitos y la evidencia técnica de continuidad. Los módulos nuevos deben mantener los componentes del diseño actual, controles de empresa y sucursal, auditoría de escrituras y contratos API existentes.
