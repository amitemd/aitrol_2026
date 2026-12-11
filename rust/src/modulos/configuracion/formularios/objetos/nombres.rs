use sha2::{Digest, Sha256};

pub(super) fn referencia(tabla: &str, columna: Option<&str>) -> String {
    let mut hash = Sha256::new();
    hash.update(tabla);
    if let Some(columna) = columna {
        hash.update([0]);
        hash.update(columna);
    }
    let huella = hash.finalize();
    let prefijo = if columna.is_some() { "C" } else { "T" };
    format!(
        "{prefijo}-{:02X}{:02X}{:02X}{:02X}{:02X}",
        huella[0], huella[1], huella[2], huella[3], huella[4]
    )
}

pub(super) fn modulo(tabla: &str) -> &'static str {
    match tabla.split('_').next().unwrap_or("") {
        "af" => "Activos fijos",
        "amb" => "Ambulatorio",
        "hosp" => "Hospitalización",
        "cb" => "Caja y bancos",
        "co" => "Contabilidad",
        "com" => "Compras",
        "inv" => "Inventarios",
        "rh" | "rrhh" => "Recursos humanos",
        "tr" | "sri" => "Tributario",
        "vt" | "ven" | "ventas" | "facturas" => "Ventas",
        "auditoria" => "Auditoría",
        "erp" => "Administración",
        "personas" | "persona" | "ciudades" | "provincias" | "paises" | "tipos" => {
            "Personas y ubicación"
        }
        "formularios" => "Diseñador de formularios",
        "users" | "roles" | "rol" | "permiso" | "permisos" | "password" | "personal"
        | "sessions" => "Usuarios y acceso",
        "cache" | "dashboard" | "menu" | "migrations" | "jobs" | "job" | "failed"
        | "ejecuciones" => "Sistema",
        _ => "Otros datos",
    }
}

pub(super) fn alias_tabla(tabla: &str, etiqueta: &str) -> String {
    if let Some((prefijo, alias)) = tabla.split_once('_')
        && matches!(
            prefijo,
            "af" | "amb" | "hosp" | "cb" | "co" | "com" | "erp" | "inv" | "rh" | "rrhh"
                | "sri" | "tr" | "ven" | "vt" | "per" | "seg" | "sis" | "fd" | "cfg" | "aud"
        )
        && !alias.is_empty()
    {
        return alias.into();
    }

    match tabla {
        "users" => "usuarios".into(),
        "sessions" => "sesiones".into(),
        _ if !etiqueta.starts_with("Objeto de datos ") => tabla.into(),
        _ => referencia(tabla, None),
    }
}

pub(super) fn tabla(tabla: &str) -> String {
    let conocida = match tabla {
        "af_activos" => "Bienes y activos fijos",
        "af_catalogos" => "Catálogos de activos fijos",
        "af_depreciaciones" => "Depreciaciones de activos",
        "af_movimientos" => "Movimientos de activos",
        "af_ordenes" => "Órdenes de trabajo de activos",
        "amb_adjuntos" => "Archivos de atenciones ambulatorias",
        "amb_catalogos_agenda" => "Catálogos de Ambulatorio",
        "amb_cie" | "amb_cie10" => "Clasificación de diagnósticos",
        "amb_pacientes" => "Pacientes",
        "amb_recursos_agenda" => "Recursos y horarios de agenda",
        "amb_recursos_clinicos" => "Recursos clínicos",
        "amb_registros" => "Registros de Ambulatorio",
        "amb_transiciones" => "Cambios de estado de turnos",
        "amb_turnos" => "Turnos de Ambulatorio",
        "amb_vademecum" => "Catálogo de medicamentos",
        "auditoria_eventos" => "Bitácora de auditoría",
        "cache" => "Almacenamiento temporal",
        "cache_locks" => "Bloqueos de almacenamiento temporal",
        "cb_asientos" => "Registros de caja y bancos",
        "cb_cierres" => "Cierres de caja",
        "cb_conciliaciones" => "Conciliaciones bancarias",
        "cb_cuentas" => "Cuentas de caja y bancos",
        "cb_extractos" => "Extractos bancarios",
        "cb_lineas_extracto" => "Movimientos del extracto bancario",
        "cb_operaciones" => "Operaciones de tesorería",
        "ciudades" => "Ciudades",
        "co_asientos" => "Asientos contables",
        "co_centros_costos" => "Centros de costos",
        "co_cuentas" => "Plan de cuentas",
        "co_integraciones" => "Integraciones contables",
        "co_lineas" => "Detalle de asientos contables",
        "co_periodos" => "Períodos contables",
        "co_plan_cuentas_plantilla" => "Plantillas del plan de cuentas",
        "com_aplicaciones_recepcion" => "Aplicaciones de recepciones de compra",
        "com_decisiones_orden_compra" => "Decisiones sobre órdenes de compra",
        "com_documentos" => "Documentos de compras",
        "com_eventos_solicitud_compra" => "Historial de solicitudes de compra",
        "com_facturas_programadas" => "Facturas de compra programadas",
        "com_facturas_recepciones" => "Facturas y recepciones de compra",
        "com_firmas_facturas" => "Firmas de facturas de compra",
        "com_lineas" => "Detalle de documentos de compras",
        "com_lineas_solicitud_compra" => "Detalle de solicitudes de compra",
        "com_politicas_aprobacion_compra" => "Políticas de aprobación de compras",
        "com_presupuestos_compra" => "Presupuestos de compra",
        "com_recurrencias" => "Recurrencias de compra",
        "com_solicitudes_compra" => "Solicitudes de compra",
        "com_sri_consultas" => "Consultas tributarias de compras",
        "dashboard_preferencias" => "Preferencias del panel general",
        "ejecuciones_mantenimiento" => "Historial de mantenimiento",
        "erp_clientes" => "Clientes",
        "erp_empresas" => "Empresas",
        "erp_identidad_empresas" => "Identidad de las empresas",
        "erp_parametros_fiscales" => "Parámetros fiscales",
        "erp_proveedores" => "Proveedores",
        "erp_sucursales" => "Sucursales",
        "failed_jobs" => "Tareas con error",
        "formularios_dinamicos" => "Borradores de formularios",
        "formularios_respuestas" => "Respuestas guardadas",
        "formularios_versiones" => "Versiones publicadas de formularios",
        "hosp_camas" => "Camas",
        "hosp_cirugia_eventos" => "Historial de eventos quirúrgicos",
        "hosp_cirugias" => "Cirugías",
        "hosp_emergencia_eventos" => "Eventos registrados en Emergencia",
        "hosp_estancias" => "Estancias hospitalarias",
        "hosp_habitaciones" => "Habitaciones hospitalarias",
        "hosp_movimientos" => "Movimientos hospitalarios",
        "hosp_pisos" => "Pisos hospitalarios",
        "hosp_quirofanos" => "Quirófanos",
        "hosp_servicios_preferencias" => "Preferencias de servicios hospitalarios",
        "hosp_solicitud_eventos" => "Historial de solicitudes hospitalarias",
        "hosp_solicitudes" => "Solicitudes hospitalarias",
        "inv_bodegas" => "Bodegas",
        "inv_categorias" => "Categorías de inventario",
        "inv_existencias" => "Existencias por bodega",
        "inv_guias_remision" => "Guías de remisión",
        "inv_importaciones" => "Importaciones de inventario",
        "inv_kardex" => "Movimientos del kárdex",
        "inv_marcas" => "Marcas de productos",
        "inv_operaciones" => "Operaciones de inventario",
        "inv_plantillas_contables" => "Plantillas contables de inventario",
        "inv_producto_imagenes" => "Imágenes de productos",
        "inv_productos" => "Productos",
        "inv_unidades" => "Unidades de medida",
        "job_batches" => "Lotes de tareas",
        "jobs" => "Tareas en cola",
        "menu" => "Opciones del menú",
        "menu_preferencias" => "Preferencias del menú",
        "migrations" => "Historial de cambios del esquema",
        "paises" => "Países",
        "password_reset_tokens" => "Recuperación de cuenta",
        "permiso_rol" => "Permisos asignados a roles",
        "permiso_usuario" => "Permisos directos por usuario",
        "permisos" => "Permisos del sistema",
        "persona_perfiles_clinicos" => "Perfiles clínicos de personas",
        "personal_access_tokens" => "Acceso de integraciones",
        "personas" => "Personas",
        "personas_importaciones" => "Importaciones de personas",
        "provincias" => "Provincias",
        "rh_contratos" => "Contratos laborales",
        "rh_empleados" => "Empleados",
        "rh_nominas" => "Nóminas",
        "rh_procesos" => "Procesos de recursos humanos",
        "rh_roles" => "Roles de pago",
        "rol_usuario" => "Roles asignados a usuarios",
        "roles" => "Roles de acceso",
        "sessions" => "Sesiones de usuario",
        "sri_codigos_retencion" => "Códigos tributarios de retención",
        "tipos_identificacion" => "Tipos de identificación",
        "tr_declaraciones" => "Declaraciones tributarias",
        "tr_documentos" => "Documentos tributarios",
        "tr_eventos" => "Historial tributario",
        "tr_nomina" => "Información tributaria de nómina",
        "users" => "Profesionales y usuarios",
        _ => {
            let parte = tabla
                .split_once('_')
                .filter(|_| modulo(tabla) != "Otros datos")
                .map_or(tabla, |(_, parte)| parte);
            return traducir(partes_de(parte))
                .unwrap_or_else(|| format!("Objeto de datos {}", referencia(tabla, None)));
        }
    };
    conocida.into()
}

pub(super) fn descripcion(tabla: &str) -> &'static str {
    match tabla {
        "personas" => {
            "Datos de identidad y contacto, como nombres, apellidos y documento. Clientes y pacientes pueden referirse a una persona."
        }
        "erp_clientes" => {
            "Registros comerciales de clientes por empresa. Para nombres, apellidos y documento, consulta Personas."
        }
        "amb_pacientes" => {
            "Ficha de paciente por empresa. Para nombres, apellidos y documento, consulta Personas."
        }
        "amb_catalogos_agenda" => {
            "Lista de especialidades, consultorios, quirófanos, seguros y convenios. El nombre identifica una opción del catálogo."
        }
        "amb_registros" => {
            "Notas y entradas clínicas de una atención. Se relacionan con un turno ambulatorio y con el profesional que las registró."
        }
        "amb_turnos" => {
            "Citas con paciente, profesional, horario, consultorio, especialidad y seguro."
        }
        "hosp_estancias" => {
            "Ingresos y egresos hospitalarios, con su persona, unidad y cama asignada."
        }
        "users" => {
            "Cuentas de acceso y profesionales de la empresa. La especialidad asignada se toma del catálogo ambulatorio."
        }
        "erp_proveedores" => "Identificación y datos de contacto de los proveedores de la empresa.",
        "inv_productos" => "Catálogo de artículos y sus datos comerciales y de inventario.",
        "hosp_camas" => "Ubicación y estado de las camas en las habitaciones del hospital.",
        _ => "",
    }
}

pub(super) fn campo(tabla: &str, columna: &str, tipo: &str) -> (String, &'static str, bool) {
    let especial = match (tabla, columna) {
        ("amb_catalogos_agenda", "nombre") => (
            "Nombre de la opción",
            "Nombre visible de la especialidad, espacio o convenio.",
            false,
        ),
        ("amb_catalogos_agenda", "campo") => (
            "Categoría del catálogo",
            "Distingue especialidad, espacio y seguro o convenio.",
            true,
        ),
        ("amb_catalogos_agenda", "clave_nombre") => (
            "Clave interna del nombre",
            "El sistema la usa para identificar nombres repetidos.",
            true,
        ),
        ("amb_catalogos_agenda", "es_quirofano") => (
            "Es quirófano",
            "Distingue un quirófano de un consultorio.",
            false,
        ),
        ("amb_registros", "id_turno") => (
            "Turno relacionado",
            "Atención ambulatoria a la que pertenece la entrada.",
            false,
        ),
        ("amb_registros", "id_usuario") => (
            "Profesional que registró",
            "Cuenta de la persona que registró la entrada clínica.",
            false,
        ),
        ("amb_registros", "id_orden") => (
            "Orden clínica relacionada",
            "Orden a la que se refiere la entrada, cuando aplica.",
            false,
        ),
        ("amb_registros", "tipo") => ("Tipo de registro clínico", "", false),
        ("amb_registros", "clave") => ("Clasificación de la entrada clínica", "", false),
        ("amb_registros", "contenido") => (
            "Contenido de la entrada clínica",
            "Datos documentados durante la atención.",
            false,
        ),
        ("users", "id_especialidad_ambulatoria") => (
            "Especialidad asignada",
            "Especialidad del profesional en la empresa activa.",
            false,
        ),
        ("personas", "nombre") => (
            "Nombres de la persona",
            "Nombres registrados en su ficha de identidad.",
            false,
        ),
        ("personas", "apellido") => (
            "Apellidos de la persona",
            "Apellidos registrados en su ficha de identidad.",
            false,
        ),
        ("personas", "identificacion") => (
            "Documento de identidad",
            "Número de identificación de la persona.",
            false,
        ),
        ("erp_clientes" | "amb_pacientes", "id_persona") => (
            "Persona vinculada",
            "Referencia a Personas, donde se consultan nombres, apellidos y documento.",
            false,
        ),
        (_, "id") => (
            "Identificador del registro",
            "Referencia que identifica este registro.",
            true,
        ),
        (_, "id_empresa") => (
            "Empresa del registro",
            "El sistema usa la empresa activa para delimitar los registros.",
            true,
        ),
        (_, "created_at") => (
            "Fecha de creación",
            "Fecha registrada automáticamente.",
            true,
        ),
        (_, "updated_at") => (
            "Última modificación",
            "Fecha registrada automáticamente.",
            true,
        ),
        (_, "deleted_at") => ("Fecha de baja", "", true),
        (_, "activo" | "activa") => ("Estado activo", "", false),
        (_, "nombre" | "name") => ("Nombre", "", false),
        (_, "email" | "correo") => ("Correo electrónico", "", false),
        (_, "email_verified_at") => ("Fecha de verificación del correo", "", true),
        (_, "estado") => ("Estado", "", false),
        (_, "id_persona") => ("Persona vinculada", "", false),
        (_, "id_usuario_creacion" | "creado_por") => ("Usuario que creó el registro", "", true),
        (_, "id_usuario_modificacion") => ("Usuario que modificó el registro", "", true),
        (
            _,
            "password"
            | "remember_token"
            | "token"
            | "sha256"
            | "huella"
            | "huella_reserva"
            | "certificado_cifrado",
        ) => ("Dato protegido", "Campo interno de seguridad.", true),
        _ => {
            if let Some(relacion) = columna
                .strip_prefix("id_")
                .or_else(|| columna.strip_suffix("_id"))
                .and_then(|nombre| traducir(partes_de(nombre)))
            {
                return (
                    format!("Referencia · {relacion}"),
                    "Vínculo con otro registro.",
                    false,
                );
            }
            let parte = columna.strip_suffix("_at").unwrap_or(columna);
            let traducido = traducir(partes_de(parte));
            let etiqueta = match (traducido, parte != columna) {
                (Some(texto), true) => format!("Fecha · {texto}"),
                (Some(texto), false) => texto,
                (None, _) => format!(
                    "Dato de {} · {}",
                    tipo.to_lowercase(),
                    referencia(tabla, Some(columna))
                ),
            };
            return (etiqueta, "", false);
        }
    };
    (especial.0.into(), especial.1, especial.2)
}

fn partes_de(identificador: &str) -> impl Iterator<Item = &str> {
    identificador.split('_').filter(|parte| !parte.is_empty())
}

fn traducir(partes: impl Iterator<Item = impl AsRef<str>>) -> Option<String> {
    let palabras: Vec<_> = partes.filter_map(|parte| palabra(parte.as_ref())).collect();
    let texto = palabras.join(" ");
    let mut caracteres = texto.chars();
    Some(
        caracteres
            .next()?
            .to_uppercase()
            .chain(caracteres)
            .collect(),
    )
}

fn palabra(parte: &str) -> Option<&'static str> {
    Some(match parte {
        "accion" => "acción",
        "actualizacion" => "actualización",
        "anio" => "año",
        "aprobacion" => "aprobación",
        "categoria" => "categoría",
        "codigo" => "código",
        "comision" => "comisión",
        "conciliacion" => "conciliación",
        "concentracion" => "concentración",
        "configuracion" => "configuración",
        "creacion" => "creación",
        "depreciacion" => "depreciación",
        "descripcion" => "descripción",
        "dia" => "día",
        "direccion" => "dirección",
        "distribucion" => "distribución",
        "duracion" => "duración",
        "emision" => "emisión",
        "habitacion" => "habitación",
        "identificacion" => "identificación",
        "imagenes" => "imágenes",
        "importacion" => "importación",
        "integracion" => "integración",
        "limite" => "límite",
        "linea" => "línea",
        "lineas" => "líneas",
        "maximo" => "máximo",
        "minimo" => "mínimo",
        "modificacion" => "modificación",
        "modulo" => "módulo",
        "nomina" => "nómina",
        "numero" => "número",
        "observacion" => "observación",
        "opcion" => "opción",
        "pais" => "país",
        "parametro" => "parámetro",
        "periodo" => "período",
        "politica" => "política",
        "presentacion" => "presentación",
        "proxima" => "próxima",
        "quirofano" => "quirófano",
        "razon" => "razón",
        "recepcion" => "recepción",
        "retencion" => "retención",
        "revision" => "revisión",
        "sanguineo" => "sanguíneo",
        "tecnica" => "técnica",
        "telefono" => "teléfono",
        "tesoreria" => "tesorería",
        "titulo" => "título",
        "urbanizacion" => "urbanización",
        "util" => "útil",
        "via" => "vía",
        "iva" => "IVA",
        "ruc" => "RUC",
        "sri" => "SRI",
        _ => {
            return PALABRAS_SIN_CAMBIO
                .split_ascii_whitespace()
                .find(|palabra| *palabra == parte);
        }
    })
}

const PALABRAS_SIN_CAMBIO: &str = "
    accion principal activo activa activos acumulado adjuntos agenda alta alergias apellido
    apellidos aporte archivo area asiento asientos auxiliar banco base bodega bodegas caja cama
    camas canal cantidad cargo caso celular centro certificado ciudad clase cliente clientes
    cobro cobros color comercial compra compras concepto confirmada consultorio contenido
    contrato cortesia costo costos creado creador cuenta cuentas datos debe departamento
    descuento desde destino detalle diagnostico diferencia documento documentos efectivo egreso
    ejercicio empleado empresa emisor enfermedad especialidad establecimiento estado estancia
    etapa evento existencia externo fabricante factura facturas fase fecha ficha fin firma
    firmado flujo forma formato formulario foto frecuencia fuente grupo haber hasta historia
    horas importe impuesto incompleto ingreso ingresos inicio laboratorio lote manzana marca
    medicamento medico mensajes modelo moneda monto motivo movimiento movimientos nacimiento
    neto nivel nombre nombres nota observaciones orden origen paciente pagada pago patrimonio
    perfil permiso persona personal piso placa plantilla porcentaje precio presupuesto primer
    primera prioridad procedencia procedimiento proceso producto productos profesional
    programada protegido proveedor provincia puerto recurso referencia registro reglas remision
    responsable respuesta resultado resumen rol ruta saldo salida sanitario segundo seguro
    serie sexo social solicitud subcuenta subtotal sucursal sueldo tasa tercero tipo total
    transaccion transporte transportista turno unidad usuario valor variacion vencimiento venta
    ventas vida vigente villa
";
