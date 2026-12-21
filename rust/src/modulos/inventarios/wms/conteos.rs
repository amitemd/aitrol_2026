mod consultas;
mod datos;
mod vista;

use super::{MENU, clave, contexto, permisos, resultado};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error},
        selectores,
    },
    nativo::Estado,
    persistencia::Consulta,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::collections::HashMap;

pub(super) const RUTA: &str = "/inventarios/wms/conteos";
const AJUSTES: &str = "inventarios.ajustes.index";
const CONTABILIDAD: &str = "contabilidad.asientos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
        .route("/inventarios/wms/conteos/crear", get(formulario))
        .route(
            "/inventarios/wms/conteos/opciones/{catalogo}",
            get(opciones),
        )
        .route("/inventarios/wms/conteos/{id}", get(detalle))
        .route("/inventarios/wms/conteos/{id}/encontrado", post(encontrado))
        .route("/inventarios/wms/conteos/{id}/lineas/{linea}", post(contar))
        .route(
            "/inventarios/wms/conteos/{id}/lineas/{linea}/refrescar",
            post(refrescar),
        )
        .route("/inventarios/wms/conteos/{id}/aprobar", post(aprobar))
        .route("/inventarios/wms/conteos/{id}/anular", post(anular))
        .route("/inventarios/wms/conteos/{id}/revertir", post(revertir))
}
async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let c = contexto(&s)?;
            let buscar = q.get("q").map_or("", String::as_str).trim();
            if buscar.chars().count() > 120 {
                return Err(Error::Campo("q", "La búsqueda es demasiado extensa."));
            }
            let pagina = q
                .get("page")
                .and_then(|p| p.parse::<u64>().ok())
                .unwrap_or(1)
                .clamp(1, 1000);
            let mut filas =
                consultas::listado(db, c, &selectores::patron(buscar), (pagina - 1) * 50)?;
            let siguiente = filas.len() > 50;
            filas.truncate(50);
            if s.json {
                return Ok(
                    Json(json!({"data":filas,"page":pagina,"more":siguiente})).into_response()
                );
            }
            s.pagina(
                db,
                "Conteos cíclicos",
                MENU,
                &vista::listado(
                    &filas,
                    buscar,
                    pagina,
                    siguiente,
                    s.cuenta.permiso(MENU, "escribir"),
                ),
            )
        },
    )
    .await
}
async fn formulario(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            contexto(&s)?;
            s.pagina(db, "Nuevo conteo", MENU, &vista::formulario(&clave()?))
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
        Acceso::Operativo(MENU, "escribir"),
        true,
        move |db, s| {
            let periodo = s.periodo(db)?;
            let (id, creado) = datos::crear(db, contexto(&s)?, periodo, &d)?;
            Ok(resultado(
                &s,
                id,
                creado,
                &format!("{RUTA}/{id}"),
                "Conteo creado con la existencia de referencia.",
            ))
        },
    )
    .await
}
async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let c=contexto(&s)?;let p=datos::conteo(db,c,id,false)?;
        let bodega:String=db.exec_first("SELECT nombre FROM inv_bodegas WHERE id_empresa=? AND id=?",(c.empresa,p.bodega))?.ok_or(Error::Base)?;
        let ubicaciones:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND (?=0 OR id=?) ORDER BY codigo",(c.empresa,p.bodega,p.ubicacion.unwrap_or(0),p.ubicacion.unwrap_or(0)))?;
        let filas=consultas::lineas(db,c,id)?;let eventos=consultas::eventos(db,c,id)?;
        if s.json{return Ok(Json(json!({"data":{"id":id,"numero":p.numero,"fecha":p.fecha,"estado":p.estado,"bodega":bodega,"id_bodega":p.bodega,"id_ubicacion":p.ubicacion,"motivo":p.motivo},"lineas":filas.iter().map(consultas::json_linea).collect::<Vec<_>>(),"eventos":eventos})).into_response());}
        let d=vista::Detalle{p:&p,bodega:&bodega,ubicaciones:&ubicaciones,filas:&filas,eventos:&eventos,actualizar:s.cuenta.permiso(MENU,"actualizar"),aprobar:s.cuenta.permiso(AJUSTES,"escribir")&&s.cuenta.permiso(CONTABILIDAD,"escribir"),revertir:s.cuenta.permiso(AJUSTES,"eliminar")&&s.cuenta.permiso(CONTABILIDAD,"actualizar")};
        s.pagina(db,"Conteo físico",MENU,&vista::detalle(d))
    }).await
}
async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let c = contexto(&s)?;
            let (patron, salto, inicial) =
                selectores::consulta(&q).ok_or(Error::Campo("q", "Revisa la búsqueda."))?;
            Ok(selectores::respuesta_catalogo(
                consultas::opciones(db, c, &catalogo, &patron, salto)?,
                inicial,
            ))
        },
    )
    .await
}
async fn encontrado(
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
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            let (registro, creado) = datos::encontrado(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Posición añadida al conteo.",
            ))
        },
    )
    .await
}
async fn contar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, linea)): Path<(u64, u64)>,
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
            datos::contar(db, contexto(&s)?, id, linea, &d)?;
            Ok(resultado(
                &s,
                linea,
                false,
                &format!("{RUTA}/{id}"),
                "Cantidad física registrada.",
            ))
        },
    )
    .await
}
async fn refrescar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, linea)): Path<(u64, u64)>,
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
            datos::refrescar(db, contexto(&s)?, id, linea, &d)?;
            Ok(resultado(
                &s,
                linea,
                false,
                &format!("{RUTA}/{id}"),
                "Referencia actualizada. Realiza el recuento.",
            ))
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
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            permisos(&s, AJUSTES, "escribir")?;
            permisos(&s, CONTABILIDAD, "escribir")?;
            let periodo = s.periodo(db)?;
            datos::aprobar(db, contexto(&s)?, periodo, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/{id}"),
                "Conteo aprobado y diferencias contabilizadas.",
            ))
        },
    )
    .await
}
async fn anular(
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
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            datos::anular(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/{id}"),
                "Conteo anulado.",
            ))
        },
    )
    .await
}
async fn revertir(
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
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            permisos(&s, AJUSTES, "eliminar")?;
            permisos(&s, CONTABILIDAD, "actualizar")?;
            let periodo = s.periodo(db)?;
            datos::revertir(db, contexto(&s)?, periodo, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/{id}"),
                "Conteo y asientos revertidos.",
            ))
        },
    )
    .await
}
