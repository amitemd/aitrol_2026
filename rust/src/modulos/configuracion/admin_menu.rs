use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, bandera, entero, opcional};

pub const RUTA_ADMIN_MENU: &str = "/configuraciones/menu";
use RUTA_ADMIN_MENU as RUTA;
const CLAVE: &str = "configuracion.menu.index";

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_ADMIN_MENU, get(indice).post(crear))
        .route(
            "/configuraciones/menu/{menu}",
            axum::routing::put(modificar)
                .delete(modificar)
                .post(modificar),
        )
        .layer(DefaultBodyLimit::max(32_768))
}

struct Opcion {
    id: u64,
    padre: Option<u64>,
    nombre: String,
    ruta: Option<String>,
    icono: Option<String>,
    orden: u16,
    activo: bool,
    admin: bool,
    protegido: bool,
}

fn opciones(db: &mut Conexion) -> Result<Vec<Opcion>, Error> {
    Ok(db
        .exec::<(
            u64,
            Option<u64>,
            String,
            Option<String>,
            Option<String>,
            u16,
            bool,
            bool,
            bool,
        ), _>(
            "SELECT id, padre_id, nombre, ruta, icono, orden, activo, solo_administrador, protegido
         FROM menu ORDER BY orden, id",
            (),
        )?
        .into_iter()
        .map(
            |(id, padre, nombre, ruta, icono, orden, activo, admin, protegido)| Opcion {
                id,
                padre,
                nombre,
                ruta,
                icono,
                orden,
                activo,
                admin,
                protegido,
            },
        )
        .collect())
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let visita = headers.get("x-inertia").is_some_and(|valor| valor == "true");
    let antigua = headers.get("x-inertia-version").is_some_and(|v| v != super::vista::VERSION);
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, sesion| {
        let datos = opciones(db)?;
        let elemento = filtros.get("editar").map(|id| {
            let id = id.parse::<u64>().ok().ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            editar(&datos, id)
        }).transpose()?;
        let busqueda = filtros.get("q").map(String::as_str).unwrap_or_default().trim();
        if busqueda.chars().count() > 160 { return Err(Error::Campo("q", "La búsqueda admite hasta 160 caracteres.")); }
        let aviso = match filtros.get("estado").map(String::as_str) {
            Some("actualizado") => Some("Menú actualizado."), Some("eliminado") => Some("Opción eliminada."), _ => None,
        };
        let formulario = if elemento.is_some() || filtros.contains_key("crear") {
            Some(elemento.map_or_else(|| json!({"activo":true,"solo_administrador":false,"orden":0,"icono":"bi-circle"}), |fila| {
                json!({"nombre":fila.nombre,"padre_id":fila.padre,"ruta":fila.ruta,"icono":fila.icono,"orden":fila.orden,"activo":fila.activo,"solo_administrador":fila.admin})
            }))
        } else { None };
        if visita && formulario.is_none() {
            return Ok(respuesta_menu(&datos, busqueda, sesion.inertia_administracion && !antigua));
        }
        let mut html = vista(&datos, busqueda, elemento.map(|fila| fila.id), formulario.as_ref(), aviso, None);
        if sesion.inertia_administracion {
            super::vista::montar_pagina(&mut html, "Menu", json!({"ruta":RUTA, "q":busqueda}));
        }
        let mut respuesta = sesion.pagina(db, "Administrar menú", CLAVE, &html)?;
        cabeceras_menu(&mut respuesta);
        Ok(respuesta)
    }).await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}

async fn modificar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    if request.method() == Method::DELETE {
        return borrar(estado, headers, id).await;
    }
    guardar(estado, headers, Some(id), request).await
}

async fn borrar(estado: Estado, headers: HeaderMap, id: u64) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, sesion| {
        let resultado = db.escritura(|db| {
            bloquear(db)?;
            let filas = opciones(db)?;
            editar(&filas, id)?;
            if filas.iter().any(|fila| fila.padre == Some(id)) {
                return Err(Error::Campo(
                    "menu",
                    "Mueve o elimina las opciones del grupo antes de borrarlo.",
                ));
            }
            db.exec_drop("DELETE FROM menu WHERE id = ?", (id,))?;
            Ok(())
        });
        match resultado {
            Ok(()) => Ok(sesion.resultado(
                "/configuraciones/menu?estado=eliminado",
                "Opción eliminada.",
                true,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let contenido = vista(&opciones(db)?, "", None, None, None, Some(mensaje));
                let mut respuesta = sesion.pagina(db, "Administrar menú", CLAVE, &contenido)?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        }
    })
    .await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    let por_formulario = id.is_some() && request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if por_formulario {
        match (datos["_method"].as_str(), id) {
            (Some("DELETE"), Some(id)) => return borrar(estado, headers, id).await,
            (Some("PUT"), _) => {}
            _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
        }
    }
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, sesion| {
        match persistir(db, id, &datos) {
            Ok(()) => Ok(sesion.resultado(
                "/configuraciones/menu?estado=actualizado",
                "Menú actualizado.",
                true,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let contenido = vista(&opciones(db)?, "", id, Some(&datos), None, Some(mensaje));
                let mut respuesta = sesion.pagina(db, "Administrar menú", CLAVE, &contenido)?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        }
    })
    .await
}

fn bloquear(db: &mut Conexion) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM menu ORDER BY protegido DESC,id LIMIT 1 FOR UPDATE",
        (),
    )?;
    Ok(())
}

/// Revisa las opciones de los módulos del comando histórico y las nuevas opciones
/// de esos mismos grupos. El catálogo procede de la instalación inicial de Rust.
pub(crate) fn diagnosticar_catalogo(
    db: &mut Conexion,
    restaurar: bool,
) -> std::io::Result<(Vec<String>, bool)> {
    let catalogo: Value = serde_json::from_str(include_str!("../../../esquema-base-postgresql.json"))
        .map_err(std::io::Error::other)?;
    let filas = catalogo["catalogos"]
        .as_array()
        .and_then(|tablas| tablas.iter().find(|t| t["tabla"] == "menu"))
        .and_then(|t| t["filas"].as_array())
        .ok_or_else(|| std::io::Error::other("Falta el catálogo inicial del menú."))?;
    let grupos = [
        "Inventarios", "Ventas", "Compras", "Activos fijos", "Caja y bancos",
        "Tributario", "Recursos humanos",
    ];
    let padres: HashMap<_, _> = filas.iter().filter_map(|fila| {
        let nombre = fila[2].as_str()?;
        let id = fila[0].as_str()?;
        (fila[1].is_null() && fila[3].is_null() && grupos.contains(&nombre)).then_some((id, nombre))
    }).collect();
    let mut catalogo: Vec<_> = filas.iter().filter_map(|fila| {
        let grupo = padres.get(fila[1].as_str()?)?;
        Some((
            *grupo,
            fila[2].as_str()?,
            fila[3].as_str()?,
            fila[4].as_str()?,
            fila[5].as_str()?.parse::<u16>().ok()?,
        ))
    }).collect();
    if padres.len() != grupos.len() || catalogo.is_empty() || catalogo.iter().any(|(_, _, ruta, _, _)| {
        crate::modulos::panel::ruta_nativa(ruta).is_none() || !administracion::destinos().contains_key(*ruta)
    }) {
        return Err(std::io::Error::other("El menú inicial contiene destinos que no están registrados en Rust."));
    }
    catalogo.sort_by_key(|(grupo, _, _, _, orden)| (grupos.iter().position(|g| g == grupo), *orden));
    let revisar = |db: &mut Conexion| -> Result<_, Error> {
        let opciones = opciones(db)?;
        let rutas: HashSet<&str> = opciones.iter().filter_map(|opcion| opcion.ruta.as_deref()).collect();
        let mut mensajes = Vec::new();
        let mut completo = true;
        for (grupo, nombre, ruta, icono, orden) in catalogo {
            if rutas.contains(ruta) {
                continue;
            }
            let padre = opciones.iter().find(|opcion| opcion.padre.is_none() && opcion.ruta.is_none() && opcion.nombre == grupo);
            let mensaje = match (restaurar, padre) {
                (true, Some(padre)) => {
                    db.exec_drop("INSERT INTO menu (padre_id,nombre,ruta,icono,orden,activo,solo_administrador,created_at,updated_at) VALUES (?,?,?,?,?,TRUE,FALSE,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)", (padre.id,nombre,ruta,icono,orden))?;
                    "Restaurada"
                }
                (_, None) => {
                    completo = false;
                    "Falta el grupo original"
                }
                _ => {
                    completo = false;
                    "Falta la opción"
                }
            };
            mensajes.push(format!("{grupo} | {ruta} | {mensaje}"));
        }
        Ok((mensajes, completo))
    };
    let resultado = if restaurar {
        db.escritura(|db| {
            bloquear(db)?;
            revisar(db)
        })
    } else {
        revisar(db)
    };
    resultado.map_err(|_| std::io::Error::other("No se pudo consultar o restaurar el menú. Comprueba el esquema de Aitrol."))
}

fn editar(filas: &[Opcion], id: u64) -> Result<&Opcion, Error> {
    let fila = filas
        .iter()
        .find(|fila| fila.id == id)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if fila.protegido {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(fila)
}

fn persistir(db: &mut Conexion, id: Option<u64>, datos: &Value) -> Result<(), Error> {
    let nombre = opcional(&datos["nombre"], "nombre", 80)?
        .ok_or(Error::Campo("nombre", "Ingresa un nombre."))?;
    let ruta = opcional(&datos["ruta"], "ruta", 160)?;
    if ruta.is_some_and(|ruta| !administracion::destinos().contains_key(ruta)) {
        return Err(Error::Campo(
            "ruta",
            "Selecciona un destino disponible del ERP.",
        ));
    }
    let padre = match &datos["padre_id"] {
        Value::Null => None,
        Value::String(texto) if texto.trim().is_empty() => None,
        valor => Some(
            entero(valor)
                .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                .ok_or(Error::Campo("padre_id", "Selecciona un grupo válido."))?,
        ),
    };
    let icono = opcional(&datos["icono"], "icono", 50)?
        .filter(|texto| icono_valido(texto))
        .ok_or(Error::Campo(
            "icono",
            "Escribe una clase de Bootstrap Icons, por ejemplo bi-people.",
        ))?;
    let maximo_orden = if db.sql("maria", "pg") == "pg" {
        i16::MAX as u16
    } else {
        u16::MAX
    };
    let orden = entero(&datos["orden"])
        .and_then(|numero| u16::try_from(numero).ok())
        .filter(|orden| *orden <= maximo_orden)
        .ok_or(Error::Campo(
            "orden",
            if maximo_orden == u16::MAX {
                "Ingresa un orden entre 0 y 65535."
            } else {
                "Ingresa un orden entre 0 y 32767."
            },
        ))?;
    let activo = bandera(&datos["activo"]).ok_or(Error::Campo(
        "activo",
        "Selecciona el estado de visibilidad.",
    ))?;
    let admin = bandera(&datos["solo_administrador"]).ok_or(Error::Campo(
        "solo_administrador",
        "Selecciona a quién se muestra la opción.",
    ))?;
    db.escritura(|db| {
        bloquear(db)?;
        let filas = opciones(db)?;
        if let Some(id) = id { editar(&filas, id)?; }
        if let Some(padre) = padre {
            if !filas.iter().any(|fila| fila.id == padre && fila.ruta.is_none()) {
                return Err(Error::Campo("padre_id", "Selecciona un grupo para ubicar esta opción."));
            }
            let jerarquia = ascendencia(&filas, padre);
            if id.is_some_and(|id| jerarquia.iter().any(|fila| fila.id == id)) {
                return Err(Error::Campo("padre_id", "Un grupo no puede quedar dentro de sí mismo ni de uno de sus submenús."));
            }
        }
        if let Some(id) = id {
            if ruta.is_some() && filas.iter().any(|fila| fila.padre == Some(id)) {
                return Err(Error::Campo("ruta", "Mueve las opciones de este grupo antes de convertirlo en enlace."));
            }
            db.exec_drop(
                "UPDATE menu SET padre_id = ?, nombre = ?, ruta = ?, icono = ?, orden = ?, activo = ?, solo_administrador = ?,
                 updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                (padre, nombre, ruta, icono, orden, activo, admin, id),
            )?;
        } else {
            db.exec_drop(
                "INSERT INTO menu (padre_id, nombre, ruta, icono, orden, activo, solo_administrador, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (padre, nombre, ruta, icono, orden, activo, admin),
            )?;
        }
        Ok(())
    })
}

fn icono_valido(icono: &str) -> bool {
    icono.strip_prefix("bi-").is_some_and(|partes| {
        partes.split('-').all(|parte| {
            !parte.is_empty()
                && parte
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
    })
}

fn ascendencia(filas: &[Opcion], id: u64) -> Vec<&Opcion> {
    let mut actual = Some(id);
    let mut ruta = Vec::new();
    let mut vistos = HashSet::new();
    while let Some(id) = actual.filter(|id| vistos.insert(*id)) {
        let Some(fila) = filas.iter().find(|fila| fila.id == id) else {
            break;
        };
        ruta.push(fila);
        actual = fila.padre;
    }
    ruta.reverse();
    ruta
}

fn vista(
    filas: &[Opcion],
    q: &str,
    id: Option<u64>,
    datos: Option<&Value>,
    aviso: Option<&str>,
    error: Option<&str>,
) -> String {
    let mut html = format!(
        r#"<div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mb-3">
        <h1 class="h4 mb-0">Administrar menú</h1><a class="btn btn-primary" href="{RUTA}?crear=1">Nueva opción</a></div>
        <form data-menu-buscar class="mb-3 d-flex gap-2" method="get" action="{RUTA}"><input class="form-control" name="q"
        aria-label="Nombre de la opción" placeholder="Nombre de la opción" maxlength="160" value="{}">
        <button class="btn btn-outline-primary" type="submit">Buscar</button></form>"#,
        e(q)
    );
    if let Some(aviso) = aviso {
        write!(
            html,
            r#"<p class="alert alert-success" role="status" data-workspace-menu-changed>{}</p>"#,
            e(aviso)
        )
        .unwrap();
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    if let Some(datos) = datos {
        formulario(&mut html, filas, id, datos);
    }
    html.push_str(&tabla(filas, q));
    html
}

fn cabeceras_menu(respuesta: &mut Response) {
    respuesta.headers_mut().append("vary", axum::http::HeaderValue::from_static("X-Inertia"));
    respuesta.headers_mut().insert("cache-control", axum::http::HeaderValue::from_static("private, no-store"));
}

fn respuesta_menu(filas: &[Opcion], q: &str, activo: bool) -> Response {
    let url = if q.is_empty() { RUTA.to_owned() } else {
        format!("{RUTA}?q={}", crate::modulos::comercial::codificar_busqueda(q))
    };
    let mut respuesta = if activo {
        ([("x-inertia", "true")], axum::Json(json!({
            "component": "Administracion/Menu", "version": super::vista::VERSION, "url": url,
            "props": {"ruta": RUTA, "q": q, "tabla": tabla(filas, q), "errors": {}}
        }))).into_response()
    } else {
        (StatusCode::CONFLICT, [("x-inertia-location", url)]).into_response()
    };
    cabeceras_menu(&mut respuesta);
    respuesta
}

fn tabla(filas: &[Opcion], q: &str) -> String {
    let mut html = String::new();
    html.push_str(r#"<section data-menu-resultados class="card"><div class="table-responsive"><table class="table align-middle mb-0">
        <thead><tr><th>Opción</th><th>Grupo</th><th>Destino</th><th>Orden</th><th>Visibilidad</th><th>Acciones</th></tr></thead><tbody>"#);
    let inicio = html.len();
    let normal = q.to_lowercase();
    for fila in filas
        .iter()
        .filter(|fila| fila.nombre.to_lowercase().contains(&normal))
    {
        let id = fila.id;
        let grupo = fila
            .padre
            .map(|id| camino(filas, id))
            .unwrap_or_else(|| "Menú principal".into());
        let estado = if !fila.activo {
            "Inactiva"
        } else if fila.admin {
            "Administradores"
        } else {
            "Activa"
        };
        write!(html, "<tr><td><i class=\"bi {} me-2\" aria-hidden=\"true\"></i>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{estado}</td><td>",
            e(fila.icono.as_deref().unwrap_or("bi-circle")), e(&fila.nombre), e(&grupo), e(fila.ruta.as_deref().unwrap_or("Grupo")), fila.orden).unwrap();
        if fila.protegido {
            html.push_str(r#"<span class="text-body-secondary">Protegida</span>"#);
        } else {
            write!(
                html,
                r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}?editar={id}">Editar</a>"#
            )
            .unwrap();
        }
        html.push_str("</td></tr>");
    }
    if html.len() == inicio {
        html.push_str(r#"<tr><td colspan="6" class="text-center text-body-secondary p-4">No hay opciones que coincidan.</td></tr>"#);
    }
    html.push_str("</tbody></table></div></section>");
    html
}

fn camino(filas: &[Opcion], id: u64) -> String {
    ascendencia(filas, id)
        .iter()
        .map(|fila| fila.nombre.as_str())
        .collect::<Vec<_>>()
        .join(" › ")
}

fn formulario(html: &mut String, filas: &[Opcion], id: Option<u64>, datos: &Value) {
    let titulo = if id.is_some() {
        "Editar opción"
    } else {
        "Nueva opción"
    };
    let accion = id.map_or_else(|| RUTA.into(), |id| format!("{RUTA}/{id}"));
    write!(html, r#"<section class="card mb-3"><div class="card-body"><h2 class="h5">{titulo}</h2>
        <form data-menu-editar method="post" action="{accion}" class="row g-3">
        <label class="col-md-6">Nombre<input name="nombre" required maxlength="80" class="form-control" value="{}"></label>
        <label class="col-md-3">Icono<input name="icono" required maxlength="50" class="form-control" value="{}"></label>
        <label class="col-md-3">Orden<input name="orden" required type="number" min="0" max="65535" class="form-control" value="{}"></label>"#,
        e(datos["nombre"].as_str().unwrap_or_default()), e(datos["icono"].as_str().unwrap_or("bi-circle")), entero(&datos["orden"]).unwrap_or_default()).unwrap();
    if id.is_some() {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    html.push_str(r#"<label class="col-md-6">Ubicación<select class="form-select" name="padre_id"><option value="">Menú principal</option>"#);
    let mut grupos: Vec<_> = filas
        .iter()
        .filter(|fila| fila.ruta.is_none())
        .filter_map(|fila| {
            let jerarquia = ascendencia(filas, fila.id);
            (!jerarquia.iter().any(|grupo| Some(grupo.id) == id))
                .then(|| (fila.id, camino(filas, fila.id)))
        })
        .collect();
    grupos.sort_by_key(|(_, camino)| camino.to_lowercase());
    for (grupo, camino) in grupos {
        let seleccionado = if entero(&datos["padre_id"]) == Some(grupo) {
            " selected"
        } else {
            ""
        };
        write!(
            html,
            r#"<option value="{grupo}"{seleccionado}>{}</option>"#,
            e(&camino)
        )
        .unwrap();
    }
    html.push_str(r#"</select></label><label class="col-md-6">Destino<select class="form-select" name="ruta"><option value="">Grupo sin enlace</option>"#);
    for (ruta, nombre) in administracion::destinos() {
        let seleccionado = if datos["ruta"].as_str() == Some(ruta.as_str()) {
            " selected"
        } else {
            ""
        };
        write!(
            html,
            r#"<option value="{}"{seleccionado}>{}</option>"#,
            e(ruta),
            e(nombre.as_str().unwrap_or(ruta))
        )
        .unwrap();
    }
    html.push_str("</select></label>");
    for (campo, titulo, defecto) in [
        ("activo", "Activa", true),
        ("solo_administrador", "Solo administradores", false),
    ] {
        let marcado = if bandera(&datos[campo]).unwrap_or(defecto) {
            " checked"
        } else {
            ""
        };
        write!(html, r#"<label class="col-auto"><input type="hidden" name="{campo}" value="0"><input class="form-check-input me-2" type="checkbox" name="{campo}" value="1"{marcado}>{titulo}</label>"#).unwrap();
    }
    write!(html, r#"<div class="col-12 d-flex gap-2"><button class="btn btn-primary" type="submit">Guardar</button>
        <a class="btn btn-outline-secondary" href="{RUTA}">Cancelar</a></div></form>"#).unwrap();
    if id.is_some_and(|id| !filas.iter().any(|fila| fila.padre == Some(id))) {
        write!(html, r#"<details class="mt-3"><summary>Eliminar opción</summary><form method="post" action="{accion}" class="mt-2">
            <input type="hidden" name="_method" value="DELETE"><button class="btn btn-outline-danger" type="submit">Confirmar eliminación</button></form></details>"#).unwrap();
    }
    html.push_str("</div></section>");
}

#[cfg(test)]
mod pruebas_inertia {
    use super::*;

    #[tokio::test]
    async fn filtra_y_escapa_el_menu_sin_habilitar_edicion_de_opciones_protegidas() {
        let opcion = Opcion {
            id: 9,
            padre: None,
            nombre: "Ventas <Caja>".into(),
            ruta: None,
            icono: None,
            orden: 2,
            activo: true,
            admin: false,
            protegido: true,
        };
        let filas = [opcion];
        let respuesta = respuesta_menu(&filas, "caja", true);
        assert_eq!(respuesta.headers()["x-inertia"], "true");
        assert_eq!(respuesta.headers()["cache-control"], "private, no-store");
        let cuerpo = axum::body::to_bytes(respuesta.into_body(), 8192).await.unwrap();
        let pagina: Value = serde_json::from_slice(&cuerpo).unwrap();
        assert_eq!(pagina["component"], "Administracion/Menu");
        let url = pagina["url"].as_str().unwrap();
        let uri: axum::http::Uri = url.parse().unwrap();
        assert_eq!(uri.path(), RUTA);
        let parametros = axum::extract::Query::<std::collections::HashMap<String, String>>::try_from_uri(&uri).unwrap();
        assert_eq!(parametros.get("q").map(String::as_str), Some("caja"));
        let html = pagina["props"]["tabla"].as_str().unwrap();
        assert!(html.contains("Ventas &lt;Caja&gt;"));
        assert!(!html.contains("editar=9"));
        assert!(!tabla(&filas, "otras").contains("Ventas"));
        let recarga = respuesta_menu(&filas, "caja", false);
        assert_eq!(recarga.status(), StatusCode::CONFLICT);
        assert_eq!(recarga.headers()["x-inertia-location"], url);
    }
}
