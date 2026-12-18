# Aitrol 2026 frente a los ERP de referencia mundial y ecuatoriana

**Fecha de evaluación:** 18 de diciembre de 2026 · **Alcance:** repositorio local `aitrol_2026`, Laravel, migración nativa a Rust y documentación pública de los competidores.

## 1. Resumen ejecutivo

Aitrol tiene una base ERP funcional especialmente orientada a las empresas comerciales, prestadoras de servicios y establecimientos de salud de Ecuador. La integración de compras, inventario, contabilidad y tesorería ya incorpora controles sofisticados, como recepción parcial, cotejo con facturas, aprobación independiente, presupuestos por centro de costo, reversión y pagos parciales. La integración del expediente clínico con facturación, inventario y contabilidad representa una propuesta vertical diferenciada.

**Conclusión.** Aitrol puede competir funcionalmente en determinados procesos administrativos y contables de pequeñas y medianas empresas ecuatorianas. Su alcance aún requiere ampliaciones y evidencia operativa para alcanzar la cobertura general de Odoo, SAP Business One y Microsoft Dynamics 365 Business Central, y la profundidad corporativa de SAP Cloud ERP y Dynamics 365 Finance/Supply Chain Management. Contífico es la referencia comercial ecuatoriana más inmediata. En distribución, SAVA constituye una referencia histórica cuya oferta vigente requiere confirmar. La verificación directa de 60 casos administrativos en Laravel obtuvo 50 aprobados, nueve fallos y un error. Resolver y volver a verificar esos diez casos es prioritario para determinar la confiabilidad del núcleo.

| Referente | Posición de Aitrol | Mejor práctica que conviene adoptar |
| --- | --- | --- |
| Odoo | Cercano en el núcleo administrativo seleccionado, brecha en aplicaciones comerciales y fabricación | Flujos completos entre aplicaciones, CRM, portal, POS, automatización, trazabilidad de lotes y fabricación |
| SAP Business One | Base financiera y de compras comparable en funciones específicas, brecha en planificación y control integral | Datos maestros, MRP, costos, trazabilidad y controles financieros |
| SAP Cloud ERP (S/4HANA Cloud) | Brecha empresarial significativa | Consolidación, múltiples monedas, control interno, planificación integrada, gestión del riesgo y estándares operativos |
| Dynamics 365 Business Central | Base administrativa competitiva para escenarios específicos, brecha en productividad, extensiones y proyectos | Espacios de trabajo por rol, flujos de aprobación, integración con herramientas de productividad y APIs |
| Dynamics 365 Finance/SCM | Brecha en planificación, operaciones y escala empresarial | Previsión financiera, abastecimiento, almacenes, fabricación y automatización avanzada |
| Siigo Contífico | Competidor directo en Ecuador; Aitrol aporta elementos administrativos y clínicos diferenciales | Experiencia simple de facturación, POS, conciliación, onboarding y colaboración con contadores |
| SAVA (Sistema Avanzado de Distribución) | Coincidencia documentada en inventarios y contabilidad; paridad actual indeterminada | Logística comercial, control de bodega, mermas y costeo de inventario |

La prioridad estratégica es convertir las capacidades existentes en procesos demostrables y fáciles de operar, terminar la paridad de Rust y desarrollar primero las funciones que elevan simultáneamente el valor en comercio y salud. Se recomienda apuntar a una alternativa ecuatoriana integral para pymes y organizaciones multisucursal, con una edición clínica especializada.

## 2. Método y evidencia

Se revisaron proveedores de módulos, rutas, casos de uso, servicios, configuración, pruebas y documentos de migración. Las capacidades externas proceden de documentación del fabricante, salvo SAVA, para el que se encontró evidencia académica y financiera histórica en Ecuador. Los productos empresariales se consideran como referencia de evolución y sus productos para pymes como comparadores directos. La disponibilidad de funcionalidades puede depender de edición, licencia, localización, integraciones y socios.

### Inventario verificable de Aitrol

| Indicador | Resultado observado |
| --- | --- |
| Proveedores funcionales registrados | 12 paquetes en `bootstrap/providers.php` |
| Rutas registradas Laravel | 1.027 entradas en `artisan route:list --json`, de las cuales 281 comienzan por `api/v1/` |
| Archivos de prueba PHPUnit | 54 en `tests/` |
| Archivos de migración Laravel | 47 en `database/migrations/` |
| Archivos Rust | 201 archivos `.rs` en `rust/src` |
| Plataforma PHP | Laravel 13.44.1, Sanctum 4.3.3 y PHPUnit 12.5.45, confirmados mediante `composer show --direct`; PHP 8.4.27 disponible en `C:/tools/php84/php.exe` |
| Plataforma nativa | Rust, Axum 0.8, Tokio 1, MySQL, PostgreSQL y componentes opcionales para emisión SRI; consultar `rust/Cargo.toml` y la matriz de paridad |
| Frontend | Blade/AdminLTE, JavaScript, escritorio con pestañas, modales, menús configurables y adaptabilidad documentada |
| Migración | `MIGRATION_STATUS.md` reporta 86 pruebas administrativas Rust por grupos, incluidas pruebas PostgreSQL/MariaDB descartables. El inventario completo comparativo de rutas sigue pendiente en ese estado. |
| Pruebas ejecutadas para este informe | 60 casos PHPUnit de 12 clases administrativas, con 50 aprobados, nueve fallos, un error y 1.501 aserciones en 140,5 segundos |

Las cifras representan inventario técnico en la fecha de inspección. Las rutas pueden incluir aliases y variantes API/web; los archivos de prueba no equivalen a casos aprobados. La cobertura y rendimiento deben medirse usando escenarios equivalentes.

### Escala de evaluación de Aitrol

| Estado | Interpretación |
| --- | --- |
| **Implementado** | Se identificaron rutas, lógica de negocio y pruebas o evidencia específica de funcionamiento. |
| **Parcial** | Se identifican fundamentos o funciones relacionadas; faltan capacidades para igualar el referente avanzado o evidencia suficiente. |
| **Brecha** | La revisión de módulos, rutas y casos de uso disponibles no encontró un flujo completo equivalente. |
| **Por verificar** | Requiere prueba adicional de integración, operación, rendimiento, cumplimiento o confirmación del proveedor. |

Las categorías valoran la evidencia disponible. Una declaración de equivalencia comercial requiere además un piloto con organizaciones reales, una revisión de permisos y resultados contables, y mediciones de servicio. No se asignan porcentajes arbitrarios de similitud.

### Resultados de la verificación directa

Se ejecutaron los casos de Contabilidad, Compras (recepciones y solicitudes), Carteras de clientes y proveedores, Caja y bancos, Inventarios, Activos fijos, RR. HH., Tributario, Tenencia y Facturación de venta con PHP 8.4.27. El perfil utilizó SQLite en memoria, conexión de correo en memoria, sesiones y caché en memoria, ambiente SRI de prueba y las banderas Rust desactivadas para evaluar Laravel. Los casos SRI seleccionados usan respuestas simuladas. Se omitió el caché existente de configuración mediante una ruta separada de `APP_CONFIG_CACHE`. PHPUnit requirió ejecución autorizada fuera del sandbox por una comprobación de lectura del autoload. Resultado final del runner `60 tests, 50 passed, 9 failed, 1 error, 1501 assertions` (83,3 % de los casos seleccionados aprobó). Esta tasa corresponde exclusivamente a la muestra de pruebas ejecutada.

| Hallazgo observado | Casos | Interpretación y acción P0 |
| --- | --- | --- |
| Contexto requerido de empresa/sucursal | 7 fallos, en `ContabilidadLocalTest` (2), `CajaBancosLocalTest` (2), `ActivosFijosLocalTest` (2) y `TributarioLocalTest` (1) | Tres solicitudes API devolvieron 422 indicando que se debe seleccionar sucursal y cuatro pantallas devolvieron 302. Los métodos de preparación inspeccionados crean empresa y usuario sin la sucursal operativa; validar con fixtures actualizados y comprobar también el bloqueo esperado cuando falta contexto. |
| Integración contable de inventarios | `InventariosLocalTest::test_operaciones_idempotencia_kardex_reporte_y_aislamiento` | Un movimiento devolvió 422 al requerir contabilización automática. Verificar el escenario con período abierto, cuentas e integración configurados y comprobar el rechazo seguro sin configuración. |
| Paginación de comprobantes de clientes | `CarteraClientesTest::test_los_comprobantes_se_entregan_en_bloques_y_conservan_el_estado_revertido` | Falló la expectativa del control «Cargar más comprobantes». Verificar los 26 registros en la interfaz y las dos páginas, preservando el estado revertido y las restricciones por empresa. |
| Firma electrónica de retenciones | `FacturacionVentaTest::test_genera_el_xml_ats_de_retencion_con_su_propio_secuencial` | El caso produjo error al invocar `C14N()` sobre un nodo ausente. El test busca identificadores XML fijos (`PropiedadesComprobante`, `CertificadoComprobante`), mientras `FirmaSri.php` construye identificadores variables. Actualizar la verificación para resolver las referencias reales de la firma y comprobar criptográficamente todos los digests. |

Hay indicios específicos de pruebas desactualizadas ante reglas de contexto y firma que evolucionaron. La causa definitiva y el comportamiento en condiciones operativas válidas quedan pendientes de una nueva ejecución de esos casos. El resultado obliga a revalidar los escenarios antes de certificar el núcleo; tampoco permite inferir fallos de producción generalizados. Los 50 casos aprobados aportan evidencia concreta en la muestra de procesos evaluados, incluida la atención de errores y los efectos contables de diversos flujos.

Evidencia trazable: [ContabilidadLocalTest](tests/Feature/ContabilidadLocalTest.php), [CajaBancosLocalTest](tests/Feature/CajaBancosLocalTest.php), [ActivosFijosLocalTest](tests/Feature/ActivosFijosLocalTest.php), [TributarioLocalTest](tests/Feature/TributarioLocalTest.php), [InventariosLocalTest](tests/Feature/InventariosLocalTest.php), [CarteraClientesTest](tests/Feature/CarteraClientesTest.php), [FacturacionVentaTest](tests/Feature/FacturacionVentaTest.php), [FirmaSri](app/Services/FirmaSri.php), [configuración PHPUnit](phpunit.xml).

## 3. Cobertura real por módulo de Aitrol

| Módulo registrado | Capacidades identificadas | Madurez de alcance | Brechas para un ERP avanzado |
| --- | --- | --- | --- |
| Configuración | Empresa, sucursal, período, personas, usuarios, roles, permisos, menús y diseño de formularios | Implementado | SSO empresarial, MFA, separación de funciones configurable, administración masiva y políticas de acceso avanzadas |
| Contabilidad | Plan de cuentas, asientos de partida doble, centros de costos, períodos, integraciones, reversas, diarios y estados financieros | Implementado | Multimoneda transaccional y revaluación, consolidación, intercompañía, múltiples normas/libros y presupuestos financieros integrales |
| Caja y bancos | Cuentas, ingresos, egresos, transferencias, depósitos, cierres, extractos, conciliación, cobros y pagos | Implementado | Conectores bancarios, conciliación automatizada con reglas, previsión de liquidez y lotes de pago |
| Comercial | Cotizaciones, facturas, notas, recurrencia, compras, solicitudes, presupuestos, aprobaciones, recepciones, cotejo y devoluciones | Implementado | Gestión de pedidos y entregas de venta integral, CRM, comisiones, pedidos omnicanal, catálogos de precios avanzados y POS |
| Inventarios | Productos, servicios, bodegas, kárdex, ajustes, transferencias valorizadas, código de barras, guías y apertura | Implementado | Lotes, series y caducidad con asignación por movimiento, FEFO, reservas, conteo cíclico avanzado, picking y reposición automática |
| Clientes | Directorio, vinculación con Personas, ficha, comprobantes, cartera, antigüedad y reportes | Implementado | Pipeline comercial, oportunidades, actividades, clientes potenciales, campañas y portal de autoservicio |
| Proveedores | Directorio, ficha, cartera, vencimientos, pagos, documentación y trazabilidad | Implementado | Evaluación de proveedores, solicitudes de oferta comparables, contratos marco y portal de proveedores |
| Activos fijos | Registro, movimientos, depreciación, bajas, órdenes de mantenimiento y reportes | Implementado | Planificación de mantenimiento preventivo, gestión integral de repuestos, indicadores de confiabilidad y múltiples normas de depreciación |
| RR. HH. | Empleados, contratos, organización, asistencia, permisos, vacaciones, nómina, décimos y roles | Implementado | Reclutamiento, competencias, formación, evaluación, portal del empleado y conectores de asistencia |
| Tributario | Preparaciones 103, 104, 107, ATS, respaldo y seguimiento de declaraciones; documentos fiscales vinculados en Comercial | Implementado / por verificar | Validación de todos los casos SRI vigentes, actualizaciones normativas y verificación integral del XML, firma, contingencia, autorización y entrega en ambos motores |
| Ambulatorio | Agenda, pacientes, triaje, consulta, recetas, resultados e historia | Implementado | Interoperabilidad clínica, validación institucional de flujos, seguridad clínica y operación con dispositivos |
| Hospitalización | Admisión, camas, traslados, emergencia, cirugía, cuidados, farmacia, expediente, pagadores y cuenta de estancia | Implementado | Identificación y medicación con lectura de pulsera, interoperabilidad LIS/PACS/FHIR, trazabilidad de acceso clínico, validación clínica y continuidad ante fallos |

**Evidencia local principal.** [README](README.md), [proveedores registrados](bootstrap/providers.php), [paquetes](packages/modules/), [configuración de reportes](config/contabilidad.php), [rutas comerciales](packages/modules/comercial/routes/comercial.php), [rutas de inventarios](packages/modules/inventarios/routes/web.php), [pruebas](tests/Feature/), [matriz de migración](MIGRATION_PARITY_MATRIX.md), [comparativo hospitalario](COMPARATIVO_HOSPITALIZACION.md).

El resumen inicial del README enumera diez módulos administrativos, mientras que el registro de proveedores de Laravel incorpora los doce de la tabla. Los aspectos clínicos amplían ese alcance.

## 4. Matriz comparativa por capacidad

La columna Aitrol expresa madurez según la escala anterior. Las columnas externas describen la oferta pública general o la evidencia histórica. Las capacidades de los productos externos pueden requerir módulos adicionales. El alcance de SAVA se deja indeterminado cuando falta documentación reciente.

| Capacidad | Aitrol 2026 | Odoo 19 | SAP (B1 / Cloud ERP) | Dynamics 365 (BC / Finance y SCM) | Siigo Contífico | SAVA |
| --- | --- | --- | --- | --- | --- | --- |
| Contabilidad y finanzas | Implementado | Contabilidad integrada y analítica | Finanzas, control y reporting avanzados | Finanzas, análisis y gestión financiera | Contabilidad, reportes y cartera | Contabilidad histórica documentada |
| Multiempresa y sucursal | Implementado, consolidación parcial | Multiempresa y localizaciones | Empresas y estructuras corporativas | Entidades, dimensiones y operaciones corporativas | Planes orientados a empresas y contadores | Por verificar |
| Compras y aprobaciones | Implementado | Compras y acuerdos | Abastecimiento, compras, control | Compras, abastecimiento y automatización | Compras y control de documentos | Por verificar |
| Presupuesto de compras | Implementado | Presupuesto y control analítico | Control presupuestario empresarial | Presupuestos y previsión según producto | Por verificar por plan | Por verificar |
| Ventas y cartera | Implementado | Ventas, cotización, cuentas por cobrar | Ventas, cartera y servicios | Ventas, cobros y servicio | Facturación, proformas, cobros y pagos | Por verificar |
| POS | Brecha | POS comercio/restaurante | Retail según solución | Commerce y soluciones asociadas | POS web/móvil | Por verificar |
| Inventario y kárdex | Implementado | Inventario, valoración y logística | Inventario y gestión de almacén | Inventario y almacén avanzado | Inventario y bodegas | Saldos de bodega documentados |
| Lotes, seriales y caducidad | Brecha en trazabilidad operativa completa | Trazabilidad y vencimientos | Trazabilidad y logística | Trazabilidad, inventario y almacén | Verificar granularidad por plan | Por verificar |
| Fabricación/MRP y calidad | Brecha | BoM, órdenes, calidad, MRP | Producción y planificación | Producción, planificación y calidad | Producciones en oferta según plan | Por verificar |
| CRM y marketing | Parcial (fichas y cartera) | CRM y marketing | Comercial y soluciones CRM | Dynamics 365 Sales y Customer Insights | Seguimiento comercial según plan | Por verificar |
| Bancos y conciliación | Implementado, automatización parcial | Conciliación y conectividad | Tesorería y conciliación | Gestión financiera y bancos | Bancos y conciliación | Por verificar |
| Nómina y RR. HH. | Implementado | RR. HH. y nómina según país | Soluciones HCM y socios | Soluciones RR. HH. y socios | Nómina según plan | Por verificar |
| Activos y mantenimiento | Implementado, planificación parcial | Activos y mantenimiento | Gestión de activos | Activos y mantenimiento | Activos fijos según plan | Por verificar |
| Fiscalidad ecuatoriana | Implementado / por verificar integralmente | Localización ecuatoriana y EDI | Localizaciones e integradores según producto | Business Central localizado por socios para Ecuador | Enfoque ecuatoriano | Por verificar vigencia |
| Proyectos, servicios y portal | Parcial / brecha | Proyectos, portal y servicios | Proyectos y servicios | Proyectos y servicios | Alcance administrativo según plan | Por verificar |
| API e integraciones | Implementado, paridad nativa parcial | Ecosistema y extensiones | Integraciones corporativas | Plataformas, conectores y extensiones | API | Por verificar |
| IA asistida por datos | Parcial (Vicky) | Aplicaciones y automatización | IA integrada | Copilot y agentes | Verificar oferta y planes vigentes | Por verificar |
| HIS / expediente clínico | Implementado, madurez institucional por verificar | Extensiones verticales | Integraciones/soluciones sectoriales | Integraciones/soluciones sectoriales | Enfoque administrativo | Por verificar |
| SLA, capacidad y recuperación | Por verificar | Oferta alojada y ecosistema de implementación | Oferta empresarial | Oferta empresarial | Servicio online | Por verificar |

Fuentes externas: [Odoo — aplicaciones](https://www.odoo.com/es_ES/page/all-apps), [Odoo — localización Ecuador](https://www.odoo.com/documentation/19.0/es_419/applications/finance/accounting/customer_invoices/electronic_invoicing/ecuador.html), [Odoo — lotes](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/product_management/product_tracking/lots.html), [SAP Business One](https://www.sap.com/products/business-one.html/), [SAP Cloud ERP](https://www.sap.com/products/erp.html), [Business Central](https://www.microsoft.com/en-us/dynamics-365/products/business-central), [Dynamics 365 Finance](https://www.microsoft.com/en-us/dynamics-365/products/finance), [Dynamics 365 SCM](https://www.microsoft.com/en-us/dynamics-365/products/supply-chain-management), [Microsoft — disponibilidad regional](https://learn.microsoft.com/en-us/dynamics365/business-central/dev-itpro/compliance/apptest-countries-and-translations/), [Contífico — planes](https://www.siigo.com/ec/planes/), [SAVA — auditoría de inventarios, Universidad del Azuay](https://dspace.uazuay.edu.ec/bitstream/datos/5632/1/11960.pdf#page=84).

## 5. Comparativo individual y prácticas que aportan valor

### 5.1. Odoo

Odoo integra aplicaciones comerciales, financieras, logísticas e industriales, además de herramientas de productividad y sitios web. Su localización ecuatoriana documenta comprobantes electrónicos, impuestos, informes fiscales y guías. Sus herramientas de fabricación ofrecen listas de materiales y seguimiento de lotes o seriales. [Catálogo de aplicaciones](https://www.odoo.com/es_ES/page/all-apps) · [Ecuador](https://www.odoo.com/documentation/19.0/es_419/applications/finance/accounting/customer_invoices/electronic_invoicing/ecuador.html) · [Configuración industrial](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/basic_setup/configure_manufacturing_product.html).

| Área | Aitrol hoy | Diferencia y propuesta |
| --- | --- | --- |
| Modularidad | Paquetes de negocio y navegación configurable | Alta/baja funcional por empresa, dependencias declaradas y configuración por módulo |
| Compras y ventas | Solicitudes, órdenes, recepciones, facturas, devoluciones, cartera | Unificar cotización → pedido → reserva → entrega → factura → cobro, con botones y documentos relacionados |
| CRM / POS | Clientes y facturas | Oportunidades, actividades y agenda comercial; POS táctil con apertura/cierre de caja, medios de pago y facturación fiscal |
| Inventario | Bodegas, kárdex y movimientos | Lotes, caducidad y FEFO; etiquetas; reposición por mínimos y almacén con lectura de códigos |
| Industrial | Catálogo y contabilidad de costos | Listas de materiales, órdenes de fabricación, consumo, producción, desperdicios y costos; control de calidad |
| Portal / productividad | Formularios, archivos, asistente y API | Portal de clientes/proveedores, aprobaciones y avisos operativos configurables |

Aspecto diferencial de Aitrol. Tiene flujos de recepción/cotejo y control de presupuesto de compras que merecen preservarse, junto a la integración clínica ecuatoriana. La oportunidad mayor está en completar la experiencia comercial y logística transversal.

### 5.2. SAP

SAP Business One apunta a pequeñas y medianas empresas con finanzas, ventas, compras, inventarios y analítica. SAP Cloud ERP amplía el horizonte hacia operaciones empresariales, abastecimiento y finanzas integradas con herramientas de datos y automatización. [Business One](https://www.sap.com/products/business-one.html/) · [Cloud ERP](https://www.sap.com/products/erp.html) · [SAP GROW](https://www.sap.com/products/erp/grow.html).

| Área | Aitrol hoy | Diferencia y propuesta |
| --- | --- | --- |
| Finanzas y control | Partida doble, cuentas, períodos, centros de costos y estados | Conciliar auxiliares y mayor automáticamente, establecer cierre guiado y aprobaciones de ajustes; desarrollar moneda extranjera, revaluación y consolidación |
| Compras | Presupuesto, solicitud, aprobación independiente, recepciones, cotejo y devoluciones | Matrices de aprobación por monto, categoría y centro; evaluación de proveedores; contratos y alertas de excepciones |
| Datos maestros | Personas, productos, empresas, proveedores | Gobierno de cambios maestros, validaciones de vigencia, duplicados, historial y responsables |
| Planificación y costos | Existencias, valorización y centros de costo | MRP, costeo de componentes, margen por unidad de negocio, presupuestos y pronósticos |
| Gestión y auditoría | Permisos, bitácora y pruebas por empresa | Separación de funciones generalizable; auditoría de modificaciones y descargas; pruebas de recuperación y controles operativos |

Aspecto diferencial de Aitrol. Puede ofrecer procedimientos precisos para empresas ecuatorianas con una interfaz contextual y un nivel de configuración ajustado al mercado local, con capacidad de evolucionar hacia controles más corporativos.

### 5.3. Microsoft Dynamics 365

Business Central ofrece ERP para pymes, procesos automatizados, herramientas financieras y colaboración con Microsoft 365. Finance y Supply Chain Management añaden capacidades empresariales de previsión, abastecimiento, planificación, fabricación, almacenes y activos. Microsoft identifica la localización de Business Central para Ecuador como proporcionada por socios. [Business Central](https://www.microsoft.com/en-us/dynamics-365/products/business-central) · [Finance](https://www.microsoft.com/en-us/dynamics-365/products/finance) · [SCM](https://www.microsoft.com/en-us/dynamics-365/products/supply-chain-management) · [Disponibilidad regional](https://learn.microsoft.com/en-us/dynamics365/business-central/dev-itpro/compliance/apptest-countries-and-translations/).

| Área | Aitrol hoy | Diferencia y propuesta |
| --- | --- | --- |
| Productividad | Escritorio por pestañas, panel, filtros y exportaciones | Portadas por rol con tareas, alertas, acciones pendientes, indicadores y entrada directa al documento |
| Automatización | Colas, recurrencias, importación y flujos específicos | Motor configurable de aprobaciones, recordatorios y reglas/eventos verificables |
| Datos y analítica | Estados, reportes y Vicky | Dataset de métricas definidas, análisis por dimensiones, exportación/consumo de BI y proyecciones |
| Integración | API v1, Sanctum, Swagger/OpenAPI | Contratos homogéneos web/API/Rust, webhooks firmados, idempotencia, trazas, conector Excel/BI y sandbox de integraciones |
| IA | Vicky consulta servicios, permisos y fuentes de lectura autorizadas | Respuestas con origen y fecha de datos, métricas de precisión, acciones guiadas con confirmación, historial y límites por rol |

Aspecto diferencial de Aitrol. El asistente Vicky ya ofrece una base para orientación, consultas y reportes de negocio acotados por permisos. El enfoque propuesto es integrarlo con las acciones de cada proceso y ampliar el valor mediante alertas verificables.

### 5.4. Siigo Contífico

Contífico ofrece planes ecuatorianos de facturación electrónica, contabilidad, inventarios, cartera, bancos, nómina y punto de venta. Su documentación incluye una API de integración y su propuesta favorece colaboración con contadores y operación digital. [Planes](https://www.siigo.com/ec/planes/) · [Guía de API](https://contifico.portaldeclientes.siigo.ec/basedeconocimiento/consultar-guia-de-uso-api/).

| Área | Aitrol hoy | Diferencia y propuesta |
| --- | --- | --- |
| Fiscalidad | XML, firma, autorizaciones, historial, guías y retenciones; papeles de trabajo y anexos | Matriz de certificación por tipo de documento, ambiente y motor; bandeja única fiscal con reintento, estado, evidencia, entrega y seguimiento |
| Operación diaria | Facturación, cartera, contabilidad y caja | Simplificar alta de empresa con checklist, primer producto/cliente/factura y verificación del estado tributario |
| POS y movilidad | Caja y bancos y facturación web | POS móvil/táctil, lector de barras, arqueo, devoluciones, ventas rápidas e impresión; piloto de conectividad intermitente |
| Contadores | Multiempresa y permisos por rol | Portal del contador por empresas autorizadas, calendario de cierres, expedientes y bandejas de revisión |
| Reportes | Contabilidad, inventario, cartera, compras y ventas | Tablero ejecutivo listo para usar con impuestos, ventas, margen, vencidos y flujo de caja, con posibilidad de abrir el documento fuente |

Aspecto diferencial de Aitrol. Las solicitudes, el presupuesto de compras, el cotejo parcial y la operación clínica integrada ofrecen líneas de diferenciación comercial. Contífico es la referencia inmediata para medir rapidez de puesta en marcha, facturación, movilidad y experiencia del contador.

### 5.5. SAVA (Sistema Avanzado de Distribución)

La interpretación de SAVA en esta evaluación corresponde al sistema utilizado en Ecuador bajo el nombre Sistema Avanzado de Distribución. Una investigación universitaria documenta reportes de bodega con cantidad, costo unitario, costo total y motivos de merma. Un informe financiero de 2019 identifica su uso para contabilidad. No se identificó una ficha oficial vigente suficiente para confirmar edición, APIs, facturación actual, nube, CRM o fabricación. [Universidad del Azuay, auditoría de Distribuidora Paldoni](https://dspace.uazuay.edu.ec/bitstream/datos/5632/1/11960.pdf#page=84) · [Informe financiero 2019](https://ecuadorpapers.org/ocr/96563%20LABORATORIOS%20OVALCOHOL%20CIA.%20LTDA./economica/Notas%20a%20los%20Estados%20Financieros%20-%20SCV.NIIF.96563.2019.1%202019-12-31%2012950571.pdf#page=14).

| Área | Evidencia SAVA y Aitrol | Propuesta para Aitrol |
| --- | --- | --- |
| Saldo de bodega | SAVA documenta cantidades y valor de productos. Aitrol tiene existencias y kárdex valorizado. | Reportes de stock al corte, rotación, existencias críticas y diferencias por bodega |
| Mermas | El reporte histórico registra motivos de deterioro. Aitrol contempla ajustes de inventario. | Tipificar merma, caducidad, avería y pérdida; responsable, evidencia, autorización e impacto contable |
| Contabilidad | Se documenta uso contable histórico. Aitrol integra partida doble con movimientos. | Trazabilidad hasta el documento original y cuadre automático de los auxiliares de inventario |
| Distribución moderna | Oferta vigente por confirmar | Reservas, preparación de pedidos, entrega parcial, guías, rutas, prueba de entrega y devoluciones |

La distribución moderna es una meta propuesta para Aitrol. Si se dispone de una versión concreta o manual vigente de SAVA, conviene completar sus controles en esta matriz antes de afirmar paridad con ese producto.

## 6. Arquitectura, seguridad y madurez empresarial

| Dimensión | Evidencia local | Trabajo necesario para competir internacionalmente |
| --- | --- | --- |
| Arquitectura modular | Casos de uso Application y, en varios paquetes, Domain/Infrastructure; API v1; Rust con módulos de dominio | Completar contratos de negocio y paridad, mantener una fuente de verdad por flujo y validar migración de datos/exportaciones |
| Consistencia de transacciones | Pruebas de asientos automáticos, recepciones, devoluciones y transferencias valorizadas; claves de operación en flujos | Pruebas concurrentes de stock, secuenciales, pagos, camas, aprobación y reversión; conciliación periódica de auxiliares |
| Tenencia y permisos | Contexto, middleware `VerificarEmpresa`, `VerificarPermiso`, Sanctum y pruebas de aislamiento | Matriz exhaustiva de acceso directo, archivos, exportaciones y APIs; política de segregación de funciones, revisión de privilegios, MFA/SSO y auditoría de acceso sensible |
| Seguridad de datos | Auditoría, permisos y cifrado de registros clínicos documentados | Validar rotación de secretos, gestión de claves, recuperación, controles de archivos, retención y privacidad; revisión independiente en entorno de prueba |
| Operación | Colas de importación, mantenimiento y documentación de despliegue | Observabilidad con métricas, alertas, trazas, runbooks, recuperación de respaldo y objetivos de disponibilidad verificables |
| Rendimiento | `PERFORMANCE_BENCHMARKS.md` registra la ausencia de medición comparable controlada Laravel/Rust | Medir p50/p95/p99, errores, memoria, CPU y concurrencia con datos iguales; comparar antes de declarar mejoras de rendimiento |
| Migración Rust | Evidencia incremental en `MIGRATION_STATUS.md` y `MIGRATION_PARITY_MATRIX.md`, soporte PostgreSQL/MariaDB y rutas nativas | Inventario completo actualizado; escenarios web/API/BD/visual con mismo resultado; finalizar componente fiscal PHP CLI/DOM/OpenSSL; criterios de aceptación y recuperación antes del cambio de motor |
| Cumplimiento | Fiscalidad ecuatoriana y documentación clínica MSP incorporadas | Validación con profesionales responsables, normativa vigente y escenarios certificados; comprobación de todos los documentos y procesos en el ambiente aplicable |
| Producto y adopción | Panel contextual, interfaz web y diseño de formularios | Onboarding medido, accesibilidad, pruebas por rol, materiales de capacitación, gestión del ciclo de releases y soporte con niveles de servicio |

Fuentes locales: [seguridad de migración](SECURITY_AUDIT.md), [rendimiento](PERFORMANCE_BENCHMARKS.md), [ruta de migración](MIGRATION_ROADMAP.md), [matriz de pruebas](TEST_MATRIX.md), [paridad de rutas](ROUTE_PARITY.md), [despliegue](DEPLOYMENT.md), [permisos](app/Http/Middleware/VerificarPermiso.php), [empresa](app/Http/Middleware/VerificarEmpresa.php), [Vicky](app/Services/VickyReportes.php).

## 7. Hoja de ruta recomendada

Prioridades relativas según impacto transversal y riesgo funcional. Las ventanas son etapas propuestas, cuya duración depende del equipo, disponibilidad y alcance del piloto.

| Prioridad | Entrega | Inspiración | Criterio de aceptación |
| --- | --- | --- | --- |
| P0 — fundación | Resolver los diez casos administrativos con resultado no aprobado de esta evaluación | Garantía de calidad y control de procesos | Los 60 casos seleccionados finalizan correctamente, conservando comprobaciones de integridad, contexto, firma y permisos. |
| P0 — fundación | Auditor completo de paridad Laravel/Rust, aislamiento de empresa, permisos y efectos en BD | SAP, Dynamics | El mismo escenario en datos descartables produce estados, responsables, documentos y asientos equivalentes; bloqueo de accesos ajenos y ausencia de duplicados |
| P0 — fundación | Cierre financiero guiado y reconciliación de cartera, inventario y mayor | SAP | Conciliación automática al corte, diferencias explicadas, cierre bloqueado ante errores y reversión auditada |
| P0 — fundación | Bandeja fiscal SRI y pruebas integrales por documento y ambiente | Contífico, Odoo | XML/XSD, firma, rechazo, autorización, PDF, entrega, reintento y auditoría reproducibles con servicios simulados o certificación autorizada |
| P0 — seguridad | Roles sensibles, segregación, controles de descarga y respaldo restaurable | SAP, Dynamics | Matriz de acceso probada sobre dos empresas, restauración de una copia descartable y registro de acciones críticas |
| P1 — mercado | POS y ciclo completo pedido–entrega–factura–cobro | Odoo, Contífico | Cuadre de caja, devolución, varios medios de pago, kárdex y asiento; repetición segura ante fallo de red |
| P1 — mercado | Lotes, series, vencimientos y FEFO con reservas por bodega | Odoo, SAP, SAVA | Trazabilidad de extremo a extremo y bloqueo de lotes vencidos según política; retiro por lote y cuadre contable |
| P1 — mercado | CRM y tableros por rol; alertas de cartera, vencimiento y compras | Odoo, Dynamics, Contífico | Seguimiento de oportunidad a cobro, tareas por responsable y enlace al origen de cada importe |
| P1 — mercado | Portal del cliente, proveedor y contador | Odoo, Contífico | Acceso por identidad y empresa, documentos, estados de cuenta, entregas y aprobaciones auditables |
| P1 — vertical salud | Seguridad de medicación, entrega clínica y seguimiento de resultados | [Comparativo hospitalario](COMPARATIVO_HOSPITALIZACION.md) | Piloto controlado con paciente sintético, lectura de pulsera/producto, excepciones documentadas y seguimiento cerrado |
| P2 — crecimiento | Motor de flujos y aprobaciones configurable; webhooks y BI | Dynamics, SAP | Regla por empresa, monto, rol y centro; reintentos, trazas y contratos API verificados |
| P2 — crecimiento | Manufactura ligera y costeo; MRP en segunda iteración | Odoo, SAP, Dynamics | BoM versionada, orden, consumo, producto terminado, desperdicio, costo y asiento; posteriormente cálculo de necesidades |
| P2 — crecimiento | Multimoneda, consolidación, intercompañía y presupuestos financieros | SAP, Dynamics | Diferencias cambiarias verificadas, eliminación de intercompañía, consolidación y conciliación contra saldos de referencia |
| P2 — crecimiento | Proyectos, servicios, mantenimiento preventivo, gestión de proveedores | Odoo, SAP, Dynamics | Costo/progreso por proyecto, mantenimiento por calendario y evaluación de proveedor con evidencia |
| P2 — crecimiento | Vicky, analítica y previsiones | Dynamics, SAP | Respuestas correctas contra reportes fuente, sin fuga de datos, con fechas y permisos; confirmación explícita para acciones sensibles |

### Orden de ejecución sugerido

1. **Etapa 1 — confiabilidad.** Inventariar los flujos existentes, cerrar las brechas P0, construir datos de referencia y establecer el nivel base de rendimiento y seguridad.
2. **Etapa 2 — competir en Ecuador.** POS, trazabilidad de inventario, fiscalidad y experiencia del contador. Validar con comercio, distribución y una organización de salud en entornos de prueba.
3. **Etapa 3 — paquete ERP de crecimiento.** CRM, portales, automatización, analítica, fabricación ligera y gestión de proyectos.
4. **Etapa 4 — madurez internacional.** Multimoneda, consolidación, cumplimiento por país, planificación avanzada, integración empresarial y evidencia de operación a escala.

## 8. Cómo demostrar paridad funcional real

Usar el mismo catálogo, depósitos, períodos, impuestos definidos para los casos y perfiles de usuario en Aitrol y el producto de referencia, con datos sintéticos. Las metas de servicio se pueden pactar con el negocio. Las cifras sugeridas a continuación son condiciones de aceptación de pruebas, no mediciones observadas.

| Escenario de evaluación | Resultado exigido |
| --- | --- |
| Compra con presupuesto | Solicitud aprobada por otra persona, reserva de presupuesto, orden, recepción parcial, cuenta transitoria, factura, devolución, pago y reversión conciliados |
| Venta con stock | Reserva y entrega cuando estén disponibles, factura, cobro parcial, nota de crédito, reversión y saldo reconciliado en cartera e inventario |
| Cierre mensual | Balance de comprobación cuadrado, estados financieros reproducibles, auxiliares y diferencias conciliados, período cerrado con permisos |
| IVA y SRI | Casos por tipo documental y ambiente, rechazo y reintento, trazabilidad y ausencia de secuenciales duplicados |
| Inventario y distribución | Trazar cantidad y valor por bodega, lote/serie cuando esté implementado, picking, merma y guía; comparar costo y saldo al cierre |
| Nómina | Casos de rubros, novedades, vacaciones, cierre y reportes tributarios; verificar montos contra casos revisados por nómina/contabilidad |
| Seguridad | Cero accesos cruzados en la matriz de casos de prueba; token de alcance insuficiente rechazado; bitácora de cambios críticos recuperable |
| Concurrencia | Cero duplicados y asientos inconsistentes ante reintentos y solicitudes simultáneas en escenarios definidos |
| Usabilidad | Medir tiempo desde alta hasta primera operación, tiempo de factura, error de captura, tareas completadas y pasos por perfil |
| Rendimiento | Registrar p50, p95, p99, errores y consumo a una carga de datos y concurrencia determinada; objetivo acordado por proceso |
| Continuidad | Restauración comprobada con datos sintéticos; RPO y RTO definidos y medidos |
| Salud | Facturar una estancia con cargos por pagador, vínculo a documentos y asientos, revisión clínica, permisos, trazabilidad y prueba de interoperabilidad validada |

## 9. Posicionamiento recomendado

La combinación con mayor potencial para Aitrol es la facilidad modular de Odoo, el control financiero de SAP, la productividad y automatización de Dynamics, la localización y simplicidad de Contífico, y la operación de distribución que se busca en SAVA. Aitrol aporta además sus propios procesos de salud y la integración con la administración de Ecuador.

**Meta próxima:** competir de forma demostrable con ERP para pymes de Ecuador en contabilidad, facturación, comercio, distribución y administración clínica; avanzar progresivamente hacia controles empresariales internacionales.

El resultado esperado debe medirse con procesos completos, resultados contables correctos, niveles de acceso, facilidad de adopción, desempeño y capacidad de recuperación. Una vez se disponga de demos de los competidores y un entorno descartable equivalente, la evaluación puede complementarse con una prueba práctica lado a lado.

