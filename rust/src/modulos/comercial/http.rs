use crate::persistencia::{Conexion, Consulta};
use aitrol::accesos::{ContextoAutorizado, Credencial, SucursalActiva};
pub(crate) use aitrol::fiscal::fecha_iso_valida as fecha_valida;
use axum::{
    Json,
    extract::{DefaultBodyLimit, FromRequest, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

use super::{
    anulacion, aplicacion, compra, cotejo,
    dominio::{Ambito, Filtros, FiltrosCompras, Registro},
    devolucion, mysql as persistencia, retencion, venta, vista,
};
use crate::modulos::configuracion::listados::{cabeceras_listado, respuesta_listado};
use crate::{
    modulos::panel::{infraestructura as panel, presentacion::shell},
    nativo::{Estado, datos_web, error_json, espera_json, host_valido, id_sesion, idioma, origen_valido, redireccion_web},
};

pub fn rutas() -> axum::Router<Estado> {
    [
        ("/ventas/documentos", Registro::Venta),
        ("/compras/documentos", Registro::Compra),
        ("/ventas/retenciones", Registro::RetencionVenta),
        ("/compras/retenciones", Registro::RetencionCompra),
        ("/ventas/cotizaciones", Registro::CotizacionVenta),
        ("/ventas/notas-credito", Registro::NotaCreditoVenta),
        ("/ventas/notas-debito", Registro::NotaDebitoVenta),
        ("/compras/ordenes-compra", Registro::OrdenCompra),
        ("/compras/notas-credito", Registro::NotaCreditoCompra),
        ("/compras/notas-debito", Registro::NotaDebitoCompra),
    ]
    .into_iter()
    .fold(axum::Router::new(), |router, (ruta, registro)| {
        router
            .route(
                ruta,
                axum::routing::get(
                    move |State(estado): State<Estado>,
                          headers: HeaderMap,
                          Query(q): Query<HashMap<String, String>>| {
                        atender(estado, headers, registro, ruta, Peticion::Listado(q))
                    },
                ),
            )
            .route(
                &format!("{ruta}/{{id}}"),
                axum::routing::get(
                    move |State(estado): State<Estado>,
                          headers: HeaderMap,
                          Query(q): Query<HashMap<String, String>>,
                          Path(id): Path<String>| async move {
                        let Some(id) = id_documento(&id) else {
                            return StatusCode::NOT_FOUND.into_response();
                        };
                        let respaldo = matches!(registro, Registro::Compra)
                            && q.get("respaldo").is_some_and(|valor| matches!(valor.as_str(), "1" | "true" | "on" | "yes"));
                        atender(estado, headers, registro, ruta, Peticion::Detalle(id, respaldo)).await
                    },
                ),
            )
    })
    .merge(rutas_archivo_directorios())
    .merge(super::cartera_proveedores::rutas())
    .merge(super::reportes_web::rutas())
    .merge(super::api_documentos::rutas())
    .merge(super::terceros::rutas())
    .merge(super::electronicos::rutas())
    .merge(super::nota_credito::rutas())
    .merge(super::nota_debito::rutas())
    .merge(super::devolucion::rutas())
    .merge(super::nota_credito_recibida::rutas())
    .merge(super::pos::rutas())
    .merge(super::recurrencias::rutas())
    .merge(super::cotizaciones::rutas())
    .route("/ventas/cotizaciones/{id}/anular", get(formulario_anulacion_cotizacion).post(anular_cotizacion).layer(DefaultBodyLimit::max(4096)))
    .route("/compras/retenciones/crear", get(formulario_retencion))
    .route("/compras/retenciones/opciones/{catalogo}", get(opciones_retencion))
    .route("/compras/retenciones/catalogo", get(catalogo_retenciones))
    .route("/compras/retenciones/{id}/xml", get(xml_retencion))
    .route("/compras/retenciones/{id}/anular", get(formulario_anulacion_retencion).post(anular_retencion).layer(DefaultBodyLimit::max(4096)))
    .route("/compras/retenciones", post(guardar_retencion).layer(DefaultBodyLimit::max(128 * 1024)))
    .route("/ventas/retenciones/crear", get(formulario_retencion_recibida))
    .route("/ventas/retenciones/recibida", get(formulario_retencion_recibida))
    .route("/ventas/retenciones/importar", post(importar_retencion_recibida).layer(DefaultBodyLimit::max(3*1024*1024)))
    .route("/ventas/retenciones/opciones/{catalogo}", get(opciones_retencion_recibida))
    .route("/ventas/retenciones/catalogo", get(catalogo_retenciones_recibidas))
    .route("/ventas/retenciones/{id}/xml", get(xml_retencion_recibida))
    .route("/ventas/retenciones/{id}/anular", get(formulario_anulacion_retencion_recibida).post(anular_retencion_recibida).layer(DefaultBodyLimit::max(4096)))
    .route("/ventas/retenciones", post(guardar_retencion_recibida).layer(DefaultBodyLimit::max(128 * 1024)))
    .route("/ventas/documentos/{id}/anular", get(formulario_anulacion).post(anular_venta).layer(DefaultBodyLimit::max(4096)))
    .route("/ventas/documentos/crear", get(formulario_venta))
    .route("/ventas/documentos/clientes/vincular", get(alta_cliente_factura).post(vincular_cliente_factura).layer(DefaultBodyLimit::max(48 * 1024)))
    .route("/caja-bancos/movimientos/{registro}", get(super::tesoreria::movimiento))
    .route("/caja-bancos/conciliacion/{registro}", get(super::tesoreria::conciliacion))
    .merge(super::tesoreria::rutas())
    .route("/ventas/documentos/{id}/trazabilidad", get(trazabilidad_venta))
    .route("/ventas/documentos/{id}/sri", get(log_sri))
    .route("/ventas/documentos/{id}/sri/{formato}", get(archivo_sri))
    .route("/ventas/documentos/{id}/contabilizar", post(contabilizar_venta).layer(DefaultBodyLimit::max(4096)))
    .route("/ventas/documentos/{id}/cobro", get(formulario_cobro).post(guardar_cobro).layer(DefaultBodyLimit::max(8192)))
    .route("/compras/documentos/{id}/trazabilidad", get(trazabilidad_compra))
    .route("/compras/documentos/{id}/contabilizar", post(contabilizar_compra).layer(DefaultBodyLimit::max(4096)))
    .route("/ventas/documentos/opciones/{catalogo}", get(opciones_venta))
    .route("/ventas/documentos", post(guardar_venta).layer(DefaultBodyLimit::max(128 * 1024)))
    .route("/compras/ordenes-compra/{orden}/recepciones", get(seguimiento_cotejo))
    .route("/compras/ordenes-compra/{orden}/recepciones/facturar", post(guardar_cotejo).layer(DefaultBodyLimit::max(3 * 1024 * 1024)))
    .route("/compras/documentos/{id}/devoluciones", get(seguimiento_devolucion).post(guardar_devolucion).layer(DefaultBodyLimit::max(32 * 1024)))
    .route("/compras/documentos/{id}/anular", get(formulario_anular_compra).post(anular_compra).layer(DefaultBodyLimit::max(4096)))
    .route("/compras/notas-credito/{id}/anular", get(formulario_anular_devolucion).post(anular_devolucion).layer(DefaultBodyLimit::max(4096)))
    .route("/ventas/notas-credito/{id}/anular",get(|s,h,p|formulario_anular_nota(s,h,p,Registro::NotaCreditoVenta)).post(|s,h,p,r|anular_nota(s,h,p,r,Registro::NotaCreditoVenta)))
    .route("/ventas/notas-debito/{id}/anular",get(|s,h,p|formulario_anular_nota(s,h,p,Registro::NotaDebitoVenta)).post(|s,h,p,r|anular_nota(s,h,p,r,Registro::NotaDebitoVenta)))
    .route("/compras/notas-debito/{id}/anular",get(|s,h,p|formulario_anular_nota(s,h,p,Registro::NotaDebitoCompra)).post(|s,h,p,r|anular_nota(s,h,p,r,Registro::NotaDebitoCompra)))
    .route("/compras/documentos/crear", get(formulario_compra))
    .route("/compras/documentos/opciones/{catalogo}", get(opciones_compra))
    .route("/compras/documentos/importar-xml", post(revisar_xml_compra).layer(DefaultBodyLimit::max(3 * 1024 * 1024)))
    .route("/compras/documentos/{id}/xml", get(descargar_xml_compra))
    .route("/compras/documentos/{id}/respaldo", get(formulario_respaldo).post(guardar_respaldo).layer(DefaultBodyLimit::max(14 * 1024 * 1024)))
    .route("/compras/documentos/{id}/respaldo/archivo", get(archivo_respaldo))
    .route("/compras/documentos", post(guardar_compra).layer(DefaultBodyLimit::max(3 * 1024 * 1024)))
    .merge(super::recepcion::rutas())
    .merge(super::orden::rutas())
    .merge(super::solicitudes::rutas())
    .merge(super::acuerdos::rutas())
    .merge(super::importaciones_compra::rutas())
}

const ARCHIVOS_DIRECTORIOS: [(&str,&str,&str,&str,Registro); 8] = [
    ("clientes.documentos.facturas","/clientes/documentos/facturas","Facturas","Factura",Registro::Venta),
    ("clientes.documentos.retenciones","/clientes/documentos/retenciones","Retenciones","Retención",Registro::RetencionVenta),
    ("clientes.documentos.notas-de-credito","/clientes/documentos/notas-de-credito","Notas de crédito","Nota de crédito",Registro::NotaCreditoVenta),
    ("clientes.documentos.notas-de-debito","/clientes/documentos/notas-de-debito","Notas de débito","Nota de débito",Registro::NotaDebitoVenta),
    ("proveedores.documentos.facturas","/proveedores/documentos/facturas","Facturas","Factura de compra",Registro::Compra),
    ("proveedores.documentos.retenciones","/proveedores/documentos/retenciones","Retenciones","Retención",Registro::RetencionCompra),
    ("proveedores.documentos.notas-de-credito","/proveedores/documentos/notas-de-credito","Notas de crédito","Nota de crédito",Registro::NotaCreditoCompra),
    ("proveedores.documentos.notas-de-debito","/proveedores/documentos/notas-de-debito","Notas de débito","Nota de débito",Registro::NotaDebitoCompra),
];

pub(crate) fn ruta_archivo_directorios(clave: &str) -> Option<&'static str> {
    ARCHIVOS_DIRECTORIOS.iter().find(|archivo| archivo.0 == clave).map(|archivo| archivo.1)
}

fn rutas_archivo_directorios() -> axum::Router<Estado> {
    ARCHIVOS_DIRECTORIOS.into_iter().fold(axum::Router::new(), |router,(permiso,ruta_archivo,titulo,tipo,registro)| {
        router.route(ruta_archivo, get(move |State(estado): State<Estado>, headers: HeaderMap,
            Query(q): Query<HashMap<String,String>>| {
            atender(estado,headers,registro,ruta_archivo,Peticion::ArchivoDirectorio(permiso,titulo,tipo,q))
        })).route(&format!("{ruta_archivo}/{{id}}"),get(move |State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>| async move {
            let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
            atender(estado,headers,registro,ruta_archivo,Peticion::DetalleArchivoDirectorio(permiso,titulo,id)).await
        }))
    })
}

enum Peticion {
    Listado(HashMap<String, String>),
    ArchivoDirectorio(&'static str,&'static str,&'static str,HashMap<String,String>),
    DetalleArchivoDirectorio(&'static str,&'static str,u64),
    Detalle(u64, bool),
    Trazabilidad(u64),
    LogSri(u64),
    XmlSri(u64),
    PdfSri(u64),
    ContabilizarFactura(u64),
    FormularioCobro(u64),
    GuardarCobro(u64, Value),
    FormularioCompra,
    OpcionesCompra(String, HashMap<String, String>),
    GuardarCompra(Value),
    RevisarXmlCompra { contenido: String, desde_sri: bool },
    XmlCompra(u64),
    SeguimientoCotejo(u64),
    GuardarCotejo(u64, Value),
    SeguimientoDevolucion(u64, u64),
    GuardarDevolucion(u64, Value),
    FormularioVenta,
    OpcionesVenta(String, HashMap<String, String>),
    AltaClienteFactura,
    VincularClienteFactura(HashMap<String, String>),
    GuardarVenta(Value),
    FormularioRetencion(Option<u64>),
    OpcionesRetencion(String, HashMap<String, String>),
    CatalogoRetenciones(HashMap<String, String>),
    XmlRetencion(u64),
    ArchivoRespaldo(u64, bool),
    FormularioRespaldo(u64),
    GuardarRespaldo(u64, Value),
    GuardarRetencion(Value),
    ImportarRetencion { contenido:String, clave:bool, origen:Option<u64> },
    FormularioAnulacion(u64),
    AnularDocumento(u64, Value),
}

pub(in crate::modulos) async fn listado_liquidaciones(
    State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>,
) -> Response {
    atender(estado,headers,Registro::Compra,super::liquidacion::RUTA,Peticion::Listado(q)).await
}

enum Fallo {
    Http(StatusCode),
    Configuracion,
    Sucursal,
    Guardado(compra::Error),
}

const RUTA_NOTAS_COMPRA: &str = "/compras/notas-credito";

async fn trazabilidad_venta(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id)=id_documento(&id) else {return StatusCode::NOT_FOUND.into_response();};
    atender(estado,headers,Registro::Venta,venta::RUTA_VENTA,Peticion::Trazabilidad(id)).await
}

async fn trazabilidad_compra(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id)=id_documento(&id) else {return StatusCode::NOT_FOUND.into_response();};
    atender(estado,headers,Registro::Compra,compra::RUTA_COMPRA,Peticion::Trazabilidad(id)).await
}

async fn seguimiento_devolucion(
    State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>,
    Query(query): Query<HashMap<String,String>>,
) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let pagina = query.get("page").map_or(Some(1), |page| page.parse::<u64>().ok());
    let Some(pagina) = pagina.filter(|page| (1..=100_000).contains(page)) else { return StatusCode::UNPROCESSABLE_ENTITY.into_response(); };
    atender(estado,headers,Registro::Compra,compra::RUTA_COMPRA,Peticion::SeguimientoDevolucion(id,pagina)).await
}

async fn guardar_devolucion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado,&headers).is_none() { return sin_sesion(&headers); }
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let datos = if req.headers().get(axum::http::header::CONTENT_TYPE).and_then(|tipo| tipo.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        match Json::<Value>::from_request(req,&()).await {
            Ok(Json(datos)) => datos,
            Err(error) => return error.into_response(),
        }
    } else {
        match datos_web(req).await.and_then(formulario_a_documento) {
            Ok(mut datos) => {
                if let Some(lineas) = datos.get_mut("lineas").and_then(Value::as_array_mut) {
                    lineas.retain(|linea| linea["cantidad"].as_str().is_some_and(|cantidad| !cantidad.trim().is_empty()));
                }
                datos
            }
            Err(error) => return error,
        }
    };
    atender(estado,headers,Registro::Compra,compra::RUTA_COMPRA,Peticion::GuardarDevolucion(id,datos)).await
}

async fn anular_compra(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado,headers,&id,req,Registro::Compra,compra::RUTA_COMPRA).await
}

async fn anular_devolucion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado,headers,&id,req,Registro::DevolucionCompra,RUTA_NOTAS_COMPRA).await
}

async fn formulario_anular_compra(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado,headers,Registro::Compra,compra::RUTA_COMPRA,Peticion::FormularioAnulacion(id)).await
}

async fn formulario_anular_devolucion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado,headers,Registro::DevolucionCompra,RUTA_NOTAS_COMPRA,Peticion::FormularioAnulacion(id)).await
}

async fn formulario_anulacion_cotizacion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado,headers,Registro::CotizacionVenta,super::cotizaciones::RUTA,Peticion::FormularioAnulacion(id)).await
}

async fn anular_cotizacion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado,headers,&id,req,Registro::CotizacionVenta,super::cotizaciones::RUTA).await
}

async fn formulario_compra(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::FormularioCompra).await
}

async fn opciones_compra(
    State(estado): State<Estado>, headers: HeaderMap,
    Path(catalogo): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::OpcionesCompra(catalogo, query)).await
}

async fn seguimiento_cotejo(State(estado): State<Estado>, headers: HeaderMap, Path(orden): Path<String>) -> Response {
    let Some(orden) = id_documento(&orden) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::SeguimientoCotejo(orden)).await
}

async fn guardar_cotejo(State(estado): State<Estado>, headers: HeaderMap, Path(orden): Path<String>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return sin_sesion(&headers); }
    let Some(orden) = id_documento(&orden) else { return StatusCode::NOT_FOUND.into_response(); };
    let Json(carga) = match Json::<Value>::from_request(req, &()).await {
        Ok(datos) => datos,
        Err(error) => return error.into_response(),
    };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::GuardarCotejo(orden,carga)).await
}

async fn revisar_xml_compra(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return sin_sesion(&headers); }
    let Json(mut carga) = match Json::<Value>::from_request(req, &()).await {
        Ok(datos) => datos,
        Err(error) => return error.into_response(),
    };
    let Some(datos) = carga.as_object_mut() else {
        return error_json(StatusCode::UNPROCESSABLE_ENTITY, "xml_compra", "Selecciona una factura XML o indica su clave del SRI.");
    };
    let (contenido, desde_sri) = match (datos.remove("xml_compra"), datos.remove("clave_compra")) {
        (Some(Value::String(xml)), None) => (xml, false),
        (None, Some(Value::String(clave))) => (clave, true),
        _ => return error_json(StatusCode::UNPROCESSABLE_ENTITY, "xml_compra", "Selecciona una factura XML o indica su clave del SRI."),
    };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::RevisarXmlCompra { contenido, desde_sri }).await
}

async fn descargar_xml_compra(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::XmlCompra(id)).await
}

async fn formulario_venta(State(estado): State<Estado>, headers: HeaderMap, Query(q):Query<HashMap<String,String>>) -> Response {
    if let Some(borrador)=q.get("borrador") {
        let Some(id)=id_documento(borrador) else{return StatusCode::NOT_FOUND.into_response()};
        return axum::response::Redirect::to(&format!("/ventas/facturas-recurrentes/borradores/{id}")).into_response();
    }
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::FormularioVenta).await
}

async fn opciones_venta(
    State(estado): State<Estado>, headers: HeaderMap,
    Path(catalogo): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::OpcionesVenta(catalogo, query)).await
}

async fn alta_cliente_factura(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::AltaClienteFactura).await
}

async fn vincular_cliente_factura(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let datos = if req.headers().get(axum::http::header::CONTENT_TYPE).and_then(|tipo| tipo.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        match Json::<HashMap<String, String>>::from_request(req, &()).await {
            Ok(Json(datos)) => datos,
            Err(error) => return error.into_response(),
        }
    } else {
        match datos_web(req).await {
            Ok(datos) => datos,
            Err(respuesta) => return respuesta,
        }
    };
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::VincularClienteFactura(datos)).await
}

async fn guardar_venta(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    recibir_documento(estado, headers, req, Registro::Venta).await
}

async fn formulario_retencion(
    State(estado): State<Estado>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>,
) -> Response {
    let origen = match query.get("origen") {
        None => None,
        Some(valor) => match id_documento(valor) {
            Some(id) => Some(id),
            None => return StatusCode::UNPROCESSABLE_ENTITY.into_response(),
        },
    };
    atender(estado, headers, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA, Peticion::FormularioRetencion(origen)).await
}

async fn opciones_retencion(
    State(estado): State<Estado>, headers: HeaderMap,
    Path(catalogo): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA, Peticion::OpcionesRetencion(catalogo, query)).await
}

async fn catalogo_retenciones(
    State(estado): State<Estado>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA, Peticion::CatalogoRetenciones(query)).await
}

async fn xml_retencion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA, Peticion::XmlRetencion(id)).await
}

async fn guardar_retencion(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    recibir_documento(estado, headers, req, Registro::RetencionCompra).await
}

async fn formulario_retencion_recibida(
    State(estado): State<Estado>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>,
) -> Response {
    let origen = match query.get("origen") {
        Some(valor) => match id_documento(valor) {
            Some(id) => Some(id),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
        None => None,
    };
    atender(estado, headers, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA, Peticion::FormularioRetencion(origen)).await
}

async fn opciones_retencion_recibida(
    State(estado): State<Estado>, headers: HeaderMap, Path(catalogo): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA, Peticion::OpcionesRetencion(catalogo, query)).await
}

async fn catalogo_retenciones_recibidas(
    State(estado): State<Estado>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA, Peticion::CatalogoRetenciones(query)).await
}

async fn xml_retencion_recibida(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA, Peticion::XmlRetencion(id)).await
}

async fn formulario_anulacion_retencion_recibida(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA, Peticion::FormularioAnulacion(id)).await
}

async fn anular_retencion_recibida(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado, headers, &id, req, Registro::RetencionVenta, retencion::RUTA_RETENCION_VENTA).await
}

async fn guardar_retencion_recibida(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    recibir_documento(estado, headers, req, Registro::RetencionVenta).await
}

async fn importar_retencion_recibida(State(estado):State<Estado>,headers:HeaderMap,req:Request)->Response{
    use base64::{Engine,engine::general_purpose::STANDARD};
    if !origen_valido(&estado,&headers){return StatusCode::FORBIDDEN.into_response();}
    if id_sesion(&estado,&headers).is_none(){return sin_sesion(&headers);}
    let datos=match crate::modulos::contabilidad::api::documento(req).await{Ok(d)=>d,Err(r)=>return r};
    let origen=match &datos["id_documento_origen"] {
        Value::Null=>None, Value::String(v) if v.trim().is_empty()=>None,
        v=>match crate::modulos::configuracion::administracion::entero(v).filter(|id|(1..=i64::MAX as u64).contains(id)){
            Some(id)=>Some(id),None=>return error_json(StatusCode::UNPROCESSABLE_ENTITY,"id_documento_origen","Selecciona una factura válida.")
        }
    };
    let clave=datos["clave_acceso"].as_str().map(str::trim).filter(|v|!v.is_empty());
    let xml=datos["xml_retencion"].as_str().filter(|v|!v.trim().is_empty()).map(str::to_owned).or_else(||{
        let archivo=&datos["xml_retencion"];
        archivo["nombre"].as_str().filter(|n|n.to_ascii_lowercase().ends_with(".xml"))?;
        let bytes=STANDARD.decode(archivo["base64"].as_str()?).ok()?;
        String::from_utf8(bytes).ok().filter(|v|!v.is_empty())
    });
    let (contenido,clave)=match (clave,xml){
        (Some(clave),None) if super::xml_retencion::clave_valida(clave)=>(clave.to_owned(),true),
        (None,Some(xml)) if xml.len()<=1_900*1024=>(xml,false),
        _=>return error_json(StatusCode::UNPROCESSABLE_ENTITY,"xml_retencion","Selecciona un archivo XML o una clave de acceso de retención de 49 dígitos.")
    };
    atender(estado,headers,Registro::RetencionVenta,retencion::RUTA_RETENCION_VENTA,Peticion::ImportarRetencion{contenido,clave,origen}).await
}

async fn archivo_respaldo(
    State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let descargar = query.get("descargar").is_some_and(|v| matches!(v.as_str(), "1" | "true"));
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::ArchivoRespaldo(id, descargar)).await
}

async fn contabilizar_venta(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::ContabilizarFactura(id)).await
}

async fn contabilizar_compra(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::ContabilizarFactura(id)).await
}

async fn log_sri(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado,headers,Registro::Venta,venta::RUTA_VENTA,Peticion::LogSri(id)).await
}

async fn archivo_sri(State(estado): State<Estado>, headers: HeaderMap, Path((id,formato)): Path<(String,String)>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let peticion=match formato.as_str() {
        "xml"=>Peticion::XmlSri(id),
        "pdf"=>Peticion::PdfSri(id),
        _=>return StatusCode::NOT_FOUND.into_response(),
    };
    atender(estado,headers,Registro::Venta,venta::RUTA_VENTA,peticion).await
}

async fn formulario_cobro(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::FormularioCobro(id)).await
}

async fn guardar_cobro(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return sin_sesion(&headers); }
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let datos = if req.headers().get(axum::http::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
        .is_some_and(|v|v.split(';').next()==Some("application/json")) {
        match Json::<Value>::from_request(req,&()).await {
            Ok(Json(datos))=>datos,
            Err(error)=>return error.into_response(),
        }
    } else {
        match datos_web(req).await {
            Ok(datos)=>json!(datos),
            Err(error)=>return error,
        }
    };
    atender(estado,headers,Registro::Venta,venta::RUTA_VENTA,Peticion::GuardarCobro(id,datos)).await
}

async fn formulario_respaldo(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::FormularioRespaldo(id)).await
}

async fn guardar_respaldo(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return sin_sesion(&headers); }
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    let Json(datos) = match Json::<Value>::from_request(req, &()).await {
        Ok(datos) => datos,
        Err(error) => return error.into_response(),
    };
    atender(estado, headers, Registro::Compra, compra::RUTA_COMPRA, Peticion::GuardarRespaldo(id, datos)).await
}

async fn formulario_anulacion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::FormularioAnulacion(id)).await
}

async fn formulario_anulacion_retencion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    atender(estado, headers, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA, Peticion::FormularioAnulacion(id)).await
}

async fn anular_retencion(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado, headers, &id, req, Registro::RetencionCompra, retencion::RUTA_RETENCION_COMPRA).await
}

async fn anular_venta(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, req: Request) -> Response {
    recibir_anulacion(estado, headers, &id, req, Registro::Venta, venta::RUTA_VENTA).await
}

fn ruta_nota(registro:Registro)->&'static str {
    match registro {
        Registro::NotaCreditoVenta=>"/ventas/notas-credito",
        Registro::NotaDebitoVenta=>"/ventas/notas-debito",
        Registro::NotaDebitoCompra=>"/compras/notas-debito",
        _=>unreachable!("registro de nota"),
    }
}

async fn formulario_anular_nota(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,registro:Registro)->Response {
    let Some(id)=id_documento(&id) else{return StatusCode::NOT_FOUND.into_response()};
    atender(estado,headers,registro,ruta_nota(registro),Peticion::FormularioAnulacion(id)).await
}

async fn anular_nota(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,req:Request,registro:Registro)->Response {
    recibir_anulacion(estado,headers,&id,req,registro,ruta_nota(registro)).await
}

async fn recibir_anulacion(
    estado: Estado, headers: HeaderMap, id: &str, req: Request, registro: Registro, ruta: &'static str,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if id_sesion(&estado, &headers).is_none() {
        return sin_sesion(&headers);
    }
    let Some(id) = id_documento(id) else { return StatusCode::NOT_FOUND.into_response(); };
    let datos = if req.headers().get(axum::http::header::CONTENT_TYPE).and_then(|tipo| tipo.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        match Json::<Value>::from_request(req, &()).await {
            Ok(Json(datos)) => datos,
            Err(error) => return error.into_response(),
        }
    } else {
        match datos_web(req).await {
            Ok(datos) => json!(datos),
            Err(error) => return error,
        }
    };
    atender(estado, headers, registro, ruta, Peticion::AnularDocumento(id, datos)).await
}

async fn guardar_compra(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    recibir_documento(estado, headers, req, Registro::Compra).await
}

async fn recibir_documento(estado: Estado, headers: HeaderMap, req: Request, registro: Registro) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if id_sesion(&estado, &headers).is_none() {
        return sin_sesion(&headers);
    }
    let datos = if req.headers().get(axum::http::header::CONTENT_TYPE).and_then(|tipo| tipo.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        match Json::<Value>::from_request(req, &()).await {
            Ok(Json(datos)) => datos,
            Err(error) => return error.into_response(),
        }
    } else {
        match datos_web(req).await.and_then(formulario_a_documento) {
            Ok(datos) => datos,
            Err(error) => return error,
        }
    };
    let (ruta, peticion) = match registro {
        Registro::Venta => (venta::RUTA_VENTA, Peticion::GuardarVenta(datos)),
        Registro::RetencionCompra => (retencion::RUTA_RETENCION_COMPRA, Peticion::GuardarRetencion(datos)),
        Registro::RetencionVenta => (retencion::RUTA_RETENCION_VENTA, Peticion::GuardarRetencion(datos)),
        _ => (compra::RUTA_COMPRA, Peticion::GuardarCompra(datos)),
    };
    atender(estado, headers, registro, ruta, peticion).await
}

pub(in crate::modulos) fn formulario_a_documento(formulario: HashMap<String, String>) -> Result<Value, Response> {
    let mut filas = BTreeMap::<usize, serde_json::Map<String, Value>>::new();
    let mut datos = serde_json::Map::new();
    let invalido = || error_json(StatusCode::UNPROCESSABLE_ENTITY, "lineas", "Revisa las líneas del documento.");
    for (campo, valor) in formulario {
        if let Some(fila) = campo.strip_prefix("lineas[") {
            let (posicion, clave) = fila.split_once("][").ok_or_else(invalido)?;
            let indice = posicion.parse::<usize>().ok().filter(|indice| *indice < 100).ok_or_else(invalido)?;
            let clave = clave.strip_suffix(']').ok_or_else(invalido)?;
            filas.entry(indice).or_default().insert(clave.into(), Value::String(valor));
        } else {
            datos.insert(campo, Value::String(valor));
        }
    }
    if filas.keys().copied().ne(0..filas.len()) {
        return Err(invalido());
    }
    datos.insert("lineas".into(), Value::Array(filas.into_values().map(Value::Object).collect()));
    Ok(Value::Object(datos))
}

impl From<StatusCode> for Fallo {
    fn from(estado: StatusCode) -> Self {
        Self::Http(estado)
    }
}

pub(super) fn id_documento(id: &str) -> Option<u64> {
    if id.is_empty()
        || id.len() > 18
        || id.starts_with('0')
        || !id.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    id.parse().ok()
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    registro: Registro,
    ruta: &'static str,
    peticion: Peticion,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return sin_sesion(&headers);
    };
    let seleccion = estado.contexto(&headers);
    let idioma = idioma(&estado, &headers);
    let json = espera_json(&headers);
    let base = estado.base.clone();
    let fiscal = estado.fiscal;
    let archivos_privados = estado.archivos_privados.clone();
    let proyecto = estado.raiz_proyecto.clone();
    let fiscal_retencion = venta::Fiscal { inicio: estado.inicio_retencion, ..fiscal };
    let piloto = estado.empresa_formularios.is_none().then_some(estado.piloto);
    let visita = headers.contains_key("x-inertia");
    let vigente = headers.get("x-inertia-version")
        .is_none_or(|v| v == crate::modulos::configuracion::vista::VERSION);
    #[cfg(test)]
    let simulador=estado.sri_simulado.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let error_db = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(base).map_err(error_db)?;
        let cuenta = panel::Cuenta::cargar(&mut db, id)
            .map_err(error_db)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta.empresa.ok_or(StatusCode::FORBIDDEN)?;
        if empresa.configuracion_inicial_pendiente {
            return Err(Fallo::Configuracion);
        }
        let (hoy, anio) = panel::fecha(&mut db).map_err(error_db)?;
        let seleccion = seleccion
            .filter(|(id, _, _)| *id == empresa.id)
            .map(|(_, s, p)| (s, p));
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(error_db)?;
        let sucursal = cabecera.sucursal.map(|id| SucursalActiva {
            id,
            id_empresa: empresa.id,
        });
        let (permiso,titulo) = match &peticion {
            Peticion::ArchivoDirectorio(permiso,titulo,..) | Peticion::DetalleArchivoDirectorio(permiso,titulo,_) => (*permiso,*titulo),
            Peticion::Listado(_) if ruta == super::liquidacion::RUTA => (super::liquidacion::PERMISO,"Liquidaciones de compra"),
            _ => (registro.permiso(),registro.titulo()),
        };
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            Some(empresa),
            Credencial::SesionWeb,
            sucursal,
            permiso,
        )
        .map_err(|_| Fallo::Sucursal)?;
        let es_escritura = matches!(peticion, Peticion::FormularioCompra | Peticion::OpcionesCompra(..) | Peticion::GuardarCompra(_) | Peticion::RevisarXmlCompra { .. } | Peticion::SeguimientoCotejo(_) | Peticion::GuardarCotejo(..)
            | Peticion::FormularioVenta | Peticion::OpcionesVenta(..) | Peticion::AltaClienteFactura | Peticion::VincularClienteFactura(_) | Peticion::GuardarVenta(_)
            | Peticion::FormularioRetencion(_) | Peticion::OpcionesRetencion(..) | Peticion::CatalogoRetenciones(_) | Peticion::GuardarRetencion(_) | Peticion::ImportarRetencion{..});
        let subir_respaldo = matches!(peticion, Peticion::FormularioRespaldo(_) | Peticion::GuardarRespaldo(..));
        let contabilizar = matches!(peticion, Peticion::ContabilizarFactura(_));
        let accion = if subir_respaldo || contabilizar || matches!(peticion, Peticion::FormularioAnulacion(_) | Peticion::AnularDocumento(..)) {
            "actualizar"
        } else if es_escritura {
            "escribir"
        } else {
            "leer"
        };
        if !cuenta.permiso(permiso, accion) || (subir_respaldo && !cuenta.permiso(registro.permiso(),"leer")) {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        if matches!(peticion, Peticion::AltaClienteFactura | Peticion::VincularClienteFactura(_))
            && !cuenta.permiso("clientes.lista", "escribir") {
            return Err(StatusCode::FORBIDDEN.into());
        }
        if contabilizar && (!cuenta.permiso("contabilidad.asientos.index","escribir") || !cuenta.permiso(registro.permiso(),"leer")) {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        let puede_cobrar=cuenta.permiso("caja-bancos.movimientos.index","escribir");
        let ver_pagos = matches!(registro, Registro::Compra)
            && cuenta.permiso(if ruta==super::liquidacion::RUTA {super::liquidacion::PERMISO}else{registro.permiso()}, "leer")
            && cuenta.permiso(super::cartera_proveedores::CUENTAS, "leer");
        if matches!(peticion, Peticion::FormularioCobro(_) | Peticion::GuardarCobro(..)) && !puede_cobrar {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        let puede_cotejar = cuenta.permiso("compras.ordenes-compra.index","leer");
        let requiere_orden = matches!(peticion, Peticion::SeguimientoCotejo(_) | Peticion::GuardarCotejo(..))
            || matches!(&peticion, Peticion::OpcionesCompra(catalogo,_) if catalogo == "ordenes-cotejo");
        if requiere_orden && !puede_cotejar {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        let puede_devolver = cuenta.permiso("compras.notas-credito.index","escribir")
            && cuenta.permiso("inventarios.movimientos.index","escribir");
        let puede_reponer = cuenta.permiso("inventarios.movimientos.index","escribir");
        if matches!(peticion, Peticion::GuardarDevolucion(..)) && !puede_devolver
            || matches!(registro, Registro::DevolucionCompra) && accion == "actualizar" && !puede_reponer {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        let mut repositorio = persistencia::DocumentosSql(&mut db);
        let fallo = |error| match error {
            aplicacion::Error::SinSucursal => Fallo::Sucursal,
            aplicacion::Error::Almacenamiento => Fallo::Http(StatusCode::SERVICE_UNAVAILABLE),
        };
        let activo = piloto.is_some_and(|p| p.permite_modulo(permiso, id, empresa.id));
        let listado = matches!(peticion, Peticion::Listado(_));
        let mut contenido = match peticion {
            Peticion::ArchivoDirectorio(_,_,tipo,q) => {
                let mut filtros = filtros(&q).filter(|f| f.q.chars().count() <= 120 && f.pagina <= 100_000)
                    .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                filtros.por_pagina = 12;
                let pagina = aplicacion::listar(&mut repositorio,&contexto,cabecera.periodo,registro,&filtros).map_err(fallo)?;
                vista::archivo_directorio(ruta,titulo,tipo,registro.origen().0 == "compras",&filtros,&pagina)
            }
            Peticion::DetalleArchivoDirectorio(_,_,id) => {
                let detalle = aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id)
                    .map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                if matches!(registro, Registro::Venta | Registro::Compra) {
                    let ambito = Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                    super::archivo_clientes::factura(&mut db,&ambito,&detalle,registro,super::archivo_clientes::Opciones {
                        volver: ruta, asiento: cuenta.permiso("contabilidad.asientos.index","leer"),
                        corte_pago: ver_pagos.then_some(hoy.as_str()),
                        documentos: cuenta.permiso(registro.permiso(),"leer"),
                        guia_venta: cuenta.permiso("inventarios.movimientos.index","escribir") && cuenta.permiso("ventas.documentos.index","leer"),
                        kardex: cuenta.permiso("inventarios.kardex.index","leer"), respaldo: None,
                    }).map_err(error_db)?
                } else {
                    let ruta = if registro.origen().0 == "compras" {"/compras/retenciones"} else {"/ventas/retenciones"};
                    vista::detalle_archivo_clientes(registro, ruta, &detalle,
                        matches!(registro,Registro::RetencionVenta | Registro::RetencionCompra) && cuenta.permiso(registro.permiso(),"leer"))
                }
            }
            Peticion::Listado(q) => {
                let mut filtros = filtros(&q).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                let solo_liquidaciones = ruta == super::liquidacion::RUTA;
                if matches!(registro, Registro::Compra) {
                    let liquidaciones = cuenta.permiso(super::liquidacion::PERMISO,"leer");
                    let comprobante = if solo_liquidaciones {
                        if q.get("comprobante").is_some_and(|c|c=="reembolso"){"reembolso"}else{"liquidacion"}
                    } else {q.get("comprobante").map_or("",String::as_str)};
                    let destino = q.get("destino").map_or("",String::as_str);
                    if !matches!(comprobante,""|"factura"|"liquidacion"|"reembolso")
                        || !matches!(destino,""|"inventario"|"materia_prima"|"activo"|"gasto"|"mixta"|"sin_clasificar") {
                        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
                    }
                    if matches!(comprobante,"liquidacion"|"reembolso") && !liquidaciones {
                        return Err(StatusCode::FORBIDDEN.into());
                    }
                    filtros.compras=Some(FiltrosCompras{comprobante,destino,liquidaciones});
                }
                if visita && !(activo && vigente) {
                    return Ok(respuesta_listado(ruta, &q, String::new(), false));
                }
                let pagina = aplicacion::listar(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    &filtros,
                )
                .map_err(fallo)?;
                let pagos_compra = if ver_pagos {
                    let ambito = Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                    let ids: Vec<_> = pagina.documentos.iter().map(|d| d.id).collect();
                    Some(super::cartera_proveedores::resumenes(&mut db, &ambito, &hoy, &ids).map_err(error_db)?)
                } else { None };
                let listado = vista::listado(registro, ruta, &filtros, &pagina, &vista::Acciones {
                    pagos_compra,
                    ver_proveedores: cuenta.permiso("proveedores.lista", "leer"),
                    crear:!solo_liquidaciones && cuenta.permiso(registro.permiso(),"escribir"),
                    actualizar:!solo_liquidaciones && cuenta.permiso(registro.permiso(),"actualizar"),
                    crear_liquidacion:matches!(registro,Registro::Compra) && cuenta.permiso(super::liquidacion::PERMISO,"leer") && cuenta.permiso(super::liquidacion::PERMISO,"escribir"),
                    actualizar_liquidacion:matches!(registro,Registro::Compra) && cuenta.permiso(super::liquidacion::PERMISO,"actualizar"),
                    asiento:cuenta.permiso("contabilidad.asientos.index","leer"),
                    contabilizar:cuenta.permiso("contabilidad.asientos.index","escribir") && cuenta.permiso(registro.permiso(),"actualizar"),
                    cobrar:puede_cobrar,
                    retencion:cuenta.permiso(if matches!(registro,Registro::Venta) {"ventas.retenciones.index"} else {"compras.retenciones.index"},"escribir"),
                    devolucion:puede_devolver,
                    nota_credito:cuenta.permiso("ventas.notas-credito.index","escribir") && cuenta.permiso(super::electronicos::PERMISO,"leer"),
                    guia_venta:cuenta.permiso("inventarios.movimientos.index","escribir"),
                    recepcion:puede_cotejar,
                    aprobaciones:cuenta.permiso("compras.aprobaciones.index","leer"),
                    seguimiento:cuenta.permiso("compras.ordenes-compra.index","leer"),
                    bandeja_sri:cuenta.permiso(super::electronicos::PERMISO,"leer"),
                });
                if visita {
                    return Ok(respuesta_listado(ruta, &q, listado, true));
                }
                listado
            }
            Peticion::Detalle(id, ver_respaldo) => {
                let detalle = aplicacion::detalle(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    id,
                )
                .map_err(fallo)?
                .ok_or(StatusCode::NOT_FOUND)?;
                if matches!(registro, Registro::Venta | Registro::Compra) {
                    let respaldo = if ver_respaldo {
                        Some(detalle.respaldo_mime.as_deref().ok_or(StatusCode::NOT_FOUND)?)
                    } else { None };
                    let ambito = Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                    super::archivo_clientes::factura(&mut db,&ambito,&detalle,registro,super::archivo_clientes::Opciones {
                        volver: ruta, asiento: cuenta.permiso("contabilidad.asientos.index","leer"), documentos: true,
                        guia_venta: cuenta.permiso("inventarios.movimientos.index","escribir"),
                        corte_pago: ver_pagos.then_some(hoy.as_str()),
                        kardex: cuenta.permiso("inventarios.kardex.index","leer"), respaldo,
                    }).map_err(error_db)?
                } else if matches!(registro,Registro::CotizacionVenta) {
                    let oportunidad=if cuenta.permiso("clientes.crm","leer") {
                        let texto=db.sql("CHAR","TEXT");
                        db.exec_first(format!("SELECT o.id,o.titulo,CAST(c.valida_hasta AS {texto}),c.revision FROM crm_cotizaciones c JOIN crm_oportunidades o ON o.id_empresa=c.id_empresa AND o.id_sucursal=c.id_sucursal AND o.id=c.id_oportunidad WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_documento=?"),(empresa.id,contexto.id_sucursal().ok_or(Fallo::Sucursal)?,id)).map_err(error_db)?
                    }else{None};
                    vista::detalle_cotizacion(ruta,&detalle,oportunidad,cuenta.permiso(registro.permiso(),"actualizar"))
                } else if matches!(registro,Registro::OrdenCompra) {
                    let acuerdo=db.exec_first("SELECT a.id,a.numero FROM com_ordenes_acuerdo_compra v JOIN com_acuerdos_compra a ON a.id_empresa=v.id_empresa AND a.id_sucursal=v.id_sucursal AND a.id=v.id_acuerdo WHERE v.id_empresa=? AND v.id_sucursal=? AND v.id_orden=?",(empresa.id,contexto.id_sucursal().ok_or(Fallo::Sucursal)?,id)).map_err(error_db)?;
                    let reposicion=if cuenta.permiso("inventarios.reportes.index","leer")&&cuenta.permiso("compras.reportes.index","leer") {
                        db.exec_first("SELECT p.codigo,p.nombre,o.dias_historial,o.cantidad_sugerida FROM inv_ordenes_reposicion o JOIN inv_reglas_reposicion r ON r.id_empresa=o.id_empresa AND r.id_sucursal=o.id_sucursal AND r.id=o.id_regla JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id_orden=?",(empresa.id,contexto.id_sucursal().ok_or(Fallo::Sucursal)?,id)).map_err(error_db)?
                    }else{None};
                    let importacion=if cuenta.permiso("compras.documentos.index","leer") && panel::existe(&mut db,"com_importaciones_compra",None).map_err(error_db)? {
                        db.exec_first("SELECT id,numero FROM com_importaciones_compra WHERE id_empresa=? AND id_sucursal=? AND id_orden=? AND estado<>'cancelada'",(empresa.id,contexto.id_sucursal().ok_or(Fallo::Sucursal)?,id)).map_err(error_db)?
                    } else {None};
                    vista::detalle_orden_acuerdo(ruta,&detalle,cuenta.permiso(registro.permiso(),"actualizar"),acuerdo,reposicion,importacion)
                } else {
                    vista::detalle(registro, ruta, &detalle, cuenta.permiso(registro.permiso(), "actualizar")
                        && (!matches!(registro, Registro::DevolucionCompra | Registro::NotaCreditoCompra) || puede_reponer))
                }
            }
            Peticion::Trazabilidad(id) => {
                let detalle = aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id)
                    .map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                let ambito=Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                super::trazabilidad::pagina(&mut db, &ambito, registro, ruta, &detalle, &cuenta).map_err(error_db)?
            }
            Peticion::LogSri(id) => {
                let detalle=aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id)
                    .map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                super::sri::log(&mut db,empresa.id,&detalle,
                    cuenta.permiso(super::electronicos::PERMISO,"leer")).map_err(error_db)?
            }
            Peticion::XmlSri(id) => {
                if aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id).map_err(fallo)?.is_none() {
                    return Err(StatusCode::NOT_FOUND.into());
                }
                return super::sri::xml(&mut db,empresa.id,id).map_err(|error|error_db(error).into());
            }
            Peticion::PdfSri(id) => {
                if aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id).map_err(fallo)?.is_none() {
                    return Err(StatusCode::NOT_FOUND.into());
                }
                return super::sri::pdf(&mut db,empresa.id,id).map_err(|error|error_db(error).into());
            }
            Peticion::ContabilizarFactura(documento) => {
                let ambito=Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                let asiento = if matches!(registro, Registro::Compra) {
                    compra::contabilizar_registrada(&mut db, &ambito, id, documento)
                } else {
                    venta::contabilizar_registrada(&mut db, &ambito, id, documento)
                }
                    .map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                if !json { return Ok(axum::response::Redirect::to(ruta).into_response()); }
                return Ok(Json(json!({"message":"Asiento de la factura registrado.","data":{"id_asiento":asiento}})).into_response());
            }
            Peticion::FormularioCobro(documento) => {
                let ambito=Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                let doc=super::cobro::documento_cobrable(&mut db,&ambito,documento,&hoy).map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                let saldo = doc.acciones.cartera.saldo(doc.total);
                if saldo<=0 {return Err(Fallo::Guardado(compra::Error::Conflicto("La factura ya no tiene un saldo pendiente de cobro.")));}
                let cuentas=super::cobro::cuentas(&mut db,&ambito).map_err(error_db)?;
                let clave=super::cobro::clave_nueva().map_err(Fallo::Guardado)?;
                vista::formulario_cobro(&doc,&hoy,saldo.min(i128::from(u64::MAX)) as u64,&cuentas,&clave)
            }
            Peticion::GuardarCobro(documento,datos) => {
                let ambito=Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                let operacion=super::cobro::guardar(&mut db,&ambito,documento,id,&hoy,&datos)
                    .map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                if !json { return Ok(axum::response::Redirect::to(ruta).into_response()); }
                return Ok(Json(json!({"message":"Cobro registrado en Caja y bancos.","data":{"id":operacion}})).into_response());
            }
            Peticion::FormularioCompra => {
                use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
                let extension = |db: &mut Conexion, instancia| predeterminados::renderizar(db,empresa.id,&cuenta,Base::Compra,instancia)
                    .map_err(compra::error_formulario).map_err(Fallo::Guardado);
                let manual = extension(&mut db,"compra-manual")?;
                let xml = extension(&mut db,"compra-xml")?;
                let bodega: Option<String> = db.exec_first("SELECT CONCAT(codigo,' · ',nombre)
                    FROM inv_bodegas WHERE id_empresa=? AND activo AND es_principal ORDER BY id LIMIT 1", (empresa.id,)).map_err(error_db)?;
                let opciones = vista::OpcionesFormularioCompra {
                    bodega: bodega.as_deref(),
                    puede_cotejar,
                    puede_editar_proveedor: cuenta.permiso("proveedores.lista","actualizar"),
                    puede_crear_proveedor: cuenta.permiso("proveedores.lista","escribir"),
                    puede_crear_producto: cuenta.permiso("inventarios.productos.index","escribir"),
                    puede_proyectos: cuenta.permiso("proyectos.index","leer"),
                };
                vista::formulario_compra(&hoy, cabecera.periodo, opciones, &manual, &xml)
            }
            Peticion::OpcionesCompra(catalogo, query) => {
                use crate::modulos::selectores;
                if catalogo == "ordenes-cotejo" {
                    let Some((patron,salto,inicial)) = selectores::consulta(&query) else {
                        return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));
                    };
                    let ambito = Ambito { empresa: contexto.id_empresa(),
                        sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo };
                    let ruc = query.get("ruc").map(String::as_str).unwrap_or_default();
                    let filas = cotejo::buscar_ordenes(&mut db, &ambito, ruc, &patron, salto).map_err(Fallo::Guardado)?;
                    return Ok(selectores::respuesta(if inicial { filas.into_iter().take(20).collect() } else { filas }));
                }
                let (tabla, filtro, identificador) = match catalogo.as_str() {
                    "terceros" => ("erp_proveedores", "deleted_at IS NULL AND", "identificacion"),
                    "productos" => ("inv_productos", "", "codigo"),
                    _ => return Err(StatusCode::NOT_FOUND.into()),
                };
                let Some((patron, salto, inicial)) = selectores::consulta(&query) else {
                    return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
                };
                if catalogo == "productos" {
                    let filas: Vec<(u64, String, Option<u64>, Option<String>)> = db.exec(
                        "SELECT id,CONCAT(codigo,' · ',nombre),iva_codigo,tipo_producto FROM inv_productos
                        WHERE id_empresa=? AND activo AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!')
                        ORDER BY nombre,id LIMIT 21 OFFSET ?", (empresa.id,&patron,&patron,salto)).map_err(error_db)?;
                    let opciones = filas.into_iter().map(|(id,texto,iva,tipo)| {
                        let tasa = iva.and_then(|codigo| venta::TARIFAS.iter()
                            .find_map(|(id,tasa)| (*id == codigo).then_some(*tasa)));
                        json!({"id":id.to_string(),"text":texto,"tasa":tasa,
                            "inventariable":tipo.as_deref().is_none_or(|tipo| tipo == "producto")})
                    }).collect();
                    return Ok(selectores::respuesta_opciones(opciones, inicial));
                }
                let opciones: Vec<(u64, String)> = db.exec(format!("SELECT id,CONCAT({identificador},' · ',nombre) FROM {tabla}
                    WHERE id_empresa = ? AND activo AND {filtro} (LOWER(nombre) LIKE LOWER(?) OR LOWER({identificador}) LIKE LOWER(?))
                    ORDER BY nombre,id LIMIT 21 OFFSET ?"), (empresa.id, &patron, &patron, salto)).map_err(error_db)?;
                return Ok(selectores::respuesta_catalogo(opciones, inicial));
            }
            Peticion::SeguimientoCotejo(orden) => {
                let ambito = Ambito { empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo };
                let opciones = cotejo::opciones(&mut db, &ambito, orden).map_err(Fallo::Guardado)?;
                return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],Json(json!({"data":opciones}))).into_response());
            }
            Peticion::GuardarCotejo(orden, datos) => {
                let ambito = Ambito { empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo };
                let actor = cotejo::Actor {id, nombre: &cuenta.nombre,
                    aprueba_diferencias: cuenta.permiso("contabilidad.asientos.index", "escribir")};
                let guardada = cotejo::guardar(&mut db,&ambito,actor,&hoy,orden,&datos).map_err(Fallo::Guardado)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{}",guardada.id)).into_response()); }
                return Ok((StatusCode::CREATED, Json(json!({"message":"Factura cotejada y contabilizada.",
                    "data":{"id":guardada.id,"numero":guardada.numero,"subtotal":moneda(guardada.subtotal),
                    "impuesto":moneda(guardada.impuesto),"total":moneda(guardada.subtotal+guardada.impuesto),
                    "id_asiento":guardada.asiento}}))).into_response());
            }
            Peticion::RevisarXmlCompra { contenido, desde_sri } => {
                let ambito = Ambito { empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo };
                let xml = if desde_sri {
                    super::sri::consultar_compra(contenido.trim())
                        .map_err(|mensaje| Fallo::Guardado(compra::campo("clave_compra", mensaje)))?
                } else { contenido };
                let mut vista = compra::previsualizar_xml(&mut db, &ambito, &xml).map_err(Fallo::Guardado)?;
                if desde_sri { vista["xml_compra"] = json!(xml); }
                return Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(json!({"data":vista}))).into_response());
            }
            Peticion::XmlCompra(id) => {
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                let almacenada: Option<String> = db.exec_first("SELECT datos_factura FROM com_documentos
                    WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = 'compras' AND tipo = 'documentos'
                    AND fecha >= ? AND fecha <= ? AND datos_factura IS NOT NULL",
                    (empresa.id,sucursal,id,format!("{}-01-01",cabecera.periodo),format!("{}-12-31", cabecera.periodo)))
                    .map_err(error_db)?;
                let fiscal: Value = almacenada.and_then(|valor| serde_json::from_str(&valor).ok()).ok_or(StatusCode::NOT_FOUND)?;
                let archivo = fiscal["xml_recibido"].as_str().filter(|xml| !xml.is_empty()).ok_or(StatusCode::NOT_FOUND)?;
                return Ok(([
                    (axum::http::header::CONTENT_TYPE,"application/xml"),
                    (axum::http::header::CONTENT_DISPOSITION,"attachment; filename=compra.xml"),
                    (axum::http::header::CACHE_CONTROL,"private, no-store"),
                ],archivo.to_owned()).into_response());
            }
            Peticion::GuardarCompra(datos) => {
                let ambito = Ambito {
                    empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?,
                    periodo: cabecera.periodo,
                };
                let guardada = if datos.get("xml_compra").is_some() {
                    compra::guardar_xml(&mut db, &ambito, id, &datos)
                } else {
                    compra::guardar(&mut db, &ambito, id, &datos)
                }.map_err(Fallo::Guardado)?;
                if !json { return Ok(redireccion_web(compra::RUTA_COMPRA)); }
                return Ok((StatusCode::CREATED, Json(json!({
                    "message":"Factura de compra registrada y contabilizada.",
                    "data": {"id":guardada.id,"numero":guardada.numero,"subtotal":moneda(guardada.subtotal),
                        "impuesto":moneda(guardada.impuesto),"total":moneda(guardada.subtotal+guardada.impuesto),
                        "id_asiento":guardada.asiento}
                }))).into_response());
            }
            Peticion::FormularioRetencion(origen) => {
                let modulo = registro.origen().0;
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                let origen = if let Some(id) = origen {
                    let reembolso=db.sql("JSON_EXTRACT(datos_factura,'$.reembolso') IS NULL","CAST(datos_factura AS JSONB)->'reembolso' IS NULL");
                    let opcion: (u64, String, u64, u64) = db.exec_first(format!("SELECT id,CONCAT(numero,' · ',tercero),subtotal,impuesto FROM com_documentos
                        WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = ? AND (tipo = 'documentos' OR (modulo='compras' AND tipo='liquidaciones')) AND anulado_at IS NULL
                          AND (tipo <> 'liquidaciones' OR {reembolso}) AND (modulo = 'compras' OR fecha BETWEEN ? AND ?)"),
                        (empresa.id,sucursal,id,modulo,format!("{}-01-01",cabecera.periodo),format!("{}-12-31",cabecera.periodo)))
                        .map_err(error_db)?.ok_or(StatusCode::NOT_FOUND)?;
                    Some(opcion)
                } else { None };
                use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
                let recibida = matches!(registro, Registro::RetencionVenta);
                let base = if recibida { Base::RetencionVenta } else { Base::RetencionCompra };
                let extension = predeterminados::renderizar(&mut db, empresa.id, &cuenta, base, "retencion")
                    .map_err(compra::error_formulario).map_err(Fallo::Guardado)?;
                if recibida {
                    vista::formulario_retencion_recibida(&hoy, cabecera.periodo, origen.as_ref(), &extension)
                } else {
                    let origen = origen.map(|(id, texto, _, _)| (id, texto));
                    vista::formulario_retencion(&hoy, cabecera.periodo, origen.as_ref(), &extension)
                }
            }
            Peticion::OpcionesRetencion(catalogo, query) => {
                use crate::modulos::selectores;
                if catalogo != "origenes" { return Err(StatusCode::NOT_FOUND.into()); }
                let Some((patron, salto, inicial)) = selectores::consulta(&query) else {
                    return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
                };
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                if matches!(registro, Registro::RetencionVenta) {
                    let opciones: Vec<(u64,String,u64,u64)> = db.exec("SELECT id,CONCAT(numero,' · ',tercero),subtotal,impuesto FROM com_documentos
                        WHERE id_empresa=? AND id_sucursal=? AND modulo='ventas' AND tipo='documentos' AND anulado_at IS NULL
                        AND fecha BETWEEN ? AND ? AND (LOWER(numero) LIKE ? ESCAPE '!' OR LOWER(tercero) LIKE ? ESCAPE '!')
                        ORDER BY fecha DESC,id DESC LIMIT 21 OFFSET ?",
                        (empresa.id,sucursal,format!("{}-01-01",cabecera.periodo),format!("{}-12-31",cabecera.periodo),
                            &patron,&patron,salto)).map_err(error_db)?;
                    let resultados = opciones.into_iter().map(|(id,texto,subtotal,impuesto)|
                        json!({"id":id.to_string(),"text":texto,"base_renta":moneda(subtotal),"base_iva":moneda(impuesto)})).collect();
                    return Ok(selectores::respuesta_opciones(resultados,inicial));
                }
                let reembolso=db.sql("JSON_EXTRACT(datos_factura,'$.reembolso') IS NULL","CAST(datos_factura AS JSONB)->'reembolso' IS NULL");
                let opciones: Vec<(u64, String)> = db.exec(format!("SELECT id,CONCAT(numero,' · ',tercero) FROM com_documentos
                    WHERE id_empresa = ? AND id_sucursal = ? AND modulo = ? AND (tipo = 'documentos' OR (modulo='compras' AND tipo='liquidaciones')) AND anulado_at IS NULL
                    AND (tipo <> 'liquidaciones' OR {reembolso})
                    AND (modulo = 'compras' OR fecha BETWEEN ? AND ?)
                    AND (LOWER(numero) LIKE ? ESCAPE '!' OR LOWER(tercero) LIKE ? ESCAPE '!') ORDER BY fecha DESC,id DESC LIMIT 21 OFFSET ?"),
                    (empresa.id,sucursal,registro.origen().0,format!("{}-01-01",cabecera.periodo),format!("{}-12-31",cabecera.periodo),
                        &patron,&patron,salto)).map_err(error_db)?;
                return Ok(selectores::respuesta_catalogo(opciones,inicial));
            }
            Peticion::CatalogoRetenciones(query) => {
                return retencion::catalogo(&mut db, &query).map_err(Fallo::Guardado);
            }
            Peticion::XmlRetencion(id) => {
                if aplicacion::detalle(&mut repositorio, &contexto, cabecera.periodo, registro, id)
                    .map_err(fallo)?.is_none() { return Err(StatusCode::NOT_FOUND.into()); }
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                let fiscal: Option<String> = db.exec_first("SELECT datos_factura FROM com_documentos
                    WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = ? AND tipo = 'retenciones' AND datos_factura IS NOT NULL",
                    (empresa.id,sucursal,id,registro.origen().0)).map_err(error_db)?;
                let fiscal: Value = fiscal.and_then(|valor| serde_json::from_str(&valor).ok()).unwrap_or(Value::Null);
                let autorizado: Option<String> = db.exec_first("SELECT xml_autorizado FROM com_sri_consultas
                    WHERE id_empresa = ? AND id_documento = ? AND estado = 'AUTORIZADO' AND xml_autorizado IS NOT NULL
                    ORDER BY id DESC LIMIT 1", (empresa.id,id)).map_err(error_db)?;
                let xml = autorizado.as_deref().or_else(|| fiscal["xml_firmado"].as_str())
                    .or_else(|| fiscal["xml_retencion"].as_str())
                    .filter(|xml| !xml.is_empty()).ok_or(StatusCode::NOT_FOUND)?;
                return Ok(([
                    (axum::http::header::CONTENT_TYPE,"application/xml"),
                    (axum::http::header::CONTENT_DISPOSITION,"attachment; filename=retencion.xml"),
                    (axum::http::header::CACHE_CONTROL,"private, no-store"),
                ],xml.to_owned()).into_response());
            }
            Peticion::ArchivoRespaldo(id, descargar) => {
                if aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id).map_err(fallo)?.is_none() {
                    return Err(StatusCode::NOT_FOUND.into());
                }
                let datos: Option<String> = db.exec_first("SELECT datos_factura FROM com_documentos
                    WHERE id_empresa = ? AND id = ? AND datos_factura IS NOT NULL", (empresa.id,id)).map_err(error_db)?;
                let datos: Value = datos.and_then(|datos| serde_json::from_str(&datos).ok()).ok_or(StatusCode::NOT_FOUND)?;
                return super::respaldo::respuesta(&archivos_privados, empresa.id, id, &datos["respaldo_compra"], descargar)
                    .map_err(Fallo::Http);
            }
            Peticion::FormularioRespaldo(id) => {
                let detalle = aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id)
                    .map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                let fiscal: Option<String> = db.exec_first("SELECT datos_factura FROM com_documentos
                    WHERE id_empresa=? AND id=? AND datos_factura IS NOT NULL",(empresa.id,id)).map_err(error_db)?;
                let fiscal: Value = fiscal.and_then(|datos| serde_json::from_str(&datos).ok()).unwrap_or_default();
                if fiscal["respaldo_compra"]["ruta"].as_str().is_some_and(|ruta| !ruta.is_empty()) {
                    return Err(StatusCode::CONFLICT.into());
                }
                vista::formulario_respaldo(&detalle.documento)
            }
            Peticion::GuardarRespaldo(id, datos) => {
                if aplicacion::detalle(&mut repositorio,&contexto,cabecera.periodo,registro,id).map_err(fallo)?.is_none() {
                    return Err(StatusCode::NOT_FOUND.into());
                }
                let ambito=Ambito {empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                super::respaldo::guardar(&mut db,&archivos_privados,&ambito,id,&datos).map_err(Fallo::Guardado)?;
                return Ok((StatusCode::CREATED,Json(json!({"message":"Archivo de respaldo guardado.","data":{"id":id}}))).into_response());
            }
            Peticion::ImportarRetencion{contenido,clave,origen}=>{
                let ambito=Ambito{empresa:empresa.id,sucursal:contexto.id_sucursal().ok_or(Fallo::Sucursal)?,periodo:cabecera.periodo};
                let xml=if clave{
                    let resultado=super::sri::consultar(&contenido,"comprobanteRetencion",#[cfg(test)] simulador.as_deref());
                    resultado.xml.ok_or_else(||Fallo::Guardado(compra::campo("clave_acceso",resultado.mensajes.join(" "))))?
                }else{contenido.clone()};
                let registro=retencion::importar_recibida(&mut db,&ambito,id,&hoy,&xml,clave.then_some(contenido.as_str()),origen).map_err(Fallo::Guardado)?;
                if !json{return Ok(axum::response::Redirect::to(&format!("{ruta}/{registro}")).into_response());}
                return Ok(Json(json!({"message":"Retención recibida y vinculada a la venta.","data":{"id":registro}})).into_response());
            }
            Peticion::GuardarRetencion(datos) => {
                let ambito = Ambito { empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo };
                if matches!(registro, Registro::RetencionVenta) {
                    let guardada = retencion::guardar_recibida(&mut db, &ambito, id, &hoy, &datos).map_err(Fallo::Guardado)?;
                    if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{guardada}")).into_response()); }
                    return Ok((StatusCode::CREATED, Json(json!({
                        "message":"Retención recibida registrada.", "data":{"id":guardada}
                    }))).into_response());
                }
                let guardada = retencion::guardar(&mut db, &ambito, id, &hoy, fiscal_retencion, &datos, &proyecto).map_err(Fallo::Guardado)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{}", guardada.id)).into_response()); }
                return Ok(Json(json!({
                    "message":"Retención generada. El XML está pendiente de firma y envío al SRI.",
                    "data":{"id":guardada.id,"numero":guardada.identidad.numero,"clave_acceso":guardada.identidad.clave_acceso,
                        "total":moneda(guardada.total),"id_asiento":guardada.asiento}
                })).into_response());
            }
            Peticion::SeguimientoDevolucion(id, pagina) => {
                let ambito = Ambito {empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo};
                let datos = devolucion::seguimiento(&mut db,&ambito,id,pagina).map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                if json { return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],Json(json!({"data":datos}))).into_response()); }
                vista::formulario_devolucion(id,&datos,puede_devolver)
            }
            Peticion::GuardarDevolucion(factura, datos) => {
                let ambito = Ambito {empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?, periodo: cabecera.periodo};
                let guardada = devolucion::guardar(&mut db,&ambito,id,&hoy,factura,&datos)
                    .map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("/compras/documentos/{factura}/devoluciones")).into_response()); }
                return Ok((StatusCode::CREATED,Json(json!({"message":"Devolución contabilizada.",
                    "data":{"id":guardada.id,"id_factura":factura,"fecha":hoy,"total":moneda(guardada.total),"id_asiento":guardada.asiento}}))).into_response());
            }
            Peticion::FormularioAnulacion(id) => {
                let detalle = aplicacion::detalle(&mut repositorio, &contexto, cabecera.periodo, registro, id)
                    .map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                if detalle.documento.anulado {
                    return Ok(axum::response::Redirect::to(&format!("{ruta}/{id}")).into_response());
                }
                vista::formulario_anulacion(registro, ruta, &detalle)
            }
            Peticion::AnularDocumento(documento, datos) => {
                let ambito = Ambito {
                    empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?,
                    periodo: cabecera.periodo,
                };
                let (resultado, mensaje) = match registro {
                    Registro::RetencionCompra => (anulacion::anular_retencion_compra(&mut db,&ambito,id,&hoy,documento,&datos), "Retención anulada."),
                    Registro::RetencionVenta => (anulacion::anular_retencion_recibida(&mut db,&ambito,id,&hoy,documento,&datos), "Retención anulada."),
                    Registro::Compra => (anulacion::anular_compra(&mut db,&ambito,id,&hoy,documento,&datos), "Compra anulada."),
                    Registro::DevolucionCompra => (anulacion::anular_devolucion_compra(&mut db,&ambito,id,&hoy,documento,&datos), "Devolución anulada."),
                    Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra => {
                        let (modulo,tipo)=registro.origen();
                        (anulacion::anular_nota(&mut db,&ambito,id,&hoy,documento,&datos,modulo,tipo),"Nota anulada.")
                    },
                    Registro::CotizacionVenta => (super::cotizaciones::anular(&mut db,&ambito,id,documento,&datos), "Cotización anulada."),
                    _ => (anulacion::anular_venta(&mut db,&ambito,id,&hoy,documento,&datos), "Factura anulada."),
                };
                let reversa = resultado.map_err(Fallo::Guardado)?.ok_or(StatusCode::NOT_FOUND)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{documento}")).into_response()); }
                return Ok(Json(json!({"message":mensaje,"data":{"id":documento,"asiento_revertido":reversa}})).into_response());
            }
            Peticion::FormularioVenta => {
                use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                let bodegas: Vec<(u64, String)> = db.exec("SELECT id,nombre FROM inv_bodegas
                    WHERE id_empresa = ? AND id_sucursal = ? AND activo ORDER BY nombre,id", (empresa.id,sucursal)).map_err(error_db)?;
                let extension = predeterminados::renderizar(&mut db,empresa.id,&cuenta,Base::Venta,"venta-manual")
                    .map_err(compra::error_formulario).map_err(Fallo::Guardado)?;
                vista::formulario_venta(&hoy, cabecera.periodo, &bodegas, &extension,
                    cuenta.permiso("clientes.lista", "escribir"),cuenta.permiso("proyectos.index","leer"))
            }
            Peticion::AltaClienteFactura => crate::modulos::clientes::presentacion::formulario_para_factura(),
            Peticion::VincularClienteFactura(datos) => {
                use crate::modulos::clientes::{dominio::ErrorEscritura, infraestructura::{self, ErrorVinculo}};
                let (cliente, texto) = infraestructura::vincular_para_factura(
                    &mut db, contexto.id_empresa(), id, &datos, None,
                ).map_err(|error| match error {
                    ErrorVinculo::Campo(campo, mensaje) => Fallo::Guardado(compra::Error::Campo(campo.into(), mensaje.into())),
                    ErrorVinculo::Escritura(ErrorEscritura::Ubicacion) => Fallo::Guardado(compra::Error::Campo(
                        "id_ciudad".into(), "La ciudad seleccionada no existe.".into(),
                    )),
                    ErrorVinculo::Escritura(ErrorEscritura::Duplicado) => Fallo::Guardado(compra::Error::Conflicto(
                        "Esta persona ya tiene una ficha de cliente inactiva o eliminada. Revisa su ficha para poder facturar.",
                    )),
                    _ => Fallo::Http(StatusCode::SERVICE_UNAVAILABLE),
                })?;
                return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],
                    Json(json!({"message":"Cliente seleccionado.","data":{"id":cliente.to_string(),"text":texto,"origen":"factura"}}))).into_response());
            }
            Peticion::OpcionesVenta(catalogo, query) => {
                use crate::modulos::selectores;
                if catalogo == "tarifas" {
                    let fecha = query.get("fecha").filter(|v| fecha_valida(v) && v.as_str() <= hoy.as_str()
                        && v[..4].parse() == Ok(cabecera.periodo))
                        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                    if query.get("detalle").is_some_and(|v| v == "1") {
                        let tarifas = venta::tarifas_venta(&mut db, empresa.id, fecha).map_err(Fallo::Guardado)?;
                        let temporal = tarifas.temporal.map(|(codigo,tasa)| json!({"codigo":codigo,"tasa":tasa}));
                        return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],
                            Json(json!({"habituales":tarifas.habituales,"temporal":temporal}))).into_response());
                    }
                    let tarifas = venta::tarifas(&mut db, empresa.id, fecha).map_err(Fallo::Guardado)?;
                    return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")], Json(tarifas)).into_response());
                }
                if catalogo == "contacto" {
                    let cliente = query.get("id").and_then(|id| id_documento(id)).ok_or(StatusCode::BAD_REQUEST)?;
                    let (direccion,telefono,email): (Option<String>,Option<String>,Option<String>) = db.exec_first(
                        "SELECT p.direccion,p.telefono,p.email FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
                         WHERE c.id_empresa=? AND c.id=? AND c.activo AND c.deleted_at IS NULL",(empresa.id,cliente))
                        .map_err(error_db)?.ok_or(StatusCode::NOT_FOUND)?;
                    return Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],
                        Json(json!({"direccion":direccion,"telefono":telefono,"email":email}))).into_response());
                }
                let Some((patron, salto, inicial)) = selectores::consulta(&query) else {
                    return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
                };
                let parametros = (empresa.id, &patron, &patron, salto);
                match catalogo.as_str() {
                    "terceros" => {
                        let opciones: Vec<(u64, String)> = db.exec("SELECT c.id,CONCAT(COALESCE(p.identificacion,''),' · ',TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))))
                            FROM erp_clientes c JOIN personas p ON p.id = c.id_persona WHERE c.id_empresa = ? AND c.activo AND c.deleted_at IS NULL
                            AND (LOWER(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!')
                            ORDER BY p.nombre,p.apellido,c.id LIMIT 21 OFFSET ?", parametros).map_err(error_db)?;
                        return Ok(selectores::respuesta_catalogo(opciones, inicial));
                    }
                    "productos" => {
                        let opciones: Vec<(u64, String, bool, Option<u64>, bool)> = db.exec("SELECT id,CONCAT(codigo,' · ',nombre),COALESCE(tipo_producto = 'producto',FALSE),iva_codigo,COALESCE(tipo_producto='servicio' AND iva_turistico,FALSE)
                            FROM inv_productos WHERE id_empresa = ? AND activo
                            AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
                            parametros).map_err(error_db)?;
                        let resultados = opciones.into_iter()
                            .map(|(id, texto, inventariable, iva, turistico)| json!({"id":id.to_string(),"text":texto,"inventariable":inventariable,"iva_codigo":iva,"iva_turistico":turistico}))
                            .collect();
                        return Ok(selectores::respuesta_opciones(resultados, inicial));
                    }
                    _ => return Err(StatusCode::NOT_FOUND.into()),
                }
            }
            Peticion::GuardarVenta(datos) => {
                let ambito = Ambito {
                    empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?,
                    periodo: cabecera.periodo,
                };
                let guardada = venta::guardar(&mut db, &ambito, id, &hoy, fiscal, &datos, &proyecto).map_err(Fallo::Guardado)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{}", guardada.id)).into_response()); }
                return Ok((StatusCode::CREATED, Json(json!({
                    "message":"Factura registrada.",
                    "data":{"id":guardada.id,"numero":guardada.numero,"clave_acceso":guardada.clave_acceso,
                        "subtotal":moneda(guardada.subtotal),"impuesto":moneda(guardada.impuesto),
                        "total":moneda(guardada.total),"id_asiento":guardada.asiento}
                }))).into_response());
            }
        };
        if activo {
            let componente = if listado { "Listado" } else { "Consulta" };
            crate::modulos::configuracion::vista::montar_administracion(&mut contenido, componente, ruta);
        }
        let mut respuesta = shell(&cabecera, idioma, titulo, permiso, &contenido).into_response();
        if listado {
            cabeceras_listado(&mut respuesta);
        }
        Ok(respuesta)
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(Fallo::Http(StatusCode::UNAUTHORIZED))) => sin_sesion(&headers),
        Ok(Err(Fallo::Configuracion)) if espera_json(&headers) => error_json(
            StatusCode::CONFLICT, "configuracion", "Completa la configuración inicial de la empresa antes de operar.",
        ),
        Ok(Err(Fallo::Sucursal)) if espera_json(&headers) => error_json(
            StatusCode::CONFLICT, "id_sucursal", "Selecciona una sucursal para continuar.",
        ),
        Ok(Err(Fallo::Configuracion)) => redireccion_web("/"),
        Ok(Err(Fallo::Sucursal)) => redireccion_web(crate::modulos::panel::http::RUTA_CONTEXTO),
        Ok(Err(Fallo::Guardado(compra::Error::Campo(campo, mensaje)))) =>
            error_json(StatusCode::UNPROCESSABLE_ENTITY, &campo, &mensaje),
        Ok(Err(Fallo::Guardado(compra::Error::SinPermiso))) =>
            (StatusCode::FORBIDDEN, Json(json!({"message":"Se requiere permiso para aprobar diferencias en Contabilidad."}))).into_response(),
        Ok(Err(Fallo::Guardado(compra::Error::Conflicto(mensaje)))) =>
            (StatusCode::CONFLICT, Json(json!({"message":mensaje}))).into_response(),
        Ok(Err(Fallo::Guardado(compra::Error::Base(error)))) => {
            eprintln!("Error al guardar el documento nativo ({})", match error {
                mysql::Error::MySqlError(ref error) if error.code == 1062 => "conflicto de unicidad",
                _ => "persistencia",
            });
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"message":"No se pudo registrar el documento."}))).into_response()
        }
        Ok(Err(Fallo::Http(estado))) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(super) fn moneda(centavos: u64) -> String {
    format!("{}.{:02}", centavos / 100, centavos % 100)
}

fn sin_sesion(headers: &HeaderMap) -> Response {
    if espera_json(headers) {
        StatusCode::UNAUTHORIZED.into_response()
    } else {
        redireccion_web("/")
    }
}

pub(super) fn filtros(datos: &HashMap<String, String>) -> Option<Filtros<'_>> {
    let desde = datos
        .get("desde")
        .map(String::as_str)
        .filter(|d| !d.is_empty());
    let hasta = datos
        .get("hasta")
        .map(String::as_str)
        .filter(|d| !d.is_empty());
    if desde.into_iter().chain(hasta).any(|d| !fecha_valida(d))
        || desde.zip(hasta).is_some_and(|(d, h)| d > h)
    {
        return None;
    }
    let q = datos.get("q").map_or("", |texto| texto.trim());
    let pagina = datos
        .get("page")
        .map_or(Some(1), |v| v.parse::<u64>().ok())?;
    let por_pagina = datos
        .get("per_page")
        .map_or(Some(20), |v| v.parse::<u64>().ok())?;
    if q.chars().count() > 160
        || !(1..=1_000_000).contains(&pagina)
        || !(1..=100).contains(&por_pagina)
    {
        return None;
    }
    Some(Filtros {
        desde,
        hasta,
        q,
        pagina,
        por_pagina,
        compras: None,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_fechas_y_limites() {
        assert!(fecha_valida("2024-02-29"));
        assert!(!fecha_valida("2026-02-29"));
        assert!(!fecha_valida("2026-11-31"));
        assert!(filtros(&HashMap::from([("page".into(), "0".into())])).is_none());
    }
}
