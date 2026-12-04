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
    aplicacion, compra,
    dominio::{Ambito, Filtros, Registro},
    mysql as persistencia, venta, vista,
};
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
                          Path(id): Path<String>| async move {
                        let Some(id) = id_documento(&id) else {
                            return StatusCode::NOT_FOUND.into_response();
                        };
                        atender(estado, headers, registro, ruta, Peticion::Detalle(id)).await
                    },
                ),
            )
    })
    .route("/ventas/documentos/crear", get(formulario_venta))
    .route("/ventas/documentos/opciones/{catalogo}", get(opciones_venta))
    .route("/ventas/documentos", post(guardar_venta).layer(DefaultBodyLimit::max(128 * 1024)))
    .route("/compras/documentos/crear", get(formulario_compra))
    .route("/compras/documentos/opciones/{catalogo}", get(opciones_compra))
    .route("/compras/documentos", post(guardar_compra).layer(DefaultBodyLimit::max(128 * 1024)))
}

enum Peticion {
    Listado(HashMap<String, String>),
    Detalle(u64),
    FormularioCompra,
    OpcionesCompra(String, HashMap<String, String>),
    GuardarCompra(Value),
    FormularioVenta,
    OpcionesVenta(String, HashMap<String, String>),
    GuardarVenta(Value),
}

enum Fallo {
    Http(StatusCode),
    Configuracion,
    Sucursal,
    Guardado(compra::Error),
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

async fn formulario_venta(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::FormularioVenta).await
}

async fn opciones_venta(
    State(estado): State<Estado>, headers: HeaderMap,
    Path(catalogo): Path<String>, Query(query): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, Registro::Venta, venta::RUTA_VENTA, Peticion::OpcionesVenta(catalogo, query)).await
}

async fn guardar_venta(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    recibir_documento(estado, headers, req, Registro::Venta).await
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
    let (ruta, peticion) = if matches!(registro, Registro::Venta) {
        (venta::RUTA_VENTA, Peticion::GuardarVenta(datos))
    } else {
        (compra::RUTA_COMPRA, Peticion::GuardarCompra(datos))
    };
    atender(estado, headers, registro, ruta, peticion).await
}

fn formulario_a_documento(formulario: HashMap<String, String>) -> Result<Value, Response> {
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

fn id_documento(id: &str) -> Option<u64> {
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
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            Some(empresa),
            Credencial::SesionWeb,
            sucursal,
            registro.permiso(),
        )
        .map_err(|_| Fallo::Sucursal)?;
        let es_escritura = matches!(peticion, Peticion::FormularioCompra | Peticion::OpcionesCompra(..) | Peticion::GuardarCompra(_)
            | Peticion::FormularioVenta | Peticion::OpcionesVenta(..) | Peticion::GuardarVenta(_));
        if !cuenta.permiso(registro.permiso(), if es_escritura { "escribir" } else { "leer" }) {
            return Err(Fallo::Http(StatusCode::FORBIDDEN));
        }
        let mut repositorio = persistencia::DocumentosSql(&mut db);
        let fallo = |error| match error {
            aplicacion::Error::SinSucursal => Fallo::Sucursal,
            aplicacion::Error::Almacenamiento => Fallo::Http(StatusCode::SERVICE_UNAVAILABLE),
        };
        let contenido = match peticion {
            Peticion::Listado(q) => {
                let filtros = filtros(&q).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                let pagina = aplicacion::listar(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    &filtros,
                )
                .map_err(fallo)?;
                vista::listado(registro, ruta, &filtros, &pagina,
                    cuenta.permiso(registro.permiso(), "escribir"))
            }
            Peticion::Detalle(id) => {
                let detalle = aplicacion::detalle(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    id,
                )
                .map_err(fallo)?
                .ok_or(StatusCode::NOT_FOUND)?;
                vista::detalle(registro, ruta, &detalle)
            }
            Peticion::FormularioCompra => vista::formulario_compra(&hoy, cabecera.periodo),
            Peticion::OpcionesCompra(catalogo, query) => {
                use crate::modulos::selectores;
                let (tabla, filtro, identificador) = match catalogo.as_str() {
                    "terceros" => ("erp_proveedores", "deleted_at IS NULL AND", "identificacion"),
                    "productos" => ("inv_productos", "", "codigo"),
                    _ => return Err(StatusCode::NOT_FOUND.into()),
                };
                let Some((patron, salto, inicial)) = selectores::consulta(&query) else {
                    return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
                };
                let opciones: Vec<(u64, String)> = db.exec(format!("SELECT id,CONCAT({identificador},' · ',nombre) FROM {tabla}
                    WHERE id_empresa = ? AND activo AND {filtro} (LOWER(nombre) LIKE LOWER(?) OR LOWER({identificador}) LIKE LOWER(?))
                    ORDER BY nombre,id LIMIT 21 OFFSET ?"), (empresa.id, &patron, &patron, salto)).map_err(error_db)?;
                return Ok(selectores::respuesta_catalogo(opciones, inicial));
            }
            Peticion::GuardarCompra(datos) => {
                let ambito = Ambito {
                    empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?,
                    periodo: cabecera.periodo,
                };
                let guardada = compra::guardar(&mut db, &ambito, id, &datos).map_err(Fallo::Guardado)?;
                if !json { return Ok(redireccion_web(compra::RUTA_COMPRA)); }
                return Ok((StatusCode::CREATED, Json(json!({
                    "message":"Documento registrado.",
                    "data": {"id":guardada.id,"numero":guardada.numero,"subtotal":moneda(guardada.subtotal),
                        "impuesto":moneda(guardada.impuesto),"total":moneda(guardada.subtotal+guardada.impuesto),
                        "id_asiento":guardada.asiento}
                }))).into_response());
            }
            Peticion::FormularioVenta => {
                let sucursal = contexto.id_sucursal().ok_or(Fallo::Sucursal)?;
                let bodegas: Vec<(u64, String)> = db.exec("SELECT id,nombre FROM inv_bodegas
                    WHERE id_empresa = ? AND id_sucursal = ? AND activo ORDER BY nombre,id", (empresa.id,sucursal)).map_err(error_db)?;
                vista::formulario_venta(&hoy, cabecera.periodo, &bodegas)
            }
            Peticion::OpcionesVenta(catalogo, query) => {
                use crate::modulos::selectores;
                let sql = match catalogo.as_str() {
                    "terceros" => "SELECT c.id,CONCAT(COALESCE(p.identificacion,''),' · ',TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))))
                        FROM erp_clientes c JOIN personas p ON p.id = c.id_persona WHERE c.id_empresa = ? AND c.activo
                        AND (LOWER(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) LIKE LOWER(?) OR LOWER(p.identificacion) LIKE LOWER(?))
                        ORDER BY p.nombre,p.apellido,c.id LIMIT 21 OFFSET ?",
                    "productos" => "SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa = ? AND activo
                        AND (LOWER(nombre) LIKE LOWER(?) OR LOWER(codigo) LIKE LOWER(?)) ORDER BY nombre,id LIMIT 21 OFFSET ?",
                    _ => return Err(StatusCode::NOT_FOUND.into()),
                };
                let Some((patron, salto, inicial)) = selectores::consulta(&query) else {
                    return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
                };
                let opciones: Vec<(u64, String)> = db.exec(sql, (empresa.id, &patron, &patron, salto)).map_err(error_db)?;
                return Ok(selectores::respuesta_catalogo(opciones, inicial));
            }
            Peticion::GuardarVenta(datos) => {
                let ambito = Ambito {
                    empresa: contexto.id_empresa(),
                    sucursal: contexto.id_sucursal().ok_or(Fallo::Sucursal)?,
                    periodo: cabecera.periodo,
                };
                let guardada = venta::guardar(&mut db, &ambito, id, &hoy, fiscal, &datos).map_err(Fallo::Guardado)?;
                if !json { return Ok(axum::response::Redirect::to(&format!("{ruta}/{}", guardada.id)).into_response()); }
                return Ok((StatusCode::CREATED, Json(json!({
                    "message":"Factura registrada.",
                    "data":{"id":guardada.id,"numero":guardada.numero,"clave_acceso":guardada.clave_acceso,
                        "subtotal":moneda(guardada.subtotal),"impuesto":moneda(guardada.impuesto),
                        "total":moneda(guardada.total),"id_asiento":guardada.asiento}
                }))).into_response());
            }
        };
        Ok(shell(&cabecera, idioma, registro.titulo(), registro.permiso(), &contenido).into_response())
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

fn moneda(centavos: u64) -> String {
    format!("{}.{:02}", centavos / 100, centavos % 100)
}

fn sin_sesion(headers: &HeaderMap) -> Response {
    if espera_json(headers) {
        StatusCode::UNAUTHORIZED.into_response()
    } else {
        redireccion_web("/")
    }
}

fn filtros(datos: &HashMap<String, String>) -> Option<Filtros<'_>> {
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
