use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::{
    modulos::clinica::{ErrorCatalogo, asignar_especialidad, guardar_catalogo_formulario, profesionales},
    persistencia::{Conexion, Consulta},
};

use super::super::administracion::{Error, Sesion};

pub(super) const CATALOGOS: &[(&str, &str)] = &[
    ("especialidad", "Especialidades de Ambulatorio"),
    ("consultorio", "Consultorios y quirófanos"),
    ("seguro", "Seguros y convenios"),
];

pub(super) const NOMBRE: &str = "especialidades.nombre";
pub(super) const REGISTRO: &str = "especialidades.registro";
const QUIROFANO: &str = "espacios.quirofano";
const PROFESIONAL: &str = "profesionales.registro";
const ESPECIALIDAD: &str = "profesionales.especialidad";
const CATALOGO: &str = "amb_catalogos_agenda";
const PROFESIONALES: &str = "users";

pub(super) struct Vinculo {
    pub alias: &'static str,
    pub columna: &'static str,
    pub etiqueta: &'static str,
    pub control: &'static str,
}

pub(super) const VINCULOS: &[Vinculo] = &[
    Vinculo { alias: NOMBRE, columna: "nombre", etiqueta: "Nombre", control: "texto" },
    Vinculo { alias: REGISTRO, columna: "id", etiqueta: "Registro a modificar", control: "opciones" },
    Vinculo { alias: QUIROFANO, columna: "es_quirofano", etiqueta: "Es quirófano", control: "check" },
    Vinculo { alias: PROFESIONAL, columna: "id", etiqueta: "Profesional a modificar", control: "opciones" },
    Vinculo { alias: ESPECIALIDAD, columna: "id_especialidad_ambulatoria", etiqueta: "Especialidad asignada", control: "opciones" },
];

pub(super) struct Operacion {
    pub id: &'static str,
    pub etiqueta: &'static str,
    pub tabla: &'static str,
    pub categoria: &'static str,
    pub requeridos: &'static [&'static str],
    pub opcionales: &'static [&'static str],
    pub modificar: bool,
}

impl Operacion {
    pub fn permite(&self, alias: &str) -> bool {
        self.requeridos.contains(&alias) || self.opcionales.contains(&alias)
    }

    pub fn permitida(&self, sesion: &Sesion) -> bool {
        let opcion = "configuracion.catalogos-ambulatorio.index";
        let permiso = if self.modificar { "actualizar" } else { "escribir" };
        sesion.cuenta.permiso(opcion, "leer") && sesion.cuenta.permiso(opcion, permiso)
            && (self.tabla != PROFESIONALES || (sesion.cuenta.usuario.administrador
                && sesion.cuenta.permiso(opcion, "escribir")))
    }
}

const fn catalogo(id: &'static str, etiqueta: &'static str, categoria: &'static str, modificar: bool, tipo_espacio: bool) -> Operacion {
    Operacion { id, etiqueta, tabla: CATALOGO, categoria, modificar,
        requeridos: if modificar { &[REGISTRO, NOMBRE] } else { &[NOMBRE] },
        opcionales: if tipo_espacio { &[QUIROFANO] } else { &[] },
    }
}

pub(super) const OPERACIONES: &[Operacion] = &[
    catalogo("crear_especialidad", "Agregar especialidad", "especialidad", false, false),
    catalogo("editar_especialidad", "Modificar especialidad", "especialidad", true, false),
    catalogo("crear_espacio", "Agregar consultorio o quirófano", "consultorio", false, true),
    catalogo("editar_espacio", "Modificar consultorio o quirófano", "consultorio", true, true),
    catalogo("crear_seguro", "Agregar seguro o convenio", "seguro", false, false),
    catalogo("editar_seguro", "Modificar seguro o convenio", "seguro", true, false),
    Operacion { id: "asignar_especialidad", etiqueta: "Asignar especialidad", tabla: PROFESIONALES,
        categoria: "", modificar: true, requeridos: &[PROFESIONAL, ESPECIALIDAD], opcionales: &[] },
];

pub(super) fn destino(id: &str) -> Option<&'static Operacion> {
    OPERACIONES.iter().find(|op| op.id == id)
}

pub(super) fn origen(id: &str, vinculo: &str) -> Option<&'static str> {
    match vinculo {
        REGISTRO => destino(id).map(|op| op.categoria).filter(|categoria| !categoria.is_empty()),
        PROFESIONAL => Some("profesional"),
        ESPECIALIDAD => Some("especialidad"),
        _ => None,
    }
}

fn error_destino(mensaje: &str) -> Error {
    Error::CampoDetallado("vinculo".into(), mensaje.into())
}

pub(super) fn validar_operacion(operacion: &str, campos: &[Value]) -> Result<(), Error> {
    let mut usados = HashSet::new();
    let destino = destino(operacion);
    for alias in campos.iter().filter_map(|campo| campo["vinculo"].as_str()) {
        if !destino.is_some_and(|op| op.permite(alias)) || !usados.insert(alias) {
            return Err(error_destino("Vincula cada columna una sola vez y usa los campos de la operación seleccionada."));
        }
    }
    if operacion.is_empty() {
        return Ok(());
    }
    let destino = destino.ok_or_else(|| error_destino("Selecciona un destino disponible para el formulario."))?;
    let faltantes: Vec<_> = destino.requeridos.iter().filter(|alias| !usados.contains(*alias))
        .filter_map(|alias| VINCULOS.iter().find(|vinculo| vinculo.alias == *alias).map(|vinculo| vinculo.etiqueta))
        .collect();
    if !faltantes.is_empty() {
        return Err(error_destino(&format!("Falta vincular {} para guardar en este destino.", faltantes.join(", "))));
    }
    Ok(())
}

pub(super) fn autorizar(campos: &[Value], sesion: &Sesion) -> Result<(), Error> {
    let id = operacion(campos);
    if !id.is_empty() && !destino(id).is_some_and(|destino| destino.permitida(sesion)) {
        return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
    }
    Ok(())
}

pub(super) fn operacion(campos: &[Value]) -> &str {
    campos.first().and_then(|campo| campo["lienzo"]["operacion"].as_str()).unwrap_or("")
}

pub(super) fn validar_destino(campos: &[Value], respuestas: &Value) -> Result<(), Error> {
    let Some(destino) = destino(operacion(campos)) else { return Ok(()) };
    if destino.tabla == CATALOGO {
        let nombre = valor_vinculado(campos, respuestas, NOMBRE).unwrap_or("");
        let maximo = if destino.categoria == "consultorio" { 80 } else { 100 };
        if nombre.is_empty() || nombre.chars().count() > maximo || nombre.chars().any(char::is_control) {
            return Err(error_destino(&format!("Escribe un nombre válido de hasta {maximo} caracteres.")));
        }
    }
    Ok(())
}

pub(super) fn escribir_destino(
    db: &mut Conexion, sesion: &Sesion, campos: &[Value], respuestas: &Value,
) -> Result<(), Error> {
    let Some(destino) = destino(operacion(campos)) else { return Ok(()) };
    autorizar(campos, sesion)?;
    validar_destino(campos, respuestas)?;
    let id = |alias| valor_vinculado(campos, respuestas, alias)
        .and_then(|valor| valor.parse::<u64>().ok()).filter(|id| *id > 0)
        .ok_or_else(|| error_destino("Selecciona un registro de la empresa activa."));
    let resultado = if destino.tabla == PROFESIONALES {
        asignar_especialidad(db, sesion.empresa, id(PROFESIONAL)?, Some(id(ESPECIALIDAD)?))
    } else {
        let registro = if destino.modificar { Some(id(REGISTRO)?) } else { None };
        let nombre = valor_vinculado(campos, respuestas, NOMBRE).ok_or(Error::Base)?;
        let quirofano = valor_vinculado(campos, respuestas, QUIROFANO).map(|valor| valor == "1");
        guardar_catalogo_formulario(db, sesion.empresa, destino.categoria, registro, nombre, quirofano)
    };
    resultado.map_err(|error| match error {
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
    let profesionales = if campos.iter().any(|campo| campo["origen"] == "profesional") {
        profesionales(db, empresa, "%%")?
    } else { Vec::new() };
    for campo in campos {
        let Some(origen) = campo["origen"].as_str() else { continue };
        let opciones: Vec<_> = if origen == "profesional" {
            profesionales.iter().map(|(id, nombre)| (id.to_string(), nombre)).collect()
        } else {
            filas.iter().filter(|(_, tipo, _)| tipo == origen)
                .map(|(id, _, nombre)| (id.to_string(), nombre)).collect()
        };
        campo["opciones"] = json!(opciones.iter().map(|(id, _)| id).collect::<Vec<_>>());
        campo["etiquetas_catalogo"] = Value::Object(opciones.into_iter().map(|(id, nombre)| (id, json!(nombre))).collect());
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
