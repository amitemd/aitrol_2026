use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::{
    nativo::{Estado, host_valido, id_sesion, idioma},
    persistencia::Conexion,
    vista_acceso::{IDIOMAS, texto},
};

use super::{
    clinica::dominio::{DIAS_SEMANA, ESTADOS, TIPOS},
    panel,
};

pub const LIMITE: usize = 20;
pub const IDENTIFICACION_CLIENTE: &[(&str, &str)] = &[
    ("cedula", "Cédula"),
    ("ruc", "RUC"),
    ("pasaporte", "Pasaporte"),
];

pub fn rutas() -> Router<Estado> {
    Router::new().route("/selectores/{catalogo}", get(catalogo))
}

async fn catalogo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let idioma = idioma(&estado, &headers);
    let opciones: Vec<_> = match catalogo.as_str() {
        "idiomas" => IDIOMAS.as_slice(),
        "graficos" => panel::GRAFICOS.as_slice(),
        "identificacion-cliente" => IDENTIFICACION_CLIENTE,
        "identificacion-clinica" => &[("1", "Cédula"), ("3", "Pasaporte")],
        "tipos-turno" => TIPOS,
        "estados-turno" => ESTADOS,
        "tipos-producto" => &[
            ("producto", "Producto inventariable"),
            ("no_inventariable", "Producto no inventariable"),
            ("servicio", "Servicio sin inventario"),
        ],
        "tipos-tesoreria" => &[("caja", "Caja"), ("banco", "Banco")],
        "dias-semana" => {
            return filtrar(
                DIAS_SEMANA
                    .iter()
                    .map(|&dia| (dia.to_owned(), dia.to_owned())),
                &parametros,
            );
        }
        "periodos" => {
            if id_sesion(&estado, &headers).is_none() {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let anio = tokio::task::spawn_blocking(move || {
                let mut db = Conexion::abrir(estado.base)?;
                panel::infraestructura::fecha(&mut db).map(|(_, anio)| anio)
            })
            .await;
            let Ok(Ok(anio)) = anio else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            return filtrar(
                (anio - 10..=anio)
                    .rev()
                    .map(|anio| (anio.to_string(), anio.to_string())),
                &parametros,
            );
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    .iter()
    .map(|&(id, etiqueta)| {
        let etiqueta = if catalogo == "graficos" {
            texto(idioma, etiqueta)
        } else {
            etiqueta.to_owned()
        };
        (id.to_owned(), etiqueta)
    })
    .collect();
    filtrar(opciones.into_iter(), &parametros)
}

fn filtrar(
    opciones: impl Iterator<Item = (String, String)>,
    parametros: &HashMap<String, String>,
) -> Response {
    let termino = parametros.get("q").map_or("", |valor| valor.trim());
    let pagina: usize = parametros
        .get("page")
        .map_or("1", String::as_str)
        .parse()
        .unwrap_or_default();
    if termino.chars().count() > 120 || !(1..=1000).contains(&pagina) {
        return respuesta(Vec::<(String, String)>::new());
    }
    let termino = sin_tildes(termino);
    respuesta(
        opciones
            .filter(|(id, nombre)| {
                sin_tildes(id).contains(&termino) || sin_tildes(nombre).contains(&termino)
            })
            .skip((pagina - 1) * LIMITE)
            .take(LIMITE + 1)
            .collect::<Vec<_>>(),
    )
}

fn sin_tildes(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|caracter| match caracter {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            _ => caracter,
        })
        .collect()
}

pub fn consulta(parametros: &HashMap<String, String>) -> Option<(String, u64, bool)> {
    let termino = parametros.get("q").map_or("", |valor| valor.trim());
    let pagina: u64 = parametros
        .get("page")
        .map_or("1", String::as_str)
        .parse()
        .ok()?;
    let inicial = termino.is_empty();
    if (inicial && pagina != 1) || termino.chars().count() > 120 || !(1..=1000).contains(&pagina) {
        return None;
    }
    Some((patron(termino), (pagina - 1) * LIMITE as u64, inicial))
}

pub(in crate::modulos) fn patron(termino: &str) -> String {
    let escapado = termino
        .to_lowercase()
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    format!("%{escapado}%")
}

pub fn respuesta_catalogo(filas: Vec<(impl ToString, String)>, inicial: bool) -> Response {
    respuesta_opciones(opciones(filas), inicial)
}

pub fn respuesta(filas: Vec<(impl ToString, String)>) -> Response {
    respuesta_opciones(opciones(filas), false)
}

fn opciones(filas: Vec<(impl ToString, String)>) -> Vec<Value> {
    filas.into_iter()
        .map(|(id, texto)| json!({"id": id.to_string(), "text": texto}))
        .collect()
}

pub fn respuesta_opciones(mut opciones: Vec<Value>, inicial: bool) -> Response {
    if inicial && opciones.len() >= LIMITE {
        return (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(json!({"results": [], "pagination": {"more": false}, "searchRequired": true})),
        )
            .into_response();
    }
    let mas = opciones.len() > LIMITE;
    opciones.truncate(LIMITE);
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"results": opciones, "pagination": {"more": mas}})),
    )
        .into_response()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[tokio::test]
    async fn abrir_el_catalogo_muestra_19_opciones_y_pide_buscar_desde_20() {
        for (cantidad, inicial, visibles, buscar, mas) in [
            (19, true, 19, false, false),
            (20, true, 0, true, false),
            (21, false, 20, false, true),
        ] {
            let opciones = (1..=cantidad)
                .map(|id| (id, format!("Categoría {id}")))
                .collect();
            let cuerpo =
                axum::body::to_bytes(respuesta_catalogo(opciones, inicial).into_body(), 8192)
                    .await
                    .unwrap();
            let datos: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
            assert_eq!(datos["results"].as_array().unwrap().len(), visibles);
            assert_eq!(datos["searchRequired"].as_bool().unwrap_or(false), buscar);
            assert_eq!(datos["pagination"]["more"], mas);
        }
        assert_eq!(consulta(&HashMap::new()), Some(("%%".into(), 0, true)));
        assert_eq!(
            consulta(&[("q".into(), "%_".into()), ("page".into(), "2".into())].into()),
            Some(("%!%!_%".into(), 20, false))
        );
    }
}
