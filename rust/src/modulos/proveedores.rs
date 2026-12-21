use std::collections::HashMap;

use crate::persistencia::{Conexion, Consulta as _};
use aitrol::accesos::{ContextoAutorizado, Credencial};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::nativo::{Estado, host_valido, id_sesion, idioma, origen_valido};

use super::{
    clientes::{
        aplicacion,
        archivos,
        dominio::{Cliente as Registro, DatosCliente, Edicion, ErrorEscritura, Filtros, Pagina},
        http::filtros,
        infraestructura::{
            actualizar_persona, edicion, eliminar as borrar, persona_por_identificacion, validar_ciudad,
        },
        presentacion::{
            Acciones, Directorio as Vista, formulario_directorio, render_ficha, render_listado,
        },
    },
    configuracion::persistencia::marca,
    comercial::cartera_proveedores::{COMPRAS, CUENTAS},
    directorios::{Consulta, Directorio, paginar},
    panel::{infraestructura as panel, presentacion::shell},
};

const VISTA: Vista = Vista {
    titulo: "Proveedores",
    singular: "proveedor",
    plural: "proveedores",
    ruta: "/proveedores",
    icono: "bi-truck",
};
const RUTA: &str = "proveedores.index";
const FICHA: &str = "Detalle de proveedor";

enum Peticion {
    Listado(Filtros),
    Ficha(u64),
    Editar(Option<u64>),
}

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route("/proveedores", get(listar).post(crear))
        .route("/proveedores/create", get(nuevo))
        .route(
            "/proveedores/{id}",
            get(ficha).post(actualizar).put(actualizar).delete(eliminar),
        )
        .route("/proveedores/{id}/edit", get(editar))
        .route("/proveedores/{id}/foto", get(archivos::foto_proveedor))
        .route("/proveedores/{id}/documentos/{archivo}", get(archivos::documento_proveedor))
        .route("/proveedores/{id}/eliminar", post(eliminar))
        .route("/proveedores/documentos/liquidaciones-de-compra", get(liquidaciones))
        .route("/proveedores/documentos/liquidaciones-de-compra/{id}",get(liquidacion_detalle))
        .merge(super::comercial::liquidacion::rutas())
        .merge(super::directorios_api::rutas_proveedores())
        .layer(DefaultBodyLimit::max(archivos::LIMITE_PETICION))
}

const LIQUIDACIONES: &str = "/proveedores/documentos/liquidaciones-de-compra";
const PERMISO_LIQUIDACIONES: &str = "proveedores.documentos.liquidaciones-de-compra";

async fn liquidaciones(State(estado): State<Estado>, headers: HeaderMap, Query(q):Query<HashMap<String,String>>) -> Response {
    use crate::modulos::configuracion::administracion::{self, Acceso, Error};
    use crate::vista_acceso::escapar as e;
    use std::fmt::Write;
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO_LIQUIDACIONES,"leer"),false,move|db,sesion| {
        let periodo=sesion.periodo(db)?;let sucursal=sesion.sucursal()?;
        let buscar=q.get("q").map_or("",String::as_str).trim();
        if buscar.chars().count()>100{return Err(Error::Campo("q","La búsqueda admite 100 caracteres."));}
        let patron=format!("%{}%",buscar.to_lowercase());let texto=db.sql("CHAR","TEXT");
        let parametros=(sesion.empresa,sucursal,format!("{periodo}-01-01"),format!("{periodo}-12-31"),&patron,&patron);
        let condicion="FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='liquidaciones' AND d.fecha BETWEEN ? AND ? AND (LOWER(d.numero) LIKE ? OR LOWER(d.tercero) LIKE ?)";
        let total:u64=db.exec_first(format!("SELECT COUNT(*) {condicion}"),parametros.clone())?.unwrap_or_default();
        let pagina=q.get("page").and_then(|v|v.parse::<u64>().ok()).unwrap_or(1).clamp(1,1_000_000);
        let filas:Vec<(u64,String,String,String,u64,bool)>=db.exec(format!("SELECT d.id,d.numero,CAST(d.fecha AS {texto}),d.tercero,d.total,d.anulado_at IS NOT NULL {condicion} ORDER BY d.fecha DESC,d.id DESC LIMIT 25 OFFSET ?"),(parametros.0,parametros.1,parametros.2,parametros.3,parametros.4,parametros.5,(pagina-1)*25))?;
        let mut html=format!(r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between align-items-center"><div class="d-flex gap-3 align-items-center"><span class="clientes-icono"><i class="bi bi-receipt-cutoff"></i></span><div><h1 class="fs-3 mb-0">Liquidaciones de compra</h1><p class="mb-0 text-body-secondary">Proveedores</p></div></div>"#);
        html.push_str(r#"<div class="d-flex flex-wrap gap-2">"#);
        if sesion.cuenta.permiso("tributario.documentos.index","leer") {html.push_str(r#"<a class="btn btn-outline-primary" href="/tributario/comprobantes-electronicos?tipo=liquidaciones" data-workspace-link="tributario.comprobantes-electronicos.liquidaciones" data-workspace-label="Liquidaciones electrónicas" data-workspace-forward><i class="bi bi-file-earmark-check"></i> Comprobantes electrónicos</a>"#);}
        if sesion.cuenta.permiso(PERMISO_LIQUIDACIONES,"escribir") {write!(html,r#"<a class="btn btn-outline-primary" href="{LIQUIDACIONES}/crear?modo=reembolso" data-workspace-link="{PERMISO_LIQUIDACIONES}.reembolso" data-workspace-label="Reembolso a empleado" data-workspace-forward><i class="bi bi-person-badge"></i> Reembolso a empleado</a><a class="btn btn-primary" href="{LIQUIDACIONES}/crear" data-workspace-link="{PERMISO_LIQUIDACIONES}.crear" data-workspace-label="Nueva liquidación" data-workspace-forward><i class="bi bi-plus-lg"></i> Nueva liquidación</a>"#).unwrap();}
        html.push_str("</div>");
        write!(html,r#"</div></div><div class="app-content"><div class="container-fluid"><section class="card clientes-directorio"><form method="get" action="{LIQUIDACIONES}" class="card-body d-flex align-items-end gap-2"><div class="flex-grow-1"><label class="form-label" for="lc-q">Buscar</label><input id="lc-q" class="form-control" name="q" maxlength="100" placeholder="Número o proveedor" value="{}"></div><button class="btn btn-outline-primary">Filtrar</button></form><div class="px-3 py-2 small text-body-secondary border-top border-bottom">{total} documentos</div><div class="table-responsive"><table class="table align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Fecha</th><th>Proveedor</th><th class="text-end">Total</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,e(buscar)).unwrap();
        for (id,numero,fecha,tercero,importe,anulado) in &filas{write!(html,r#"<tr><th>{}</th><td>{}</td><td>{}</td><td class="text-end">USD {}</td><td>{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{LIQUIDACIONES}/{id}" data-workspace-link="proveedores.liquidaciones.{id}" data-workspace-label="Liquidación de compra" data-workspace-forward>Ver</a></td></tr>"#,e(numero),e(fecha),e(tercero),super::comercial::vista::importe(*importe),if *anulado{"Anulada"}else{"Registrada"}).unwrap();}
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="6"><div class="clientes-vacio text-center"><span class="clientes-icono mx-auto mb-3"><i class="bi bi-receipt-cutoff"></i></span><p class="fw-semibold">Todavía no hay documentos</p></div></td></tr>"#);}
        let buscar=super::comercial::codificar_busqueda(buscar);let pie=super::comercial::paginacion_tabla(pagina,total,25,filas.len(),|p|format!("{LIQUIDACIONES}?q={buscar}&amp;page={p}"));
        write!(html,r#"</tbody></table></div><div class="card-footer">{pie}</div></section></div></div>"#).unwrap();
        sesion.pagina(db,"Liquidaciones de compra",PERMISO_LIQUIDACIONES,&html)
    }).await
}

async fn liquidacion_detalle(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response {
    use crate::modulos::configuracion::administracion::{self,Acceso,Error};
    use crate::vista_acceso::escapar as e;
    use std::fmt::Write;
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO_LIQUIDACIONES,"leer"),false,move|db,s|{
        let texto=db.sql("CHAR","TEXT");let (numero,fecha,tercero,base,iva,total,fiscal):(String,String,String,u64,u64,u64,Option<String>)=db.exec_first(format!("SELECT numero,CAST(fecha AS {texto}),tercero,subtotal,impuesto,total,datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='liquidaciones'"),(s.empresa,s.sucursal()?,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let fiscal:Value=fiscal.as_deref().and_then(|v|serde_json::from_str(v).ok()).unwrap_or_default();let clave=fiscal["clave_acceso"].as_str().unwrap_or("");
        let (asiento,anulada):(Option<u64>,bool)=db.exec_first("SELECT (SELECT a.id FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.id_origen=d.id AND a.origen='comercial.documento' LIMIT 1),d.anulado_at IS NOT NULL FROM com_documentos d WHERE d.id_empresa=? AND d.id=?",(s.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let filas:Vec<(String,u64,u64,u64)>=db.exec("SELECT descripcion,subtotal,impuesto,total FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(s.empresa,id))?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{LIQUIDACIONES}" data-workspace-link="{PERMISO_LIQUIDACIONES}" data-workspace-label="Liquidaciones de compra" data-workspace-forward>Liquidaciones de compra</a><h1>Liquidación {}</h1><p>{} · {}</p></div></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Comprobante y proveedor</h2><p>Clave de acceso {}</p><table class="table"><thead><tr><th>Concepto</th><th class="text-end">Subtotal</th><th class="text-end">IVA</th><th class="text-end">Total</th></tr></thead><tbody>"#,e(&numero),e(&fecha),e(&tercero),e(clave));
        for (concepto,base,iva,total) in filas{write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,e(&concepto),super::comercial::vista::importe(base),super::comercial::vista::importe(iva),super::comercial::vista::importe(total)).unwrap();}
        html.push_str("</tbody></table></section>");
        let reembolso=fiscal["reembolso"].is_object();
        if let Some(comprobantes)=fiscal["reembolso"]["comprobantes"].as_array() {
            html.push_str(r#"<section class="factura-seccion"><h2><i class="bi bi-file-earmark-check"></i> Reembolso de gastos al empleado</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Comprobante original</th><th>Fecha</th><th class="text-end">Base</th><th class="text-end">IVA</th><th></th></tr></thead><tbody>"#);
            for (indice,c) in comprobantes.iter().enumerate(){
                write!(html,r#"<tr><td><strong>{}</strong><br><span class="text-body-secondary">{}</span></td><td>{}</td><td class="text-end">USD {}</td><td class="text-end">USD {}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{LIQUIDACIONES}/{id}/sustentos/{indice}/xml" title="Descargar XML original" aria-label="Descargar XML original"><i class="bi bi-download"></i></a></td></tr>"#,
                    e(c["numero"].as_str().unwrap_or_default()),e(c["proveedor"].as_str().unwrap_or_default()),e(c["fecha"].as_str().unwrap_or_default()),
                    super::comercial::vista::importe(c["subtotal"].as_u64().unwrap_or_default()),super::comercial::vista::importe(c["impuesto"].as_u64().unwrap_or_default())).unwrap();
            }
            html.push_str("</tbody></table></div><p class=\"form-text mb-0\">El reembolso se contabiliza en la cuenta por pagar al empleado. Las facturas originales quedan vinculadas como sustento.</p></section>");
        }
        write!(html,r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2>Resumen de liquidación</h2><dl class="factura-totales"><div><dt>Subtotal</dt><dd>USD {}</dd></div><div><dt>IVA</dt><dd>USD {}</dd></div><div class="factura-total"><dt>Total</dt><dd>USD {}</dd></div></dl>"#,super::comercial::vista::importe(base),super::comercial::vista::importe(iva),super::comercial::vista::importe(total)).unwrap();
        if s.cuenta.permiso("tributario.documentos.index","leer"){write!(html,r#"<a class="btn btn-outline-primary w-100" href="/tributario/comprobantes-electronicos/liquidaciones/{id}" data-workspace-link="tributario.liquidaciones.{id}" data-workspace-label="Estado SRI" data-workspace-forward>Estado y archivos SRI</a>"#).unwrap();}
        if let Some(asiento)=asiento {
            if s.cuenta.permiso("contabilidad.asientos.index","leer"){write!(html,r#"<a class="btn btn-outline-primary w-100 mt-2" href="/contabilidad/asientos/{asiento}" data-ajax-open="Asiento contable"><i class="bi bi-journal-text"></i> Asiento contable</a>"#).unwrap();}
            if !anulada && !reembolso && s.cuenta.permiso("compras.retenciones.index","escribir"){write!(html,r#"<a class="btn btn-outline-primary w-100 mt-2" href="/compras/retenciones/crear?origen={id}" data-workspace-link="compras.retenciones.crear" data-workspace-label="Registrar retención" data-workspace-forward><i class="bi bi-receipt"></i> Registrar retención</a>"#).unwrap();}
            if !anulada && s.cuenta.permiso("caja-bancos.movimientos.index","escribir")&&s.cuenta.permiso("proveedores.reportes.cuentas-por-pagar","leer"){write!(html,r#"<a class="btn btn-outline-primary w-100 mt-2" href="/proveedores/pagos/{id}/crear" data-ajax-open="Registrar pago"><i class="bi bi-cash-stack"></i> Registrar pago</a>"#).unwrap();}
            if !anulada && s.cuenta.permiso(PERMISO_LIQUIDACIONES,"actualizar"){write!(html,r#"<a class="btn btn-outline-danger w-100 mt-2" href="{LIQUIDACIONES}/{id}/anular"><i class="bi bi-x-circle"></i> Anular liquidación</a>"#).unwrap();}
        }
        html.push_str("</section></aside></div></div></main>");s.pagina(db,"Liquidación de compra",PERMISO_LIQUIDACIONES,&html)
    }).await
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    responder(estado, headers, Peticion::Editar(None)).await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    responder(estado, headers, Peticion::Editar(Some(id))).await
}

async fn crear(
    State(estado): State<Estado>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    recibir(estado, headers, None, req).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    recibir(estado, headers, Some(id), req).await
}

async fn recibir(estado: Estado, headers: HeaderMap, id: Option<u64>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return StatusCode::UNAUTHORIZED.into_response(); }
    match archivos::entrada(req).await {
        Ok(datos) => modificar(estado, headers, id, Some(datos)).await,
        Err(error) => error,
    }
}

async fn eliminar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    modificar(estado, headers, Some(id), None).await
}

pub async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(datos): Query<HashMap<String, String>>,
) -> Response {
    let Some(filtros) = filtros(&datos) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    responder(estado, headers, Peticion::Listado(filtros)).await
}

pub async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if id.is_empty()
        || id.len() > 18
        || id.starts_with('0')
        || !id.bytes().all(|b| b.is_ascii_digit())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    responder(estado, headers, Peticion::Ficha(id.parse().unwrap())).await
}

async fn responder(estado: Estado, headers: HeaderMap, peticion: Peticion) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let base = estado.base.clone();
    let seleccion = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let db_error = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(base).map_err(db_error)?;
        let cuenta = panel::Cuenta::cargar(&mut db, id)
            .map_err(db_error)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            cuenta.empresa,
            Credencial::SesionWeb,
            None,
            RUTA,
        )
        .map_err(|_| StatusCode::FORBIDDEN)?;
        let accion = match peticion {
            Peticion::Editar(None) => "escribir",
            Peticion::Editar(Some(_)) => "actualizar",
            _ => "leer",
        };
        if !cuenta.permiso("proveedores.lista", accion) {
            return Err(StatusCode::FORBIDDEN);
        }

        let (titulo, html) = match peticion {
            Peticion::Listado(filtros) => {
                let consulta = Consulta {
                    directorio: Directorio::Proveedores,
                    empresa: contexto.id_empresa(),
                    busqueda: Some(filtros.busqueda.as_str()).filter(|texto| !texto.is_empty()),
                    pagina: filtros.pagina,
                    por_pagina: filtros.por_pagina,
                };
                let (total, ids) = paginar(&mut db, &consulta).map_err(db_error)?;
                let proveedores =
                    registros(&mut db, contexto.id_empresa(), &ids).map_err(db_error)?;
                (
                    VISTA.titulo,
                    render_listado(
                        &Pagina {
                            clientes: proveedores,
                            total,
                        },
                        &filtros,
                        &VISTA,
                        Acciones {
                            crear: cuenta.permiso("proveedores.lista", "escribir"),
                            editar: cuenta.permiso("proveedores.lista", "actualizar"),
                            eliminar: cuenta.permiso("proveedores.lista", "eliminar"),
                            estado_cuenta: cuenta.permiso(CUENTAS, "leer"),
                            compras: cuenta.permiso(COMPRAS, "leer"),
                            apertura: cuenta.usuario.administrador,
                        },
                    ),
                )
            }
            Peticion::Ficha(id) => {
                let proveedor = registros(&mut db, contexto.id_empresa(), &[id])
                    .map_err(db_error)?
                    .pop()
                    .ok_or(StatusCode::NOT_FOUND)?;
                (FICHA, render_ficha(&proveedor, &VISTA, cuenta.permiso(CUENTAS, "leer"), cuenta.permiso(COMPRAS, "leer")))
            }
            Peticion::Editar(id) => {
                let datos = if let Some(id) = id {
                    edicion(&mut db, contexto.id_empresa(), id, true)
                        .map_err(db_error)?
                        .ok_or(StatusCode::NOT_FOUND)?
                } else {
                    Edicion::default()
                };
                let titulo = if id.is_some() {
                    "Editar proveedor"
                } else {
                    "Nuevo proveedor"
                };
                (titulo, formulario_directorio(id, &datos, &VISTA))
            }
        };
        let (_, anio) = panel::fecha(&mut db).map_err(db_error)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (empresa == contexto.id_empresa()).then_some((sucursal, periodo))
        });
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(db_error)?;
        Ok((cabecera, titulo, html))
    })
    .await;
    match resultado {
        Ok(Ok((cabecera, titulo, html))) => {
            shell(&cabecera, idioma(&estado, &headers), titulo, RUTA, &html).into_response()
        }
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn modificar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    formulario: Option<archivos::Entrada>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let ajax = headers
        .get(header::ACCEPT)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.contains("application/json"));
    let (accion, mensaje) = match (id, formulario.is_some()) {
        (_, false) => ("eliminar", "Proveedor eliminado del listado."),
        (None, true) => ("escribir", "Proveedor registrado."),
        (Some(_), true) => ("actualizar", "Proveedor actualizado."),
    };
    let base = estado.base.clone();
    let raiz = estado.archivos_privados.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let disponible = |_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "",
                "No se pudo guardar el cambio.",
            )
        };
        let mut db = Conexion::abrir(base).map_err(disponible)?;
        let cuenta = panel::Cuenta::cargar(&mut db, usuario)
            .map_err(disponible)?
            .ok_or((
                StatusCode::UNAUTHORIZED,
                "",
                "Tu sesión venció. Vuelve a iniciar sesión.",
            ))?;
        let empresa = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
            .filter(|_| cuenta.permiso("proveedores.lista", accion))
            .ok_or((
                StatusCode::FORBIDDEN,
                "",
                "Tu cuenta no tiene permiso para realizar esta acción.",
            ))?;
        let resultado = if let Some(archivos::Entrada { campos: mut formulario, adjuntos }) = formulario {
            if id.is_none() {
                crate::modulos::personas::completar_directorio(&mut db,&mut formulario).map_err(|_|(StatusCode::SERVICE_UNAVAILABLE,"","No se pudo consultar la persona."))?;
            }
            let mut datos = aplicacion::validar(&formulario)
                .map_err(|(campo, mensaje)| (StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje))?;
            let mut perfil = json!({"contactos":datos.perfil["contactos"]});
            for campo in ["ciudad", "provincia"] {
                if let Some(valor) = formulario.get(campo).map(|v| v.trim()) {
                    if valor.chars().count() > 100 {
                        return Err((
                            StatusCode::UNPROCESSABLE_ENTITY,
                            campo,
                            "El valor excede la longitud permitida.",
                        ));
                    }
                    perfil[campo] = if valor.is_empty() {
                        Value::Null
                    } else {
                        json!(valor)
                    };
                }
            }
            datos.perfil = perfil;
            datos.persona.retain(|(campo, valor)| {
                (id.is_some() || valor.is_some()) && (matches!(*campo, "nombre" | "apellido") || formulario.contains_key(*campo))
            });
            archivos::guardar(&mut db, &raiz, empresa.id, true, adjuntos, |tx|
                guardar(tx, empresa.id, usuario, id, datos))
        } else {
            borrar(
                &mut db,
                empresa.id,
                id.expect("la ruta recibe un proveedor"),
                true,
            )
        };
        resultado.map_err(|error| match error {
            ErrorEscritura::NoExiste => (StatusCode::NOT_FOUND, "", "Proveedor no encontrado."),
            ErrorEscritura::Ubicacion => (StatusCode::UNPROCESSABLE_ENTITY, "id_ciudad", "La ciudad seleccionada no existe."),
            ErrorEscritura::Duplicado => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "identificacion",
                "Ya existe un proveedor con esta identificación.",
            ),
            ErrorEscritura::Almacenamiento => (
                StatusCode::SERVICE_UNAVAILABLE,
                "",
                "No se pudo guardar el cambio.",
            ),
        })
    })
    .await;
    match resultado {
        Ok(Ok(())) if !ajax => Redirect::to("/proveedores").into_response(),
        Ok(Ok(())) => (
            if id.is_none() {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"message": mensaje})),
        )
            .into_response(),
        Ok(Err((codigo, campo, mensaje))) => {
            let mut cuerpo = json!({"message": mensaje});
            if !campo.is_empty() {
                cuerpo["errors"] = json!({campo: [mensaje]});
            }
            (codigo, Json(cuerpo)).into_response()
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(super) fn guardar(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    datos: DatosCliente,
) -> Result<(u64, u64), ErrorEscritura> {
    validar_ciudad(db, &datos)?;
    let tipo = match datos.tipo {
        1 => "cedula",
        2 => "ruc",
        _ => "pasaporte",
    };
    let marca = marca(db);
    let mut perfil = serde_json::Map::new();
    let mut contacto_anterior = (None::<String>,None::<String>,None::<String>);
    if let Some(id) = id {
        let anterior: Option<(u64, Option<String>,Option<String>,Option<String>,Option<String>)> = db.exec_first(
            "SELECT id,perfil,email,telefono,direccion FROM erp_proveedores
            WHERE id_empresa = ? AND id = ? AND deleted_at IS NULL FOR UPDATE",
            (empresa, id),
        )?;
        let (_, anterior,email,telefono,direccion) = anterior.ok_or(ErrorEscritura::NoExiste)?;
        contacto_anterior=(email,telefono,direccion);
        if let Some(anterior) = anterior {
            let valor: Value =
                serde_json::from_str(&anterior).map_err(|_| ErrorEscritura::Almacenamiento)?;
            if let Some(campos) = valor.as_object() {
                perfil = campos.clone();
            }
        }
    }
    let campo = |clave| {
        datos
            .persona
            .iter()
            .find(|(campo, _)| *campo == clave)
            .and_then(|(_, v)| v.as_deref())
    };
    let nombres = campo("nombre").unwrap_or_default();
    let nombre = format!("{nombres} {}", campo("apellido").unwrap_or_default())
        .trim_end()
        .to_owned();
    let persona =
        persona_por_identificacion(db, datos.tipo, &datos.identificacion, nombres, usuario)?;
    let duplicado: Option<u64> = db.exec_first("SELECT id FROM erp_proveedores
        WHERE id_empresa = ? AND tipo_identificacion = ? AND identificacion = ? AND id <> ? LIMIT 1",
        (empresa,tipo,&datos.identificacion,id.unwrap_or(0)))?;
    if duplicado.is_some() {
        return Err(ErrorEscritura::Duplicado);
    }
    perfil.extend(datos.perfil.as_object().expect("perfil validado").clone());
    let perfil = Value::Object(perfil).to_string();
    let (correo_persona,telefono_persona,direccion_persona):(Option<String>,Option<String>,Option<String>)=db.exec_first("SELECT email,telefono,direccion FROM personas WHERE id=?",(persona,))?.ok_or(ErrorEscritura::Almacenamiento)?;
    let contacto = |clave,persona:Option<String>,anterior:Option<String>| {
        if datos.persona.iter().any(|(nombre,_)| *nombre==clave) {campo(clave).map(str::to_owned)} else {persona.or(anterior)}
    };
    let (correo, telefono, direccion) = (contacto("email",correo_persona,contacto_anterior.0),contacto("telefono",telefono_persona,contacto_anterior.1),contacto("direccion",direccion_persona,contacto_anterior.2));
    let id = if let Some(id) = id {
        db.exec_drop(&format!("UPDATE erp_proveedores SET id_persona = ?,tipo_identificacion = ?,identificacion = ?,
            nombre = ?,email = ?,telefono = ?,direccion = ?,activo = ?,perfil = ?,id_usuario_modificacion = ?,updated_at = {marca}
            WHERE id_empresa = ? AND id = ?"), (persona,tipo,&datos.identificacion,nombre,correo,telefono,direccion,datos.activo,perfil,usuario,empresa,id))?;
        id
    } else {
        super::empresas::insertar_id(db, &format!("INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre,
            email,telefono,direccion,activo,perfil,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            (empresa,persona,tipo,&datos.identificacion,nombre,correo,telefono,direccion,datos.activo,perfil,usuario))?
    };
    actualizar_persona(db, persona, usuario, datos.persona)?;
    Ok((id, persona))
}

fn registros(db: &mut Conexion, empresa: u64, ids: &[u64]) -> mysql::Result<Vec<Registro>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marcas = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let creado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.created_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.created_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let actualizado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.updated_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.updated_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let sql = format!(
        "SELECT d.id, COALESCE(NULLIF(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), ''), d.nombre),
            CASE d.tipo_identificacion WHEN 'cedula' THEN 1 WHEN 'ruc' THEN 2 WHEN 'pasaporte' THEN 3 ELSE 0 END,
            d.identificacion, COALESCE(p.email, d.email), COALESCE(p.telefono, d.telefono),
            COALESCE(p.direccion, d.direccion), d.activo, creador.name,
            {creado}, editor.name,
            CASE WHEN editor.id IS NULL AND d.updated_at = d.created_at THEN NULL
                ELSE {actualizado} END
         FROM erp_proveedores d
         LEFT JOIN personas p ON p.id = d.id_persona
         LEFT JOIN users creador ON creador.id = d.id_usuario_creacion AND creador.id_empresa = d.id_empresa
         LEFT JOIN users editor ON editor.id = d.id_usuario_modificacion AND editor.id_empresa = d.id_empresa
         WHERE d.id_empresa = ? AND d.deleted_at IS NULL AND d.id IN ({marcas})
         ORDER BY d.nombre, d.id"
    );
    let parametros = std::iter::once(empresa)
        .chain(ids.iter().copied())
        .map(mysql::Value::from)
        .collect();
    Ok(db
        .exec(sql, mysql::Params::Positional(parametros))?
        .into_iter()
        .map(
            |(
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            )| Registro {
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            },
        )
        .collect())
}
