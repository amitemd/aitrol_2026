use serde_json::{Map, Value, json};

use crate::{
    modulos::clinica::{ErrorCatalogo, guardar_especialidad_formulario},
    persistencia::{Conexion, Consulta},
};

use super::super::administracion::{Error, Sesion};

pub(super) const CATALOGOS: &[(&str, &str)] = &[
    ("especialidad", "Especialidades de Ambulatorio"),
    ("consultorio", "Consultorios y quirófanos"),
    ("seguro", "Seguros y convenios"),
];

pub(super) const OPERACIONES: &[(&str, &str)] = &[
    ("", "Guardar respuesta"),
    ("crear_especialidad", "Especialidades · Agregar"),
    ("editar_especialidad", "Especialidades · Modificar"),
];

pub(super) const VINCULOS: &[(&str, &str)] = &[
    ("especialidades.nombre", "Especialidades · Nombre"),
    ("especialidades.registro", "Especialidades · Registro a modificar"),
];

fn error_destino(mensaje: &str) -> Error {
    Error::CampoDetallado("vinculo".into(), mensaje.into())
}

pub(super) fn validar_operacion(operacion: &str, campos: &[Value]) -> Result<(), Error> {
    if !OPERACIONES.iter().any(|(id, _)| *id == operacion) {
        return Err(error_destino("Selecciona un destino disponible para el formulario."));
    }
    if operacion.is_empty() { return Ok(()); }
    let nombres = campos.iter().filter(|campo| campo["vinculo"] == "especialidades.nombre").count();
    let registros = campos.iter().filter(|campo| campo["vinculo"] == "especialidades.registro").count();
    if nombres != 1 || registros != usize::from(operacion == "editar_especialidad") {
        return Err(error_destino("Vincula un único campo Nombre y, al modificar, un selector Registro a modificar."));
    }
    Ok(())
}

pub(super) fn autorizar(campos: &[Value], sesion: &Sesion) -> Result<(), Error> {
    let permiso = match operacion(campos) {
        "crear_especialidad" => "escribir",
        "editar_especialidad" => "actualizar",
        _ => return Ok(()),
    };
    let opcion = "configuracion.catalogos-ambulatorio.index";
    if !sesion.cuenta.permiso(opcion, "leer") || !sesion.cuenta.permiso(opcion, permiso) {
        return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
    }
    Ok(())
}

pub(super) fn operacion(campos: &[Value]) -> &str {
    campos.first().and_then(|campo| campo["lienzo"]["operacion"].as_str()).unwrap_or("")
}

pub(super) fn validar_destino(campos: &[Value], respuestas: &Value) -> Result<(), Error> {
    if operacion(campos).is_empty() { return Ok(()); }
    let nombre = valor_vinculado(campos, respuestas, "especialidades.nombre").unwrap_or("");
    if nombre.is_empty() || nombre.chars().count() > 100 {
        return Err(error_destino("Escribe un nombre de especialidad de hasta 100 caracteres."));
    }
    Ok(())
}

pub(super) fn escribir_destino(
    db: &mut Conexion, sesion: &Sesion, campos: &[Value], respuestas: &Value,
) -> Result<(), Error> {
    if operacion(campos).is_empty() { return Ok(()); }
    autorizar(campos, sesion)?;
    validar_destino(campos, respuestas)?;
    let registro = if operacion(campos) == "editar_especialidad" {
        Some(valor_vinculado(campos, respuestas, "especialidades.registro")
            .and_then(|valor| valor.parse::<u64>().ok()).filter(|id| *id > 0)
            .ok_or_else(|| error_destino("Selecciona la especialidad que se va a modificar."))?)
    } else { None };
    let nombre = valor_vinculado(campos, respuestas, "especialidades.nombre").ok_or(Error::Base)?;
    guardar_especialidad_formulario(db, sesion.empresa, registro, nombre).map_err(|error| match error {
        ErrorCatalogo::Campo(mensaje) => error_destino(mensaje),
        ErrorCatalogo::Base => Error::Base,
    })
}

fn valor_vinculado<'a>(campos: &[Value], respuestas: &'a Value, clave: &str) -> Option<&'a str> {
    let indice = campos.iter().position(|campo| campo["vinculo"] == clave)?;
    respuestas[indice].as_str()
}

pub(super) fn clave_valida(clave: &str) -> bool {
    clave.len() <= 48
        && clave.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
        && clave.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

pub(super) fn longitud_mascara(campo: &Value) -> Option<usize> {
    match campo["mascara_captura"].as_str() {
        Some("identificacion") => Some(10),
        Some("ruc") => Some(13),
        _ => None,
    }
}

pub(super) fn cargar_catalogos(
    db: &mut Conexion,
    empresa: u64,
    campos: &mut [Value],
) -> Result<(), Error> {
    if !campos.iter().any(|campo| campo["origen"].is_string()) {
        return Ok(());
    }
    let filas: Vec<(u64, String, String)> = db.exec(
        "SELECT id, campo, nombre FROM amb_catalogos_agenda
         WHERE id_empresa = ? AND campo IN ('especialidad','consultorio','seguro')
         ORDER BY nombre, id",
        (empresa,),
    )?;
    for campo in campos {
        let Some(origen) = campo["origen"].as_str() else { continue };
        let opciones: Vec<Value> = filas.iter().filter(|(_, tipo, _)| tipo == origen)
            .map(|(id, _, _)| json!(id.to_string())).collect();
        let etiquetas: Map<String, Value> = filas.iter().filter(|(_, tipo, _)| tipo == origen)
            .map(|(id, _, nombre)| (id.to_string(), json!(nombre))).collect();
        campo["opciones"] = json!(opciones);
        campo["etiquetas_catalogo"] = Value::Object(etiquetas);
    }
    Ok(())
}

pub(super) fn vincular(campos: &[Value], respuestas: Value) -> Value {
    let mut datos = Map::new();
    let mut etiquetas = Map::new();
    for (indice, campo) in campos.iter().enumerate() {
        if let Some(clave) = campo["clave_dato"].as_str() {
            datos.insert(clave.to_owned(), respuestas[indice].clone());
        }
        if let Some(etiqueta) = respuestas[indice].as_str()
            .and_then(|valor| campo["etiquetas_catalogo"].get(valor))
        {
            etiquetas.insert(indice.to_string(), etiqueta.clone());
        }
    }
    if datos.is_empty() && etiquetas.is_empty() {
        respuestas
    } else {
        json!({"valores": respuestas, "datos": datos, "etiquetas": etiquetas})
    }
}

pub(super) fn respuesta_visible(contenido: &Value, indice: usize, campo: &Value) -> String {
    let clave = indice.to_string();
    let valores = contenido.get("valores").unwrap_or(contenido);
    let Some(valor) = valores.get(indice).or_else(|| valores.get(&clave)).and_then(Value::as_str)
        .filter(|valor| !valor.is_empty()) else {
        return "Sin respuesta".into();
    };
    match campo["mascara_historial"].as_str() {
        Some("oculto") => return "••••".into(),
        Some("ultimos4") => {
            let caracteres = valor.chars().count();
            return if caracteres > 4 {
                format!("••••{}", valor.chars().skip(caracteres - 4).collect::<String>())
            } else {
                "••••".into()
            };
        }
        _ => {}
    }
    match (campo["control"].as_str(), valor) {
        (Some("check"), "1") => "Sí".into(),
        (Some("check"), "0") => "No".into(),
        _ => contenido["etiquetas"][clave].as_str().unwrap_or(valor).to_owned(),
    }
}
