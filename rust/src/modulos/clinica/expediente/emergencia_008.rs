//! Registro 008 por ingreso a Emergencia. Las consultas se limitan a la empresa,
//! estancia, movimiento y permisos de cada servicio.
use super::super::{examen_fisico, hospital};
use super::{CifradoClinico, Conexion, Consulta, Error, Sesion, dato, permiso};
use serde_json::Value;
mod impresion;
#[cfg(test)]
mod pruebas;

#[derive(Default)]
struct Admision {
    empresa: String,
    institucion: String,
    identificacion: String,
    tipo: u64,
    nombres: [String; 4],
    nacimiento: String,
    sexo: String,
    telefono: String,
    celular: String,
    direccion: String,
    provincia: String,
    ciudad: String,
    fecha: String,
    admisionista: String,
    motivo: String,
    estancia: u64,
}

#[derive(Default)]
struct Evento {
    datos: Value,
    fecha: String,
    autor: String,
    documento: String,
    nombre: String,
    apellido: String,
    segundo_apellido: String,
    nivel: Option<u8>,
}

#[derive(Default)]
struct Ingreso {
    movimiento: u64,
    salida: Option<u64>,
    fecha: String,
    inicio: String,
    destino: String,
    egreso: String,
    triaje: Option<Evento>,
    valoracion: Option<Evento>,
    complementarios: Vec<String>,
    examenes: Vec<usize>,
    tratamiento: Vec<[String; 5]>,
    notas: Vec<String>,
    observaciones: Vec<String>,
    previos: Vec<String>,
}

fn campo<'a>(v: &'a Value, clave: &str) -> &'a str {
    v[clave].as_str().unwrap_or_default().trim()
}

pub(super) fn local(db: &Conexion, col: &str) -> String {
    db.sql(
        "DATE_FORMAT(DATE_SUB(VALOR, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(VALOR AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')",
    )
    .replace("VALOR", col)
}

/// Misma filiación y edad a la fecha del ingreso para todo el expediente.
pub(super) fn paciente_pdf(db: &mut Conexion, empresa: u64, id: u64) -> Result<super::pdf::Paciente, Error> {
    let a = admision(db, empresa, id, None)?;
    let (valor, unidad) = impresion::edad(&a.nacimiento, &a.fecha);
    Ok(super::pdf::Paciente {
        empresa: a.empresa,
        identificacion: a.identificacion,
        nombres: a.nombres[2..].join(" ").trim().to_owned(),
        apellidos: a.nombres[..2].join(" ").trim().to_owned(),
        partes: a.nombres,
        nacimiento: a.nacimiento,
        sexo: a.sexo,
        estancia: Some(id),
        edad: format!("{valor} {unidad}").trim().into(),
        ingreso: a.fecha,
        admisionista: a.admisionista,
        contacto: [a.telefono, a.celular, a.provincia, a.ciudad, a.direccion],
    })
}

fn admision(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    cifrado: Option<&CifradoClinico>,
) -> Result<Admision, Error> {
    let fecha = local(db, "h.ingreso_at");
    let (institucion,comercial,identificacion,tipo,nombre,apellido,nacimiento,sexo,fecha,admisionista,motivo):
        (String,String,String,u64,String,String,String,String,String,String,String)=db.exec_first(format!(
        "SELECT e.razon_social,COALESCE(NULLIF(e.nombre_comercial,''),e.razon_social),COALESCE(p.identificacion,''),COALESCE(p.id_tipo_identificacion,0),
        COALESCE(p.nombre,''),COALESCE(p.apellido,''),CONCAT_WS('',p.fecha_nacimiento),COALESCE(h.sexo_registrado,''),{fecha},u.name,h.motivo
        FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona JOIN erp_empresas e ON e.id=h.id_empresa
        JOIN users u ON u.id=h.id_ingreso WHERE h.id_empresa=? AND h.id=?"), (empresa,id))?.ok_or(Error::Base)?;
    let (primero,segundo,ap1,ap2,telefono,celular,direccion,provincia,ciudad):
        (String,String,String,String,String,String,String,String,String)=db.exec_first(
        "SELECT COALESCE(p.primer_nombre,''),COALESCE(p.segundo_nombre,''),COALESCE(p.primer_apellido,''),COALESCE(p.segundo_apellido,''),
        COALESCE(p.telefono,''),COALESCE(p.celular,''),COALESCE(p.direccion,''),COALESCE(pr.nombre,''),COALESCE(c.nombre,'')
        FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona LEFT JOIN ciudades c ON c.id=p.id_ciudad
        LEFT JOIN provincias pr ON pr.id=c.id_provincia WHERE h.id_empresa=? AND h.id=?", (empresa,id))?.ok_or(Error::Base)?;
    Ok(Admision {
        empresa: comercial,
        institucion,
        identificacion,
        tipo,
        nombres: [
            if ap1.is_empty() { apellido } else { ap1 },
            ap2,
            if primero.is_empty() { nombre } else { primero },
            segundo,
        ],
        nacimiento,
        sexo,
        telefono,
        celular,
        direccion,
        provincia,
        ciudad,
        fecha,
        admisionista,
        motivo: dato(cifrado, &motivo),
        estancia: id,
    })
}

fn eventos(
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    ingreso: &mut Ingreso,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let fecha = local(db, "v.created_at");
    let filas:Vec<(String,String,String,String,String,String,String,String,Option<u8>)>=db.exec(format!(
        "SELECT v.tipo,v.contenido,{fecha},u.name,COALESCE(p.identificacion,''),COALESCE(NULLIF(p.primer_nombre,''),p.nombre,''),
        COALESCE(NULLIF(p.primer_apellido,''),p.apellido,''),COALESCE(p.segundo_apellido,''),v.nivel
        FROM hosp_emergencia_eventos v JOIN hosp_movimientos m ON m.id=v.id_movimiento
        JOIN hosp_estancias h ON h.id=m.id_estancia JOIN users u ON u.id=v.id_usuario LEFT JOIN personas p ON p.id=u.id_persona
        WHERE h.id_empresa=? AND h.id=? AND m.id=? ORDER BY v.id"),(s.empresa,id,ingreso.movimiento))?;
    for (tipo, contenido, fecha, autor, documento, nombre, apellido, segundo_apellido, nivel) in filas {
        let Some(datos) = cifrado.and_then(|c| c.abrir(&contenido).ok()) else {
            ingreso.notas.push(format!("{fecha} · {autor} · Registro cifrado no disponible."));
            continue;
        };
        let evento = Evento { datos, fecha, autor, documento, nombre, apellido, segundo_apellido, nivel };
        let nota = campo(&evento.datos, "nota");
        let plan = campo(&evento.datos["campos"], "plan");
        if ingreso.inicio.is_empty() && matches!(tipo.as_str(), "iniciar" | "valoracion") {
            ingreso.inicio = evento.fecha.clone();
        }
        match tipo.as_str() {
            "triaje" if ingreso.triaje.is_none() => ingreso.triaje = Some(evento),
            "valoracion" => {
                if let Some(anterior) = ingreso.valoracion.replace(evento) {
                    ingreso.previos.push(resumen(&anterior, "Valoración anterior"));
                }
            }
            "triaje" => ingreso.previos.push(resumen(&evento, "Control posterior")),
            _ => {
                let etiqueta = match tipo.as_str() {
                    "evolucion" => "Evolución",
                    "observacion" => "Pase a observación",
                    _ => "Inicio de atención",
                };
                if !nota.is_empty() || !plan.is_empty() {
                    ingreso
                        .notas
                        .push(format!("{etiqueta} · {} · {} · {nota} {plan}", evento.fecha, evento.autor));
                }
            }
        }
    }
    Ok(())
}

fn resumen(evento: &Evento, tipo: &str) -> String {
    let mut lineas = vec![format!("{tipo} · {} · {}", evento.fecha, evento.autor)];
    let d = &evento.datos;
    for key in ["campos", "glasgow", "antecedentes", "clasificacion"] {
        if let Some(obj) = d[key].as_object() {
            for (k, v) in obj {
                if !v.is_null() {
                    lineas.push(format!(
                        "{}: {}",
                        k.replace('_', " "),
                        v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())
                    ));
                }
            }
        }
    }
    for dx in d["diagnosticos"].as_array().into_iter().flatten() {
        lineas.push(format!("{} · {} · {}", campo(dx, "tipo"), campo(dx, "codigo"), campo(dx, "descripcion")));
    }
    for alergia in d["alergias"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        lineas.push(format!("Alergia: {alergia}"));
    }
    let seleccion = examen_fisico::marcadas(d);
    if !seleccion.is_empty() {
        lineas.push(format!("Áreas marcadas: {}", seleccion.join(", ")));
    }
    if let Some(n) = evento.nivel {
        lineas.push(format!("Nivel de triaje: {n}"));
    }
    if !campo(d, "nota").is_empty() {
        lineas.push(campo(d, "nota").into());
    }
    lineas.join("\n")
}

// Una orden puede contener varios estudios. Solo marcar coincidencias inequívocas.
fn casilla_k(area: &str, nombre: &str) -> Option<usize> {
    let nombre = nombre
        .trim()
        .to_uppercase()
        .replace('Á', "A")
        .replace('É', "E")
        .replace('Í', "I")
        .replace('Ó', "O")
        .replace('Ú', "U");
    Some(match (area, nombre.as_str()) {
        ("laboratorio", "BIOMETRIA" | "BIOMETRIA HEMATICA" | "HEMOGRAMA" | "HEMOGRAMA COMPLETO") => 1,
        ("laboratorio", "UROANALISIS" | "EXAMEN GENERAL DE ORINA" | "EMO") => 2,
        ("laboratorio", "QUIMICA SANGUINEA") => 3,
        ("laboratorio", "ELECTROLITOS" | "ELECTROLITOS SERICOS") => 4,
        ("laboratorio", "GASOMETRIA" | "GASOMETRIA ARTERIAL" | "GASOMETRIA VENOSA") => 5,
        ("procedimientos" | "imagenes", "ELECTROCARDIOGRAMA" | "ECG") => 6,
        ("procedimientos", "ENDOSCOPIA" | "ENDOSCOPIA DIGESTIVA ALTA") => 7,
        ("imagenes", "RX TORAX" | "RX DE TORAX" | "RADIOGRAFIA DE TORAX") => 8,
        ("imagenes", "RX ABDOMEN" | "RX DE ABDOMEN" | "RADIOGRAFIA DE ABDOMEN") => 9,
        ("imagenes", "RX OSEA" | "RADIOGRAFIA OSEA") => 10,
        ("imagenes", "ECOGRAFIA ABDOMEN" | "ECOGRAFIA ABDOMINAL" | "ECOGRAFIA DE ABDOMEN") => 11,
        ("imagenes", "ECOGRAFIA PELVICA") => 12,
        ("imagenes", "TOMOGRAFIA" | "TOMOGRAFIA COMPUTARIZADA") => 13,
        ("imagenes", "RESONANCIA" | "RESONANCIA MAGNETICA") => 14,
        ("interconsultas" | "oncologia", _) => 15,
        (_, "OTROS") => 16,
        _ => return None,
    })
}

fn solicitudes(
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    ingreso: &mut Ingreso,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let fecha = local(db, "o.created_at");
    let filas:Vec<(u64,String,String,String,String)>=db.exec(format!(
        "SELECT o.id,o.area,o.contenido,{fecha},o.estado FROM hosp_solicitudes o
        JOIN hosp_estancias h ON h.id=o.id_estancia JOIN hosp_movimientos m ON m.id_estancia=h.id AND m.id=?
        LEFT JOIN hosp_movimientos fin ON fin.id_estancia=h.id AND fin.id=?
        WHERE h.id_empresa=? AND h.id=? AND o.created_at>=m.created_at AND (fin.id IS NULL OR o.created_at<fin.created_at)
        AND o.area IN ('laboratorio','imagenes','procedimientos','interconsultas','oncologia','farmacia') ORDER BY o.id"),
        (ingreso.movimiento,ingreso.salida,s.empresa,id))?;
    for (numero, area, contenido, fecha, estado) in filas {
        if !permiso(s, &area, "leer") {
            continue;
        }
        let Some(d) = cifrado.and_then(|c| c.abrir(&contenido).ok()) else {
            ingreso.notas.push(format!("Orden #{numero} · Contenido cifrado no disponible."));
            continue;
        };
        let titulo = campo(&d, "titulo");
        if estado == "cancelada" {
            ingreso.notas.push(format!("Orden #{numero} cancelada · {titulo}"));
            continue;
        }
        if area == "farmacia" {
            let p = &d["posologia"];
            let dosis = format!("{} {}", campo(p, "amb_dosis"), campo(p, "amb_unidad_dosis"));
            let pauta = if campo(p, "amb_frecuencia_tipo") == "horas" {
                format!("Cada {} horas", campo(p, "amb_intervalo_horas"))
            } else if !campo(p, "amb_frecuencia").is_empty() {
                campo(p, "amb_frecuencia").into()
            } else {
                campo(&d["campos"], "pauta").into()
            };
            ingreso.tratamiento.push([
                titulo.into(),
                campo(p, "amb_via").into(),
                dosis.trim().into(),
                pauta,
                campo(p, "amb_duracion_dias").into(),
            ]);
            let detalle = campo(&d, "detalle");
            if !detalle.is_empty() {
                ingreso.notas.push(format!("{titulo} · {detalle}"));
            }
        } else {
            let mut lista = d["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["nombre"].as_str())
                .collect::<Vec<_>>();
            if lista.is_empty() {
                lista.push(titulo);
            }
            ingreso.examenes.extend(lista.iter().filter_map(|n| casilla_k(&area, n)));
            let estudios = lista.join(", ");
            ingreso.complementarios.push(format!("{fecha} · {area} #{numero} · {estudios}"));
        }
    }
    if permiso(s, "enfermeria", "leer")
        && crate::modulos::panel::infraestructura::existe(db, "hosp_consumos", None)?
    {
        let filas:Vec<(String,String,Option<String>)>=db.exec(
            "SELECT p.nombre,u.name,c.detalle FROM hosp_consumos c JOIN hosp_estancias h ON h.id=c.id_estancia
            JOIN inv_productos p ON p.id=c.id_producto AND p.id_empresa=h.id_empresa JOIN users u ON u.id=c.id_usuario
            JOIN hosp_movimientos m ON m.id_estancia=h.id AND m.id=? LEFT JOIN hosp_movimientos fin ON fin.id_estancia=h.id AND fin.id=?
            WHERE h.id_empresa=? AND h.id=? AND c.tipo='medicamento' AND c.created_at>=m.created_at
            AND (fin.id IS NULL OR c.created_at<fin.created_at) ORDER BY c.id",(ingreso.movimiento,ingreso.salida,s.empresa,id))?;
        for (producto, autor, carga) in filas {
            if let Some(d) = carga.and_then(|c| cifrado?.abrir(&c).ok()) {
                let nota = d.as_str().unwrap_or_else(|| campo(&d, "nota"));
                ingreso.notas.push(format!(
                    "{producto} · Administrado · {} · {} {} · {autor} · {nota}",
                    campo(&d, "administrado_en").replace('T', " "),
                    campo(&d, "dosis"),
                    campo(&d, "via")
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn generar(
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    cifrado: Option<&CifradoClinico>,
) -> Result<Vec<u8>, Error> {
    let admision = admision(db, s.empresa, id, cifrado)?;
    let fecha = local(db, "m.created_at");
    let filas: Vec<(u64, String, String, String, String, String, Option<String>)> = db.exec(
        format!(
            "SELECT m.id,m.tipo,m.unidad,{fecha},COALESCE(h.egreso,''),COALESCE(c.codigo,''),h.resumen_alta
        FROM hosp_movimientos m JOIN hosp_estancias h ON h.id=m.id_estancia
        LEFT JOIN hosp_camas c ON c.id=m.cama_destino AND c.id_empresa=h.id_empresa
        WHERE h.id_empresa=? AND h.id=? ORDER BY m.id"
        ),
        (s.empresa, id),
    )?;
    let mut ingresos = Vec::new();
    let mut activo: Option<Ingreso> = None;
    for (mov, tipo, unidad, fecha, egreso, cama, resumen) in filas {
        if unidad == "emergencia" && matches!(tipo.as_str(), "ingreso" | "traslado") {
            activo.get_or_insert_with(|| Ingreso { movimiento: mov, fecha, ..Ingreso::default() });
        } else if matches!(tipo.as_str(), "traslado" | "egreso")
            && let Some(mut ing) = activo.take()
        {
            ing.salida = Some(mov);
            if tipo == "traslado" {
                ing.destino = unidad.clone();
                ing.observaciones.push(format!(
                    "Traslado · {fecha} · {} {}",
                    hospital::nombre_unidad(&unidad),
                    cama
                ));
            } else if permiso(s, "alta", "leer") {
                ing.egreso = egreso;
                ing.observaciones
                    .push(format!("{fecha} · {}", hospital::etiqueta(hospital::EGRESOS, &ing.egreso)));
                if let Some(r) = resumen {
                    ing.observaciones.push(dato(cifrado, &r));
                }
            }
            ingresos.push(ing);
        }
    }
    if let Some(ing) = activo {
        ingresos.push(ing);
    }
    for ing in &mut ingresos {
        eventos(db, s, id, ing, cifrado)?;
        solicitudes(db, s, id, ing, cifrado)?;
    }
    if ingresos.is_empty() {
        ingresos.push(Ingreso {
            observaciones: vec!["Sin ingreso a Emergencia registrado en esta estancia.".into()],
            ..Ingreso::default()
        });
    }
    Ok(impresion::generar(&admision, &ingresos))
}
