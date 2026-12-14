# Hospitalización en Aitrol

Aitrol vincula ingreso, cama, traslados, órdenes, cuidados, cirugía, farmacia y egreso a una misma estancia. Su ventaja concreta para Ecuador es la continuidad entre el expediente clínico, los formularios MSP con datos y la cuenta hospitalaria con facturación, inventario y asiento. La brecha principal está en asignar cada pendiente a un responsable y demostrar que se atendió a tiempo.

La comparación se basa en el código y las pruebas disponibles de Aitrol Rust y en documentación pública. Para evaluar superioridad hacen falta resultados de instalaciones comparables con casos equivalentes.

## Comparativo por flujo

| Flujo | Referencia | Qué tiene Aitrol | Brecha que importa |
| --- | --- | --- | --- |
| Admisión, traslados y camas | Bahmni publica un censo configurable, colas de ingreso y egreso y disposición física de camas. [Bahmni](https://www.bahmni.org/inpatient-management/) | Estancia única, estados de cama, traslado con origen y destino y confirmación de entrega. La nueva bandeja reúne recepciones pendientes. | Asignar limpieza, bloqueo y entrega de camas y medir el tiempo hasta disponibilidad. |
| Trabajo del equipo en piso | Epic organiza el trabajo por disciplina y unidad para equipos de agudos, hospitalización y cuidados intensivos. [Epic](https://www.epic.com/software/acute-and-inpatient-care/) | Ficha por estancia, perfiles de servicio, órdenes, resultados, Enfermería y documentos. La nueva bandeja reúne pendientes de la empresa. | Asignación por profesional y turno, filtros por unidad y continuidad de pendientes tras el egreso. |
| Emergencia, UCI y UCIN | Epic describe herramientas de atención aguda y seguimiento de pacientes críticos. [Epic](https://www.epic.com/software/acute-and-inpatient-care/) | Triaje, constantes, Glasgow, valoración, evolución, transición de Emergencia a piso y servicios separados de UCI y UCIN. | Flujosheets de cuidados críticos y neonatales, captura de equipos y alertas institucionales validadas. Distinguir las notas libres de las mediciones estructuradas. |
| Medicación | Oracle Health muestra actividades pendientes y verifica paciente y medicamento por código de barras, con motivos de excepción. [Oracle Health](https://docs.oracle.com/en/industries/health/oracle-health-ehr/ehrfg/oracle-health-ehr-user-guide.pdf#page=75) | Pauta estructurada, cálculo de cantidad, control de alergias, dispensación, agenda, administración, omisión y rechazo. Se añadió una bandeja de dosis vencidas, próximas en cuatro horas y en espera de dispensación. | Verificación con pulsera y medicamento, excepciones trazables y controles de medicación de alto riesgo validados por Farmacia. |
| Órdenes e informes | Joint Commission describe el seguimiento hasta que los resultados llegan a un profesional responsable. HL7 distingue la solicitud del informe diagnóstico. [Joint Commission](https://digitalassets.jointcommission.org/api/public/content/77c6421712dc463eae4b2398f9bf01a5) · [HL7 FHIR](https://hl7.org/fhir/R4/servicerequest.html) | Órdenes e informes vinculados, PDF individual, criticidad manual y revisión con conducta, autor y fecha. Los informes críticos admiten responsable, respaldo y plazo de revisión. Una bandeja conserva el contacto pendiente con el paciente o su representante tras la revisión y el egreso. | Indicadores de tiempo hasta la comunicación, alertas operativas y validación de los criterios y plazos por servicio. |
| Relevo clínico | I-PASS estructura gravedad, resumen, acciones, contingencias y síntesis del receptor. La OMS aborda la seguridad de la medicación en transiciones. [AHRQ](https://www.ahrq.gov/teamstepps-program/curriculum/communication/tools/ipass.html) · [OMS](https://www.who.int/publications/i/item/WHO-UHC-SDS-2019.9) | Entrega cifrada, recepción fechada, revisión del tratamiento en traslados y conciliación documentada al egreso. La pantalla ahora registra estado clínico, acciones y contingencias por separado. | Conciliación estructurada de medicación domiciliaria y hospitalaria, asignación de acciones y aplicación del relevo al cambio de turno de Enfermería. |
| Cirugía y recuperación | La OMS contempla pausas antes de anestesia, antes de la incisión y antes de salir de quirófano. [OMS](https://www.who.int/docs/default-source/patient-safety/9789241598590-eng-checklist.pdf) | Equipo y quirófano planificados, preparación, pausa, verificación de salida y Recuperación, con control de transiciones. | Lista por ítem con responsables, registro de excepciones y validación de la versión institucional en sala. |
| Expediente, egreso e interoperabilidad | FHIR ofrece recursos separados para solicitudes, informes y tareas. [HL7 FHIR](https://hl7.org/fhir/R4/workflow.html) | Epicrisis, balance, administración, órdenes en formularios MSP y trazabilidad de consumos. El episodio relaciona facturación, inventario y contabilidad. | Interfaces de Hospitalización con LIS y PACS, identidad compartida, perfiles FHIR probados, firma electrónica clínica y captura especializada donde todavía falta. |
| Operación y seguridad | Criterios de evaluación de la instalación de Aitrol. | Permisos por servicio y empresa, cifrado de registros clínicos y autoría de transiciones. | Verificar continuidad ante caída de red, restauración de respaldos, trazabilidad de consultas clínicas y métricas de calidad en un piloto real. |

## Selección incorporada en Rust

1. **Pendientes clínicos**, accesible desde la portada. Agrupa resultados, dosis y recepciones de traslado. Cada registro abre el punto de trabajo de la estancia. Se reutilizan los permisos del servicio y el alcance por empresa.
2. **Revisión de resultados** de Laboratorio, Imágenes y Procedimientos. La criticidad la indica quien publica. Un profesional autorizado documenta la conducta o seguimiento. Se conservan el informe original y la revisión cifrada. El reintento del mismo guardado conserva una sola revisión. La bandeja admite resultados pendientes en estancias egresadas.
3. **Entrega estructurada entre unidades**, basada en I-PASS. La pantalla solicita el estado declarado, resumen, acciones y contingencias. El equipo receptor guarda su síntesis. El historial y los documentos del episodio muestran los campos registrados.

La bandeja es un medio interno. La comunicación inmediata de resultados críticos requiere destinatario asignado, escalamiento y validación del procedimiento institucional.

La verificación con datos sintéticos en MariaDB comprobó el aislamiento por empresa y permisos, la preservación de una sola revisión bajo dos guardados concurrentes, el estado de las dosis y el traslado con confirmación de recepción. Edge abrió las tres bandejas a 390 px.

## Orden de mejora

| Prioridad | Entrega | Cómo medirla |
| --- | --- | --- |
| 1 | Identificación con pulsera y verificación de medicación al pie de cama. Catálogo de códigos, excepciones y piloto en una unidad. | Administraciones con doble lectura, excepciones por motivo y discrepancias interceptadas. |
| 1 | Medir el seguimiento de resultados críticos y configurar avisos operativos. | Tiempo desde la publicación hasta la revisión y la confirmación con el paciente. Pendientes sin responsable y después del egreso. |
| 1 | Conciliación estructurada al ingreso, traslado y alta. | Proporción de estancias con conciliación por transición y discrepancias pendientes al egreso. |
| 2 | Censo operativo con asignación por cama, profesional y turno. | Tiempo de entrega de cama, pendientes reasignados y recepciones sin confirmar. |
| 2 | Lista quirúrgica verificable por ítem y rol. | Cumplimiento por pausa y excepciones justificadas. |
| 3 | Contratos con LIS y PACS y perfiles FHIR validados con un socio real. | Conformidad, resultados ligados a la orden correcta y recuperación de errores o duplicados. |

Establecer una línea base por unidad, perfil y turno. Comparar la mediana y el percentil 90 de los tiempos junto con la carga de documentación.
