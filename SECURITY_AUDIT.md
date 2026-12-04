# Auditoría de seguridad de la migración

La revisión inicial de los selectores cubrió autenticación, contexto de empresa, consultas parametrizadas y límites de petición. La prueba PostgreSQL incluyó dos empresas y verificó el filtro contable. El endpoint público de catálogos fijos entrega etiquetas generales. El período requiere sesión.

| Pendiente | Evidencia necesaria |
| --- | --- |
| Acceso directo a registros y descargas | Solicitudes con IDs de otra empresa y roles con permisos de lectura, escritura e impresión separados. |
| Archivos privados y adjuntos | Validar alcance del titular, ruta, tipo de contenido y sesión en cada entrega. |
| Sesiones y cambios de estado | Comparar cookies, expiración, origen de mutaciones, auditoría y rate limiting. |
| PostgreSQL | Verificar rol de ejecución, pertenencia, propiedad de tablas y viabilidad de RLS con conexiones reutilizadas. |
| Terceros y secretos | Usar perfiles de prueba. Verificar permisos y logs sin volcar contraseñas, certificados ni tokens. |
