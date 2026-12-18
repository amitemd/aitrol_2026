//! Plantillas accesibles desde el diseñador, sin crear documentos al consultar.
use super::{DISENO, Error, Sesion, datos, e, json, listado::Filtros};
use crate::modulos::{clinica::modelos_diseno, panel::ruta_nativa};
use axum::http::StatusCode;
use serde_json::Value;
use std::{fmt::Write, sync::LazyLock};

static PLANTILLAS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plantillas.json")).expect("plantillas administrativas")
});

fn permiso(p: &Value) -> &str {
    p["permiso"]
        .as_str()
        .unwrap_or_else(|| p["id"].as_str().unwrap())
}

fn operacion(op: &datos::Operacion) -> Value {
    let campos: Vec<_> = op
        .requeridos
        .iter()
        .chain(op.opcionales)
        .map(|alias| {
            let v = datos::VINCULOS.iter().find(|v| v.alias == *alias).unwrap();
            json!({"tipo":v.control, "etiqueta":v.etiqueta, "vinculo":alias,
            "ancho":if v.control=="parrafo" {12} else {6},
            "requerido":op.requeridos.contains(alias)})
        })
        .collect();
    json!({"ancho":1080,"alto":340,"operacion":op.id,"elementos":campos})
}

fn independiente(p: &Value) -> Value {
    let campos: Vec<_> = p["campos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|nombre| {
            let tipo = match nombre.as_str().unwrap() {
                "Importe" | "Cantidad" | "Cuotas" | "Debe" | "Haber" => "numero",
                "Entrada" | "Salida" => "hora",
                "Correo" => "correo",
                "Teléfono" => "telefono",
                "Observación" | "Detalle" | "Descripción" | "Motivo" => "parrafo",
                s if s.starts_with("Fecha") => "fecha",
                _ => "texto",
            };
            json!({"tipo":tipo, "etiqueta":nombre, "ancho":if tipo=="parrafo" {12} else {6}})
        })
        .collect();
    json!({"ancho":1080,"alto":340,"elementos":campos})
}

pub(super) fn iniciar(s: &Sesion, id: &str) -> Result<(String, Value), Error> {
    if let Some(op) = datos::destino(id) {
        if !op.permitida(s) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        return Ok((op.etiqueta.into(), operacion(op)));
    }
    if let Some(p) = PLANTILLAS.iter().find(|p| p["id"] == id) {
        if !s.cuenta.permiso(permiso(p), "leer") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        return Ok((p["titulo"].as_str().unwrap().to_owned(), independiente(p)));
    }
    if let Some(p) = iniciales().into_iter().find(|p| p["icono"] == id) {
        return Ok((
            p["titulo"].as_str().unwrap().to_owned(),
            json!({"ancho":1080,"alto":340,"elementos":p["elementos"]}),
        ));
    }
    Err(Error::Estado(StatusCode::NOT_FOUND))
}

fn iniciales() -> Vec<Value> {
    super::plantillas_iniciales().as_array().unwrap().clone()
}

pub(super) fn listado(html: &mut String, s: &Sesion, filtros: &Filtros) {
    let mut filas = String::new();
    let mut total = 0;
    let escribe = s.cuenta.permiso(super::EDITOR, "escribir");
    let mut agregar =
        |nombre: &str, grupo: &str, id: Option<&str>, enlace: Option<&str>, boton: &str| {
            if !filtros.coincide(&format!("{grupo} {nombre}")) {
                return;
            }
            total += 1;
            write!(
                filas,
                r#"<tr><th scope="row">{}</th><td>{}</td><td><div class="d-flex flex-wrap gap-2">"#,
                e(nombre),
                e(grupo)
            )
            .unwrap();
            if let Some(ruta) = enlace {
                let (etiqueta, extra) = if id.is_none() {
                    ("Ver PDF", r#" target="_blank" rel="noopener""#)
                } else {
                    ("Abrir módulo", "")
                };
                write!(
                filas,
                r#"<a class="btn btn-sm btn-outline-secondary" href="{}"{extra}>{etiqueta}</a>"#,
                e(ruta)
            )
            .unwrap();
            }
            if escribe && let Some(id) = id {
                let url = filtros.url(&format!("{DISENO}/crear"), Some(&format!("plantilla={id}")));
                write!(
                    filas,
                    r#"<a class="btn btn-sm btn-outline-primary" href="{}">{boton}</a>"#,
                    e(&url)
                )
                .unwrap();
            }
            filas.push_str("</div></td></tr>");
        };
    if filtros.admite("sistema") {
        for op in datos::OPERACIONES.iter().filter(|op| op.permitida(s)) {
            let area = if op.id.ends_with("_producto") {
                "Inventarios"
            } else {
                "Ambulatorio"
            };
            agregar(
                op.etiqueta,
                &format!("{area} · Vinculada"),
                Some(op.id),
                None,
                "Usar plantilla",
            );
        }
        for p in PLANTILLAS
            .iter()
            .filter(|p| s.cuenta.permiso(permiso(p), "leer"))
        {
            let id = p["id"].as_str().unwrap();
            let destino = if id.ends_with(".create") && !s.cuenta.permiso(permiso(p), "escribir") {
                None
            } else {
                ruta_nativa(id)
            };
            agregar(
                p["titulo"].as_str().unwrap(),
                "Plantilla independiente",
                Some(id),
                destino,
                "Crear copia",
            );
        }
        for p in iniciales() {
            agregar(
                p["titulo"].as_str().unwrap(),
                "Plantilla independiente",
                p["icono"].as_str(),
                None,
                "Crear copia",
            );
        }
    }
    if filtros.admite("clinico") && s.cuenta.permiso("hospitalizacion.ficha", "leer") {
        for (codigo, titulo, grupo) in modelos_diseno() {
            let historial = if codigo == "078" {
                " · Histórico 2019"
            } else {
                ""
            };
            agregar(
                &format!("{codigo} · {titulo}{historial}"),
                &format!("Hospitalización · {grupo}"),
                None,
                Some(&format!(
                    "/hospital/servicios/formularios/msp/modelos/{codigo}"
                )),
                "",
            );
        }
    }
    if total > 0 {
        write!(html,r#"<section class="card clientes-directorio mt-3"><div class="card-header">
            <h2 class="h5 mb-1">Formularios del sistema <span class="badge text-bg-secondary">{total}</span></h2>
            <p class="small text-body-secondary mb-0">Las copias guardan respuestas por separado. Las plantillas vinculadas operan sobre su catálogo. Los PDF clínicos se consultan sin datos de pacientes.</p>
            </div><div class="table-responsive" style="max-height:55vh"><table class="table align-middle table-hover mb-0"><thead class="sticky-top table-light"><tr>
            <th scope="col">Formulario</th><th scope="col">Área o tipo</th><th scope="col">Acciones</th></tr></thead><tbody>{filas}</tbody></table></div></section>"#).unwrap();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn plantillas_de_sistema_abren_destinos_reales_y_se_pueden_guardar() {
        let mut ids = std::collections::HashSet::new();
        for p in PLANTILLAS.iter() {
            let id = p["id"].as_str().unwrap();
            assert!(ids.insert(id) && ruta_nativa(id).is_some(), "{id}");
            super::super::lienzo::guardar(&json!({"lienzo":independiente(p)})).unwrap();
        }
        for op in datos::OPERACIONES {
            let campos = super::super::lienzo::guardar(&json!({"lienzo":operacion(op)})).unwrap();
            datos::validar_vinculos_completos(campos.as_array().unwrap()).unwrap();
            assert_eq!(datos::operacion(campos.as_array().unwrap()), op.id);
        }
        let alternos: Value = serde_json::from_str(include_str!("modelos-clinicos.json")).unwrap();
        assert_eq!(modelos_diseno().count(), 73);
        assert_eq!(
            alternos.as_object().unwrap().len(),
            modelos_diseno().count()
        );
        for (codigo, titulo, _) in modelos_diseno() {
            assert_eq!(alternos[codigo], titulo, "{codigo}");
        }
    }
}
