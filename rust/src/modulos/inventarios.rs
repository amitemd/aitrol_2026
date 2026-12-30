use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error, Sesion},
    nativo::Estado,
    persistencia::Consulta,
};

pub(super) mod consultas;
pub(super) mod catalogos;
pub(super) mod productos;
mod guia_emision;
pub(in crate::modulos) use guia_emision::ejemplo_certificacion as guia_certificacion;
pub(in crate::modulos) mod guia_estado;
pub(in crate::modulos) mod guia_pdf;
mod guias;
mod traslados;
mod vista;
mod reposicion;
mod planificacion;
mod operaciones_api;
pub(in crate::modulos) mod wms;

use traslados::{Contexto, Retorno, Traslado};

pub const TRANSFERENCIAS: &str = "/inventarios/transferencias";
pub const MOVIMIENTOS: &str = "/inventarios/movimientos";
pub const AJUSTES: &str = "/inventarios/ajustes";
const MENU: &str = "inventarios.transferencias.index";
const PERMISO: &str = "inventarios.movimientos.index";
const CONTABILIDAD: &str = "contabilidad.asientos.index";

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(TRANSFERENCIAS, get(transferencias))
        .route(MOVIMIENTOS, get(movimientos).post(registrar))
        .route(AJUSTES, get(ajustes).post(registrar_ajuste))
        .route("/inventarios/ajustes/crear", get(crear_ajuste))
        .route("/inventarios/ajustes/{registro}", get(detalle_ajuste))
        .merge(consultas::rutas())
        .merge(reposicion::rutas())
        .merge(planificacion::rutas())
        .merge(wms::rutas())
        .merge(crate::modulos::comercial::fabricacion::rutas())
        .merge(catalogos::rutas())
        .route("/inventarios/movimientos/crear", get(crear))
        .route(
            "/inventarios/movimientos/opciones/{catalogo}",
            get(opciones),
        )
        .route("/inventarios/movimientos/{registro}", get(detalle))
        .route(
            "/inventarios/movimientos/{registro}/recepcion",
            post(recibir),
        )
        .route(
            "/inventarios/movimientos/{registro}/reversion",
            post(revertir),
        )
        .route(
            "/inventarios/movimientos/{registro}/guia-remision",
            get(guias::detalle).post(guia_emision::guardar),
        )
        .route(
            "/ventas/documentos/{registro}/guia-remision",
            get(guia_emision::formulario_venta).post(guia_emision::guardar_venta),
        )
        .route(
            "/compras/notas-credito/{registro}/guia-remision",
            get(guia_emision::formulario_devolucion).post(guia_emision::guardar_devolucion),
        )
        .route(
            "/inventarios/movimientos/{registro}/guia-remision/archivo/{archivo}",
            get(guias::archivo),
        )
        .route(
            "/inventarios/movimientos/{registro}/guia-remision/estado",
            get(guia_estado::detalle),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
        .merge(productos::rutas())
        .merge(operaciones_api::rutas())
}

fn contexto(sesion: &Sesion) -> Result<Contexto, Error> {
    Ok(Contexto {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
        actor: sesion.cuenta.usuario.id,
    })
}

fn id(registro: &str) -> Result<u64, Error> {
    registro
        .parse()
        .ok()
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn transferencias(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    indice(estado, headers, filtros, vista::Seccion::Transferencias).await
}

async fn movimientos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    indice(estado, headers, filtros, vista::Seccion::Movimientos).await
}

async fn ajustes(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    indice(estado, headers, filtros, vista::Seccion::Ajustes).await
}

async fn indice(
    estado: Estado,
    headers: HeaderMap,
    filtros: HashMap<String, String>,
    seccion: vista::Seccion,
) -> Response {
    let (titulo, menu, permiso) = seccion.presentacion();
    let visita = headers.contains_key("x-inertia");
    let vigente = headers.get("x-inertia-version")
        .is_none_or(|v| v == super::configuracion::vista::VERSION);
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(permiso, "leer"),
        false,
        move |db, sesion| {
            let contexto = contexto(&sesion)?;
            let periodo = sesion.periodo(db)?;
            let (mut html, tabla) = vista::indice(
                db,
                contexto,
                &filtros,
                periodo,
                seccion,
                sesion.cuenta.permiso(permiso, "escribir"),
            )?;
            let ruta = seccion.ruta();
            if visita {
                return Ok(respuesta_inventario(ruta, &filtros, tabla, vigente && sesion.inertia_inventarios));
            }
            html.push_str(&tabla);
            html.push_str("</div>");
            if sesion.inertia_inventarios {
                super::configuracion::vista::montar_administracion(&mut html, "Inventario", ruta);
            }
            let mut respuesta = sesion.pagina(db, titulo, menu, &html)?;
            cabeceras_inventario(&mut respuesta);
            Ok(respuesta)
        },
    )
    .await
}

fn cabeceras_inventario(respuesta: &mut Response) {
    use axum::http::HeaderValue;
    respuesta.headers_mut().append("vary", HeaderValue::from_static("X-Inertia"));
    respuesta.headers_mut().insert("cache-control", HeaderValue::from_static("private, no-store"));
}

fn respuesta_inventario(ruta: &str, filtros: &HashMap<String, String>, tabla: String, activo: bool) -> Response {
    let mut url = ruta.to_owned();
    for clave in ["q", "desde", "hasta", "estado_guia", "id_producto", "id_bodega", "page"] {
        if let Some(valor) = filtros.get(clave).filter(|v| !v.is_empty()) {
            url.push(if url.len() == ruta.len() { '?' } else { '&' });
            url.push_str(clave);
            url.push('=');
            url.push_str(&vista::url(valor));
        }
    }
    let mut respuesta = if activo {
        ([("x-inertia", "true")], Json(json!({
            "component": "Administracion/Inventario",
            "version": super::configuracion::vista::VERSION,
            "url": url, "props": {"ruta": ruta, "tabla": tabla, "errors": {}}
        }))).into_response()
    } else {
        (StatusCode::CONFLICT, [("x-inertia-location", url)]).into_response()
    };
    cabeceras_inventario(&mut respuesta);
    respuesta
}

#[tokio::test]
async fn visitas_conservan_filtros_y_recargan_si_inertia_se_desactiva() {
    let filtros = HashMap::from([
        ("q".into(), "A&B".into()), ("id_bodega".into(), "8".into()),
        ("estado_guia".into(), "SIN_GUIA".into()), ("page".into(), "2".into()),
    ]);
    let url = format!("{TRANSFERENCIAS}?q=A%26B&estado_guia=SIN_GUIA&id_bodega=8&page=2");
    let respuesta = respuesta_inventario(TRANSFERENCIAS, &filtros, "filas".into(), true);
    assert_eq!(respuesta.headers()["x-inertia"], "true");
    assert_eq!(respuesta.headers()["cache-control"], "private, no-store");
    let cuerpo = axum::body::to_bytes(respuesta.into_body(), 4096).await.unwrap();
    let pagina: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
    assert_eq!(pagina["url"], url);
    assert_eq!(pagina["component"], "Administracion/Inventario");
    assert_eq!(pagina["props"]["tabla"], "filas");
    let recarga = respuesta_inventario(TRANSFERENCIAS, &filtros, "filas".into(), false);
    assert_eq!(recarga.status(), StatusCode::CONFLICT);
    assert_eq!(recarga.headers()["x-inertia-location"], url.as_str());
}

async fn detalle_ajuste(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
) -> Response {
    let (titulo, menu, permiso) = vista::Seccion::Ajustes.presentacion();
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let contexto = contexto(&sesion)?;
        let id = id(&registro)?;
        let existe = db.exec_first::<u64,_>("SELECT o.id FROM inv_operaciones o JOIN inv_bodegas b
            ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega WHERE o.id_empresa=? AND b.id_sucursal=?
            AND o.id=? AND o.tipo IN ('ajuste_entrada','ajuste_salida')",(contexto.empresa,contexto.sucursal,id))?;
        if existe.is_none() {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        let html = vista::detalle(db,contexto,id,false,false,sesion.cuenta.permiso(CONTABILIDAD,"leer"),false)?;
        sesion.pagina(db,titulo,menu,&html)
    }).await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        false,
        move |db, sesion| {
            let tipo=q.get("tipo").map(String::as_str).unwrap_or("transferencia");
            if tipo=="transferencia" {
                let html = vista::crear(sesion.cuenta.permiso(CONTABILIDAD, "escribir"))?;
                sesion.pagina(db, "Nueva transferencia", MENU, &html)
            } else {
                let html=vista::crear_directo(tipo,false)?;
                sesion.pagina(db,"Nuevo movimiento",PERMISO,&html)
            }
        },
    )
    .await
}

async fn crear_ajuste(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo("inventarios.ajustes.index","escribir"),false,move |db,sesion|{
        let tipo=q.get("tipo").map(String::as_str).unwrap_or("ajuste_entrada");
        let html=vista::crear_directo(tipo,true)?;
        sesion.pagina(db,"Nuevo ajuste","inventarios.ajustes.index",&html)
    }).await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::OperativoAlguno(PERMISO, &["leer", "escribir"]), false, move |db, sesion| {
        let contexto = contexto(&sesion)?;
        let consulta = filtros.get("q").map(|q| q.trim()).unwrap_or_default();
        if consulta.chars().count() > 120 || consulta.contains('\0') {
            return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
        }
        let pagina = vista::pagina(&filtros)?;
        let patron = format!("%{}%", consulta.to_lowercase());
        let limite = vista::POR_PAGINA + 1;
        let desplazamiento = (pagina - 1) * vista::POR_PAGINA;
        let filas: Vec<(u64, String, String)> = match catalogo.as_str() {
            "productos" => db.exec("SELECT id,codigo,nombre FROM inv_productos
                WHERE id_empresa=? AND activo AND tipo_producto='producto'
                AND (LOWER(codigo) LIKE ? OR LOWER(nombre) LIKE ? OR LOWER(codigo_barras) LIKE ?)
                ORDER BY nombre,id LIMIT ? OFFSET ?", (contexto.empresa, &patron, &patron, &patron, limite, desplazamiento))?,
            "bodegas" => db.exec("SELECT b.id,b.codigo,CONCAT(b.nombre,' · ',s.nombre) FROM inv_bodegas b
                JOIN erp_sucursales s ON s.id_empresa=b.id_empresa AND s.id=b.id_sucursal
                WHERE b.id_empresa=? AND b.activo AND (? OR b.id_sucursal=?)
                AND (LOWER(b.codigo) LIKE ? OR LOWER(b.nombre) LIKE ? OR LOWER(s.nombre) LIKE ?)
                ORDER BY b.nombre,b.id LIMIT ? OFFSET ?", (contexto.empresa,
                    filtros.get("toda_empresa").is_some_and(|v| matches!(v.as_str(), "1" | "true")), contexto.sucursal,
                    &patron, &patron, &patron, limite, desplazamiento))?,
            "cuentas" if sesion.cuenta.permiso(CONTABILIDAD, "escribir") =>
                db.exec("SELECT id,codigo,nombre FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar
                    AND clase='activo' AND NOT efectivo AND (LOWER(codigo) LIKE ? OR LOWER(nombre) LIKE ?)
                    ORDER BY codigo,id LIMIT ? OFFSET ?", (contexto.empresa, &patron, &patron, limite, desplazamiento))?,
            "cuentas" => return Err(Error::Estado(StatusCode::FORBIDDEN)),
            _ => return Err(Error::Estado(StatusCode::NOT_FOUND)),
        };
        let mas = filas.len() > vista::POR_PAGINA as usize;
        let resultados: Vec<_> = filas.into_iter().take(vista::POR_PAGINA as usize)
            .map(|(id, codigo, nombre)| json!({"id":id,"text":format!("{codigo} · {nombre}")})).collect();
        Ok(Json(json!({"results":resultados,"pagination":{"more":mas}})).into_response())
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, sesion| {
            let contexto = contexto(&sesion)?;
            let html = vista::detalle(
                db,
                contexto,
                id(&registro)?,
                sesion.cuenta.permiso(PERMISO, "actualizar"),
                sesion.cuenta.permiso(PERMISO, "eliminar"),
                sesion.cuenta.permiso(CONTABILIDAD, "leer"),
                sesion.cuenta.permiso(PERMISO, "escribir"),
            )?;
            sesion.pagina(db, "Movimiento de inventario", MENU, &html)
        },
    )
    .await
}

async fn registrar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    registrar_web(estado, headers, request, false).await
}

async fn registrar_ajuste(State(estado):State<Estado>,headers:HeaderMap,request:Request)->Response {
    registrar_web(estado,headers,request,true).await
}

async fn registrar_web(estado: Estado, headers: HeaderMap, request: Request, ajuste: bool) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(if ajuste {"inventarios.ajustes.index"}else{PERMISO}, "escribir"),
        true,
        move |db, sesion| {
            let contexto = contexto(&sesion)?;
            let (id, repetida, asiento_traslado) = if datos["tipo"]=="transferencia" && !ajuste {
                let traslado=Traslado::validar(&datos)?;
                if traslado.cuentas.is_some() && !sesion.cuenta.permiso(CONTABILIDAD,"escribir") {return Err(Error::Estado(StatusCode::FORBIDDEN));}
                let (id,repetida)=traslados::registrar(db,contexto,&traslado)?;
                (id,repetida,traslado.cuentas.is_some())
            }else{
                let (id,repetida)=traslados::registrar_directo(db,contexto,&datos,ajuste)?;
                (id,repetida,false)
            };
            let mensaje = if repetida {
                "La operación ya estaba registrada."
            } else if asiento_traslado {
                "Transferencia y asiento registrados."
            } else {
                "Operación registrada en Kardex."
            };
            Ok(if sesion.json {
                (
                    if repetida {
                        StatusCode::OK
                    } else {
                        StatusCode::CREATED
                    },
                    Json(json!({"message":mensaje,"data":{"id":id}})),
                )
                    .into_response()
            } else {
                Redirect::to(if ajuste{AJUSTES}else{MOVIMIENTOS}).into_response()
            })
        },
    )
    .await
}

async fn recibir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    seguimiento(estado, headers, registro, request, false).await
}

async fn revertir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    seguimiento(estado, headers, registro, request, true).await
}

async fn seguimiento(
    estado: Estado,
    headers: HeaderMap,
    registro: String,
    request: Request,
    reversion: bool,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        true,
        move |db, sesion| {
            let permiso = if reversion { "eliminar" } else { "actualizar" };
            if !sesion.cuenta.permiso(PERMISO, permiso) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let id = id(&registro)?;
            let contexto = contexto(&sesion)?;
            let mensaje = if reversion {
                traslados::revertir(db, contexto, id, Retorno::validar(&datos)?)?;
                "Reversión registrada en inventario."
            } else {
                traslados::recibir(db, contexto, id, &datos)?;
                "Recepción registrada."
            };
            let url = format!("{MOVIMIENTOS}/{id}");
            Ok(if sesion.json {
                Json(json!({"message": mensaje, "modalUrl": url, "actualizarListado": true}))
                    .into_response()
            } else {
                Redirect::to(&url).into_response()
            })
        },
    )
    .await
}

#[cfg(test)]
pub(crate) mod pruebas;
