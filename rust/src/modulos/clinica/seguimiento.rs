use std::{collections::HashMap, fmt::Write};

use axum::{http::StatusCode, response::Html};
use serde_json::json;

use crate::{
    modulos::{comercial::http::fecha_valida, panel::infraestructura::Cuenta},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{catalogos, cifrado::CifradoClinico, consulta::Error, vista};

pub(super) const RUTA: &str = "/ambulatorio/seguimientos";
const TIPOS_SQL: &str =
    "'resultado_lab','resultado_imagen','biopsia','resultado_externo','interconsulta'";
const PAGINA: u32 = 20;
const PRIORIDADES: &[(&str, &str)] = &[
    ("normal", "Normal"),
    ("prioritaria", "Prioritaria"),
    ("critica", "Crítica"),
];

pub(super) fn etiqueta(tipo: &str) -> Option<(&'static str, &'static str)> {
    Some(match tipo {
        "resultado_lab" => ("Resultado de laboratorio", "laboratorio"),
        "resultado_imagen" => ("Resultado de imágenes", "imagenes"),
        "biopsia" => ("Resultado de biopsia", "biopsias"),
        "resultado_externo" => ("Resultado externo", "externos"),
        "interconsulta" => ("Interconsulta", "ordenes"),
        _ => return None,
    })
}

fn estados(tipo: &str) -> &'static [(&'static str, &'static str)] {
    if tipo == "interconsulta" {
        &[
            ("pendiente", "Pendiente de envío"),
            ("enviada", "Enviada"),
            ("respondida", "Respondida"),
            ("cerrada", "Cerrada"),
        ]
    } else {
        &[
            ("pendiente", "Pendiente de revisión"),
            ("revisado", "Revisado"),
            ("comunicado", "Comunicado al paciente"),
        ]
    }
}

fn permite_paso(tipo: &str, actual: &str, destino: &str) -> bool {
    let estados = estados(tipo);
    estados
        .iter()
        .position(|(clave, _)| *clave == actual)
        .is_some_and(|posicion| {
            estados[posicion].0 == destino
                || estados
                    .get(posicion + 1)
                    .is_some_and(|(clave, _)| *clave == destino)
        })
}

type Fila = (
    u64,
    u64,
    String,
    String,
    u64,
    u64,
    String,
    String,
    String,
    Option<String>,
    u64,
    String,
);

const ORIGEN: &str = "FROM amb_registros r
    JOIN amb_turnos t ON t.id = r.id_turno
    JOIN amb_pacientes a ON a.id = t.id_paciente AND a.id_empresa = t.id_empresa
    JOIN personas p ON p.id = a.id_persona
    LEFT JOIN amb_seguimientos s ON s.id = (SELECT MAX(h.id) FROM amb_seguimientos h WHERE h.id_registro = r.id)
    JOIN users responsable ON responsable.id = COALESCE(s.id_responsable, t.id_profesional)";

fn columnas(db: &Conexion, incluye_informe: bool) -> String {
    let fecha = db.sql(
        "DATE_FORMAT(s.vencimiento, '%Y-%m-%d')",
        "TO_CHAR(s.vencimiento, 'YYYY-MM-DD')",
    );
    let informe = if incluye_informe { "r.contenido" } else { "''" };
    format!("SELECT r.id, t.id, r.tipo, TRIM(CONCAT_WS(' ', p.nombre, p.apellido)), t.id_profesional,
        responsable.id, responsable.name, COALESCE(s.estado, 'pendiente'), COALESCE(s.prioridad, 'normal'),
        {fecha}, COALESCE(s.id, 0), {informe} {ORIGEN}")
}

fn vista_detalle(db: &mut Conexion, empresa: u64, registro: u64) -> Result<Fila, Error> {
    db.exec_first(
        format!("{} WHERE t.id_empresa = ? AND r.id = ? AND NOT r.incompleto AND r.tipo IN ({TIPOS_SQL})", columnas(db, true)),
        (empresa, registro),
    )?.ok_or(Error::NoEncontrado)
}

pub(super) fn bandeja(
    db: &mut Conexion,
    empresa: u64,
    cuenta: &Cuenta,
    hospital: bool,
    hoy: &str,
    filtros: &HashMap<String, String>,
    pagina: u32,
) -> Result<Html<String>, StatusCode> {
    let (tipo, nombre) = match filtros.get("tipo").map(String::as_str) {
        None | Some("resultados") => ("resultados", "Resultados por revisar"),
        Some("interconsultas") => ("interconsultas", "Interconsultas"),
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let estado = match filtros.get("estado").map(String::as_str) {
        None | Some("pendientes") => "pendientes",
        Some("gestionados") => "gestionados",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let solo_mios = match filtros.get("alcance").map(String::as_str) {
        None | Some("equipo") => false,
        Some("mios") => true,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let turno = filtros
        .get("turno")
        .map(|id| {
            id.parse::<u64>()
                .ok()
                .filter(|id| *id > 0)
                .ok_or(StatusCode::BAD_REQUEST)
        })
        .transpose()?;
    let paciente = turno
        .map(|id| {
            db.exec_first::<u64, _>(
                "SELECT id_paciente FROM amb_turnos WHERE id_empresa = ? AND id = ?",
                (empresa, id),
            )
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::NOT_FOUND)
        })
        .transpose()?;
    let consulta_paciente = turno.map_or_else(String::new, |id| format!("&amp;turno={id}"));
    let origen = turno.map_or_else(
        || "/ambulatorio".to_owned(),
        |id| format!("/ambulatorio/turnos/{id}"),
    );
    let clase = if tipo == "interconsultas" {
        "r.tipo = 'interconsulta'"
    } else {
        "r.tipo <> 'interconsulta'"
    };
    let pendiente = if tipo == "interconsultas" {
        "COALESCE(s.estado, 'pendiente') <> 'cerrada'"
    } else {
        "COALESCE(s.estado, 'pendiente') = 'pendiente'"
    };
    let condicion = if estado == "pendientes" {
        pendiente.to_owned()
    } else {
        format!("NOT ({pendiente})")
    };
    let filas: Vec<Fila> = db.exec(
        format!("{} WHERE t.id_empresa = ? AND NOT r.incompleto AND r.tipo IN ({TIPOS_SQL}) AND {clase} AND {condicion}
            AND (? = 0 OR responsable.id = ?) AND (? = 0 OR t.id_paciente = ?)
            ORDER BY CASE s.prioridad WHEN 'critica' THEN 0 WHEN 'prioritaria' THEN 1 ELSE 2 END,
            CASE WHEN s.vencimiento IS NULL THEN 1 ELSE 0 END, s.vencimiento, r.id DESC LIMIT ? OFFSET ?", columnas(db, false)),
        (empresa, u8::from(solo_mios), cuenta.usuario.id, u8::from(paciente.is_some()), paciente.unwrap_or_default(), PAGINA + 1, (pagina - 1) * PAGINA),
    ).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let mut html = vista::cabecera_agenda(&cuenta.nombre, hospital);
    let marca = |seleccionado| if seleccionado { " selected" } else { "" };
    let entrada_paciente = turno.map_or_else(String::new, |id| {
        format!(r#"<input type="hidden" name="turno" value="{id}">"#)
    });
    let nombre_origen = if turno.is_some() {
        "Volver a la ficha"
    } else {
        "Volver a la agenda"
    };
    write!(html, r#"<div class="amb-stack"><nav class="amb-agenda-shortcuts" aria-label="Bandejas clínicas">{}{}{}</nav>
        <section class="amb-panel"><div class="amb-panel-head"><h1>{nombre}</h1></div>
        <form class="amb-form amb-filters" action="{RUTA}" method="get"><input type="hidden" name="tipo" value="{tipo}">{entrada_paciente}
        <label>Estado<select name="estado"><option value="pendientes"{}>Pendientes</option><option value="gestionados"{}>Gestionados</option></select></label>
        <label>Responsable<select name="alcance"><option value="equipo"{}>Todo el equipo</option><option value="mios"{}>Asignados a mí</option></select></label>
        <button class="amb-btn amb-primary" type="submit">Aplicar filtros</button></form><div class="amb-record-list">"#,
        vista::tarjeta(&origen, nombre_origen, "", "arrow-left"),
        vista::tarjeta(&format!("{RUTA}?tipo=resultados{consulta_paciente}"), "Resultados", "Laboratorio, imágenes y biopsias", "droplet"),
        vista::tarjeta(&format!("{RUTA}?tipo=interconsultas{consulta_paciente}"), "Interconsultas", "Envíos y respuestas", "clipboard2-plus"),
        marca(estado == "pendientes"), marca(estado == "gestionados"), marca(!solo_mios), marca(solo_mios)).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<p class="amb-muted">No hay seguimientos con estos filtros.</p>"#);
    }
    let filiaciones = super::filiacion::de_turnos(db, empresa, filas.iter().take(PAGINA as usize).map(|fila|fila.1))
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    for (id, turno, tipo, paciente, _, _, profesional, estado, prioridad, vence, _, _) in
        filas.iter().take(PAGINA as usize)
    {
        let (t, _) = etiqueta(tipo).unwrap();
        let vencido = vence.as_deref().is_some_and(|fecha| fecha < hoy)
            && !matches!(estado.as_str(), "revisado" | "comunicado" | "cerrada");
        let clase = if vencido || prioridad == "critica" {
            "amb-cancelado"
        } else {
            "amb-atencion"
        };
        let estado = vista::etiqueta(estados(tipo), estado);
        let prioridad = vista::etiqueta(PRIORIDADES, prioridad);
        let fecha = vence.as_deref().map_or_else(
            || "Sin plazo asignado".into(),
            |fecha| {
                let marca = if vencido { " · Plazo vencido" } else { "" };
                format!("Vence {}{marca}", vista::dia(fecha))
            },
        );
        let aviso = super::filiacion::aviso(filiaciones.get(turno).copied(),true);
        write!(html, r#"<article class="amb-record"><strong>{} · {t}</strong>{aviso}<p><span class="amb-badge {clase}">{}</span> · {} · {fecha}</p>
            <p>Responsable: {}</p><div class="amb-actions"><a class="amb-btn amb-small amb-primary" href="{RUTA}/{id}">Abrir seguimiento</a>
            <a class="amb-btn amb-small" href="/ambulatorio/turnos/{turno}">Abrir ficha</a></div></article>"#,
            e(paciente), e(estado), e(prioridad), e(profesional)).unwrap();
    }
    html.push_str("</div>");
    let alcance = if solo_mios { "mios" } else { "equipo" };
    vista::paginacion(
        &mut html,
        &format!(
            "{RUTA}?tipo={tipo}&amp;estado={estado}&amp;alcance={alcance}{consulta_paciente}&amp;"
        ),
        pagina,
        filas.len() > PAGINA as usize,
    );
    html.push_str("</section></div></main></div>");
    Ok(vista::documento(nombre, html))
}

pub(super) fn detalle(
    db: &mut Conexion,
    cifrado: Option<&CifradoClinico>,
    empresa: u64,
    cuenta: &Cuenta,
    hospital: bool,
    registro: u64,
    actualizado: bool,
) -> Result<Html<String>, Error> {
    let (
        id,
        turno,
        tipo,
        paciente,
        tratante,
        asignado,
        responsable,
        estado,
        prioridad,
        vence,
        revision,
        contenido,
    ) = vista_detalle(db, empresa, registro)?;
    let (nombre, panel) = etiqueta(&tipo).unwrap();
    let adjunto = db
        .exec_first::<u64, _>(
            "SELECT id_registro FROM amb_adjuntos WHERE id_registro = ?",
            (id,),
        )?
        .is_some();
    let mut html = vista::cabecera_agenda(&cuenta.nombre, hospital);
    let ruta_bandeja = if tipo == "interconsulta" {
        "/ambulatorio/seguimientos?tipo=interconsultas"
    } else {
        RUTA
    };
    write!(html, r#"<div class="amb-stack"><nav class="amb-agenda-shortcuts" aria-label="Seguimiento clínico">{}{}</nav>
        <section class="amb-panel"><div class="amb-panel-head"><h1>{nombre}</h1></div><div class="amb-record-list">
        <article class="amb-record"><h2>{}</h2><p>{} · {}</p><p>Responsable: {}</p>"#,
        vista::tarjeta(ruta_bandeja, "Bandeja clínica", "Volver a los seguimientos", "clipboard2-plus"),
        vista::tarjeta(&format!("/ambulatorio/turnos/{turno}?panel={panel}#panel-clinico"), "Ficha del paciente", "Consultar la atención de origen", "activity"),
        e(&paciente), e(vista::etiqueta(estados(&tipo), &estado)), e(vista::etiqueta(PRIORIDADES, &prioridad)), e(&responsable)).unwrap();
    html.push_str(&super::filiacion::aviso(super::filiacion::de_turno(db, empresa, turno)?, false));
    if let Some(fecha) = &vence {
        write!(html, "<p>Vence {}</p>", vista::dia(fecha)).unwrap();
    }
    if let Some(datos) = cifrado.and_then(|cifrado| cifrado.abrir(&contenido).ok()) {
        for campo in ["amb_titulo", "amb_detalle"] {
            if let Some(texto) = datos[campo].as_str().filter(|texto| !texto.is_empty()) {
                write!(html, r#"<p class="amb-triaje-nota">{}</p>"#, e(texto)).unwrap();
            }
        }
    }
    if adjunto {
        write!(html, r#"<a class="amb-btn amb-small" href="/ambulatorio/turnos/{turno}/adjuntos/{id}">Descargar adjunto clínico</a>"#).unwrap();
    }
    if cuenta.permiso("ambulatorio.index", "escribir") {
        write!(html, r#"<a class="amb-btn amb-small" href="/ambulatorio?control_de={turno}#nuevo-turno">Agendar control</a>"#).unwrap();
    }
    html.push_str("</article>");
    if actualizado {
        html.push_str(
            r#"<p class="amb-clinical-status" role="status">Seguimiento actualizado.</p>"#,
        );
    }
    if cifrado.is_some() && puede_gestionar(cuenta, tratante, asignado) {
        let opciones = catalogos::profesionales(db, empresa, "%%")?;
        write!(html, r#"<form class="amb-record amb-form" method="post" action="{RUTA}/{id}">
            <input type="hidden" name="revision" value="{revision}"><h2>Actualizar seguimiento</h2><div class="amb-form-pair">
            <label>Estado<select name="estado" required>"#).unwrap();
        for (clave, nombre) in estados(&tipo)
            .iter()
            .filter(|(clave, _)| permite_paso(&tipo, &estado, clave))
        {
            opcion(&mut html, clave, nombre, *clave == estado);
        }
        html.push_str(r#"</select></label><label>Prioridad<select name="prioridad" required>"#);
        for (clave, nombre) in PRIORIDADES {
            opcion(&mut html, clave, nombre, *clave == prioridad);
        }
        html.push_str(r#"</select></label><label>Responsable<select name="responsable" required>"#);
        opcion(&mut html, &asignado.to_string(), &responsable, true);
        for (profesional, nombre) in opciones
            .into_iter()
            .filter(|(profesional, _)| *profesional != asignado)
        {
            opcion(&mut html, &profesional.to_string(), &nombre, false);
        }
        write!(html, r#"</select></label><label>Vencimiento<input type="date" name="vencimiento" value="{}"></label></div>
            <label>Nota de seguimiento<textarea name="nota" rows="3" maxlength="2000"></textarea></label>
            <button class="amb-btn amb-primary" type="submit">Guardar seguimiento</button></form>"#, e(vence.as_deref().unwrap_or_default())).unwrap();
    }
    let fecha = db.sql(
        "DATE_FORMAT(s.created_at, '%Y-%m-%d %H:%i')",
        "TO_CHAR(s.created_at, 'YYYY-MM-DD HH24:MI')",
    );
    let eventos: Vec<(String, String, String, String, Option<String>)> = db.exec(
        format!("SELECT {fecha}, actor.name, s.estado, responsable.name, s.contenido FROM amb_seguimientos s
            JOIN users actor ON actor.id = s.id_usuario JOIN users responsable ON responsable.id = s.id_responsable
            WHERE s.id_registro = ? ORDER BY s.id DESC LIMIT 30"), (id,),
    )?;
    html.push_str(
        r#"<section class="amb-record"><h2>Cambios recientes</h2><ol class="amb-timeline">"#,
    );
    if eventos.is_empty() {
        html.push_str("<li>El seguimiento aún no tiene cambios registrados.</li>");
    }
    for (fecha, actor, estado, responsable, nota) in eventos {
        let mensaje = nota.and_then(|nota| cifrado?.abrir(&nota).ok());
        write!(
            html,
            "<li><strong>{}</strong><small>{} · {} · Responsable: {}</small>",
            e(vista::etiqueta(estados(&tipo), &estado)),
            e(&fecha),
            e(&actor),
            e(&responsable)
        )
        .unwrap();
        if let Some(texto) = mensaje.as_ref().and_then(|datos| datos["nota"].as_str()) {
            write!(html, r#"<p class="amb-triaje-nota">{}</p>"#, e(texto)).unwrap();
        }
        html.push_str("</li>");
    }
    html.push_str("</ol></section></div></section></div></main></div>");
    Ok(vista::documento(nombre, html))
}

fn opcion(html: &mut String, clave: &str, nombre: &str, activa: bool) {
    let seleccion = if activa { " selected" } else { "" };
    write!(
        html,
        r#"<option value="{}"{seleccion}>{}</option>"#,
        e(clave),
        e(nombre)
    )
    .unwrap();
}

fn puede_gestionar(cuenta: &Cuenta, tratante: u64, asignado: u64) -> bool {
    cuenta.permiso("ambulatorio.ficha", "actualizar")
        && (cuenta.usuario.administrador
            || cuenta.usuario.id == tratante
            || cuenta.usuario.id == asignado)
}

pub(super) fn guardar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    cuenta: &Cuenta,
    registro: u64,
    form: &HashMap<String, String>,
) -> Result<(), Error> {
    let campo = |nombre| form.get(nombre).map_or("", |valor| valor.trim());
    let revision = campo("revision")
        .parse::<u64>()
        .map_err(|_| Error::Campo("revision", "Abre el seguimiento para actualizarlo."))?;
    let responsable = campo("responsable")
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or(Error::Campo(
            "responsable",
            "Selecciona un profesional de la empresa.",
        ))?;
    let prioridad = campo("prioridad");
    if !PRIORIDADES.iter().any(|(clave, _)| *clave == prioridad) {
        return Err(Error::Campo("prioridad", "Selecciona una prioridad."));
    }
    let vence = campo("vencimiento");
    if !vence.is_empty() && (!fecha_valida(vence) || vence < "1000-01-01") {
        return Err(Error::Campo("vencimiento", "Selecciona una fecha válida."));
    }
    let nota = campo("nota");
    if nota.chars().count() > 2000
        || nota
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::Campo(
            "nota",
            "La nota admite hasta 2000 caracteres.",
        ));
    }
    db.escritura(|db| {
        db.exec_first::<u64, _>(
            "SELECT r.id FROM amb_registros r WHERE r.id = ? AND EXISTS
                (SELECT 1 FROM amb_turnos t WHERE t.id = r.id_turno AND t.id_empresa = ?) FOR UPDATE",
            (registro, empresa),
        )?.ok_or(Error::NoEncontrado)?;
        let (_, _, tipo, _, tratante, asignado, _, actual, prioridad_actual, vence_actual, ultima, _) = vista_detalle(db, empresa, registro)?;
        if !puede_gestionar(cuenta, tratante, asignado) {
            return Err(Error::Responsable);
        }
        if revision != ultima {
            return Err(Error::Campo("revision", "El seguimiento cambió. Vuelve a abrirlo antes de guardar."));
        }
        let destino = campo("estado");
        if !permite_paso(&tipo, &actual, destino) {
            return Err(Error::Campo("estado", "Selecciona un estado disponible para este seguimiento."));
        }
        if destino != actual && nota.is_empty() {
            return Err(Error::Campo("nota", "Registra qué se hizo antes de cambiar el estado."));
        }
        if responsable != asignado && !Cuenta::para_agenda(db, responsable)?.as_ref().is_some_and(|c| {
            catalogos::profesional(c, empresa) && c.permiso("ambulatorio.ficha", "actualizar")
        }) {
            return Err(Error::Campo("responsable", "Selecciona un profesional habilitado de la empresa."));
        }
        if destino == actual && prioridad == prioridad_actual && vence == vence_actual.as_deref().unwrap_or_default()
            && responsable == asignado && nota.is_empty() {
            return Ok(());
        }
        let contenido = (!nota.is_empty()).then(|| cifrado.sellar_valor(&json!({"nota": nota}))).transpose().map_err(|_| Error::Cifrado)?;
        let fecha = db.sql("?", "CAST(? AS DATE)");
        db.exec_drop(&format!("INSERT INTO amb_seguimientos
            (id_registro, id_responsable, id_usuario, estado, prioridad, vencimiento, contenido, created_at)
            VALUES (?, ?, ?, ?, ?, {fecha}, ?, NOW())"),
            (registro, responsable, cuenta.usuario.id, destino, prioridad, (!vence.is_empty()).then_some(vence), contenido))?;
        Ok(())
    })
}
