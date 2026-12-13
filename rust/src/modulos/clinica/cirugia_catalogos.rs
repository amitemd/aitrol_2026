use std::{collections::HashMap, fmt::Write};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde_json::{Map, Value, json};

use crate::{
    modulos::{
        configuracion::administracion::{self, Error},
        panel::infraestructura::Cuenta,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::super::{
    catalogos,
    hospital::{exigir, id_valido},
    valoracion,
};
use super::{HOSPITAL, permiso};

const QUIROFANOS: &str =
    "SELECT 'hospital' AS origen, id, nombre FROM hosp_quirofanos WHERE id_empresa=?
    UNION ALL SELECT 'ambulatorio' AS origen, id, nombre FROM amb_catalogos_agenda
    WHERE id_empresa=? AND campo='consultorio' AND es_quirofano";

pub(super) async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, HOSPITAL, false, move |db, sesion| {
        let cirugia = permiso("cirugia");
        exigir(&sesion, &cirugia, "leer")?;
        if !sesion.cuenta.permiso(&cirugia, "escribir") {
            exigir(&sesion, &cirugia, "actualizar")?;
        }
        let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
            return Ok(selectores::respuesta(Vec::<(String, String)>::new()));
        };
        let filas = match catalogo.as_str() {
            "quirofanos" => db
                .exec::<(String, u64, String), _>(
                    format!(
                "SELECT origen,id,nombre FROM ({QUIROFANOS}) q WHERE LOWER(nombre) LIKE ? ESCAPE '!'
                 ORDER BY nombre,origen,id LIMIT 21 OFFSET ?"),
                    (sesion.empresa, sesion.empresa, patron, salto),
                )?
                .into_iter()
                .map(|(origen, id, nombre)| (format!("{origen}:{id}"), nombre))
                .collect(),
            "equipo" => catalogos::profesionales(db, sesion.empresa, &patron)?
                .into_iter()
                .skip(salto as usize)
                .take(21)
                .map(|(id, nombre)| (id.to_string(), nombre))
                .collect(),
            _ => return Err(Error::Estado(StatusCode::NOT_FOUND)),
        };
        Ok(selectores::respuesta_catalogo(filas, inicial))
    })
    .await
}

pub(super) fn selector_procedimiento(html: &mut String, etiqueta: &str) {
    write!(html,r#"<label>{}<select name="hosp_titulo" required><option value="">Buscar procedimiento</option>"#,e(etiqueta)).unwrap();
    for (grupo, elementos) in valoracion::procedimientos_quirurgicos() {
        write!(html, r#"<optgroup label="{}">"#, e(grupo)).unwrap();
        for nombre in nombres(elementos) {
            write!(
                html,
                r#"<option value="{}">{}</option>"#,
                e(nombre),
                e(nombre)
            )
            .unwrap();
        }
        html.push_str("</optgroup>");
    }
    html.push_str("</select></label>");
}

fn nombres(elementos: &Value) -> impl Iterator<Item = &str> {
    elementos
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|opcion| opcion["nombre"].as_str())
}

pub(super) fn procedimiento_valido(valor: &str) -> bool {
    valoracion::procedimientos_quirurgicos()
        .values()
        .flat_map(nombres)
        .any(|nombre| nombre.to_uppercase() == valor)
}

pub(super) fn selector_recurso(html: &mut String, campo: &str, titulo: &str) {
    let (nombre, atributos, opciones, minimo, catalogo) = if campo == "quirofano" {
        ("quirofano_id", "", "<option></option>", 0, "quirofanos")
    } else {
        ("equipo_ids[]", " multiple", "", 2, "equipo")
    };
    write!(html,r#"<label>{}<select name="{nombre}"{atributos} data-select2-url="/hospital/servicios/cirugia/catalogos/{catalogo}"
        data-select2-min="{minimo}" data-select2-placeholder="Buscar por nombre">{opciones}</select></label>"#,e(titulo)).unwrap();
}

pub(super) struct Seleccion<'a> {
    sala: Option<&'a str>,
    equipo: Vec<u64>,
}

impl<'a> Seleccion<'a> {
    pub(super) fn leer(datos: &'a Value) -> Result<Self, Error> {
        let sala = administracion::opcional(&datos["quirofano_id"], "quirofano_id", 32)?;
        let error = || {
            Error::Campo(
                "equipo_ids",
                "Selecciona profesionales registrados de la empresa.",
            )
        };
        let mut equipo = Vec::new();
        if !datos["equipo_ids"].is_null() {
            for valor in datos["equipo_ids"].as_array().ok_or_else(error)? {
                equipo.push(id_valido(valor, "equipo_ids")?.ok_or_else(error)?);
            }
            equipo.sort_unstable();
            equipo.dedup();
        }
        Ok(Self { sala, equipo })
    }

    pub(super) fn referencias(&self) -> Value {
        json!({"quirofano":self.sala,"equipo":self.equipo})
    }

    pub(super) fn guardar_nombres(
        &self,
        db: &mut Conexion,
        empresa: u64,
        campos: &mut Map<String, Value>,
    ) -> Result<(), Error> {
        if let Some(sala) = self.sala {
            let error = || {
                Error::Campo(
                    "quirofano_id",
                    "Selecciona un quirófano registrado de la empresa.",
                )
            };
            let (origen, id) = sala.split_once(':').ok_or_else(error)?;
            let id = id
                .parse::<i64>()
                .ok()
                .filter(|id| *id > 0)
                .ok_or_else(error)?;
            let nombre: String = db
                .exec_first(
                    format!("SELECT nombre FROM ({QUIROFANOS}) q WHERE origen=? AND id=?"),
                    (empresa, empresa, origen, id),
                )?
                .ok_or_else(error)?;
            campos.insert("quirofano".into(), json!(nombre));
        }
        if !self.equipo.is_empty() {
            let mut nombres = Vec::new();
            for &id in &self.equipo {
                let cuenta = Cuenta::para_agenda(db, id)?
                    .filter(|cuenta| catalogos::profesional(cuenta, empresa))
                    .ok_or(Error::Campo(
                        "equipo_ids",
                        "Selecciona profesionales activos de la empresa.",
                    ))?;
                nombres.push(cuenta.nombre);
            }
            campos.insert("equipo".into(), json!(nombres.join(" · ")));
        }
        Ok(())
    }
}
