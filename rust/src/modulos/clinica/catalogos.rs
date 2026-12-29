use std::{collections::HashMap, fmt::Write};

use axum::response::Html;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::panel::infraestructura::Cuenta,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

use super::{aplicacion::correo_valido, vista};

pub(super) const PERMISO: &str = "configuracion.catalogos-ambulatorio.index";
pub(super) const CAMPOS: &[(&str, &str)] = &[
    ("consultorio", "Consultorios y quirófanos"),
    ("especialidad", "Especialidades"),
    ("seguro", "Seguros y convenios"),
];
const PERMISOS_CLINICOS: &[(&str, &str)] = &[
    ("ambulatorio.index", "leer"),
    ("ambulatorio.ficha", "leer"),
    ("ambulatorio.ficha", "escribir"),
    ("ambulatorio.ficha", "actualizar"),
];

pub(super) type Opcion = (String, String, bool);

#[derive(Default)]
pub(super) struct Opciones {
    pub catalogos: Vec<Opcion>,
    pub profesionales: Vec<(u64, String)>,
    pub especialidades_profesionales: HashMap<u64, String>,
    pub crear_catalogos: bool,
    pub crear_profesionales: bool,
}

impl Opciones {
    pub(super) fn cargar(db: &mut Conexion, empresa: u64, cuenta: &Cuenta) -> mysql::Result<Self> {
        Ok(Self {
            catalogos: db.exec(
                "SELECT campo, nombre, es_quirofano FROM amb_catalogos_agenda
                 WHERE id_empresa = ? ORDER BY nombre, id",
                (empresa,),
            )?,
            profesionales: profesionales(db, empresa, "%%")?,
            especialidades_profesionales: db.exec::<(u64, String), _>(
                format!("SELECT u.id, e.nombre {ESPECIALIDAD_PROFESIONAL} WHERE u.id_empresa = ?"),
                (empresa,),
            )?.into_iter().collect(),
            crear_catalogos: cuenta.permiso(PERMISO, "leer") && cuenta.permiso(PERMISO, "escribir"),
            crear_profesionales: cuenta.usuario.administrador,
        })
    }

    pub(super) fn json(&self) -> Value {
        let mut datos = serde_json::Map::new();
        for &(campo, _) in CAMPOS {
            let items: Vec<_> = self.catalogos.iter().filter(|(tipo, _, _)| tipo == campo)
                .map(|(_, nombre, quirofano)| json!({"campo": campo, "nombre": nombre, "es_quirofano": quirofano}))
                .collect();
            datos.insert(campo.into(), json!(items));
        }
        let profesionales: Vec<_> = self
            .profesionales
            .iter()
            .map(|(id, nombre)| json!({"id": id.to_string(), "nombre": nombre, "especialidad": self.especialidades_profesionales.get(id)}))
            .collect();
        datos.insert("profesionales".into(), json!(profesionales));
        Value::Object(datos)
    }
}

const ESPECIALIDAD_PROFESIONAL: &str = "FROM users u JOIN amb_catalogos_agenda e
    ON e.id = u.id_especialidad_ambulatoria AND e.id_empresa = u.id_empresa AND e.campo = 'especialidad'";

pub(super) fn especialidad_profesional(db: &mut Conexion, empresa: u64, id: u64) -> mysql::Result<Option<String>> {
    db.exec_first(format!("SELECT e.nombre {ESPECIALIDAD_PROFESIONAL} WHERE u.id_empresa = ? AND u.id = ?"), (empresa, id))
}

pub(super) fn profesional(cuenta: &Cuenta, empresa: u64) -> bool {
    cuenta.usuario.id_empresa == Some(empresa)
        && PERMISOS_CLINICOS
            .iter()
            .all(|(opcion, accion)| cuenta.permiso(opcion, accion))
}

pub(crate) fn profesionales(
    db: &mut Conexion,
    empresa: u64,
    patron: &str,
) -> mysql::Result<Vec<(u64, String)>> {
    let candidatos: Vec<(u64, String)> = db.exec(
        "SELECT id, name FROM users WHERE id_empresa = ? AND activo AND LOWER(name) LIKE ? ESCAPE '!'
         ORDER BY name, id", (empresa, patron),
    )?;
    let mut filas = Vec::new();
    for (id, nombre) in candidatos {
        if Cuenta::para_agenda(db, id)?
            .as_ref()
            .is_some_and(|cuenta| profesional(cuenta, empresa))
        {
            filas.push((id, nombre));
        }
    }
    Ok(filas)
}

pub(super) fn campo_valido(campo: &str) -> bool {
    CAMPOS.iter().any(|(clave, _)| *clave == campo)
}

pub(crate) fn clave_nombre(nombre: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(nombre.trim().to_lowercase().as_bytes())
    )
}

pub(super) fn canonico(
    db: &mut Conexion,
    empresa: u64,
    campo: &str,
    nombre: &str,
) -> mysql::Result<Option<String>> {
    db.exec_first(
        "SELECT nombre FROM amb_catalogos_agenda WHERE id_empresa = ? AND campo = ? AND clave_nombre = ?",
        (empresa, campo, clave_nombre(nombre)),
    )
}

pub(crate) enum Error {
    Campo(&'static str),
    Base,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Base
    }
}

pub(super) fn crear_opcion(
    db: &mut Conexion,
    empresa: u64,
    campo: &str,
    form: &HashMap<String, String>,
) -> Result<(), Error> {
    let nombre = nombre(form, if campo == "consultorio" { 80 } else { 100 })?;
    let es_quirofano = match form.get("es_quirofano").map(String::as_str) {
        Some("1") if campo == "consultorio" => true,
        None | Some("0") => false,
        _ => {
            return Err(Error::Campo("Selecciona un tipo de espacio válido."));
        }
    };
    insertar_nuevo(db,
        "INSERT INTO amb_catalogos_agenda (id_empresa, campo, nombre, clave_nombre, es_quirofano, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, NOW(), NOW())",
        "(id_empresa, campo, clave_nombre)",
        (empresa, campo, nombre, clave_nombre(nombre), es_quirofano),
    )?.ok_or(Error::Campo("Ese nombre ya está registrado en este catálogo."))?;
    Ok(())
}

pub(crate) fn guardar_catalogo_formulario(
    db: &mut Conexion, empresa: u64, categoria: &str, registro: Option<u64>, nuevo_nombre: &str,
    quirofano: Option<bool>,
) -> Result<(), Error> {
    let mut form = HashMap::from([("nombre".to_owned(), nuevo_nombre.to_owned())]);
    if let Some(quirofano) = quirofano {
        form.insert("es_quirofano".into(), if quirofano { "1" } else { "0" }.into());
    }
    let Some(registro) = registro else {
        return crear_opcion(db, empresa, categoria, &form);
    };
    let nuevo_nombre = nombre(&form, if categoria == "consultorio" { 80 } else { 100 })?;
    let clave = clave_nombre(nuevo_nombre);
    let existente: Option<u64> = db.exec_first(
        "SELECT id FROM amb_catalogos_agenda WHERE id_empresa=? AND campo=? AND id=? FOR UPDATE",
        (empresa, categoria, registro),
    )?;
    if existente.is_none() {
        return Err(Error::Campo("Selecciona un registro del catálogo de la empresa activa."));
    }
    let duplicado: Option<u64> = db.exec_first(
        "SELECT id FROM amb_catalogos_agenda WHERE id_empresa=? AND campo=? AND clave_nombre=? AND id<>?",
        (empresa, categoria, &clave, registro),
    )?;
    if duplicado.is_some() {
        return Err(Error::Campo("Ese nombre ya está registrado en este catálogo."));
    }
    db.exec_drop(
        "UPDATE amb_catalogos_agenda SET nombre=?, clave_nombre=?, es_quirofano=COALESCE(?, es_quirofano), updated_at=NOW()
         WHERE id_empresa=? AND campo=? AND id=?",
        (nuevo_nombre, clave, quirofano, empresa, categoria, registro),
    )?;
    Ok(())
}

pub(super) fn crear_profesional(
    db: &mut Conexion,
    empresa: u64,
    form: &HashMap<String, String>,
) -> Result<(), Error> {
    let nombre = nombre(form, 255)?;
    let correo = form
        .get("correo")
        .map(|valor| valor.trim().to_lowercase())
        .filter(|correo| correo.len() <= 255 && correo_valido(correo))
        .ok_or(Error::Campo("Ingresa un correo electrónico válido."))?;
    let clave = form
        .get("password")
        .filter(|clave| clave.chars().count() >= 12 && clave.len() <= 72 && !clave.contains('\0'))
        .ok_or(Error::Campo(
            "Usa al menos 12 caracteres y hasta 72 bytes para la contraseña temporal.",
        ))?;
    if form.get("password_confirmation") != Some(clave) {
        return Err(Error::Campo("Las contraseñas no coinciden."));
    }
    let hash = bcrypt::hash_with_result(clave, 12)
        .map_err(|_| Error::Base)?
        .format_for_version(bcrypt::Version::TwoY);
    db.escritura(|db| {
        db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE id=? FOR UPDATE", (empresa,))?
            .ok_or(Error::Base)?;
        if !crate::modulos::saas::prueba::puede_habilitar_usuario(db, empresa)? {
            return Err(Error::Campo(crate::modulos::saas::prueba::CUPO_USUARIOS));
        }
        let especialidad = id_especialidad(db, empresa, form)?;
        let id = insertar_nuevo(db,
            "INSERT INTO users (id_empresa, name, email, password, id_especialidad_ambulatoria, activo, is_admin, is_admin_global, debe_cambiar_clave, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, TRUE, FALSE, FALSE, TRUE, NOW(), NOW())",
            "(email)",
            (empresa, nombre, correo, hash, especialidad),
        )?.ok_or(Error::Campo("Ya existe una cuenta con ese correo."))?;
        for &(opcion, accion) in PERMISOS_CLINICOS {
            let sql = db.sql(
                "INSERT INTO permisos (id_empresa, opcion, accion) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE opcion = VALUES(opcion)",
                "INSERT INTO permisos (id_empresa, opcion, accion) VALUES (?, ?, ?) ON CONFLICT (id_empresa, opcion, accion) DO NOTHING",
            );
            db.exec_drop(sql, (empresa, opcion, accion))?;
            db.exec_drop(
                "INSERT INTO permiso_usuario (id_empresa, id_usuario, id_permiso, permitido)
                 SELECT id_empresa, ?, id, TRUE FROM permisos WHERE id_empresa = ? AND opcion = ? AND accion = ?",
                (id, empresa, opcion, accion),
            )?;
        }
        Ok(())
    })
}

fn id_especialidad(db: &mut Conexion, empresa: u64, form: &HashMap<String, String>) -> Result<Option<u64>, Error> {
    let Some(especialidad) = form.get("especialidad").filter(|nombre| !nombre.is_empty()) else { return Ok(None) };
    db.exec_first(
        "SELECT id FROM amb_catalogos_agenda WHERE id_empresa = ? AND campo = 'especialidad' AND clave_nombre = ?",
        (empresa, clave_nombre(especialidad)),
    )?.map(Some).ok_or(Error::Campo("Selecciona una especialidad del catálogo de la empresa."))
}

pub(super) fn actualizar_especialidad(db: &mut Conexion, empresa: u64, form: &HashMap<String, String>) -> Result<(), Error> {
    let id = form.get("id_profesional").and_then(|valor| valor.parse::<u64>().ok())
        .ok_or(Error::Campo("Selecciona un profesional válido."))?;
    let especialidad = id_especialidad(db, empresa, form)?;
    asignar_especialidad(db, empresa, id, especialidad)
}

pub(crate) fn asignar_especialidad(
    db: &mut Conexion, empresa: u64, id: u64, especialidad: Option<u64>,
) -> Result<(), Error> {
    if !Cuenta::para_agenda(db, id)?.as_ref().is_some_and(|cuenta| profesional(cuenta, empresa)) {
        return Err(Error::Campo("Selecciona un profesional activo de esta empresa."));
    }
    db.exec_drop("UPDATE users SET id_especialidad_ambulatoria = ?, updated_at = NOW() WHERE id_empresa = ? AND id = ? AND activo",
        (especialidad, empresa, id))?;
    Ok(())
}

fn selector_especialidad(html: &mut String, opciones: &Opciones, actual: Option<&str>) {
    html.push_str(r#"<label>Especialidad<select name="especialidad"><option value="">Sin asignar</option>"#);
    for (_, nombre, _) in opciones.catalogos.iter().filter(|(campo, _, _)| campo == "especialidad") {
        let seleccion = if actual == Some(nombre.as_str()) { " selected" } else { "" };
        write!(html, r#"<option value="{}"{seleccion}>{}</option>"#, escapar(nombre), escapar(nombre)).unwrap();
    }
    html.push_str("</select></label>");
}

fn nombre(form: &HashMap<String, String>, maximo: usize) -> Result<&str, Error> {
    form.get("nombre")
        .map(|valor| valor.trim())
        .filter(|nombre| {
            !nombre.is_empty()
                && nombre.chars().count() <= maximo
                && !nombre.chars().any(char::is_control)
        })
        .ok_or(Error::Campo(
            "Ingresa un nombre dentro del límite indicado.",
        ))
}

pub(super) fn insertar_nuevo(
    db: &mut Conexion,
    sql: &str,
    conflicto: &str,
    parametros: impl Into<mysql::Params>,
) -> mysql::Result<Option<u64>> {
    if db.sql("", "postgres") == "postgres" {
        return db.exec_first(
            format!("{sql} ON CONFLICT {conflicto} DO NOTHING RETURNING id"),
            parametros,
        );
    }
    match crate::modulos::empresas::insertar_id(db, sql, parametros) {
        Ok(id) => Ok(Some(id)),
        Err(mysql::Error::MySqlError(error)) if error.code == 1062 => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn pagina(
    cuenta: &Cuenta,
    campo: &str,
    opciones: &Opciones,
    pagina: u32,
    quirofano: bool,
    mensaje: Option<&str>,
    enviado: Option<&str>,
) -> Html<String> {
    let mut html = vista::cabecera_agenda(
        &cuenta.nombre,
        cuenta.permiso("hospitalizacion.index", "leer"),
    );
    html.push_str(
        r#"<section class="amb-panel"><div class="amb-panel-head"><h1>Catálogos de Ambulatorio</h1>
        <a class="amb-inline-action" href="/ambulatorio#nuevo-turno">Volver a Nuevo turno</a></div>
        <nav class="amb-panel-head" aria-label="Catálogos de Ambulatorio">"#,
    );
    let profesional = campo == "profesional";
    for &(clave, titulo) in CAMPOS.iter().chain(
        cuenta
            .usuario
            .administrador
            .then_some(&("profesional", "Profesionales")),
    ) {
        let activa = if clave == campo {
            r#" aria-current="page""#
        } else {
            ""
        };
        write!(html, r#"<a class="amb-btn amb-small" href="/configuraciones/catalogos-ambulatorio?campo={clave}"{activa}>{titulo}</a>"#).unwrap();
    }
    html.push_str("</nav>");
    if (profesional && cuenta.usuario.administrador) || (!profesional && opciones.crear_catalogos) {
        let titulo = if profesional {
            "Crear profesional"
        } else {
            "Crear opción"
        };
        let maximo = if profesional {
            255
        } else if campo == "consultorio" {
            80
        } else {
            100
        };
        write!(
            html,
            r#"<section id="nuevo-catalogo"><div class="amb-panel-head"><h2>{titulo}</h2></div>
            <form method="post" action="/configuraciones/catalogos-ambulatorio" class="amb-form">
            <input type="hidden" name="campo" value="{campo}">
            <label>Nombre<input name="nombre" maxlength="{maximo}" value="{}" required></label>"#,
            escapar(enviado.unwrap_or_default())
        )
        .unwrap();
        if profesional {
            html.push_str(r#"<label>Correo electrónico<input type="email" name="correo" maxlength="255" required></label>
                <label>Contraseña temporal<input type="password" name="password" minlength="12" maxlength="72" autocomplete="new-password" required></label>
                <label>Confirmar contraseña temporal<input type="password" name="password_confirmation" minlength="12" maxlength="72" autocomplete="new-password" required></label>
                <p class="amb-muted">La cuenta tendrá permisos clínicos de Ambulatorio y deberá cambiar la contraseña en el primer acceso.</p>"#);
            selector_especialidad(&mut html, opciones, None);
        } else if campo == "consultorio" {
            let seleccion = if quirofano { " selected" } else { "" };
            write!(html, r#"<label>Tipo de espacio<select name="es_quirofano">
                <option value="0">Consultorio</option><option value="1"{seleccion}>Quirófano</option></select></label>"#).unwrap();
        }
        if let Some(mensaje) = mensaje {
            write!(
                html,
                r#"<p class="amb-inline-status" role="status">{}</p>"#,
                escapar(mensaje)
            )
            .unwrap();
        }
        write!(html, r#"<div><button class="amb-btn amb-primary" type="submit">{titulo}</button></div></form></section>"#).unwrap();
    }
    if profesional && cuenta.usuario.administrador && !opciones.profesionales.is_empty() {
        html.push_str(r#"<details class="amb-record"><summary>Asignar especialidad a un profesional</summary>
            <form method="post" action="/configuraciones/catalogos-ambulatorio" class="amb-form">
            <input type="hidden" name="campo" value="profesional_especialidad">
            <label>Profesional<select name="id_profesional" required><option value="">Selecciona un profesional</option>"#);
        for (id, nombre) in &opciones.profesionales {
            let asignada = opciones.especialidades_profesionales.get(id).map_or("", String::as_str);
            write!(html, r#"<option value="{id}">{}</option>"#, escapar(&[nombre.as_str(), asignada].into_iter()
                .filter(|valor| !valor.is_empty()).collect::<Vec<_>>().join(" · "))).unwrap();
        }
        html.push_str("</select></label>");
        selector_especialidad(&mut html, opciones, None);
        html.push_str(r#"<button class="amb-btn amb-primary" type="submit">Guardar especialidad</button></form></details>"#);
    }
    let filas: Vec<_> = if profesional {
        opciones
            .profesionales
            .iter()
            .map(|(_, nombre)| (nombre.as_str(), ""))
            .collect()
    } else {
        opciones
            .catalogos
            .iter()
            .filter(|(tipo, _, _)| tipo == campo)
            .map(|(_, nombre, quirofano)| {
                let tipo = if campo != "consultorio" {
                    ""
                } else if *quirofano {
                    "Quirófano"
                } else {
                    "Consultorio"
                };
                (nombre.as_str(), tipo)
            })
            .collect()
    };
    let salto = (pagina as usize - 1) * 25;
    html.push_str(r#"<div class="amb-record-list">"#);
    if filas.len() <= salto {
        html.push_str(r#"<p class="amb-muted">Todavía no hay registros en esta página.</p>"#);
    }
    for (nombre, clase) in filas.iter().skip(salto).take(25) {
        write!(html, r#"<article class="amb-record amb-visita-historial"><strong>{}</strong>"#, escapar(nombre)).unwrap();
        if !clase.is_empty() {
            let espacio = if *clase == "Quirófano" { "quirofano" } else { "consultorio" };
            write!(html, r#"<small class="hosp-area-badge" data-hosp-espacio="{espacio}">{clase}</small>"#).unwrap();
        }
        html.push_str("</article>");
    }
    html.push_str("</div>");
    vista::paginacion(
        &mut html,
        &format!("/configuraciones/catalogos-ambulatorio?campo={campo}&amp;"),
        pagina,
        filas.len() > salto + 25,
    );
    html.push_str("</section></main></div>");
    vista::documento("Catálogos de Ambulatorio", html)
}
