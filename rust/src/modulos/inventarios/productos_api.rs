use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use super::{ConsultaWeb, LIMITE, PERMISO, RUTA, datos, id, registro_json};
use crate::{
    modulos::{
        configuracion::administracion::entero,
        contabilidad::api::{self, Accion},
    },
    nativo::Estado,
};

const RUTA_API: &str = "/api/v1/inventarios/productos";
const LECTURA: &str = "inventarios:leer";
const ESCRITURA: &str = "inventarios:escribir";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            RUTA_API,
            get(listado)
                .post(crear)
                .layer(DefaultBodyLimit::max(LIMITE)),
        )
        .route(
            "/api/v1/inventarios/productos/{producto}",
            get(detalle)
                .put(actualizar)
                .layer(DefaultBodyLimit::max(LIMITE)),
        )
}

fn presentar(mut ficha: Value) -> Value {
    if let Some(minimo) = entero(&ficha["stock_minimo"]) {
        ficha["stock_minimo"] = json!(format!("{}.{:03}", minimo / 1000, minimo % 1000));
    }
    ficha
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<ConsultaWeb>,
) -> Response {
    api::ejecutar_con_alcance(estado, headers, PERMISO, Accion::Leer, LECTURA, move |db, c| {
        let filtros = datos::Filtros::nuevo(&q)?;
        let (filas, total) = datos::listado(db, c.empresa, None, &filtros)?;
        let filas: Vec<_> = filas.into_iter().map(presentar).collect();
        let pagina = filtros.pagina;
        let por_pagina = filtros.por_pagina;
        let ultima = total.div_ceil(por_pagina).max(1);
        let url = |pagina| format!("{}{RUTA_API}?page={pagina}&per_page={por_pagina}", c.origen);
        let desde = (!filas.is_empty()).then_some((pagina - 1) * por_pagina + 1);
        let hasta = desde.map(|inicio| inicio + filas.len() as u64 - 1);
        Ok(Json(json!({
            "data": filas, "total": total, "current_page": pagina, "per_page": por_pagina,
            "last_page": ultima, "from": desde, "to": hasta,
            "first_page_url": url(1), "last_page_url": url(ultima), "path": format!("{}{RUTA_API}", c.origen),
            "next_page_url": (pagina < ultima).then(|| url(pagina + 1)),
            "prev_page_url": (pagina > 1).then(|| url(pagina - 1))
        })).into_response())
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(producto): Path<String>,
) -> Response {
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Leer,
        LECTURA,
        move |db, c| {
            let ficha = datos::detalle(db, c.empresa, id(&producto)?)?;
            Ok(registro_json(presentar(ficha)))
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, req: Request) -> Response {
    guardar(estado, None, req).await
}

async fn actualizar(
    State(estado): State<Estado>,
    Path(producto): Path<String>,
    req: Request,
) -> Response {
    guardar(estado, Some(producto), req).await
}

async fn guardar(estado: Estado, producto: Option<String>, req: Request) -> Response {
    let headers = req.headers().clone();
    let accion = if producto.is_some() {
        Accion::Actualizar
    } else {
        Accion::Escribir
    };
    let datos = match api::documento(req).await {
        Ok(datos) => datos,
        Err(resp) => return resp,
    };
    let raiz = estado.archivos_privados.clone();
    api::ejecutar_con_alcance(estado, headers, PERMISO, accion, ESCRITURA, move |db, c| {
        let id = producto.as_deref().map(id).transpose()?;
        let guardado = datos::guardar(db, c.empresa, c.usuario, id, false, &datos, &raiz)?;
        let fila = presentar(datos::detalle(db, c.empresa, guardado)?);
        Ok(api::registro(
            fila,
            id.is_none().then_some((c.origen, RUTA, guardado)),
        ))
    })
    .await
}
