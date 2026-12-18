//! Presupuestos por sucursal y centro de costo, y solicitudes de compra.
use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::api::{self, Accion},
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::Conexion,
    vista_acceso::escapar as e,
};

mod datos;
mod ofertas;
mod proveedores;
mod seguimiento;
use datos::{Actor, Ambito, Presupuesto};

const ORDEN: &str = "compras.ordenes-compra.index";
const APROBACION: &str = "compras.aprobaciones.index";
const PRESUPUESTOS: &str = "/compras/presupuestos";
const SOLICITUDES: &str = "/compras/solicitudes";
type Filtros = HashMap<String, String>;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(seguimiento::rutas())
        .merge(proveedores::rutas())
        .merge(ofertas::rutas())
        .route(
            PRESUPUESTOS,
            get(presupuestos)
                .put(guardar_presupuesto)
                .post(guardar_presupuesto),
        )
        .route("/compras/presupuestos/{id}/solicitar", get(nueva))
        .route(SOLICITUDES, get(solicitudes).post(crear))
        .route("/compras/solicitudes/{id}", get(detalle))
        .route("/compras/solicitudes/{id}/decidir", post(decidir))
        .route("/compras/solicitudes/{id}/generar-orden", post(convertir))
        .route("/compras/solicitudes/{id}/cancelar", post(cancelar))
        .route(
            "/api/v1/compras/presupuestos",
            get(api_presupuestos).put(api_guardar_presupuesto),
        )
        .route(
            "/api/v1/compras/solicitudes",
            get(api_solicitudes).post(api_crear),
        )
        .route("/api/v1/compras/solicitudes/{id}", get(api_detalle))
        .route(
            "/api/v1/compras/solicitudes/{id}/decidir",
            post(api_decidir),
        )
        .route(
            "/api/v1/compras/solicitudes/{id}/generar-orden",
            post(api_convertir),
        )
        .route(
            "/api/v1/compras/solicitudes/{id}/cancelar",
            post(api_cancelar),
        )
        .route(
            "/compras/ordenes-compra/{id}/anular",
            get(formulario_anular_orden).post(anular_orden),
        )
        .route(
            "/api/v1/compras/ordenes-compra/{id}/anular",
            post(api_anular_orden),
        )
        .route(
            "/api/v1/compras/ordenes-compra/{id}/aprobacion",
            get(api_aprobacion).post(api_decidir_orden),
        )
        .route(
            "/api/v1/compras/ordenes-compra/aprobaciones",
            get(api_aprobaciones),
        )
        .route(
            "/api/v1/compras/ordenes-compra/politica-aprobacion",
            get(api_politica).put(api_guardar_politica),
        )
        .layer(DefaultBodyLimit::max(128 * 1024))
}

fn ambito(sesion: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
    })
}

fn actor(sesion: &Sesion) -> Actor<'_> {
    Actor {
        id: sesion.cuenta.usuario.id,
        nombre: &sesion.cuenta.nombre,
        revisor: sesion.cuenta.permiso(APROBACION, "actualizar"),
    }
}

fn id_ruta(valor: &str) -> Result<u64, Error> {
    valor
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0 && *id <= 999_999_999_999_999_999 && !valor.starts_with('0'))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn pagina(filtros: &Filtros) -> u64 {
    filtros
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .clamp(1, 100_000)
}

fn anio(valor: &Value, actual: u16) -> Result<u16, Error> {
    administracion::entero(valor)
        .filter(|anio| (1900..=u64::from(actual) + 1).contains(anio))
        .map(|anio| anio as u16)
        .ok_or(Error::Campo("anio", "Selecciona un año válido."))
}

fn filtro_estado(filtros: &Filtros) -> Result<Option<&str>, Error> {
    let estado = filtros
        .get("estado")
        .map(String::as_str)
        .filter(|e| !e.is_empty());
    if estado.is_some_and(|estado| !datos::ESTADOS.iter().any(|(clave, _)| *clave == estado)) {
        return Err(Error::Campo("estado", "Selecciona un estado válido."));
    }
    Ok(estado)
}

fn resultado(s: &Sesion, id: u64, detalle: Value, creado: bool) -> Response {
    let url = format!("{SOLICITUDES}/{id}");
    if s.json {
        (
            if creado {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data": {"url": url, "detalle": detalle}})),
        )
            .into_response()
    } else {
        Redirect::to(&url).into_response()
    }
}

fn titulo(titulo: &str, enlace: &str, etiqueta: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap justify-content-between gap-2 align-items-center"><div class="d-flex gap-3 align-items-center listado-cabecera-titulo"><span class="clientes-icono" aria-hidden="true"><i class="bi bi-clipboard2-check"></i></span><div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">Compras</p></div></div><div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary" href="/compras/seguimiento"><i class="bi bi-bar-chart-line me-1" aria-hidden="true"></i>Seguimiento</a><a class="btn btn-outline-secondary" href="{enlace}">{etiqueta}</a></div></div></div><div class="app-content"><div class="container-fluid">"#
    )
}

async fn presupuestos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<Filtros>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN, "leer"), false, move |db, s| {
        let (_, vigente) = fecha(db)?;
        let anio = if let Some(valor) = filtros.get("anio") { anio(&json!(valor), vigente)? } else { s.periodo(db)? };
        let p = pagina(&filtros);
        let (filas, total) = datos::presupuestos(db, ambito(&s)?, anio, p)?;
        let mut html = titulo("Presupuestos de compra", SOLICITUDES, "Solicitudes de compra");
        write!(html, r#"<section class="card"><form class="card-header d-flex gap-2 align-items-end" method="get"><label>Año<input class="form-control" type="number" name="anio" min="1900" max="{}" value="{anio}"></label><button class="btn btn-primary">Consultar</button></form>"#, vigente+1).unwrap();
        if s.cuenta.usuario.administrador {
            let centros = datos::centros(db, s.empresa)?;
            html.push_str(r#"<form class="card-body row g-2 align-items-end border-bottom" method="post" action="/compras/presupuestos"><label class="col-md-6">Centro de costo<select class="form-select" name="id_centro_costo" required><option value="">Selecciona un centro activo</option>"#);
            for (id, codigo, nombre) in centros { write!(html, r#"<option value="{id}">{} · {}</option>"#, e(&codigo), e(&nombre)).unwrap(); }
            write!(html, r#"</select></label><input type="hidden" name="anio" value="{anio}"><label class="col-md-4">Presupuesto USD<input class="form-control" type="number" step="0.01" min="0" max="10000000000000" name="monto" required></label><div class="col-md-2"><button class="btn btn-primary">Guardar</button></div></form>"#).unwrap();
        }
        html.push_str(r#"<div class="table-responsive"><table class="table table-hover mb-0"><thead><tr><th>Centro de costo</th><th>Presupuesto</th><th>Reservado</th><th>Comprometido</th><th>Disponible</th><th>Acciones</th></tr></thead><tbody>"#);
        let cantidad = filas.len();
        for fila in filas {
            let accion = if fila.activo && s.cuenta.permiso(ORDEN, "escribir") { format!(r#"<a class="btn btn-sm btn-outline-primary" href="{PRESUPUESTOS}/{id}/solicitar" data-workspace-link="compras.solicitudes.create.{id}" data-workspace-label="Nueva solicitud de compra" data-workspace-forward>Solicitar compra</a>"#, id=fila.id) } else { String::new() };
            write!(html, "<tr><td>{} · {}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"fw-semibold\">{}</td><td>{accion}</td></tr>", e(&fila.codigo), e(&fila.centro), datos::decimal(fila.monto,2), datos::decimal(fila.reservado,2), datos::decimal(fila.comprometido,2), datos::decimal(fila.disponible()?,2)).unwrap();
        }
        if total == 0 { html.push_str("<tr><td colspan=\"6\" class=\"text-center text-body-secondary\">Sin presupuestos en este ejercicio.</td></tr>"); }
        html.push_str("</tbody></table></div></section>");
        html.push_str(&super::vista::paginacion_tabla(p, total, 25, cantidad, |p| format!("{PRESUPUESTOS}?anio={anio}&amp;page={p}")));
        html.push_str("</div></div>");
        s.pagina(db, "Presupuestos de compra", ORDEN, &html)
    }).await
}

async fn guardar_presupuesto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let entrada = match administracion::datos(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "leer"),
        true,
        move |db, s| {
            if !s.cuenta.usuario.administrador {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let (_, vigente) = fecha(db)?;
            let anio = anio(&entrada["anio"], vigente)?;
            let fila = datos::guardar_presupuesto(db, ambito(&s)?, actor(&s), anio, &entrada)?;
            Ok(if s.json {
                Json(json!({"data":fila.presentar()?})).into_response()
            } else {
                Redirect::to(&format!("{PRESUPUESTOS}?anio={anio}")).into_response()
            })
        },
    )
    .await
}

async fn nueva(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN,"escribir"), false, move |db, s| {
        let p = datos::presupuesto(db, ambito(&s)?, id_ruta(&id)?)?;
        if !p.activo { return Err(Error::Conflicto("El presupuesto pertenece a un centro de costo inactivo.")); }
        let (hoy, actual) = fecha(db)?;
        let fecha = if p.anio == actual { hoy } else { format!("{}-01-01", p.anio) };
        let html = super::orden::formulario_solicitud(p.id,&p.centro,p.anio,&fecha,p.disponible()?,s.cuenta.permiso("compras.documentos.index","leer"));
        s.pagina(db,"Nueva solicitud de compra",ORDEN,&html)
    }).await
}

async fn solicitudes(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<Filtros>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN,"leer"), false, move |db,s| {
        let filtro = filtro_estado(&filtros)?;
        let p = pagina(&filtros);
        let (filas, total) = datos::solicitudes(db, ambito(&s)?, filtro, p)?;
        let mut html = titulo("Solicitudes de compra", PRESUPUESTOS, "Presupuestos de compra");
        html.push_str(r#"<section class="card clientes-directorio"><form method="get" class="row g-2 align-items-end m-0 p-3 border-bottom"><label class="col-md-5"><span class="form-label d-block">Estado</span><select class="form-select" name="estado"><option value="">Todos</option>"#);
        for (clave, etiqueta) in datos::ESTADOS { write!(html, "<option value=\"{clave}\"{}>{etiqueta}</option>", if filtro == Some(clave) { " selected" } else { "" }).unwrap(); }
        write!(html,r#"</select></label><div class="col-auto"><button class="btn btn-primary">Filtrar</button></div></form><div class="px-3 py-2 small text-body-secondary border-bottom">{total} solicitudes</div><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Fecha</th><th>Centro de costo</th><th>Estado</th><th class="text-end">Total USD</th><th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#).unwrap();
        let cantidad = filas.len();
        for fila in filas { write!(html, r#"<tr><th scope="row"><a href="{SOLICITUDES}/{id}" data-workspace-link="compras.solicitudes.{id}" data-workspace-label="Solicitud SOL-{id}" data-workspace-forward>SOL-{id}</a></th><td>{}</td><td>{}</td><td><span class="badge {}">{}</span></td><td class="text-end">{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{SOLICITUDES}/{id}" data-workspace-link="compras.solicitudes.{id}" data-workspace-label="Solicitud SOL-{id}" data-workspace-forward><i class="bi bi-eye me-1" aria-hidden="true"></i>Ver detalle</a></td></tr>"#, e(&fila.fecha), e(&fila.centro), clase_estado(&fila.estado), datos::etiqueta(&fila.estado), datos::decimal(fila.total,2),id=fila.id).unwrap(); }
        if total==0 {html.push_str("<tr><td colspan=\"6\" class=\"text-center text-body-secondary p-4\">Sin solicitudes.</td></tr>");}
        html.push_str("</tbody></table></div></section>");
        html.push_str(&super::vista::paginacion_tabla(p,total,25,cantidad,|p| format!("{SOLICITUDES}?estado={}&amp;page={p}",filtro.unwrap_or(""))));
        html.push_str("</div></div>");
        s.pagina(db,"Solicitudes de compra",ORDEN,&html)
    }).await
}

fn clase_estado(estado:&str)->&'static str {
    match estado {"pendiente"=>"text-bg-warning","reservada"=>"text-bg-success","convertida"=>"text-bg-primary","rechazada"=>"text-bg-danger",_=>"text-bg-secondary"}
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN,"leer"), false, move |db,s| {
        let id = id_ruta(&id)?;
        let a=ambito(&s)?;
        let datos = datos::detalle(db, a, id)?;
        let comparador=ofertas::disponible(db)?;
        let hay_ofertas=ofertas::hay_ofertas(db,a,id)?;
        let adjudicada=ofertas::adjudicacion(db,a,id)?;
        let solicitud = &datos["solicitud"];
        let texto = |clave: &str| e(solicitud[clave].as_str().unwrap_or(""));
        let estado = solicitud["estado"].as_str().unwrap_or("");
        let autor = solicitud["id_usuario_creacion"].as_u64() == Some(s.cuenta.usuario.id);
        let revisor = s.cuenta.permiso(APROBACION,"actualizar");
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{SOLICITUDES}"><i class="bi bi-arrow-left" aria-hidden="true"></i> Solicitudes de compra</a><h1>Solicitud SOL-{id}</h1><p>{} · {}</p></div><span class="badge {}">{}</span></header><div class="factura-distribucion"><div class="factura-cuerpo">
            <section class="factura-seccion"><h2><i class="bi bi-clipboard2-check" aria-hidden="true"></i> Solicitud de compra</h2><dl class="row mb-0"><dt class="col-sm-4">Centro de costo</dt><dd class="col-sm-8">{}</dd><dt class="col-sm-4">Fecha</dt><dd class="col-sm-8">{}</dd><dt class="col-sm-4">Motivo</dt><dd class="col-sm-8 text-break">{}</dd></dl></section>
            <section class="factura-seccion factura-detalle"><h2><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Concepto</th><th class="text-end">Cantidad</th><th class="text-end">Precio</th><th class="text-end">Total USD</th></tr></thead><tbody>"#,texto("fecha"),texto("centro"),clase_estado(estado),datos::etiqueta(estado),texto("centro"),texto("fecha"),texto("motivo"));
        if let Some(lineas)=datos["lineas"].as_array() { for l in lineas { let campo=|c:&str|e(l[c].as_str().unwrap_or("")); write!(html,"<tr><th scope=\"row\">{}</th><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td></tr>",campo("descripcion"),campo("cantidad"),campo("precio"),campo("total")).unwrap(); } }
        html.push_str("</tbody></table></div></section>");
        if comparador {write!(html,r#"<section class="factura-seccion"><div class="factura-seccion-barra"><h2><i class="bi bi-bar-chart-line" aria-hidden="true"></i> Cotizaciones de proveedores</h2><a class="btn btn-outline-primary" href="{SOLICITUDES}/{id}/ofertas" data-workspace-link="compras.solicitudes.{id}.ofertas" data-workspace-label="Ofertas SOL-{id}" data-workspace-forward>Comparar ofertas</a></div></section>"#).unwrap();}
        if estado=="pendiente" && revisor && !autor {
            let aprobar=if hay_ofertas {""} else {r#"<option value="reservada">Aprobar y reservar</option>"#};
            write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-clipboard-check" aria-hidden="true"></i> Revisión</h2><form method="post" action="{SOLICITUDES}/{id}/decidir"><label class="form-label" for="solicitud-decision">Decisión</label><select id="solicitud-decision" class="form-select" name="decision">{aprobar}<option value="rechazada">Rechazar</option></select><label class="form-label mt-3" for="solicitud-revision-motivo">Motivo</label><textarea id="solicitud-revision-motivo" class="form-control" name="motivo" maxlength="500"></textarea><button class="btn btn-primary mt-3">Registrar decisión</button></form></section>"#).unwrap();
        }
        if estado=="reservada" && s.cuenta.permiso(ORDEN,"escribir") {
            let proveedor=if let Some(j)=&adjudicada {format!(r#"<input type="hidden" name="id_tercero" value="{}"><input id="solicitud-proveedor" class="form-control" value="{}" readonly>"#,j.proveedor,e(&j.nombre))}else {r#"<select id="solicitud-proveedor" class="form-select" name="id_tercero" data-select2-url="/compras/ordenes-compra/opciones/proveedores" data-select2-min="0" data-select2-placeholder="Busca por nombre o identificación" required><option value=""></option></select>"#.into()};
            let inicio=adjudicada.as_ref().map_or_else(||texto("fecha"),|j|e(&j.inicio));
            let maximo=adjudicada.as_ref().map_or_else(String::new,|j|format!(r#"max="{}""#,e(&j.fin)));
            write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-receipt" aria-hidden="true"></i> Generar orden de compra</h2><form method="post" class="row g-3" action="{SOLICITUDES}/{id}/generar-orden"><div class="col-md-7"><label class="form-label" for="solicitud-proveedor">Proveedor</label>{proveedor}</div><div class="col-md-5"><label class="form-label" for="solicitud-numero">Número de orden</label><input id="solicitud-numero" name="numero" class="form-control" maxlength="60" required></div><div class="col-md-5"><label class="form-label" for="solicitud-orden-fecha">Fecha</label><input id="solicitud-orden-fecha" type="date" name="fecha" class="form-control" value="{inicio}" min="{inicio}" {maximo} required></div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>Generar orden</button></div></form></section>"#).unwrap();
        }
        if matches!(estado,"pendiente"|"reservada") && (autor || revisor) && s.cuenta.permiso(ORDEN,"actualizar") {write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-x-circle" aria-hidden="true"></i> Cancelación</h2><form method="post" action="{SOLICITUDES}/{id}/cancelar"><label class="form-label" for="solicitud-cancelacion">Motivo de cancelación</label><textarea id="solicitud-cancelacion" class="form-control" name="motivo" maxlength="500" required></textarea><button class="btn btn-outline-danger mt-3">Cancelar solicitud</button></form></section>"#).unwrap();}
        html.push_str("<section class=\"factura-seccion\"><h2><i class=\"bi bi-clock-history\" aria-hidden=\"true\"></i> Historial de revisiones</h2><ul class=\"list-group list-group-flush\">");
        if let Some(historial)=datos["historial"].as_array() { for h in historial { let campo=|c:&str|e(h[c].as_str().unwrap_or(""));write!(html,"<li class=\"list-group-item\">{} · {} · {}<br>{}</li>",datos::etiqueta(h["estado"].as_str().unwrap_or("")),campo("responsable"),campo("created_at"),campo("motivo")).unwrap(); } }
        html.push_str("</ul></section></div><aside class=\"factura-resumen\"><section class=\"factura-seccion\"><h2><i class=\"bi bi-calculator\" aria-hidden=\"true\"></i> Resumen de la solicitud</h2><dl class=\"factura-totales\">");
        for (etiqueta,clave) in [("Subtotal sin impuestos","subtotal"),("Impuesto","impuesto"),("Total","total")] {write!(html,r#"<div{}><dt>{etiqueta}</dt><dd>USD {}</dd></div>"#,if clave=="total"{" class=\"factura-total\""}else{""},texto(clave)).unwrap();}
        write!(html,r#"</dl><p class="small mb-3">Disponible actual del presupuesto: <strong>USD {}</strong></p>"#,e(datos["presupuesto"]["disponible"].as_str().unwrap_or(""))).unwrap();
        if let Some(orden)=datos["orden"]["id"].as_u64() {write!(html,r#"<a class="btn btn-outline-primary w-100" href="/compras/ordenes-compra/{orden}">Ver orden {}</a>"#,e(datos["orden"]["numero"].as_str().unwrap_or(""))).unwrap();}
        html.push_str("</section></aside></div></div></div>");
        s.pagina(db,"Detalle de solicitud de compra",ORDEN,&html)
    }).await
}

#[derive(Clone, Copy)]
enum Operacion {
    Crear,
    Decidir,
    Convertir,
    Cancelar,
}

impl Operacion {
    fn ejecutar(
        self,
        db: &mut Conexion,
        ambito: Ambito,
        actor: Actor<'_>,
        id: Option<u64>,
        entrada: &Value,
    ) -> Result<u64, Error> {
        match self {
            Self::Crear => datos::crear(db, ambito, actor, entrada),
            Self::Decidir => datos::decidir(db, ambito, actor, id.ok_or(Error::Base)?, entrada),
            Self::Convertir => datos::convertir(db, ambito, actor, id.ok_or(Error::Base)?, entrada),
            Self::Cancelar => datos::cancelar(db, ambito, actor, id.ok_or(Error::Base)?, entrada),
        }
    }
    fn creado(self) -> bool {
        matches!(self, Self::Crear | Self::Convertir)
    }
    fn permiso(self) -> (&'static str, Accion) {
        match self {
            Self::Crear | Self::Convertir => (ORDEN, Accion::Escribir),
            Self::Decidir => (APROBACION, Accion::Actualizar),
            Self::Cancelar => (ORDEN, Accion::Actualizar),
        }
    }
}

async fn escritura(
    estado: Estado,
    headers: HeaderMap,
    id: Option<String>,
    req: Request,
    operacion: Operacion,
) -> Response {
    let entrada = match administracion::datos(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "leer"),
        true,
        move |db, s| {
            let (opcion, permiso) = operacion.permiso();
            let accion = match permiso {
                Accion::Escribir => "escribir",
                _ => "actualizar",
            };
            if !s.cuenta.permiso(opcion, accion) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let ambito = ambito(&s)?;
            let id = operacion.ejecutar(
                db,
                ambito,
                actor(&s),
                id.as_deref().map(id_ruta).transpose()?,
                &entrada,
            )?;
            Ok(resultado(
                &s,
                id,
                datos::detalle(db, ambito, id)?,
                operacion.creado(),
            ))
        },
    )
    .await
}

async fn crear(State(e): State<Estado>, h: HeaderMap, r: Request) -> Response {
    escritura(e, h, None, r, Operacion::Crear).await
}
async fn decidir(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    r: Request,
) -> Response {
    escritura(e, h, Some(id), r, Operacion::Decidir).await
}
async fn convertir(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    r: Request,
) -> Response {
    escritura(e, h, Some(id), r, Operacion::Convertir).await
}
async fn cancelar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    r: Request,
) -> Response {
    escritura(e, h, Some(id), r, Operacion::Cancelar).await
}

pub(super) fn ambito_api(db: &mut Conexion, c: &api::Contexto<'_>, entrada: &Value) -> Result<Ambito, Error> {
    let sucursales = c.cuenta.sucursales(db)?;
    let sucursal = if entrada["id_sucursal"].is_null() && sucursales.len() == 1 {
        Some(sucursales[0].id)
    } else {
        administracion::entero(&entrada["id_sucursal"])
    };
    let sucursal = sucursal
        .filter(|id| sucursales.iter().any(|s| s.id == *id))
        .ok_or(Error::Campo(
            "id_sucursal",
            "Selecciona una sucursal de tu empresa.",
        ))?;
    Ok(Ambito {
        empresa: c.empresa,
        sucursal,
    })
}

fn actor_api<'a>(c: &'a api::Contexto<'a>) -> Actor<'a> {
    Actor {
        id: c.usuario,
        nombre: &c.cuenta.nombre,
        revisor: c.cuenta.permiso(APROBACION, "actualizar"),
    }
}

fn pagina_api(
    filas: Vec<Value>,
    total: u64,
    p: u64,
    origen: &str,
    ruta: &str,
    filtros: &Filtros,
) -> Response {
    let mut pares: Vec<_> = filtros
        .iter()
        .filter(|(clave, _)| clave.as_str() != "page")
        .collect();
    pares.sort_unstable_by_key(|(clave, _)| *clave);
    let consulta = pares
        .into_iter()
        .map(|(clave, valor)| {
            format!(
                "{}={}&",
                super::codificar_consulta(clave),
                super::codificar_consulta(valor)
            )
        })
        .collect::<String>();
    let ruta = format!("{origen}/api/v1{ruta}");
    Json(json!({"data":api::paginado(p,25,total,&ruta,&consulta,filas)})).into_response()
}

fn contexto_api(mut entrada: Value, filtros: &Filtros) -> Value {
    for campo in ["id_sucursal", "periodo"] {
        if entrada[campo].is_null()
            && let Some(valor) = filtros.get(campo)
        {
            entrada[campo] = json!(valor);
        }
    }
    entrada
}

async fn api_presupuestos(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let entrada = json!(f);
        let ambito = ambito_api(db, &c, &entrada)?;
        let (_, vigente) = fecha(db)?;
        let anio = if entrada["anio"].is_null() {
            vigente
        } else {
            anio(&entrada["anio"], vigente)?
        };
        let p = pagina(&f);
        let (filas, total) = datos::presupuestos(db, ambito, anio, p)?;
        Ok(pagina_api(
            filas
                .iter()
                .map(Presupuesto::presentar)
                .collect::<Result<_, _>>()?,
            total,
            p,
            c.origen,
            PRESUPUESTOS,
            &f,
        ))
    })
    .await
}

async fn api_guardar_presupuesto(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(e,h,ORDEN,Accion::Administrar,vec!["compras:leer","compras:presupuestar"],vec![],move|db,c|{
        let ambito=ambito_api(db,&c,&entrada)?;let(_,vigente)=fecha(db)?;let anio=anio(&entrada["anio"],vigente)?;
        Ok(Json(json!({"data":datos::guardar_presupuesto(db,ambito,actor_api(&c),anio,&entrada)?.presentar()?})).into_response())
    }).await
}

async fn api_solicitudes(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let ambito = ambito_api(db, &c, &json!(f))?;
        let p = pagina(&f);
        let (filas, total) = datos::solicitudes(db, ambito, filtro_estado(&f)?, p)?;
        Ok(pagina_api(
            filas.iter().map(datos::Solicitud::presentar).collect(),
            total,
            p,
            c.origen,
            SOLICITUDES,
            &f,
        ))
    })
    .await
}

async fn api_detalle(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let ambito = ambito_api(db, &c, &json!(f))?;
        Ok(Json(json!({"data":datos::detalle(db,ambito,id_ruta(&id)?)?})).into_response())
    })
    .await
}

async fn api_escritura(
    e: Estado,
    h: HeaderMap,
    id: Option<String>,
    f: Filtros,
    r: Request,
    operacion: Operacion,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    let alcance = if matches!(operacion, Operacion::Decidir) {
        "compras:aprobar"
    } else {
        "compras:escribir"
    };
    api::ejecutar_con_requisitos(
        e,
        h,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", alcance],
        vec![operacion.permiso()],
        move |db, c| {
            let ambito = ambito_api(db, &c, &entrada)?;
            let id = operacion.ejecutar(
                db,
                ambito,
                actor_api(&c),
                id.as_deref().map(id_ruta).transpose()?,
                &entrada,
            )?;
            Ok((
                if operacion.creado() {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                },
                Json(json!({"data":datos::detalle(db,ambito,id)?})),
            )
                .into_response())
        },
    )
    .await
}

async fn api_crear(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    api_escritura(e, h, None, f, r, Operacion::Crear).await
}
async fn api_decidir(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    api_escritura(e, h, Some(id), f, r, Operacion::Decidir).await
}
async fn api_convertir(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    api_escritura(e, h, Some(id), f, r, Operacion::Convertir).await
}
async fn api_cancelar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    api_escritura(e, h, Some(id), f, r, Operacion::Cancelar).await
}

async fn formulario_anular_orden(
    State(estado): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    administracion::ejecutar(estado,h,Acceso::Operativo(ORDEN,"actualizar"),false,move|db,s|{
        let id=id_ruta(&id)?;let a=ambito(&s)?;
        let numero:String=crate::persistencia::Consulta::exec_first(db,"SELECT numero FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra' AND anulado_at IS NULL",(a.empresa,a.sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut html=titulo("Anular orden de compra","/compras/ordenes-compra","Volver a órdenes");
        write!(html,r#"<form class="card" method="post" action="/compras/ordenes-compra/{id}/anular"><div class="card-body"><p>Orden {}</p><label class="d-block">Motivo<textarea name="motivo" class="form-control" maxlength="500" required></textarea></label><button class="btn btn-danger mt-3" type="submit">Anular orden</button></div></form></div></div>"#,e(&numero)).unwrap();
        s.pagina(db,"Anular orden de compra",ORDEN,&html)
    }).await
}

async fn anular_orden(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(ORDEN, "actualizar"),
        true,
        move |db, s| {
            let periodo = s.periodo(db)?;
            let resultado = datos::anular_orden(
                db,
                ambito(&s)?,
                actor(&s),
                id_ruta(&id)?,
                &entrada,
                Some(periodo),
            )?;
            Ok(if s.json {
                Json(json!({"data":resultado})).into_response()
            } else {
                Redirect::to("/compras/ordenes-compra").into_response()
            })
        },
    )
    .await
}

async fn api_anular_orden(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    api::ejecutar_con_alcance(e,h,ORDEN,Accion::Actualizar,"compras:escribir",move|db,c|{
        let ambito=ambito_api(db,&c,&entrada)?;
        let periodo=if entrada["periodo"].is_null(){None}else{let(_,vigente)=fecha(db)?;Some(anio(&entrada["periodo"],vigente)?)};
        Ok(Json(json!({"data":datos::anular_orden(db,ambito,actor_api(&c),id_ruta(&id)?,&entrada,periodo)?})).into_response())
    }).await
}

async fn api_aprobacion(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let a = ambito_api(db, &c, &json!(f))?;
        Ok(Json(json!({"data":datos::detalle_aprobacion(db,a,id_ruta(&id)?)?})).into_response())
    })
    .await
}

async fn api_decidir_orden(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        e,
        h,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", "compras:aprobar"],
        vec![(APROBACION, Accion::Actualizar)],
        move |db, c| {
            let a = ambito_api(db, &c, &entrada)?;
            let id = id_ruta(&id)?;
            super::orden::decidir_orden(
                db,
                a.empresa,
                a.sucursal,
                c.usuario,
                &c.cuenta.nombre,
                id,
                &entrada,
            )?;
            Ok(Json(json!({"data":datos::detalle_aprobacion(db,a,id)?})).into_response())
        },
    )
    .await
}

async fn api_aprobaciones(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let a = ambito_api(db, &c, &json!(f))?;
        let p = pagina(&f);
        let estado = f.get("estado").map_or("pendiente", String::as_str);
        let q = f.get("q").map_or("", String::as_str);
        let (filas, total) = datos::aprobaciones(db, a, estado, q, p)?;
        Ok(pagina_api(
            filas,
            total,
            p,
            c.origen,
            "/compras/ordenes-compra/aprobaciones",
            &f,
        ))
    })
    .await
}

async fn api_politica(State(e): State<Estado>, h: HeaderMap) -> Response {
    api::ejecutar_con_requisitos(
        e,
        h,
        ORDEN,
        Accion::Administrar,
        vec!["compras:leer", "compras:configurar-aprobaciones"],
        vec![],
        move |db, c| {
            Ok(Json(json!({"data":super::orden::politica_json(db,c.empresa)?})).into_response())
        },
    )
    .await
}

async fn api_guardar_politica(State(e): State<Estado>, h: HeaderMap, r: Request) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(e,h,ORDEN,Accion::Administrar,vec!["compras:leer","compras:configurar-aprobaciones"],vec![],move|db,c|{
        Ok(Json(json!({"data":super::orden::guardar_politica_datos(db,c.empresa,c.usuario,&entrada)?})).into_response())
    }).await
}
