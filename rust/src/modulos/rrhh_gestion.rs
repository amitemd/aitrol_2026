use mysql::Value as Sql;
use serde_json::Value;

use super::{Alcance, Error, NO_ENCONTRADO, Seccion, activo, numero, registro, seccion, texto};
use crate::modulos::{
    clientes::{dominio::COMPONENTES, infraestructura::{actualizar_persona, persona_por_identificacion}},
    configuracion::{
        administracion::{bandera, entero, opcional},
        persistencia::marca,
    },
};
use crate::persistencia::{Conexion, Consulta};

#[derive(Clone, Copy)]
pub(super) struct Proceso {
    pub tipos: &'static [(&'static str, &'static str)],
    pub empleado: bool,
    pub inicio: &'static str,
    pub fin: &'static str,
    pub cantidad: &'static str,
    pub importe: bool,
    pub estados: Option<[&'static str; 3]>,
}

impl Proceso {
    const fn nuevo(tipos: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            tipos,
            empleado: true,
            inicio: "",
            fin: "",
            cantidad: "",
            importe: false,
            estados: None,
        }
    }
}

pub(super) fn proceso(s: Seccion) -> Option<Proceso> {
    let flujo = match s.clave {
        "organizacion" => Proceso {
            empleado: false,
            ..Proceso::nuevo(&[
                ("departamento", "Departamento"),
                ("cargo", "Cargo"),
                ("turno", "Turno"),
                ("centro-costo", "Centro de costo"),
            ])
        },
        "asistencia" => Proceso {
            inicio: "Fecha de asistencia",
            cantidad: "Horas",
            ..Proceso::nuevo(&[
                ("jornada", "Jornada"),
                ("extra", "Horas extra"),
                ("atraso", "Atraso"),
                ("ausencia", "Ausencia"),
            ])
        },
        "permisos" => Proceso {
            inicio: "Desde",
            fin: "Hasta",
            ..Proceso::nuevo(&[
                ("vacaciones", "Vacaciones"),
                ("licencia", "Licencia"),
                ("permiso", "Permiso"),
            ])
        },
        "saldos-vacaciones" => Proceso {
            inicio: "Fecha de disponibilidad",
            cantidad: "Días calendario",
            ..Proceso::nuevo(&[("credito", "Abono de días")])
        },
        "conceptos" => Proceso {
            inicio: "Vigente desde",
            fin: "Vigente hasta",
            importe: true,
            cantidad: "Porcentaje sobre el sueldo base",
            ..Proceso::nuevo(&[
                ("ingreso-fijo", "Ingreso fijo"),
                ("descuento-fijo", "Descuento fijo"),
                ("ingreso-porcentual", "Ingreso porcentual"),
                ("descuento-porcentual", "Descuento porcentual"),
            ])
        },
        "novedades" => Proceso {
            inicio: "Fecha de aplicación",
            importe: true,
            ..Proceso::nuevo(&[
                ("ingreso", "Ingreso"),
                ("descuento", "Descuento"),
                ("cuota", "Cuota de préstamo o anticipo"),
            ])
        },
        "prestamos" => Proceso {
            inicio: "Fecha de desembolso",
            importe: true,
            ..Proceso::nuevo(&[("prestamo", "Préstamo"), ("anticipo", "Anticipo")])
        },
        "decimos" => Proceso {
            inicio: "Fecha de pago en nómina",
            importe: true,
            ..Proceso::nuevo(&[
                ("decimo-tercero", "Décimo tercero"),
                ("decimo-cuarto", "Décimo cuarto"),
                ("utilidades", "Utilidades"),
                ("vacaciones-pago", "Vacaciones · importe reconocido"),
                ("beneficio", "Otro beneficio"),
            ])
        },
        "reclutamiento" => Proceso {
            empleado: false,
            inicio: "Fecha de registro",
            fin: "Fecha límite",
            estados: Some(["En revisión", "Seleccionado o cubierto", "Descartado"]),
            ..Proceso::nuevo(&[("vacante", "Vacante"), ("candidatura", "Candidatura")])
        },
        "incorporacion" => Proceso {
            inicio: "Fecha programada",
            estados: Some(["Por completar", "Completado", "Cancelado"]),
            ..Proceso::nuevo(&[
                ("ingreso", "Tarea de incorporación"),
                ("salida", "Tarea de desvinculación"),
            ])
        },
        "desempeno" => Proceso {
            inicio: "Fecha de evaluación",
            cantidad: "Puntuación sobre 100",
            ..Proceso::nuevo(&[("objetivo", "Objetivo"), ("evaluacion", "Evaluación")])
        },
        "capacitacion" => Proceso {
            inicio: "Fecha de capacitación",
            fin: "Fecha de vencimiento",
            cantidad: "Horas",
            ..Proceso::nuevo(&[("curso", "Curso"), ("certificacion", "Certificación")])
        },
        _ => return None,
    };
    Some(flujo)
}

const RESUELTO: Error = Error::Conflicto("El registro ya fue resuelto.");

pub(super) fn verificar_edicion(s: Seccion, fila: &Value) -> Result<(), Error> {
    if s.clave == "novedades" && !fila["tasa_anual_pb"].is_null() {
        return Err(Error::Conflicto("La cuota pertenece a un plan. Resuélvela desde Novedades."));
    }
    if procesable(s) && texto(fila, "estado") != "pendiente" && !solo_estado(s, fila) {
        return Err(RESUELTO);
    }
    Ok(())
}

pub(super) fn procesable(s: Seccion) -> bool {
    s.clave != "organizacion" && proceso(s).is_some()
}

pub(super) fn solo_estado(s: Seccion, fila: &Value) -> bool {
    s.clave == "conceptos" && texto(fila, "estado") == "aprobado"
}

pub(super) fn guardar(
    db: &mut Conexion,
    alcance: Alcance,
    s: Seccion,
    id: Option<u64>,
    datos: &Value,
) -> Result<(&'static str,u64), Error> {
    let actual = id.map(|id| registro(db, alcance, s, id)).transpose()?;
    if let Some(actual) = &actual {
        if s.clave == "conceptos" && bandera(&datos["solo_estado"]) == Some(true) {
            if !solo_estado(s, actual) {
                return Err(Error::Conflicto("El concepto debe estar aprobado."));
            }
            let valor =
                bandera(&datos["activo"]).ok_or(Error::Campo("activo", "Selecciona el estado."))?;
            alcance.actualizar(
                db,
                s.tabla(),
                id.ok_or(NO_ENCONTRADO)?,
                &[("activo", valor.into())],
            )?;
            return Ok(("Estado actualizado.",id.ok_or(NO_ENCONTRADO)?));
        }
        if procesable(s) && texto(actual, "estado") != "pendiente" {
            return Err(RESUELTO);
        }
        verificar_edicion(s,actual)?;
    }
    let campos = match s.clave {
        "empleados" => empleado(db, alcance, id, actual.as_ref(), datos)?,
        "contratos" => contrato(db, alcance, id, actual.as_ref(), datos)?,
        _ => procedimiento(db, alcance, s, id, datos)?,
    };
    let registro = if let Some(id) = id {
        alcance.actualizar(db, s.tabla(), id, &campos)?;
        id
    } else {
        alcance.insertar(db, s.tabla(), &campos)?
    };
    Ok(("Registro guardado.",registro))
}

type Campos = Vec<(&'static str, Sql)>;

fn empleado(
    db: &mut Conexion,
    a: Alcance,
    id: Option<u64>,
    actual: Option<&Value>,
    datos: &Value,
) -> Result<Campos, Error> {
    let mut entrada = datos.clone();
    if id.is_none() { crate::modulos::personas::completar_empleado(db,&mut entrada)?; }
    let datos = &entrada;
    let codigo = opcional(&datos["codigo"],"codigo",30)?.or_else(||actual.map(|fila|texto(fila,"codigo")).filter(|codigo|!codigo.is_empty()));
    let codigo=match codigo {
        Some(codigo)=>codigo.to_ascii_uppercase(),
        None=>{
            let mut consecutivo=db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_empleados WHERE id_empresa=?",(a.empresa,))?.unwrap_or_default()+1;
            loop {
                let candidato=format!("EMP-{consecutivo:06}");
                if db.exec_first::<u64,_>("SELECT id FROM rh_empleados WHERE id_empresa=? AND UPPER(codigo)=? LIMIT 1",(a.empresa,&candidato))?.is_none(){break candidato;}
                consecutivo+=1;
            }
        }
    };
    if !codigo
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err(Error::Campo(
            "codigo",
            "Usa letras, números, guiones o guiones bajos.",
        ));
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM rh_empleados WHERE id_empresa = ? AND UPPER(codigo) = ? AND id <> ?",
            (a.empresa, &codigo, id.unwrap_or(0)),
        )?
        .is_some()
    {
        return Err(Error::Campo(
            "codigo",
            "El código ya está asignado en esta empresa.",
        ));
    }
    let mut componentes = COMPONENTES.iter().map(|(clave, _, limite)| {
        Ok((*clave, opcional(&datos[*clave], clave, *limite)?.map(str::to_owned)))
    }).collect::<Result<Vec<_>, Error>>()?;
    let estructurado = componentes[0].1.is_some();
    if !estructurado && componentes[1..].iter().any(|(_, valor)| valor.is_some()) {
        return Err(Error::Campo("primer_nombre", "Ingresa el primer nombre."));
    }
    let nombre_anterior = opcional(&datos["nombre"], "nombre", 160)?;
    let unir = |partes: &[(&str, Option<String>)]| {
        partes.iter().filter_map(|(_, valor)| valor.as_deref()).collect::<Vec<_>>().join(" ")
    };
    let nombres = if estructurado { unir(&componentes[..2]) } else {
        nombre_anterior.ok_or(Error::Campo("primer_nombre", "Ingresa el primer nombre."))?.to_owned()
    };
    let apellidos = unir(&componentes[2..]);
    let nombre = format!("{nombres} {apellidos}").trim().to_owned();
    if nombre.chars().count() > 160 {
        return Err(Error::Campo("primer_nombre", "El nombre completo admite hasta 160 caracteres."));
    }
    let mut escribir_componentes = estructurado || actual.is_some_and(|fila| texto(fila, "nombre") != nombre);
    let correo = opcional(&datos["correo"], "correo", 150)?;
    if let Some(correo) = correo {
        let valido = correo.split_once('@').is_some_and(|(buzon, dominio)| {
            !buzon.is_empty()
                && !dominio.is_empty()
                && !dominio.contains('@')
                && !correo.chars().any(char::is_whitespace)
        });
        if !valido {
            return Err(Error::Campo(
                "correo",
                "Ingresa un correo electrónico válido.",
            ));
        }
    }
    let ingreso = fecha(datos, "ingreso", false)?.or_else(|| actual.and_then(|r| r["ingreso"].as_str()));
    let salida = if datos.get("salida").is_some() {
        fecha(datos, "salida", false)?
    } else {
        actual.and_then(|r| r["salida"].as_str())
    };
    if salida.is_some() && ingreso.is_none() {
        return Err(Error::Campo("ingreso", "Registra la fecha de ingreso antes de indicar una fecha de salida."));
    }
    if salida.zip(ingreso).is_some_and(|(salida, ingreso)| salida < ingreso) {
        return Err(Error::Campo(
            "salida",
            "La salida debe ser igual o posterior al ingreso.",
        ));
    }
    let mut campos = vec![
        ("codigo", codigo.into()),
        ("nombre", nombre.clone().into()),
        ("ingreso", ingreso.into()),
        ("salida", salida.into()),
    ];
    if datos.get("correo").is_some() {
        campos.push(("correo", correo.into()));
    }
    if datos.get("id_ciudad").is_some() {
        let ciudad=identificador(datos,"id_ciudad",false)?;
        if let Some(ciudad)=ciudad {
            if db.exec_first::<u64,_>("SELECT id FROM ciudades WHERE id=?",(ciudad,))?.is_none(){return Err(Error::Campo("id_ciudad","Selecciona una ciudad del catálogo."));}
        }
        campos.push(("id_ciudad",ciudad.into()));
    }
    for (campo,maximo) in [("direccion",250),("telefono",40),("profesion",160),("institucion_formacion",160),("formacion_adicional",3000)] {
        if datos.get(campo).is_some(){campos.push((campo,opcional(&datos[campo],campo,maximo)?.into()));}
    }
    if datos.get("correo_personal").is_some(){
        let correo=opcional(&datos["correo_personal"],"correo_personal",150)?;
        if correo.is_some_and(|valor|!valor.split_once('@').is_some_and(|(local,dominio)|!local.is_empty()&&!dominio.is_empty()&&!dominio.contains('@')&&!valor.chars().any(char::is_whitespace))){return Err(Error::Campo("correo_personal","Ingresa un correo electrónico válido."));}
        campos.push(("correo_personal",correo.into()));
    }
    if datos.get("nivel_estudios").is_some(){
        let nivel=opcional(&datos["nivel_estudios"],"nivel_estudios",25)?;
        if nivel.is_some_and(|nivel|!super::expediente::NIVELES.iter().any(|(codigo,_)|*codigo==nivel)){return Err(Error::Campo("nivel_estudios","Selecciona un nivel de estudios válido."));}
        campos.push(("nivel_estudios",nivel.into()));
    }
    for (campo, tipo) in [("id_departamento", "departamento"), ("id_cargo", "cargo")] {
        if datos.get(campo).is_none() {
            continue;
        }
        let valor = identificador(datos, campo, false)?;
        if let Some(valor) = valor {
            let fila = registro(db, a, seccion("organizacion").unwrap(), valor)?;
            if texto(&fila, "tipo") != tipo {
                return Err(NO_ENCONTRADO);
            }
            if !activo(&fila) && actual.and_then(|r| entero(&r[campo])) != Some(valor) {
                return Err(Error::Campo(campo, "Selecciona una opción activa."));
            }
        }
        campos.push((campo, valor.into()));
    }

    let identificacion = if datos.get("identificacion").is_some() {
        opcional(&datos["identificacion"], "identificacion", 40)?
    } else {
        actual
            .map(|r| texto(r, "identificacion"))
            .filter(|n| !n.is_empty())
    };
    let tipo = opcional(&datos["tipo_identificacion"], "tipo_identificacion", 15)?;
    if tipo.is_some_and(|tipo| !matches!(tipo, "cedula" | "ruc" | "pasaporte")) {
        return Err(Error::Campo(
            "tipo_identificacion",
            "Selecciona un tipo válido.",
        ));
    }
    let normalizada = identificacion.map(str::to_ascii_uppercase);
    let mut persona = None;
    if let Some(numero) = normalizada.as_deref() {
        let tipo =
            tipo.or_else(
                || match (numero.len(), numero.bytes().all(|b| b.is_ascii_digit())) {
                    (10, true) => Some("cedula"),
                    (13, true) => Some("ruc"),
                    (1..=30, _)
                        if numero.as_bytes()[0].is_ascii_alphanumeric()
                            && numero
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
                    {
                        Some("pasaporte")
                    }
                    _ => None,
                },
            );
        if let Some(tipo) = tipo {
            if !crate::identificacion::formato_valido(tipo, numero).map_err(|_| Error::Base)? {
                return Err(Error::Campo(
                    "identificacion",
                    "La identificación no cumple el formato seleccionado.",
                ));
            }
            let catalogo = match tipo {
                "cedula" => 1,
                "ruc" => 2,
                _ => 3,
            };
            let vinculada = persona_por_identificacion(db, catalogo, numero, &nombre, a.usuario)?;
            if db.exec_first::<u64,_>("SELECT id FROM rh_empleados WHERE id_empresa=? AND id<>? AND (id_persona=? OR (id_persona IS NULL AND UPPER(identificacion)=?)) LIMIT 1",(a.empresa,id.unwrap_or(0),vinculada,numero))?.is_some() {
                return Err(Error::Campo("identificacion","Esta persona ya está registrada como empleado de la empresa."));
            }
            let perfil = db
                .exec_first::<(Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>), _>(
                    "SELECT nombre, apellido, primer_nombre, segundo_nombre, primer_apellido, segundo_apellido FROM personas WHERE id = ?",
                    (vinculada,),
                )?
                .ok_or(Error::Base)?;
            let nombre_persona = format!(
                "{} {}",
                perfil.0.as_deref().unwrap_or(""),
                perfil.1.as_deref().unwrap_or("")
            );
            let componentes_persona = [perfil.2, perfil.3, perfil.4, perfil.5];
            let cambio = if estructurado {
                perfil.0.as_deref() != Some(nombres.as_str())
                    || perfil.1.as_deref() != (!apellidos.is_empty()).then_some(apellidos.as_str())
                    || componentes.iter().map(|(_, valor)| valor).ne(componentes_persona.iter())
            } else {
                nombre_persona.trim() != nombre
            };
            if cambio {
                let mut datos_persona = componentes.clone();
                datos_persona.push(("nombre", Some(nombres.clone())));
                datos_persona.push(("apellido", (!apellidos.is_empty()).then(|| apellidos.clone())));
                actualizar_persona(db, vinculada, a.usuario, datos_persona)?;
                escribir_componentes = true;
            } else {
                for ((_, destino), valor) in componentes.iter_mut().zip(componentes_persona) {
                    *destino = valor;
                }
                escribir_componentes = true;
            }
            persona = Some(vinculada);
        }
    }
    campos.push((
        "identificacion",
        if persona.is_some() {
            normalizada.as_deref()
        } else {
            identificacion
        }
        .into(),
    ));
    if persona.is_some() || datos.get("identificacion").is_some() {
        campos.push(("id_persona", persona.into()));
    }
    if escribir_componentes {
        campos.extend(componentes.into_iter().map(|(clave, valor)| (clave, valor.into())));
    }
    Ok(campos)
}

fn contrato(
    db: &mut Conexion,
    a: Alcance,
    id: Option<u64>,
    actual: Option<&Value>,
    datos: &Value,
) -> Result<Campos, Error> {
    let empleado = identificador(datos, "id_empleado", true)?.ok_or(NO_ENCONTRADO)?;
    let titular = registro(db, a, seccion("empleados").unwrap(), empleado)?;
    if titular["ingreso"].is_null() {
        return Err(Error::Campo("id_empleado", "Completa la fecha de ingreso del empleado antes de registrar un contrato."));
    }
    if actual.is_some_and(|r| entero(&r["id_empleado"]) != Some(empleado)) {
        return Err(Error::Conflicto(
            "El titular del contrato no puede cambiar.",
        ));
    }
    let tipo = requerido(datos, "tipo", 40)?;
    let inicio = fecha(datos, "inicio", true)?.unwrap_or_default();
    let fin = fin_posterior(datos, inicio, false)?;
    if inicio < texto(&titular, "ingreso")
        || titular["salida"]
            .as_str()
            .is_some_and(|salida| inicio > salida)
    {
        return Err(Error::Campo(
            "inicio",
            "La fecha inicial debe estar dentro de la relación laboral.",
        ));
    }
    if db.exec_first::<u64, _>(
        "SELECT id FROM rh_contratos WHERE id_empresa = ? AND id_sucursal = ? AND id_empleado = ?
         AND id <> ? AND inicio <= ? AND (fin IS NULL OR fin >= ?) LIMIT 1",
        (a.empresa, a.sucursal, empleado, id.unwrap_or(0), fin.unwrap_or("9999-12-31"), inicio),
    )?.is_some() {
        return Err(Error::Campo("inicio", "Las fechas se superponen con otro contrato del empleado."));
    }
    let sueldo = decimal(datos, "sueldo", 1, 999_999_999)?;
    let horas = decimal(datos, "horas_semanales", 100, 16_800)?;
    Ok(vec![
        ("id_empleado", empleado.into()),
        ("tipo", tipo.into()),
        ("inicio", inicio.into()),
        ("fin", fin.into()),
        ("sueldo", sueldo.into()),
        ("horas_semanales", super::importe(horas).into()),
    ])
}

fn procedimiento(
    db: &mut Conexion,
    a: Alcance,
    s: Seccion,
    id_actual: Option<u64>,
    datos: &Value,
) -> Result<Campos, Error> {
    let flujo = proceso(s).ok_or(NO_ENCONTRADO)?;
    let tipo = requerido(datos, "tipo", 30)?;
    if !flujo.tipos.iter().any(|(clave, _)| tipo == *clave) {
        return Err(Error::Campo("tipo", "Selecciona un tipo válido."));
    }
    let titulo = requerido(datos, "titulo", 160)?;
    let empleado = if flujo.empleado {
        identificador(datos, "id_empleado", true)?
    } else {
        None
    };
    if let Some(id) = empleado {
        registro(db, a, seccion("empleados").unwrap(), id)?;
    }
    let inicio = if flujo.inicio.is_empty() {
        None
    } else {
        fecha(datos, "inicio", true)?
    };
    let fin = if flujo.fin.is_empty() {
        None
    } else {
        fin_posterior(datos, inicio.unwrap_or_default(), s.clave == "permisos")?
    };
    validar_mes(db, a, s, inicio.unwrap_or_default())?;
    let porcentual = tipo.ends_with("-porcentual");
    let valor = if flujo.importe && !(s.clave == "conceptos" && porcentual) {
        Some(decimal(datos, "importe", 1, 999_999_999)?)
    } else {
        None
    };
    let cantidad = if !flujo.cantidad.is_empty() && (s.clave != "conceptos" || porcentual) {
        if s.clave == "saldos-vacaciones" {
            Some(
                identificador(datos, "cantidad", true)?
                    .filter(|n| *n <= 100)
                    .ok_or(Error::Campo("cantidad", "Ingresa de 1 a 100 días enteros."))?
                    .to_string(),
            )
        } else {
            Some(super::importe(decimal(
                datos,
                "cantidad",
                if porcentual { 1 } else { 0 },
                10_000,
            )?))
        }
    } else {
        None
    };
    let prestamo = if s.clave == "novedades" && tipo == "cuota" {
        let id = identificador(datos, "id_prestamo", true)?.ok_or(NO_ENCONTRADO)?;
        let fila = registro(db, a, seccion("prestamos").unwrap(), id)?;
        if texto(&fila, "estado") != "aprobado"
            || entero(&fila["id_empleado"]) != empleado
            || texto(&fila, "inicio") > inicio.unwrap_or_default()
        {
            return Err(NO_ENCONTRADO);
        }
        let entero = db.sql("UNSIGNED", "BIGINT");
        let ocupado:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(importe),0) AS {entero}) FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion IN ('novedades','cobros') AND tipo='cuota' AND id_prestamo=? AND estado IN ('pendiente','aprobado') AND id<>?"),(a.empresa,a.sucursal,id,id_actual.unwrap_or(0)))?.unwrap_or_default();
        if ocupado.saturating_add(valor.unwrap_or(0) as u64) > numero(&fila,"importe") as u64 {
            return Err(Error::Campo("importe","Las cuotas registradas superarían el importe del préstamo."));
        }
        Some(id)
    } else {
        None
    };
    let mut campos = vec![
        ("seccion", s.clave.into()),
        ("titulo", titulo.into()),
        ("tipo", tipo.into()),
        ("id_empleado", empleado.into()),
        ("inicio", inicio.into()),
        ("fin", fin.into()),
        ("importe", valor.into()),
        ("cantidad", cantidad.into()),
        ("id_prestamo", prestamo.into()),
        ("detalle", notas(datos)?.into()),
    ];
    if matches!(s.clave, "organizacion" | "conceptos") && datos.get("activo").is_some() {
        let valor =
            bandera(&datos["activo"]).ok_or(Error::Campo("activo", "Selecciona el estado."))?;
        campos.push(("activo", valor.into()));
    }
    Ok(campos)
}

pub(super) fn resolver(
    db: &mut Conexion,
    a: Alcance,
    s: Seccion,
    id: u64,
    datos: &Value,
) -> Result<(), Error> {
    let estado = requerido(datos, "estado", 15)?;
    if !matches!(estado, "aprobado" | "rechazado") {
        return Err(Error::Campo("estado", "Selecciona un estado válido."));
    }
    let actual = registro(db, a, s, id)?;
    if texto(&actual, "estado") != "pendiente" {
        return Err(RESUELTO);
    }
    if estado == "aprobado" {
        validar_mes(db, a, s, texto(&actual, "inicio"))?;
        if s.clave=="novedades" && texto(&actual,"tipo")=="cuota" && !actual["id_beneficio"].is_null() {
            let origen=registro(db,a,seccion("decimos").unwrap(),numero(&actual,"id_beneficio") as u64)?;
            if texto(&origen,"estado")!="aprobado" || !origen["id_nomina"].is_null()
                || origen["id_empleado"]!=actual["id_empleado"] || origen["inicio"]!=actual["inicio"]
                || numero(&origen,"importe")<numero(&actual,"importe")
                || super::prestamos::nombre_beneficio(texto(&origen,"tipo")).is_none() {
                return Err(Error::Campo("estado","Aprueba primero el beneficio del empleado. Si cambió la fecha o el importe ya no alcanza, rechaza el abono y solicita otro."));
            }
        }
        if s.clave=="novedades" && texto(&actual,"tipo")=="cuota" && actual["id_beneficio"].is_null() && !actual["tasa_anual_pb"].is_null() {
            super::prestamos::verificar_cuota(db,a,&actual)?;
        }
        if s.clave == "permisos" {
            validar_permiso(db, a, &actual)?;
        }
    }
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE rh_procesos SET estado = ?, resuelto_por = ?, resuelto_at = {marca}, updated_at = {marca}
        WHERE id_empresa = ? AND id_sucursal = ? AND seccion = ? AND id = ?"),
        (estado, a.usuario, a.empresa, a.sucursal, s.clave, id))?;
    Ok(())
}

fn validar_mes(db: &mut Conexion, a: Alcance, s: Seccion, inicio: &str) -> Result<(), Error> {
    if matches!(s.clave, "novedades" | "decimos") {
        let mes = format!(
            "{}-01",
            inicio
                .get(..7)
                .ok_or(Error::Campo("inicio", "Ingresa una fecha válida."))?
        );
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM rh_nominas WHERE id_empresa = ? AND id_sucursal = ? AND periodo = ?
            AND estado IN ('cerrada','pagada')",
                (a.empresa, a.sucursal, mes),
            )?
            .is_some()
        {
            return Err(Error::Campo(
                "inicio",
                "La nómina de este mes ya fue cerrada.",
            ));
        }
    }
    Ok(())
}

fn validar_permiso(db: &mut Conexion, a: Alcance, actual: &Value) -> Result<(), Error> {
    let empleado = numero(actual, "id_empleado");
    let inicio = texto(actual, "inicio");
    let fin = texto(actual, "fin");
    let base = "FROM rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND id_empleado = ? AND estado = 'aprobado'";
    if db
        .exec_first::<u64, _>(
            format!(
                "SELECT id {base} AND seccion = 'permisos' AND inicio <= ? AND fin >= ? LIMIT 1"
            ),
            (a.empresa, a.sucursal, empleado, fin, inicio),
        )?
        .is_some()
    {
        return Err(Error::Campo(
            "estado",
            "Ya existe un permiso aprobado que coincide con estas fechas.",
        ));
    }
    if texto(actual, "tipo") == "vacaciones" {
        let formato = db.sql(
            "CAST(COALESCE(SUM(cantidad),0) AS SIGNED)",
            "CAST(COALESCE(SUM(cantidad),0) AS BIGINT)",
        );
        let disponibles = db
            .exec_first::<u64, _>(
                format!(
                    "SELECT {formato} {base} AND seccion = 'saldos-vacaciones' AND inicio <= ?"
                ),
                (a.empresa, a.sucursal, empleado, inicio),
            )?
            .unwrap_or_default() as i64;
        let dias = db.sql("DATEDIFF(fin,inicio)", "fin-inicio");
        let reservados = db.exec_first::<u64, _>(format!("SELECT COALESCE(SUM({dias}+1),0) {base} AND seccion = 'permisos' AND tipo = 'vacaciones'"),
            (a.empresa, a.sucursal, empleado))?.unwrap_or_default() as i64;
        let solicitados = db
            .exec_first::<u64, _>(
                db.sql(
                    "SELECT DATEDIFF(?, ?) + 1",
                    "SELECT CAST(? AS DATE) - CAST(? AS DATE) + 1",
                ),
                (fin, inicio),
            )?
            .unwrap_or_default() as i64;
        if solicitados > disponibles - reservados {
            return Err(Error::Campo(
                "estado",
                "Los días solicitados superan el saldo de vacaciones disponible.",
            ));
        }
    }
    Ok(())
}

pub(super) fn requerido<'a>(
    datos: &'a Value,
    campo: &'static str,
    maximo: usize,
) -> Result<&'a str, Error> {
    opcional(&datos[campo], campo, maximo)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

fn notas(datos: &Value) -> Result<Option<&str>, Error> {
    if datos["detalle"].is_null() {
        return Ok(None);
    }
    let notas = datos["detalle"]
        .as_str()
        .map(str::trim)
        .filter(|s| s.chars().count() <= 3000 && !s.contains('\0'))
        .ok_or(Error::Campo(
            "detalle",
            "Las notas admiten hasta 3000 caracteres.",
        ))?;
    Ok((!notas.is_empty()).then_some(notas))
}

fn identificador(
    datos: &Value,
    campo: &'static str,
    obligatorio: bool,
) -> Result<Option<u64>, Error> {
    let dato = &datos[campo];
    if !obligatorio && (dato.is_null() || dato.as_str().is_some_and(|s| s.trim().is_empty())) {
        return Ok(None);
    }
    entero(dato)
        .filter(|n| *n > 0)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona un valor válido."))
}

fn fecha<'a>(
    datos: &'a Value,
    campo: &'static str,
    obligatorio: bool,
) -> Result<Option<&'a str>, Error> {
    let fecha = opcional(&datos[campo], campo, 10)?;
    if fecha.is_some_and(|s| !aitrol::fiscal::fecha_iso_valida(s))
        || (obligatorio && fecha.is_none())
    {
        return Err(Error::Campo(campo, "Ingresa una fecha válida."));
    }
    Ok(fecha)
}

fn fin_posterior<'a>(
    datos: &'a Value,
    inicio: &str,
    obligatorio: bool,
) -> Result<Option<&'a str>, Error> {
    let fin = fecha(datos, "fin", obligatorio)?;
    if fin.is_some_and(|fin| fin < inicio) {
        return Err(Error::Campo(
            "fin",
            "La fecha final debe ser igual o posterior al inicio.",
        ));
    }
    Ok(fin)
}

pub(super) fn centavos(texto: &str) -> Option<i64> {
    let (entero, fraccion) = texto.split_once('.').unwrap_or((texto, ""));
    if entero.is_empty()
        || entero.len() > 7
        || fraccion.len() > 2
        || !entero
            .bytes()
            .chain(fraccion.bytes())
            .all(|c| c.is_ascii_digit())
        || texto.ends_with('.')
    {
        return None;
    }
    let base = entero.parse::<i64>().ok()? * 100;
    let decimales = fraccion.parse::<i64>().unwrap_or(0) * if fraccion.len() == 1 { 10 } else { 1 };
    Some(base + decimales)
}

fn decimal(datos: &Value, campo: &'static str, min: i64, max: i64) -> Result<i64, Error> {
    let texto = datos[campo]
        .as_str()
        .map(str::trim)
        .map(str::to_owned)
        .unwrap_or_else(|| datos[campo].to_string());
    centavos(&texto)
        .filter(|n| (min..=max).contains(n))
        .ok_or(Error::Campo(
            campo,
            "Ingresa un valor dentro del rango permitido, con hasta dos decimales.",
        ))
}
