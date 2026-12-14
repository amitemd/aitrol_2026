use std::{collections::HashMap, fmt::Write};

use axum::response::Html;
use serde_json::{Value, json};

use crate::{
    modulos::{
        comercial::http::fecha_valida, configuracion::importaciones::identificador,
        empresas::insertar_id, panel::infraestructura::Cuenta,
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    cifrado::CifradoClinico,
    consulta::{Error, uuid_valido},
    dominio::Turno,
    registro, vista,
};

const ESTADOS: &[(&str, &str)] = &[
    ("activa", "Activa"),
    ("suspendida", "Suspendida"),
    ("finalizada", "Finalizada"),
];
const FUENTES: &[(&str, &str)] = &[
    ("paciente", "Paciente o cuidador"),
    ("documento", "Receta o documento previo"),
    ("profesional", "Confirmada por el profesional"),
];
const CAMPOS: &[(&str, &str, usize)] = &[
    ("nombre", "Medicamento", 180),
    ("dosis", "Dosis registrada", 100),
    ("via", "Vía registrada", 80),
    ("frecuencia", "Frecuencia registrada", 120),
];
const LIMITE_PAGINA: u32 = 15;

pub(super) fn ruta(turno: u64) -> String {
    format!("/ambulatorio/turnos/{turno}/medicacion")
}

fn admite_cambio(estado_turno: &str) -> bool {
    matches!(estado_turno, "atencion" | "atendido")
}

fn puede_editar(cuenta: &Cuenta, turno: &Turno) -> bool {
    admite_cambio(&turno.estado)
        && cuenta.permiso("ambulatorio.ficha", "escribir")
        && (cuenta.usuario.administrador || cuenta.usuario.id == turno.id_profesional)
}

fn paciente(db: &mut Conexion, empresa: u64, turno: u64) -> Result<u64, Error> {
    db.exec_first(
        "SELECT id_paciente FROM amb_turnos WHERE id = ? AND id_empresa = ?",
        (turno, empresa),
    )?
    .ok_or(Error::NoEncontrado)
}

type Cambio = (u64, String, String, String, String);
type Fila = (u64, u64, String, String, String, String);

fn fecha_cambio(db: &Conexion) -> &'static str {
    db.sql(
        "DATE_FORMAT(c.created_at, '%Y-%m-%d %H:%i')",
        "TO_CHAR(c.created_at, 'YYYY-MM-DD HH24:MI')",
    )
}

fn listado(
    db: &mut Conexion,
    paciente: u64,
    activas: bool,
    pagina: u32,
    limite: u32,
) -> Result<Vec<Fila>, Error> {
    let fecha = fecha_cambio(db);
    let estado = if activas {
        "c.estado = 'activa'"
    } else {
        "c.estado <> 'activa'"
    };
    Ok(db.exec(
        format!(
            "SELECT m.id,c.id,c.estado,c.contenido,u.name,{fecha}
        FROM amb_medicaciones m JOIN amb_medicacion_cambios c ON c.id =
            (SELECT MAX(h.id) FROM amb_medicacion_cambios h WHERE h.id_medicacion=m.id)
        JOIN users u ON u.id=c.id_usuario WHERE m.id_paciente=? AND {estado}
        ORDER BY c.id DESC LIMIT ? OFFSET ?"
        ),
        (paciente, limite, (pagina - 1) * LIMITE_PAGINA),
    )?)
}

fn historial(db: &mut Conexion, paciente: u64, id: u64, pagina: u32) -> Result<Vec<Cambio>, Error> {
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM amb_medicaciones WHERE id = ? AND id_paciente = ?",
            (id, paciente),
        )?
        .is_none()
    {
        return Err(Error::NoEncontrado);
    }
    let fecha = fecha_cambio(db);
    Ok(db.exec(format!("SELECT c.id,c.estado,c.contenido,u.name,{fecha} FROM amb_medicacion_cambios c
        JOIN users u ON u.id=c.id_usuario WHERE c.id_medicacion=? ORDER BY c.id DESC LIMIT ? OFFSET ?"),
        (id, LIMITE_PAGINA + 1, (pagina - 1) * LIMITE_PAGINA))?)
}

pub(super) fn resumen(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
) -> Result<Vec<String>, Error> {
    let paciente = paciente(db, empresa, turno)?;
    listado(db, paciente, true, 1, 6)?
        .iter()
        .map(|(_, _, _, contenido, _, _)| {
            let datos = cifrado.abrir(contenido).map_err(|_| Error::Cifrado)?;
            Ok(CAMPOS
                .iter()
                .filter_map(|(campo, _, _)| datos[*campo].as_str())
                .collect::<Vec<_>>()
                .join(" · "))
        })
        .collect()
}

pub(super) fn pagina(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    cuenta: &Cuenta,
    hospital: bool,
    turno: &Turno,
    filtros: &HashMap<String, String>,
    pagina: u32,
) -> Result<Html<String>, Error> {
    let paciente = paciente(db, empresa, turno.id)?;
    let ruta = ruta(turno.id);
    let mut html = vista::cabecera_agenda(&cuenta.nombre, hospital);
    let activas = filtros.get("vista").map(String::as_str) != Some("historica");
    let historial_id = filtros
        .get("historial")
        .map(|s| s.parse::<u64>().map_err(|_| Error::NoEncontrado))
        .transpose()?;
    let (titulo, enlace) = if let Some(id) = historial_id {
        (
            "Historial de medicación",
            format!("{ruta}?historial={id}&amp;"),
        )
    } else if activas {
        ("Medicación activa", format!("{ruta}?"))
    } else {
        (
            "Medicación suspendida y finalizada",
            format!("{ruta}?vista=historica&amp;"),
        )
    };
    write!(html, r#"<div class="amb-stack"><nav class="amb-agenda-shortcuts" aria-label="Medicación del paciente">{}{}{}</nav>
        <section class="amb-panel"><div class="amb-panel-head"><h1>{titulo}</h1><span>{}</span></div><div class="amb-record-list">"#,
        vista::tarjeta(&format!("/ambulatorio/turnos/{}", turno.id), "Ficha del paciente", "Volver a la atención", "arrow-left"),
        vista::tarjeta(&ruta, "Medicación activa", "Tratamientos en curso", "capsule"),
        vista::tarjeta(&format!("{ruta}?vista=historica"), "Medicación anterior", "Tratamientos suspendidos o finalizados", "history"),
        e(&turno.paciente)).unwrap();
    html.push_str(&super::filiacion::aviso(super::filiacion::de_turno(db, empresa, turno.id)?, false));
    if filtros.get("guardado").is_some_and(|v| v == "1") {
        html.push_str(
            r#"<p class="amb-clinical-status" role="status">Medicación actualizada.</p>"#,
        );
    }
    let editar = puede_editar(cuenta, turno);
    let hay_mas = if let Some(id) = historial_id {
        let cambios = historial(db, paciente, id, pagina)?;
        for (_, estado, contenido, actor, fecha) in cambios.iter().take(LIMITE_PAGINA as usize) {
            let datos = cifrado.abrir(contenido).map_err(|_| Error::Cifrado)?;
            ficha(&mut html, &datos, estado, actor, fecha);
            html.push_str("</article>");
        }
        cambios.len() > LIMITE_PAGINA as usize
    } else {
        if editar && activas && pagina == 1 {
            let clave = identificador().ok_or(Error::Base)?;
            write!(html, r#"<details class="amb-record"><summary><strong>Registrar medicamento</strong><span class="amb-plus" aria-hidden="true"></span></summary>
                <form class="amb-form" method="post" action="{ruta}"><input type="hidden" name="clave" value="{}">"#, e(&clave)).unwrap();
            campos(&mut html, &Value::Null);
            html.push_str(r#"<button class="amb-btn amb-primary" type="submit">Guardar medicamento</button></form></details>"#);
        }
        let registros = listado(db, paciente, activas, pagina, LIMITE_PAGINA + 1)?;
        if registros.is_empty() {
            html.push_str(if activas {
                r#"<p class="amb-muted">No hay medicamentos activos registrados.</p>"#
            } else {
                r#"<p class="amb-muted">No hay medicamentos suspendidos o finalizados.</p>"#
            });
        }
        for (id, revision, estado, contenido, actor, fecha) in
            registros.iter().take(LIMITE_PAGINA as usize)
        {
            let datos = cifrado.abrir(contenido).map_err(|_| Error::Cifrado)?;
            ficha(&mut html, &datos, estado, actor, fecha);
            write!(
                html,
                r#"<a class="amb-btn amb-small" href="{ruta}?historial={id}">Ver cambios</a>"#
            )
            .unwrap();
            if editar && estado != "finalizada" {
                write!(html, r#"<details><summary>Actualizar registro</summary><form class="amb-form" method="post" action="{ruta}/{id}">
                    <input type="hidden" name="revision" value="{revision}"><label>Estado<select name="estado" required>"#).unwrap();
                opciones(&mut html, ESTADOS, estado);
                html.push_str("</select></label>");
                campos(&mut html, &datos);
                html.push_str(r#"<label>Motivo del cambio de estado<textarea name="motivo" rows="2" maxlength="1000"></textarea></label>
                    <button class="amb-btn amb-primary" type="submit">Guardar cambios</button></form></details>"#);
            }
            html.push_str("</article>");
        }
        registros.len() > LIMITE_PAGINA as usize
    };
    html.push_str("</div>");
    vista::paginacion(&mut html, &enlace, pagina, hay_mas);
    html.push_str("</section></div></main></div>");
    Ok(vista::documento(titulo, html))
}

fn ficha(html: &mut String, datos: &Value, estado: &str, actor: &str, fecha: &str) {
    let dato = |campo| datos[campo].as_str().unwrap_or_default();
    let estado = vista::etiqueta(ESTADOS, estado);
    write!(html, r#"<article class="amb-record"><strong>{}</strong> <span class="amb-badge">{}</span><dl class="amb-record-body">"#,
        e(dato("nombre")), e(estado)).unwrap();
    for &(campo, etiqueta, _) in CAMPOS.iter().skip(1) {
        if !dato(campo).is_empty() {
            write!(
                html,
                "<div><dt>{etiqueta}</dt><dd>{}</dd></div>",
                e(dato(campo))
            )
            .unwrap();
        }
    }
    if !dato("inicio").is_empty() {
        write!(
            html,
            "<div><dt>Inicio</dt><dd>{}</dd></div>",
            vista::dia(dato("inicio"))
        )
        .unwrap();
    }
    for (etiqueta, contenido) in [
        ("Fuente", vista::etiqueta(FUENTES, dato("fuente"))),
        ("Observaciones", dato("nota")),
        ("Motivo del cambio", dato("motivo")),
    ] {
        if !contenido.is_empty() {
            write!(
                html,
                r#"<div><dt>{etiqueta}</dt><dd class="amb-triaje-nota">{}</dd></div>"#,
                e(contenido)
            )
            .unwrap();
        }
    }
    write!(html, "</dl><small>{} · {}</small>", e(actor), e(fecha)).unwrap();
}

fn opciones(html: &mut String, valores: &[(&str, &str)], actual: &str) {
    for (valor, nombre) in valores {
        let seleccion = if *valor == actual { " selected" } else { "" };
        write!(
            html,
            r#"<option value="{valor}"{seleccion}>{nombre}</option>"#
        )
        .unwrap();
    }
}

fn campos(html: &mut String, datos: &Value) {
    let dato = |campo| e(datos[campo].as_str().unwrap_or_default());
    html.push_str(r#"<div class="amb-form-pair">"#);
    for &(campo, etiqueta, maximo) in CAMPOS {
        let requerido = if campo == "nombre" { " required" } else { "" };
        write!(html, r#"<label>{etiqueta}<input name="{campo}" value="{}" maxlength="{maximo}"{requerido}></label>"#, dato(campo)).unwrap();
    }
    write!(
        html,
        r#"<label>Fecha de inicio<input name="inicio" type="date" value="{}"></label>
        <label>Fuente<select name="fuente"><option value="">Sin especificar</option>"#,
        dato("inicio")
    )
    .unwrap();
    opciones(html, FUENTES, datos["fuente"].as_str().unwrap_or_default());
    write!(html, r#"</select></label></div><label>Observaciones<textarea name="nota" rows="2" maxlength="1000">{}</textarea></label>"#, dato("nota")).unwrap();
}

pub(super) fn guardar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    cuenta: &Cuenta,
    turno: u64,
    id: Option<u64>,
    form: HashMap<String, String>,
) -> Result<(), Error> {
    let entrada = json!(form);
    let mut datos = json!({});
    for &(campo, _, maximo) in CAMPOS {
        datos[campo] = json!(registro::texto(&entrada, campo, maximo, campo == "nombre")?);
    }
    let inicio = registro::texto(&entrada, "inicio", 10, false)?;
    if inicio.is_some_and(|fecha| !fecha_valida(fecha) || fecha < "1000-01-01") {
        return Err(Error::Campo(
            "inicio",
            "Selecciona una fecha de inicio válida.",
        ));
    }
    let fuente = registro::texto(&entrada, "fuente", 20, false)?;
    if fuente.is_some_and(|fuente| !FUENTES.iter().any(|(codigo, _)| *codigo == fuente)) {
        return Err(Error::Campo(
            "fuente",
            "Selecciona una fuente de información válida.",
        ));
    }
    datos["inicio"] = json!(inicio);
    datos["fuente"] = json!(fuente);
    datos["nota"] = json!(registro::texto(&entrada, "nota", 1000, false)?);
    datos["motivo"] = json!(registro::texto(&entrada, "motivo", 1000, false)?);
    db.escritura(|db| {
        let estado_turno = super::consulta::bloquear_turno(db, empresa, turno, cuenta.usuario.id, cuenta.usuario.administrador)?;
        if !admite_cambio(&estado_turno) {
            return Err(Error::Campo("turno", "La medicación se registra desde una atención iniciada o atendida."));
        }
        if let Some(inicio) = inicio && inicio > crate::modulos::panel::infraestructura::fecha(db)?.0.as_str() {
            return Err(Error::Campo("inicio", "La fecha de inicio debe ser de hoy o anterior."));
        }
        let paciente = paciente(db, empresa, turno)?;
        let (id, estado) = if let Some(id) = id {
            db.exec_first::<u64,_>("SELECT id FROM amb_medicaciones WHERE id=? AND id_paciente=? FOR UPDATE", (id, paciente))?.ok_or(Error::NoEncontrado)?;
            let (revision, actual, anterior): (u64, String, String) = db.exec_first(
                "SELECT id,estado,contenido FROM amb_medicacion_cambios WHERE id_medicacion=? ORDER BY id DESC LIMIT 1", (id,),
            )?.ok_or(Error::NoEncontrado)?;
            if entrada["revision"].as_str().and_then(|valor| valor.parse::<u64>().ok()) != Some(revision) {
                return Err(Error::Campo("revision", "La medicación cambió. Vuelve a abrirla antes de guardar."));
            }
            let estado = entrada["estado"].as_str().filter(|estado| ESTADOS.iter().any(|(codigo, _)| codigo == estado))
                .ok_or(Error::Campo("estado", "Selecciona un estado disponible."))?;
            if actual == "finalizada" {
                return Err(Error::Campo("estado", "El tratamiento ya fue finalizado. Registra uno nuevo si corresponde."));
            }
            if actual != estado && datos["motivo"].is_null() {
                return Err(Error::Campo("motivo", "Registra el motivo para cambiar el estado."));
            }
            let mut anterior = cifrado.abrir(&anterior).map_err(|_| Error::Cifrado)?;
            anterior["motivo"] = Value::Null;
            if actual == estado && datos == anterior {
                return Ok(());
            }
            (id, estado)
        } else {
            let clave = entrada["clave"].as_str().filter(|clave| uuid_valido(clave))
                .ok_or(Error::Campo("clave", "Abre nuevamente el formulario para registrar un medicamento."))?;
            db.exec_first::<u64,_>("SELECT id FROM amb_pacientes WHERE id=? AND id_empresa=? FOR UPDATE", (paciente, empresa))?.ok_or(Error::NoEncontrado)?;
            let uuid = db.sql("?", "CAST(? AS UUID)");
            if let Some((contenido, actor)) = db.exec_first::<(String,u64),_>(format!("SELECT c.contenido,c.id_usuario FROM amb_medicaciones m
                JOIN amb_medicacion_cambios c ON c.id_medicacion=m.id WHERE m.id_paciente=? AND m.clave={uuid} ORDER BY c.id LIMIT 1"), (paciente, clave))? {
                let anterior = cifrado.abrir(&contenido).map_err(|_| Error::Cifrado)?;
                if actor == cuenta.usuario.id && anterior == datos {
                    return Ok(());
                }
                return Err(Error::Campo("clave", "El formulario ya registró otra versión. Abre uno nuevo."));
            }
            (insertar_id(db, &format!("INSERT INTO amb_medicaciones (id_paciente,clave) VALUES (?,{uuid})"), (paciente, clave))?, "activa")
        };
        let contenido = cifrado.sellar_valor(&datos).map_err(|_| Error::Cifrado)?;
        db.exec_drop("INSERT INTO amb_medicacion_cambios (id_medicacion,id_turno,id_usuario,estado,contenido,created_at)
            VALUES (?,?,?,?,?,NOW())", (id, turno, cuenta.usuario.id, estado, contenido))?;
        Ok(())
    })
}
