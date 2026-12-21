mod datos;
mod informe;
mod vista;

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        selectores,
    },
    nativo::Estado,
    persistencia::Consulta,
};

pub(crate) const RUTA: &str = "/contabilidad/consolidaciones";
const MENU: &str = "contabilidad.consolidaciones.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
        .route("/contabilidad/consolidaciones/{id}", get(detalle))
        .route(
            "/contabilidad/consolidaciones/{id}/acciones/{accion}",
            post(accion),
        )
        .route(
            "/contabilidad/consolidaciones/{id}/opciones/{catalogo}",
            get(opciones),
        )
        .route(
            "/contabilidad/consolidaciones/{id}/cierres/{cierre}",
            get(cierre),
        )
        .route(
            "/contabilidad/consolidaciones/{id}/cierres/{cierre}/publicar",
            post(publicar),
        )
        .route(
            "/contabilidad/consolidaciones/{id}/cierres/{cierre}/exportar",
            get(exportar),
        )
}

fn resultado(s: &Sesion, destino: &str, id: u64, mensaje: &str) -> Response {
    if s.json {
        Json(json!({"id":id,"message":mensaje,"url":destino})).into_response()
    } else {
        Redirect::to(destino).into_response()
    }
}

async fn indice(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, |db, s| {
        let grupos:Vec<(u64,String,String,String,String)>=db.exec("SELECT g.id,g.codigo,g.nombre,g.moneda,e.razon_social FROM co_consolidaciones g JOIN erp_empresas e ON e.id=g.id_matriz ORDER BY g.codigo",())?;
        let empresas=datos::empresas(db)?;
        if s.json {
            return Ok(Json(json!({"data":grupos,"empresas":empresas})).into_response());
        }
        let (hoy,_) = crate::modulos::panel::infraestructura::fecha(db)?;
        s.pagina(db, "Consolidación financiera", MENU, &vista::indice(&grupos,&empresas,&hoy))
    }).await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, s| {
        let id = datos::crear(db, s.cuenta.usuario.id, &d)?;
        Ok(resultado(
            &s,
            &format!("{RUTA}/{id}"),
            id,
            "Grupo de consolidación guardado.",
        ))
    })
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, s| {
        let g = datos::grupo(db, id, false)?;
        let d = datos::detalle(db, &g)?;
        if s.json {
            return Ok(Json(d).into_response());
        }
        s.pagina(db, "Grupo de consolidación", MENU, &vista::grupo(&g, &d)?)
    })
    .await
}

async fn accion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, accion)): Path<(u64, String)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, s| {
        let actor = s.cuenta.usuario.id;
        let destino = format!("{RUTA}/{id}");
        let registro = db.escritura(|db| {
            let g = datos::grupo(db, id, true)?;
            match accion.as_str() {
                "entidad" => datos::entidad(db, &g, actor, &d),
                "cuenta" => datos::cuenta(db, &g, &d),
                "mapear" => datos::mapear(db, &g, actor, &d),
                "mapear-codigos" => {
                    datos::mapear_codigos(db, &g, actor, datos::id(&d, "id_empresa")?)
                }
                "tasa" => datos::guardar_tasa(db, &g, actor, &d),
                "ajuste" => datos::ajuste(db, &g, actor, &d),
                "conciliar" => datos::conciliar(db, &g, actor, &d),
                "revertir" => datos::revertir(db, &g, actor, &d),
                "cierre" => informe::generar(db, &g, actor, &d),
                _ => Err(Error::Estado(StatusCode::NOT_FOUND)),
            }
        })?;
        let destino = if accion == "cierre" {
            format!("{destino}/cierres/{registro}")
        } else {
            destino
        };
        Ok(resultado(&s, &destino, registro, "Operación registrada."))
    })
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, catalogo)): Path<(u64, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, _| {
        let g = datos::grupo(db, id, false)?;
        let (patron, salto, inicial) =
            selectores::consulta(&q).ok_or(Error::Campo("q", "Revisa la búsqueda."))?;
        let filas = datos::opciones(db, &g, &catalogo, &patron, salto, &q)?;
        Ok(selectores::respuesta_catalogo(filas, inicial))
    })
    .await
}

async fn cierre(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, cierre)): Path<(u64, u64)>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, s| {
        let g = datos::grupo(db, id, false)?;
        let d = informe::consultar(db, &g, cierre)?;
        if s.json {
            return Ok(Json(d).into_response());
        }
        s.pagina(
            db,
            "Estados consolidados",
            MENU,
            &vista::informe(&g, cierre, &d),
        )
    })
    .await
}

async fn publicar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, cierre)): Path<(u64, u64)>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, s| {
        db.escritura(|db| {
            let g = datos::grupo(db, id, true)?;
            informe::publicar(db, &g, cierre, s.cuenta.usuario.id)
        })?;
        Ok(resultado(
            &s,
            &format!("{RUTA}/{id}/cierres/{cierre}"),
            cierre,
            "Estados consolidados publicados.",
        ))
    })
    .await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, cierre)): Path<(u64, u64)>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, false, move |db, _| {
        let g = datos::grupo(db, id, false)?;
        let csv = informe::csv(db, &g, cierre)?;
        Ok((
            [
                (header::CONTENT_TYPE, "text/csv; charset=UTF-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"detalle-consolidado.csv\"",
                ),
            ],
            csv,
        )
            .into_response())
    })
    .await
}
