mod datos;
pub(super) mod vista;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;
use std::collections::HashMap;

use super::{CONTABILIDAD, MENU, RUTA, ambito, puede_contabilizar};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error},
        selectores,
    },
    nativo::Estado,
};

pub(in crate::modulos) use datos::fuente_asignada;
pub(super) use datos::{
    Resumen, existe_historial, existen_activos, resumen, revertir_orden_en_transaccion,
};

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/inventarios/fabricacion/ordenes/{orden}/parciales/{accion}",
            post(registrar),
        )
        .route(
            "/inventarios/fabricacion/ordenes/{orden}/parciales/{lote}/revertir",
            post(revertir),
        )
        .route(
            "/inventarios/fabricacion/ordenes/{orden}/costos-disponibles",
            get(fuentes),
        )
}

fn respuesta(
    s: &administracion::Sesion,
    orden: u64,
    lote: Option<u64>,
    nuevo: bool,
    mensaje: &str,
) -> Response {
    let ruta = format!("{RUTA}/ordenes/{orden}");
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":orden,"lote":lote,"url":ruta},"message":mensaje})),
        )
            .into_response()
    } else {
        Redirect::to(&ruta).into_response()
    }
}

async fn registrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((orden, accion)): Path<(u64, String)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            if !puede_contabilizar(&s) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            if accion == "cerrar" {
                datos::cerrar(db, &a, s.cuenta.usuario.id, orden, &d)?;
                return Ok(respuesta(&s, orden, None, false, "Producción cerrada."));
            }
            let (lote, nuevo) = datos::registrar(db, &a, s.cuenta.usuario.id, orden, &accion, &d)?;
            Ok(respuesta(
                &s,
                orden,
                Some(lote),
                nuevo,
                "Movimiento de fabricación contabilizado.",
            ))
        },
    )
    .await
}

async fn revertir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((orden, lote)): Path<(u64, u64)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            if !puede_contabilizar(&s) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            datos::revertir_lote(db, &a, s.cuenta.usuario.id, orden, lote, &d)?;
            Ok(respuesta(
                &s,
                orden,
                Some(lote),
                false,
                "Movimiento revertido.",
            ))
        },
    )
    .await
}

async fn fuentes(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(orden): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        false,
        move |db, s| {
            if !s.cuenta.permiso(CONTABILIDAD, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            super::datos::orden(db, &a, orden, false)?;
            let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
                return Err(Error::Campo("q", "Revisa los datos de búsqueda."));
            };
            Ok(selectores::respuesta_catalogo(
                datos::fuentes(db, &a, &patron, salto)?,
                inicial,
            ))
        },
    )
    .await
}
