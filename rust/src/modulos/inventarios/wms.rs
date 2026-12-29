mod consultas;
mod conteos;
mod datos;
mod existencias;
mod pedidos;
pub(in crate::modulos) use pedidos::COTIZACION_DISPONIBLE;
mod vista;

use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        selectores,
    },
    nativo::Estado,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use datos::Contexto;
pub(in crate::modulos) use existencias::{
    Movimiento, ajuste_fisico, disponibilidad_en_bodega, disponibilidad_sql, entrada, salida,
    salida_origenes, salida_reservada,
};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(super) const RUTA: &str = "/inventarios/wms";
const MENU: &str = "inventarios.wms.index";
const PRODUCTOS: &str = "inventarios.productos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice))
        .route(
            "/inventarios/wms/productos/activar",
            get(formulario_producto),
        )
        .route("/inventarios/wms/productos", post(activar))
        .route(
            "/inventarios/wms/ubicaciones/crear",
            get(formulario_ubicacion),
        )
        .route("/inventarios/wms/ubicaciones", post(crear_ubicacion))
        .route("/inventarios/wms/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/wms/pendientes/{id}",
            get(formulario_asignar).post(asignar),
        )
        .route(
            "/inventarios/wms/existencias/{id}",
            get(formulario_reubicar).post(reubicar),
        )
        .route("/inventarios/wms/trazas/{id}", get(traza).post(bloqueo))
        .merge(pedidos::rutas())
        .merge(conteos::rutas())
}

fn contexto(s: &Sesion) -> Result<Contexto, Error> {
    Ok(Contexto {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        usuario: s.cuenta.usuario.id,
    })
}
fn permisos(s: &Sesion, opcion: &str, accion: &str) -> Result<(), Error> {
    if !s.cuenta.permiso(opcion, accion) {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}
fn clave() -> Result<String, Error> {
    crate::modulos::configuracion::importaciones::identificador().ok_or(Error::Base)
}
fn resultado(s: &Sesion, id: u64, creado: bool, destino: &str, mensaje: &str) -> Response {
    if s.json {
        (
            if creado {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id,"url":destino},"message":mensaje})),
        )
            .into_response()
    } else {
        Redirect::to(destino).into_response()
    }
}
async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let c=contexto(&s)?;
        let tab=q.get("vista").map_or("conciliacion",String::as_str);
        let buscar=q.get("q").map_or("",String::as_str).trim();
        if buscar.chars().count()>120{return Err(Error::Campo("q","La búsqueda es demasiado extensa."));}
        let patron=selectores::patron(buscar);
        let pagina=q.get("page").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,1000);
        let salto=(pagina-1)*50;
        let mut filas:Vec<Value>=match tab{
            "pendientes"=>consultas::pendientes(db,c,&patron,salto)?.iter().map(consultas::json_pendiente).collect(),
            "existencias"=>consultas::existencias(db,c,&patron,salto)?.iter().map(consultas::json_existencia).collect(),
            "ubicaciones"=>consultas::ubicaciones(db,c,&patron,salto)?.into_iter().map(|(id,bodega,codigo,nombre,tipo,activa)|json!({"id":id,"bodega":bodega,"codigo":codigo,"nombre":nombre,"tipo":tipo,"activa":activa})).collect(),
            "conciliacion"=>consultas::conciliacion(db,c,&patron,salto)?.into_iter().map(|(producto_id,bodega_id,producto,bodega,kardex,ubicada,pendiente,disponible,reservada,costo)|json!({"id_producto":producto_id,"id_bodega":bodega_id,"producto":producto,"bodega":bodega,"kardex":kardex,"ubicada":ubicada,"pendiente":pendiente,"disponible":disponible,"reservada":reservada,"valor":crate::modulos::comercial::movimientos::valor(kardex,costo),"diferencia":kardex as i64-ubicada as i64-pendiente as i64})).collect(),
            _=>return Err(Error::Campo("vista","Selecciona una vista válida.")),
        };
        let siguiente=filas.len()>50;filas.truncate(50);
        if s.json{return Ok(Json(json!({"data":filas,"page":pagina,"more":siguiente})).into_response());}
        s.pagina(db,"Gestión de almacenes",MENU,&vista::listado(tab,buscar,pagina,&filas,siguiente,s.cuenta.permiso(MENU,"escribir"),s.cuenta.permiso(MENU,"actualizar")))
    }).await
}
async fn formulario_producto(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            contexto(&s)?;
            permisos(&s, PRODUCTOS, "actualizar")?;
            s.pagina(db, "Activar trazabilidad", MENU, &vista::activar())
        },
    )
    .await
}
async fn formulario_ubicacion(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            contexto(&s)?;
            s.pagina(db, "Nueva ubicación", MENU, &vista::ubicacion())
        },
    )
    .await
}
async fn activar(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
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
            permisos(&s, PRODUCTOS, "actualizar")?;
            let (id, creado) = datos::activar(db, contexto(&s)?, &d)?;
            Ok(resultado(
                &s,
                id,
                creado,
                &format!("{RUTA}?vista=pendientes"),
                "Trazabilidad activada. Identifica las existencias pendientes.",
            ))
        },
    )
    .await
}
async fn crear_ubicacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    req: Request,
) -> Response {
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
            let (id, creado) = datos::crear_ubicacion(db, contexto(&s)?, &d)?;
            Ok(resultado(
                &s,
                id,
                creado,
                &format!("{RUTA}?vista=ubicaciones"),
                "Ubicación registrada.",
            ))
        },
    )
    .await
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
            let (patron, salto, inicial) = selectores::consulta(&q)
                .ok_or(Error::Campo("q", "Revisa los datos de búsqueda."))?;
            Ok(selectores::respuesta_catalogo(
                consultas::opciones(db, c, &catalogo, &patron, salto)?,
                inicial,
            ))
        },
    )
    .await
}
async fn formulario_asignar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        false,
        move |db, s| {
            let c = contexto(&s)?;
            let p = consultas::pendiente(db, c, id)?;
            if p.8 == 0 || p.10 {
                return Err(Error::Conflicto(
                    "El ingreso aún está en tránsito o ya está completamente ubicado.",
                ));
            }
            let ubicaciones = consultas::ubicaciones_bodega(db, c, p.2)?;
            s.pagina(
                db,
                "Identificar ingreso",
                MENU,
                &vista::asignar(&p, &ubicaciones, &clave()?),
            )
        },
    )
    .await
}
async fn asignar(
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
            let (registro, creado) = datos::asignar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}?vista=pendientes"),
                "Unidades identificadas y ubicadas.",
            ))
        },
    )
    .await
}
async fn formulario_reubicar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        false,
        move |db, s| {
            let c = contexto(&s)?;
            let p = consultas::existencia(db, c, id)?;
            if p.9 == 0 {
                return Err(Error::Conflicto("La posición de origen no tiene unidades."));
            }
            let ubicaciones = consultas::ubicaciones_bodega(db, c, p.3)?;
            s.pagina(
                db,
                "Reubicar existencia",
                MENU,
                &vista::reubicar(&p, &ubicaciones, &clave()?),
            )
        },
    )
    .await
}
async fn reubicar(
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
            let (registro, creado) = datos::trasladar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}?vista=existencias"),
                "Ubicación actualizada.",
            ))
        },
    )
    .await
}
async fn traza(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let (info,historial)=consultas::historial(db,contexto(&s)?,id)?;
        if s.json{return Ok(Json(json!({"data":{"id":id,"producto":info.0,"codigo":info.1,"caducidad":info.2,"bloqueada":info.3},"movimientos":historial})).into_response());}
        s.pagina(db,"Trazabilidad",MENU,&vista::traza(id,&info,&historial,s.cuenta.permiso(MENU,"actualizar")&&s.cuenta.permiso(PRODUCTOS,"actualizar")))
    }).await
}
async fn bloqueo(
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
            permisos(&s, PRODUCTOS, "actualizar")?;
            datos::cambiar_bloqueo(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/trazas/{id}"),
                "Estado de calidad actualizado.",
            ))
        },
    )
    .await
}
