use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, patch},
};
use serde_json::{Value, json};

use super::id;
use crate::{
    modulos::configuracion::administracion::{self, Acceso},
    nativo::Estado,
};

#[path = "productos_api.rs"]
mod api;
#[path = "productos_datos.rs"]
mod datos;
#[path = "productos_galeria.rs"]
mod galeria;
#[path = "productos_vista.rs"]
mod vista;

const RUTA: &str = "/inventarios/productos";
const PERMISO: &str = "inventarios.productos.index";
const LIMITE: usize = 34 * 1024 * 1024;
type ConsultaWeb = HashMap<String, String>;

pub(in crate::modulos) use datos::guardar_vinculado;
pub(in crate::modulos) use vista::{ABRIR_NUEVO, RECURSOS_FICHA};

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            RUTA,
            get(listado)
                .post(crear)
                .layer(DefaultBodyLimit::max(LIMITE)),
        )
        .route("/inventarios/productos/crear", get(formulario_nuevo))
        .route("/inventarios/productos/verificar", get(verificar))
        .route("/inventarios/productos/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/productos/{producto}",
            get(detalle)
                .put(actualizar)
                .post(actualizar)
                .layer(DefaultBodyLimit::max(LIMITE)),
        )
        .route(
            "/inventarios/productos/{producto}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/productos/{producto}/estado",
            patch(cambiar_estado)
                .post(cambiar_estado)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/inventarios/productos/{producto}/historial",
            get(historial),
        )
        .route(
            "/inventarios/productos/{producto}/imagenes/{imagen}",
            get(crate::modulos::panel::imagenes::producto),
        )
        .merge(api::rutas())
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<ConsultaWeb>,
) -> Response {
    let fragmento = headers
        .get("x-aitrol-fragmento")
        .is_some_and(|f| f == "listado-productos");
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let filtros = datos::Filtros::nuevo(&q)?;
            let (productos, total) = datos::listado(db, s.empresa, Some(s.sucursal()?), &filtros)?;
            let acciones = vista::Acciones::de(&s);
            let tabla = vista::tabla(&productos, total, &filtros, &q, &acciones);
            if fragmento {
                return Ok(Html(tabla).into_response());
            }
            let mut html = vista::listado(&tabla, &q, &acciones);
            if s.inertia_inventarios {
                crate::modulos::configuracion::vista::montar_administracion(&mut html, "Directorio", RUTA);
            }
            s.pagina(db, "Productos | Inventarios", PERMISO, &html)
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(producto): Path<String>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(PERMISO),
        false,
        move |db, s| {
            let producto = id(&producto)?;
            let ficha = datos::detalle(db, s.empresa, producto)?;
            let fotos = galeria::fotos(db, s.empresa, producto)?;
            let html = vista::detalle(db, s.empresa, &ficha, &fotos, &vista::Acciones::de(&s))?;
            s.pagina(db, "Ficha del producto", PERMISO, &html)
        },
    )
    .await
}

async fn formulario_nuevo(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    formulario(estado, headers, None).await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(producto): Path<String>,
) -> Response {
    formulario(estado, headers, Some(producto)).await
}

async fn formulario(estado: Estado, headers: HeaderMap, producto: Option<String>) -> Response {
    let accion = if producto.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(PERMISO, accion), false, move |db, s| {
        let producto = producto.as_deref().map(id).transpose()?;
        let (ficha, fotos) = match producto {
            Some(producto) => (datos::detalle(db, s.empresa, producto)?, galeria::fotos(db, s.empresa, producto)?),
            None => (json!({"codigo": datos::sugerir_codigo(db, s.empresa)?, "activo": true, "tipo_producto": "producto"}), vec![]),
        };
        let titulo = if producto.is_some() { "Editar producto" } else { "Nuevo producto" };
        let mut html = vista::formulario(db, s.empresa, &ficha, &fotos, titulo)?;
        if s.inertia_inventarios {
            crate::modulos::configuracion::vista::montar_administracion(&mut html, "Ficha", RUTA);
        }
        s.pagina(db, titulo, PERMISO, &html)
    }).await
}

async fn crear(State(estado): State<Estado>, req: Request) -> Response {
    guardar(estado, None, false, req).await
}

async fn actualizar(
    State(estado): State<Estado>,
    Path(producto): Path<String>,
    req: Request,
) -> Response {
    guardar(estado, Some(producto), false, req).await
}

async fn cambiar_estado(
    State(estado): State<Estado>,
    Path(producto): Path<String>,
    req: Request,
) -> Response {
    guardar(estado, Some(producto), true, req).await
}

async fn guardar(
    estado: Estado,
    producto: Option<String>,
    solo_estado: bool,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let accion = if producto.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    let documento = match administracion::datos(req).await {
        Ok(datos) => datos,
        Err(resp) => return resp,
    };
    let raiz = estado.archivos_privados.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(PERMISO, accion),
        true,
        move |db, s| {
            let producto = producto.as_deref().map(id).transpose()?;
            let guardado = datos::guardar(
                db,
                s.empresa,
                s.cuenta.usuario.id,
                producto,
                solo_estado,
                &documento,
                &raiz,
            )?;
            let url = format!("{RUTA}/{guardado}");
            let mensaje = if solo_estado {
                "Estado del producto actualizado."
            } else {
                "Producto guardado."
            };
            Ok(if s.json {
                let status = if producto.is_some() {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                };
                let mut respuesta = json!({"message": mensaje, "id": guardado, "url": url});
                if producto.is_none() {
                    let ficha = datos::producto(db, s.empresa, guardado, false)?;
                    let tasa = ficha["iva_codigo"].as_u64().and_then(|codigo| {
                        crate::modulos::comercial::venta::TARIFAS.iter()
                            .find_map(|(id, tasa)| (*id == codigo).then_some(*tasa))
                    });
                    respuesta["data"] = json!({"id": guardado, "codigo": ficha["codigo"],
                        "nombre": ficha["nombre"], "tipo_producto": ficha["tipo_producto"], "tasa": tasa});
                }
                (status, Json(respuesta)).into_response()
            } else {
                Redirect::to(&url).into_response()
            })
        },
    )
    .await
}

async fn verificar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<ConsultaWeb>,
) -> Response {
    let fragmento = headers
        .get("x-aitrol-fragmento")
        .is_some_and(|f| f == "existencias-producto");
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let producto = q
                .get("producto")
                .filter(|v| !v.is_empty())
                .map(|v| id(v))
                .transpose()?;
            let (ficha, existencias) = if let Some(id) = producto {
                let ficha = datos::detalle(db, s.empresa, id)?;
                let existencias = if ficha["tipo_producto"] == "producto" {
                    datos::existencias(db, s.empresa, id)?
                } else {
                    vec![]
                };
                (Some(ficha), existencias)
            } else {
                (None, vec![])
            };
            let contenido = vista::existencias(ficha.as_ref(), &existencias, s.sucursal()?);
            if fragmento {
                return Ok(Html(contenido).into_response());
            }
            s.pagina(
                db,
                "Verificar existencias",
                PERMISO,
                &vista::verificar(ficha.as_ref(), &contenido),
            )
        },
    )
    .await
}

async fn historial(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(producto): Path<String>,
    Query(q): Query<ConsultaWeb>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let producto = id(&producto)?;
            let ficha = datos::detalle(db, s.empresa, producto)?;
            let pagina = datos::numero(&q, "page", 1, 100_000)?;
            let periodo = s.periodo(db)?;
            let sucursal = s.sucursal()?;
            let movimientos = datos::historial(db, s.empresa, sucursal, producto, periodo, pagina)?;
            let kardex = s
                .cuenta
                .permiso("inventarios.kardex.index", "leer")
                .then(|| datos::kardex(db, s.empresa, sucursal, producto))
                .transpose()?;
            s.pagina(
                db,
                "Historial del producto",
                PERMISO,
                &vista::historial(&ficha, periodo, pagina, &movimientos, kardex.as_deref()),
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<ConsultaWeb>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::OperativoAlguno(PERMISO, &["leer", "escribir", "actualizar"]), false, move |db, s| {
        let filtros = datos::Filtros::nuevo(&q)?;
        let (results, more) = if catalogo == "productos" {
            let (filas, total) = datos::listado(db, s.empresa, None, &filtros)?;
            let resultados = filas.iter().map(|p| json!({
                "id": p["id"], "text": format!("{} · {}", datos::texto(&p["codigo"]), datos::texto(&p["nombre"]))
            })).collect::<Vec<_>>();
            (resultados, filtros.pagina * filtros.por_pagina < total)
        } else {
            let filas = datos::opciones(db, s.empresa, &catalogo, &filtros)?;
            let more = filas.len() as u64 > filtros.por_pagina;
            (filas.into_iter().take(filtros.por_pagina as usize).map(|(id, texto)| json!({"id":id,"text":texto})).collect(), more)
        };
        Ok(Json(json!({"results": results, "pagination": {"more": more}})).into_response())
    }).await
}

fn registro_json(ficha: Value) -> Response {
    Json(json!({"data": ficha})).into_response()
}
