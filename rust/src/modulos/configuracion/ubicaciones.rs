use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use super::administracion::{self, Acceso, Error, entero, opcional};
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const RUTA_UBICACIONES: &str = "/configuraciones/ubicaciones";
pub(super) const OPCIONES_UBICACIONES: &str = "/configuraciones/ubicaciones/opciones";
use OPCIONES_UBICACIONES as OPCIONES;
const CLAVE: &str = "configuracion.ubicaciones.index";

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_UBICACIONES, get(indice).post(guardar))
        .route(OPCIONES_UBICACIONES, get(opciones))
}

#[derive(Clone, Copy)]
enum Nivel {
    Pais,
    Provincia,
    Ciudad,
}

impl Nivel {
    fn validar(valor: &str) -> Result<Self, Error> {
        match valor {
            "pais" => Ok(Self::Pais),
            "provincia" => Ok(Self::Provincia),
            "ciudad" => Ok(Self::Ciudad),
            _ => Err(Error::Campo("nivel", "Selecciona un tipo de ubicación.")),
        }
    }

    const fn tabla(self) -> &'static str {
        match self {
            Self::Pais => "paises",
            Self::Provincia => "provincias",
            Self::Ciudad => "ciudades",
        }
    }

    const fn padre(self) -> Option<(&'static str, Self)> {
        match self {
            Self::Pais => None,
            Self::Provincia => Some(("id_pais", Self::Pais)),
            Self::Ciudad => Some(("id_provincia", Self::Provincia)),
        }
    }
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, sesion| {
        let guardado = filtros
            .get("estado")
            .is_some_and(|estado| estado == "guardado");
        let mut html = vista(guardado, None, &Value::Null);
        if sesion.inertia_administracion {
            super::vista::montar_administracion(&mut html, "Ubicaciones", RUTA_UBICACIONES);
        }
        sesion.pagina(db, "Ubicaciones", CLAVE, &html)
    })
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Catalogo, false, move |db, _| {
        Ok(Json(consultar(db, &filtros)?).into_response())
    })
    .await
}

async fn guardar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Global,
        true,
        move |db, sesion| match insertar(db, &datos) {
            Ok(()) => Ok(sesion.resultado(
                "/configuraciones/ubicaciones?estado=guardado",
                "Ubicación registrada.",
                false,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let mut respuesta = sesion.pagina(
                    db,
                    "Ubicaciones",
                    CLAVE,
                    &vista(false, Some(mensaje), &datos),
                )?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        },
    )
    .await
}

fn validar_id(
    db: &mut Conexion,
    nivel: Nivel,
    valor: Option<u64>,
    campo: &'static str,
) -> Result<u64, Error> {
    let id = valor
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .ok_or(Error::Campo(campo, "Selecciona una ubicación válida."))?;
    let sql = format!("SELECT id FROM {} WHERE id = ?", nivel.tabla());
    db.exec_first::<u64, _>(sql, (id,))?
        .ok_or(Error::Campo(campo, "La ubicación seleccionada no existe."))
}

fn seleccionar(filas: Vec<(u64, String)>, etiqueta: &str) -> Vec<Value> {
    filas
        .into_iter()
        .map(|(id, nombre)| json!({"id":id, (etiqueta):nombre}))
        .collect()
}

fn lista(db: &mut Conexion, nivel: Nivel, padre: Option<u64>) -> Result<Vec<Value>, Error> {
    let tabla = nivel.tabla();
    let filas: Vec<(u64, String)> = if let Some((columna, _)) = nivel.padre() {
        let Some(padre) = padre else {
            return Ok(Vec::new());
        };
        db.exec(
            format!("SELECT id, nombre FROM {tabla} WHERE {columna} = ? ORDER BY nombre, id"),
            (padre,),
        )?
    } else {
        db.exec(
            format!("SELECT id, nombre FROM {tabla} ORDER BY nombre, id"),
            (),
        )?
    };
    Ok(seleccionar(filas, "nombre"))
}

fn consultar(db: &mut Conexion, filtros: &HashMap<String, String>) -> Result<Value, Error> {
    let valor = |campo| {
        filtros
            .get(campo)
            .map(String::as_str)
            .map(str::trim)
            .filter(|valor| !valor.is_empty())
    };
    let nivel = valor("nivel").map(Nivel::validar).transpose()?;
    let q = valor("q").unwrap_or_default();
    if q.chars().count() > 120 {
        return Err(Error::Campo(
            "q",
            "Busca por un nombre de hasta 120 caracteres.",
        ));
    }
    let pagina = valor("page")
        .map_or(Some(1), |pagina| pagina.parse::<u64>().ok())
        .filter(|pagina| (1..=100_000).contains(pagina))
        .ok_or(Error::Campo("page", "La página no es válida."))?;
    let mut identificador = |campo, nivel| {
        valor(campo)
            .map(|id| validar_id(db, nivel, id.parse().ok(), campo))
            .transpose()
    };
    let mut pais = identificador("pais", Nivel::Pais)?;
    let mut provincia = identificador("provincia", Nivel::Provincia)?;
    let ciudad = identificador("ciudad", Nivel::Ciudad)?;
    let jerarquia: Option<(u64, String, u64, String, u64, String)> = if let Some(ciudad) = ciudad {
        db.exec_first("SELECT p.id, p.nombre, v.id, v.nombre, c.id, c.nombre FROM ciudades c
            JOIN provincias v ON c.id_provincia = v.id JOIN paises p ON v.id_pais = p.id WHERE c.id = ?", (ciudad,))?
    } else {
        None
    };
    if let Some((id_pais, _, id_provincia, _, _, _)) = &jerarquia {
        pais = Some(*id_pais);
        provincia = Some(*id_provincia);
    }
    if let Some(nivel) = nivel {
        let mut condiciones = Vec::new();
        let mut parametros = Vec::<Sql>::new();
        if let Some((columna, nivel_padre)) = nivel.padre() {
            condiciones.push(format!("{columna} = ?"));
            let padre = if matches!(nivel_padre, Nivel::Pais) {
                pais
            } else {
                provincia
            };
            parametros.push(padre.unwrap_or(0).into());
        }
        if !q.is_empty() {
            condiciones.push("LOWER(nombre) LIKE ? ESCAPE '!'".into());
            parametros.push(
                format!(
                    "%{}%",
                    q.to_lowercase()
                        .replace('!', "!!")
                        .replace('%', "!%")
                        .replace('_', "!_")
                )
                .into(),
            );
        }
        let condicion = if condiciones.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", condiciones.join(" AND "))
        };
        parametros.push(((pagina - 1) * 30).into());
        let mut filas: Vec<(u64, String)> = db.exec(
            format!(
                "SELECT id, nombre FROM {}{condicion} ORDER BY nombre, id LIMIT 31 OFFSET ?",
                nivel.tabla()
            ),
            Params::Positional(parametros),
        )?;
        let mas = filas.len() > 30;
        filas.truncate(30);
        return Ok(json!({"results":seleccionar(filas, "text"), "pagination":{"more":mas}}));
    }
    if matches!(valor("seleccion"), Some("1" | "true" | "on" | "yes")) {
        if let Some((pais, nombre_pais, provincia, nombre_provincia, ciudad, nombre_ciudad)) =
            jerarquia
        {
            return Ok(
                json!({"pais":{"id":pais,"text":nombre_pais}, "provincia":{"id":provincia,"text":nombre_provincia},
                "ciudad":{"id":ciudad,"text":nombre_ciudad}}),
            );
        }
        let pais: Option<(u64, String)> = match pais {
            Some(id) => db.exec_first("SELECT id, nombre FROM paises WHERE id = ?", (id,))?,
            None => None,
        };
        return Ok(json!({"pais": pais.map(|(id,nombre)| json!({"id":id,"text":nombre}))}));
    }
    Ok(
        json!({"pais":pais, "provincia":provincia, "paises":lista(db, Nivel::Pais, None)?,
        "provincias":lista(db, Nivel::Provincia, pais)?, "ciudades":lista(db, Nivel::Ciudad, provincia)?}),
    )
}

fn insertar(db: &mut Conexion, datos: &Value) -> Result<(), Error> {
    let nivel = Nivel::validar(datos["tipo"].as_str().unwrap_or_default())
        .map_err(|_| Error::Campo("tipo", "Selecciona un tipo de ubicación."))?;
    let nombre = opcional(&datos["nombre"], "nombre", 120)?
        .ok_or(Error::Campo("nombre", "Ingresa el nombre."))?;
    let tabla = nivel.tabla();
    let (columna, valor) = if let Some((columna, padre)) = nivel.padre() {
        (
            columna,
            Sql::from(validar_id(db, padre, entero(&datos[columna]), columna)?),
        )
    } else {
        let codigo = opcional(&datos["codigo"], "codigo", 2)?
            .filter(|texto| {
                texto.len() == 2 && texto.bytes().all(|byte| byte.is_ascii_alphabetic())
            })
            .ok_or(Error::Campo(
                "codigo",
                "Ingresa dos letras para el código de país.",
            ))?;
        ("codigo", Sql::from(codigo.to_ascii_uppercase()))
    };
    let parametros = Params::Positional(vec![valor, nombre.into()]);
    let sql = format!("INSERT INTO {tabla} ({columna}, nombre) VALUES (?, ?)");
    let duplicado = Error::Campo("nombre", "Ya existe una ubicación con ese nombre o código.");
    if db.sql("maria", "pg") == "pg" {
        db.exec_first::<u64, _>(
            format!("{sql} ON CONFLICT DO NOTHING RETURNING id"),
            parametros,
        )?
        .ok_or(duplicado)?;
    } else {
        match db.exec_drop(&sql, parametros) {
            Err(mysql::Error::MySqlError(error)) if error.code == 1062 => return Err(duplicado),
            otro => otro?,
        }
    }
    Ok(())
}

fn vista(guardado: bool, error: Option<&str>, datos: &Value) -> String {
    let mut html = String::from(r#"<h1 class="h4">Ubicaciones</h1>"#);
    if guardado {
        html.push_str(r#"<p class="alert alert-success" role="status">Ubicación registrada.</p>"#);
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    let tipo = datos["tipo"].as_str().unwrap_or("pais");
    let seleccion = |opcion| if opcion == tipo { " selected" } else { "" };
    write!(html, r#"<div class="row g-3"><div class="col-lg-6"><section class="card">
        <div class="card-header"><h2 class="h5 mb-0">Explorar catálogo</h2></div>
        <div class="card-body" data-ubicacion data-url="{OPCIONES}">
        <label class="form-label d-block">País<select class="form-select" data-ubicacion-pais><option value="">Seleccionar</option></select></label>
        <label class="form-label d-block">Provincia o estado<select class="form-select" data-ubicacion-provincia disabled><option value="">Seleccionar</option></select></label>
        <label class="form-label d-block">Ciudad<select class="form-select" data-ubicacion-ciudad disabled><option value="">Seleccionar</option></select></label>
        <p class="form-text" data-ubicacion-estado role="status"></p></div></section></div>
        <div class="col-lg-6"><form method="post" data-alta-ubicacion class="card" action="{RUTA_UBICACIONES}">
        <div class="card-header"><h2 class="h5 mb-0">Agregar ubicación</h2></div>
        <div class="card-body" data-ubicacion data-url="{OPCIONES}">
        <label class="form-label d-block">Tipo<select data-ubicacion-tipo name="tipo" class="form-select">
        <option value="pais"{}>País</option><option value="provincia"{}>Provincia o estado</option><option value="ciudad"{}>Ciudad</option></select></label>
        <label class="form-label d-block">Nombre<input name="nombre" class="form-control" required maxlength="120" value="{}"></label>
        <label class="form-label w-100" data-ubicacion-campo="pais">Código del país<input class="form-control" maxlength="2" name="codigo" placeholder="EC" value="{}"></label>
        <label class="form-label w-100" data-ubicacion-campo="provincia" hidden>País<select class="form-select" name="id_pais" data-ubicacion-pais data-selected="{}"><option value="">Seleccionar</option></select></label>
        <label class="form-label w-100" data-ubicacion-campo="ciudad" hidden>Provincia o estado<select class="form-select" name="id_provincia" data-ubicacion-provincia><option value="">Seleccionar</option></select></label>
        <p class="form-text" data-ubicacion-estado role="status"></p></div><div class="card-footer text-end">
        <button class="btn btn-primary">Guardar ubicación</button></div></form></div></div>"#,
        seleccion("pais"), seleccion("provincia"), seleccion("ciudad"), e(datos["nombre"].as_str().unwrap_or_default()),
        e(datos["codigo"].as_str().unwrap_or_default()), entero(&datos["id_pais"]).map(|id| id.to_string()).unwrap_or_default()).unwrap();
    html
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    #[ignore = "requiere PostgreSQL local descartable"]
    fn administracion_pg_ubicaciones_valida_padres_y_duplicados() {
        let mut db = administracion::conexion_prueba_administrativa();
        for sql in [
            "CREATE TEMP TABLE paises(id BIGSERIAL PRIMARY KEY, codigo TEXT UNIQUE, nombre TEXT)",
            "CREATE TEMP TABLE provincias(id BIGSERIAL PRIMARY KEY, id_pais BIGINT, nombre TEXT)",
            "CREATE TEMP TABLE ciudades(id BIGSERIAL PRIMARY KEY, id_provincia BIGINT, nombre TEXT)",
        ] {
            db.exec_drop(sql, ()).unwrap();
        }
        let pais = json!({"tipo":"pais","codigo":"ec","nombre":"Ecuador"});
        insertar(&mut db, &pais).unwrap();
        assert!(matches!(insertar(&mut db, &pais), Err(Error::Campo("nombre", _))));
        insertar(&mut db, &json!({"tipo":"provincia","nombre":"Guayas","id_pais":"1"})).unwrap();
        let mut ciudad = json!({"tipo":"ciudad","nombre":"Guayaquil","id_provincia":"99"});
        assert!(matches!(insertar(&mut db, &ciudad), Err(Error::Campo("id_provincia", _))));
        ciudad["id_provincia"] = json!("1");
        insertar(&mut db, &ciudad).unwrap();
        let filtros = HashMap::from([("ciudad".into(),"1".into()),("seleccion".into(),"1".into())]);
        let seleccion = consultar(&mut db, &filtros).unwrap();
        assert_eq!(seleccion["pais"]["text"], "Ecuador");
        assert_eq!(seleccion["provincia"]["text"], "Guayas");
        assert_eq!(seleccion["ciudad"]["text"], "Guayaquil");
    }
}
