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
use datos::{Actor, Ambito, Presupuesto};

const ORDEN: &str = "compras.ordenes-compra.index";
const APROBACION: &str = "compras.aprobaciones.index";
const PRESUPUESTOS: &str = "/compras/presupuestos";
const SOLICITUDES: &str = "/compras/solicitudes";
type Filtros = HashMap<String, String>;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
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
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap justify-content-between gap-2 align-items-center"><h1 class="h3 mb-0">{titulo}</h1><a class="btn btn-outline-secondary" href="{enlace}">{etiqueta}</a></div></div><div class="app-content"><div class="container-fluid">"#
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
            let accion = if fila.activo && s.cuenta.permiso(ORDEN, "escribir") { format!(r#"<a class="btn btn-sm btn-outline-primary" href="{PRESUPUESTOS}/{}/solicitar">Solicitar compra</a>"#, fila.id) } else { String::new() };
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
        let mut html = titulo("Nueva solicitud de compra", PRESUPUESTOS, "Presupuestos");
        let fila = super::orden::fila(false);
        write!(html, r#"<form class="card" method="post" action="{SOLICITUDES}" data-orden-compra><div class="card-body"><p>{} · {} · Disponible USD {}</p><input type="hidden" name="id_presupuesto" value="{}"><div class="row g-3 mb-3"><label class="col-md-4">Fecha<input class="form-control" name="fecha" type="date" value="{fecha}" min="{}-01-01" max="{}-12-31" required></label><label class="col-md-8">Motivo<textarea class="form-control" name="motivo" maxlength="500" required></textarea></label></div><div data-orden-lineas>{fila}</div><button type="button" class="btn btn-outline-primary my-3" data-orden-agregar>Agregar línea</button><template data-orden-plantilla>{fila}</template><p role="status" data-orden-total></p><p role="alert" data-orden-error hidden></p><button class="btn btn-primary" type="submit">Enviar a revisión</button></div></form></div></div>"#, e(&p.centro), p.anio, datos::decimal(p.disponible()?,2), p.id, p.anio, p.anio).unwrap();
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
        html.push_str(r#"<section class="card"><form method="get" class="card-header d-flex align-items-end gap-2"><label>Estado<select class="form-select" name="estado"><option value="">Todos</option>"#);
        for (clave, etiqueta) in datos::ESTADOS { write!(html, "<option value=\"{clave}\"{}>{etiqueta}</option>", if filtro == Some(clave) { " selected" } else { "" }).unwrap(); }
        html.push_str(r#"</select></label><button class="btn btn-primary">Filtrar</button></form><div class="table-responsive"><table class="table table-hover mb-0"><thead><tr><th>Número</th><th>Fecha</th><th>Centro de costo</th><th>Estado</th><th>Total USD</th></tr></thead><tbody>"#);
        let cantidad = filas.len();
        for fila in filas { write!(html, r#"<tr><td><a href="{SOLICITUDES}/{}">SOL-{}</a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#, fila.id, fila.id, e(&fila.fecha), e(&fila.centro), datos::etiqueta(&fila.estado), datos::decimal(fila.total,2)).unwrap(); }
        if total==0 {html.push_str("<tr><td colspan=\"5\" class=\"text-center text-body-secondary\">Sin solicitudes.</td></tr>");}
        html.push_str("</tbody></table></div></section>");
        html.push_str(&super::vista::paginacion_tabla(p,total,25,cantidad,|p| format!("{SOLICITUDES}?estado={}&amp;page={p}",filtro.unwrap_or(""))));
        html.push_str("</div></div>");
        s.pagina(db,"Solicitudes de compra",ORDEN,&html)
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN,"leer"), false, move |db,s| {
        let id = id_ruta(&id)?;
        let datos = datos::detalle(db, ambito(&s)?, id)?;
        let mut html = titulo("Detalle de solicitud de compra", SOLICITUDES, "Solicitudes");
        let solicitud = &datos["solicitud"];
        let texto = |clave: &str| e(solicitud[clave].as_str().unwrap_or(""));
        let estado = solicitud["estado"].as_str().unwrap_or("");
        let autor = solicitud["id_usuario_creacion"].as_u64() == Some(s.cuenta.usuario.id);
        let revisor = s.cuenta.permiso(APROBACION,"actualizar");
        write!(html, r#"<section class="card"><div class="card-body"><h2 class="h5">SOL-{id} · {}</h2><p>{} · {}</p><p>{}</p><p>Total USD {} · Disponible USD {}</p><table class="table"><thead><tr><th>Concepto</th><th>Cantidad</th><th>Precio</th><th>Total USD</th></tr></thead><tbody>"#, datos::etiqueta(estado), texto("fecha"), texto("centro"), texto("motivo"), texto("total"), e(datos["presupuesto"]["disponible"].as_str().unwrap_or(""))).unwrap();
        if let Some(lineas)=datos["lineas"].as_array() { for l in lineas { let campo=|c:&str|e(l[c].as_str().unwrap_or("")); write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",campo("descripcion"),campo("cantidad"),campo("precio"),campo("total")).unwrap(); } }
        html.push_str("</tbody></table>");
        if estado=="pendiente" && revisor && !autor { write!(html,r#"<form class="border rounded p-3 mb-3" method="post" action="{SOLICITUDES}/{id}/decidir"><label>Decisión<select class="form-select" name="decision"><option value="reservada">Aprobar y reservar</option><option value="rechazada">Rechazar</option></select></label><label class="d-block mt-2">Motivo<textarea class="form-control" name="motivo" maxlength="500"></textarea></label><button class="btn btn-primary mt-2">Registrar decisión</button></form>"#).unwrap(); }
        if estado=="reservada" && s.cuenta.permiso(ORDEN,"escribir") {
            let proveedores = datos::proveedores(db,s.empresa)?;
            write!(html,r#"<form method="post" class="border rounded p-3 mb-3 row g-2" action="{SOLICITUDES}/{id}/generar-orden"><h3 class="h6">Generar orden de compra</h3><label class="col-md-5">Proveedor<select class="form-select" name="id_tercero" required><option value="">Selecciona</option>"#).unwrap();
            for (id,nombre) in proveedores {write!(html,r#"<option value="{id}">{}</option>"#,e(&nombre)).unwrap();}
            write!(html,r#"</select></label><label class="col-md-3">Número<input name="numero" class="form-control" maxlength="60" required></label><label class="col-md-4">Fecha<input type="date" name="fecha" class="form-control" value="{}" min="{}" required></label><div><button class="btn btn-primary">Generar orden</button></div></form>"#,texto("fecha"),texto("fecha")).unwrap();
        }
        if matches!(estado,"pendiente"|"reservada") && (autor || revisor) && s.cuenta.permiso(ORDEN,"actualizar") {write!(html,r#"<form method="post" class="border rounded p-3 mb-3" action="{SOLICITUDES}/{id}/cancelar"><label>Motivo de cancelación<textarea class="form-control" name="motivo" maxlength="500" required></textarea></label><button class="btn btn-outline-danger mt-2">Cancelar solicitud</button></form>"#).unwrap();}
        if let Some(orden)=datos["orden"]["id"].as_u64() {write!(html,r#"<p><a href="/compras/ordenes-compra/{orden}">Ver orden de compra {}</a></p>"#,e(datos["orden"]["numero"].as_str().unwrap_or(""))).unwrap();}
        html.push_str("<h3 class=\"h6\">Historial de revisiones</h3><ul class=\"list-group list-group-flush\">");
        if let Some(historial)=datos["historial"].as_array() { for h in historial { let campo=|c:&str|e(h[c].as_str().unwrap_or(""));write!(html,"<li class=\"list-group-item\">{} · {} · {}<br>{}</li>",datos::etiqueta(h["estado"].as_str().unwrap_or("")),campo("responsable"),campo("created_at"),campo("motivo")).unwrap(); } }
        html.push_str("</ul></div></section></div></div>");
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

fn ambito_api(db: &mut Conexion, c: &api::Contexto<'_>, entrada: &Value) -> Result<Ambito, Error> {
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
