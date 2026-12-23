mod datos;
mod vista;

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error, Sesion},
    nativo::Estado,
};

pub(crate) const RUTA: &str = "/contabilidad/reportes/planificacion-financiera";
const PERMISO: &str = "contabilidad.reportes.planificacion-financiera";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice))
        .route(
            "/contabilidad/reportes/planificacion-financiera/exportar",
            get(exportar),
        )
        .route(
            "/contabilidad/reportes/planificacion-financiera/presupuestos",
            post(crear),
        )
        .route(
            "/contabilidad/reportes/planificacion-financiera/presupuestos/{id}",
            get(detalle),
        )
        .route(
            "/contabilidad/reportes/planificacion-financiera/presupuestos/{id}/cuentas",
            post(guardar_cuenta),
        )
        .route(
            "/contabilidad/reportes/planificacion-financiera/presupuestos/{id}/cuentas/{cuenta}/quitar",
            post(quitar_cuenta),
        )
        .route(
            "/contabilidad/reportes/planificacion-financiera/presupuestos/{id}/aprobar",
            post(aprobar),
        )
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    consultar(estado, headers, q, false).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    consultar(estado, headers, q, true).await
}

async fn consultar(
    estado: Estado,
    headers: HeaderMap,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(PERMISO),
        false,
        move |db, s| {
            let (hoy, anio_actual) = crate::modulos::panel::infraestructura::fecha(db)?;
            let anio = s.periodo(db)?;
            let filtros = datos::Filtros::leer(db, s.empresa, &q, anio, anio_actual, &hoy)?;
            let informe = datos::informe(db, s.empresa, &filtros)?;
            if exportar {
                return Ok(super::api::descargar_csv(
                    RUTA,
                    vista::csv(&filtros, &informe),
                ));
            }
            if s.json {
                return Ok(Json(informe.json(&filtros)).into_response());
            }
            let planes = datos::planes(db, s.empresa, filtros.anio)?;
            let centros = datos::centros(db, s.empresa)?;
            let html = vista::indice(
                &filtros,
                &informe,
                &planes,
                &centros,
                s.cuenta.permiso(PERMISO, "escribir"),
            )?;
            s.pagina(db, "Planificación financiera", PERMISO, &html)
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(PERMISO, "escribir"),
        true,
        move |db, s| {
            let id = datos::crear(db, s.empresa, s.cuenta.usuario.id, &d)?;
            Ok(respuesta(&s, id, "Presupuesto guardado."))
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(PERMISO), false, move |db, s| {
        let plan = datos::plan(db, s.empresa, id, false)?;
        let lineas = datos::lineas(db, s.empresa, id)?;
        let cuentas = datos::cuentas(db, s.empresa)?;
        if s.json {
            return Ok(Json(json!({"presupuesto": plan.json(), "cuentas": lineas.iter().map(datos::Linea::json).collect::<Vec<_>>()})).into_response());
        }
        let seleccion = datos::id_filtro(&q, "id_cuenta")?;
        let html = vista::detalle(&plan, &lineas, &cuentas, seleccion, s.cuenta.permiso(PERMISO, "actualizar"), s.cuenta.permiso(PERMISO, "administrar"), s.cuenta.permiso(PERMISO, "escribir"))?;
        s.pagina(db, "Presupuesto financiero", PERMISO, &html)
    }).await
}

async fn guardar_cuenta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(PERMISO, "actualizar"),
        true,
        move |db, s| {
            datos::guardar_cuenta(db, s.empresa, id, &d)?;
            Ok(respuesta(&s, id, "Cuenta presupuestada guardada."))
        },
    )
    .await
}

async fn aprobar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(PERMISO, "administrar"),
        true,
        move |db, s| {
            datos::aprobar(db, s.empresa, id, s.cuenta.usuario.id, &d)?;
            Ok(respuesta(&s, id, "Presupuesto aprobado."))
        },
    )
    .await
}

async fn quitar_cuenta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, cuenta)): Path<(u64, u64)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(PERMISO, "actualizar"),
        true,
        move |db, s| {
            datos::quitar_cuenta(db, s.empresa, id, cuenta, &d)?;
            Ok(respuesta(&s, id, "Cuenta retirada del borrador."))
        },
    )
    .await
}

fn respuesta(s: &Sesion, id: u64, mensaje: &str) -> Response {
    let destino = format!("{RUTA}/presupuestos/{id}");
    if s.json {
        Json(json!({"id": id, "url": destino, "message": mensaje})).into_response()
    } else {
        Redirect::to(&destino).into_response()
    }
}

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
