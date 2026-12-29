mod consultas;
mod cotizacion;
mod datos;
mod preparacion;
mod vista;
pub(in crate::modulos) use cotizacion::DISPONIBLE as COTIZACION_DISPONIBLE;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::collections::HashMap;

use super::{MENU, clave, contexto, permisos, resultado};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error},
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::Consulta,
};

pub(super) const RUTA: &str = "/inventarios/wms/pedidos";
const VENTAS: &str = "ventas.documentos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
        .route("/inventarios/wms/pedidos/crear", get(formulario))
        .route(
            "/inventarios/wms/pedidos/opciones/{catalogo}",
            get(opciones),
        )
        .route("/inventarios/wms/pedidos/{id}", get(detalle))
        .route("/inventarios/wms/pedidos/{id}/partidas", post(partida))
        .route("/inventarios/wms/pedidos/{id}/confirmar", post(confirmar))
        .route("/inventarios/wms/pedidos/{id}/cancelar", post(cancelar))
        .route("/inventarios/wms/pedidos/{id}/reservar", post(reservar))
        .route(
            "/inventarios/wms/pedidos/{id}/reservas/{registro}/recoger",
            post(recoger),
        )
        .route(
            "/inventarios/wms/pedidos/{id}/reservas/{registro}/ajustar",
            post(ajustar),
        )
        .route("/inventarios/wms/pedidos/{id}/paquetes", post(empacar))
        .route(
            "/inventarios/wms/pedidos/{id}/paquetes/{registro}/anular",
            post(anular_paquete),
        )
        .route(
            "/inventarios/wms/pedidos/{id}/paquetes/{registro}/despachar",
            post(despachar),
        )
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
                "Pedidos y despachos",
                MENU,
                &vista::listado(
                    &filas,
                    buscar,
                    pagina,
                    siguiente,
                    s.cuenta.permiso(MENU, "escribir") && s.cuenta.permiso(VENTAS, "escribir"),
                ),
            )
        },
    )
    .await
}

async fn formulario(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            let c = contexto(&s)?;
            permisos(&s, VENTAS, "escribir")?;
            let (hoy, _) = fecha(db)?;
            let puede_cotizar = s.cuenta.permiso(cotizacion::PERMISO, "leer");
            let origen = if let Some(id) = q.get("id_cotizacion") {
                permisos(&s, cotizacion::PERMISO, "leer")?;
                let id = id.parse::<u64>().ok().filter(|i| *i > 0 && *i <= i64::MAX as u64)
                    .ok_or(Error::Campo("id_cotizacion","Cotización inválida."))?;
                Some(cotizacion::previa(db, c, id, &hoy)?)
            } else { None };
            s.pagina(
                db,
                "Nuevo pedido",
                MENU,
                &vista::formulario(&hoy, &clave()?, puede_cotizar, origen.as_ref()),
            )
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
            permisos(&s, VENTAS, "escribir")?;
            if !d["id_cotizacion"].is_null() && d["id_cotizacion"].as_str() != Some("") {
                permisos(&s, cotizacion::PERMISO, "leer")?;
            }
            let periodo = s.periodo(db)?;
            let (id, creado) = datos::crear(db, contexto(&s)?, periodo, &d)?;
            Ok(resultado(
                &s,
                id,
                creado,
                &format!("{RUTA}/{id}"),
                "Pedido registrado.",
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
        let c=contexto(&s)?;let p=datos::pedido(db,c,id,false)?;
        let cliente:String=db.exec_first("SELECT CONCAT(n.identificacion,' · ',n.nombre) FROM erp_clientes c JOIN personas n ON n.id=c.id_persona WHERE c.id_empresa=? AND c.id=?",(c.empresa,p.cliente))?.ok_or(Error::Base)?;
        let bodega:String=db.exec_first("SELECT nombre FROM inv_bodegas WHERE id_empresa=? AND id=?",(c.empresa,p.bodega))?.ok_or(Error::Base)?;
        let partidas=consultas::partidas(db,c,id)?;let reservas=consultas::reservas(db,c,id)?;let paquetes=consultas::paquetes(db,c,id)?;let eventos=consultas::eventos(db,c,id)?;
        if s.json{return Ok(Json(json!({"data":{"id":p.id,"numero":p.numero,"estado":p.estado,"fecha":p.fecha,"id_cliente":p.cliente,"cliente":cliente,"id_bodega":p.bodega,"bodega":bodega,"cotizacion":p.cotizacion,"id_proyecto":p.proyecto,"observacion":p.observacion},"partidas":partidas.iter().map(consultas::Partida::json).collect::<Vec<_>>(),"reservas":reservas.iter().map(consultas::Reserva::json).collect::<Vec<_>>(),"paquetes":paquetes,"eventos":eventos})).into_response());}
        let d=vista::Detalle{p:&p,cliente:&cliente,bodega:&bodega,partidas:&partidas,reservas:&reservas,paquetes:&paquetes,eventos:&eventos,actualizar:s.cuenta.permiso(MENU,"actualizar"),vender:s.cuenta.permiso(VENTAS,"escribir")};
        s.pagina(db,"Pedido y preparación",MENU,&vista::detalle(d,s.cuenta.permiso(cotizacion::PERMISO,"leer"))?)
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
            if catalogo == "cotizaciones" {
                permisos(&s,cotizacion::PERMISO,"leer")?;
            }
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

async fn partida(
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
            permisos(&s, VENTAS, "escribir")?;
            let (registro, creado) = datos::agregar_partida(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Partida registrada.",
            ))
        },
    )
    .await
}

async fn confirmar(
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
            permisos(&s, VENTAS, "escribir")?;
            datos::confirmar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/{id}"),
                "Pedido confirmado.",
            ))
        },
    )
    .await
}

async fn cancelar(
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
            permisos(&s, VENTAS, "actualizar")?;
            datos::cancelar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                id,
                false,
                &format!("{RUTA}/{id}"),
                "Pedido cancelado y reservas liberadas.",
            ))
        },
    )
    .await
}

async fn reservar(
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
            let (registro, creado) = preparacion::reservar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Existencias reservadas.",
            ))
        },
    )
    .await
}

async fn recoger(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            let (registro, creado) = preparacion::recoger(db, contexto(&s)?, id, registro, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Recogida registrada.",
            ))
        },
    )
    .await
}

async fn ajustar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            let (registro, creado) =
                preparacion::ajustar_reserva(db, contexto(&s)?, id, registro, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Reserva actualizada.",
            ))
        },
    )
    .await
}

async fn empacar(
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
            let (registro, creado) = preparacion::empacar(db, contexto(&s)?, id, &d)?;
            Ok(resultado(
                &s,
                registro,
                creado,
                &format!("{RUTA}/{id}"),
                "Paquete registrado.",
            ))
        },
    )
    .await
}

async fn anular_paquete(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            preparacion::anular_paquete(db, contexto(&s)?, id, registro, &d)?;
            Ok(resultado(
                &s,
                registro,
                false,
                &format!("{RUTA}/{id}"),
                "Paquete anulado.",
            ))
        },
    )
    .await
}

async fn despachar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
    req: Request,
) -> Response {
    let fiscal = estado.fiscal;
    let raiz = estado.raiz_proyecto.clone();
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
            permisos(&s, VENTAS, "escribir")?;
            let periodo = s.periodo(db)?;
            let (factura, creada) = preparacion::despachar(
                db,
                contexto(&s)?,
                periodo,
                id,
                registro,
                &d,
                fiscal,
                &raiz,
            )?;
            Ok(resultado(
                &s,
                factura,
                creada,
                &format!("{RUTA}/{id}"),
                "Despacho y factura registrados con inventario y contabilidad.",
            ))
        },
    )
    .await
}
