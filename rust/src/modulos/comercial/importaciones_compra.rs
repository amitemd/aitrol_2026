use super::importaciones_compra_datos::{self as datos, Ambito, NO_ENCONTRADO};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        panel::{infraestructura::fecha, presentacion::cabecera_listado},
        selectores,
    },
    nativo::Estado,
    persistencia::Consulta,
    vista_acceso::escapar as e,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{collections::HashMap, fmt::Write};

const BASE: &str = "/compras/importaciones";
const MENU: &str = "compras.importaciones.index";
const ORDEN: &str = "compras.ordenes-compra.index";
const COMPRAS: &str = "compras.documentos.index";
const INVENTARIO: &str = "inventarios.movimientos.index";
const CONTABILIDAD: &str = "contabilidad.asientos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(BASE, get(indice).post(crear))
        .route("/compras/importaciones/crear", get(formulario))
        .route("/compras/importaciones/opciones/{catalogo}", get(opciones))
        .route("/compras/importaciones/{id}", get(detalle))
        .route(
            "/compras/importaciones/{id}/facturas",
            post(|e, h, r| operar(e, h, r, "factura")),
        )
        .route(
            "/compras/importaciones/{id}/gastos",
            post(|e, h, r| operar(e, h, r, "gasto")),
        )
        .route(
            "/compras/importaciones/{id}/liquidar",
            post(|e, h, r| operar(e, h, r, "liquidar")),
        )
        .route(
            "/compras/importaciones/{id}/cancelar",
            post(|e, h, r| operar(e, h, r, "cancelar")),
        )
        .route(
            "/compras/importaciones/{id}/documentos/{doc}/retirar",
            post(retirar),
        )
        .route(
            "/compras/importaciones/documento/{doc}",
            get(documento_cartera),
        )
}
fn ambito(s: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        usuario: s.cuenta.usuario.id,
    })
}
fn exigir(s: &Sesion, permisos: &[(&str, &str)]) -> Result<(), Error> {
    if permisos.iter().all(|(r, a)| s.cuenta.permiso(r, a)) {
        Ok(())
    } else {
        Err(Error::Estado(StatusCode::FORBIDDEN))
    }
}
fn dinero(n: u64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
fn cabecera(titulo: &str, subtitulo: &str) -> String {
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><div class="d-flex justify-content-between align-items-center flex-wrap gap-3 mb-3"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-globe-americas" aria-hidden="true"></i></span><div><h1 class="h3 mb-0">{}</h1><p class="text-body-secondary mb-0">{}</p></div></div><a class="btn btn-outline-secondary" href="{BASE}"><i class="bi bi-arrow-left me-1"></i>Importaciones</a></div>"#,
        e(titulo),
        e(subtitulo)
    )
}
fn seleccionar(campo: &str, titulo: &str, catalogo: &str) -> String {
    format!(
        r#"<label class="form-label" for="imp-{campo}">{titulo}</label><select class="form-select" id="imp-{campo}" name="{campo}" data-select2-url="{BASE}/opciones/{catalogo}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" required><option value=""></option></select>"#
    )
}
fn cabecera_expediente(titulo: &str, subtitulo: &str) -> String {
    format!(r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
    <header class="factura-cabecera"><div><a href="{BASE}"><i class="bi bi-arrow-left" aria-hidden="true"></i> Lista de importaciones</a><h1>{}</h1><p>{}</p></div></header>"#, e(titulo), e(subtitulo))
}
fn resultado(s: &Sesion, id: u64, nuevo: bool) -> Response {
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id}})),
        )
            .into_response()
    } else {
        Redirect::to(&format!("{BASE}/{id}")).into_response()
    }
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN, "leer"), false, move |db, s| {
        exigir(&s, &[(COMPRAS, "leer")])?;
        let a = ambito(&s)?;
        let busqueda = q.get("q").map_or("", |t| t.trim());
        if busqueda.chars().count() > 100 {
            return Err(Error::Campo("q", "La búsqueda admite hasta 100 caracteres."));
        }
        let patron = selectores::patron(busqueda);
        let filtro = "FROM com_importaciones_compra i JOIN com_documentos o ON o.id_empresa=i.id_empresa AND o.id=i.id_orden WHERE i.id_empresa=? AND i.id_sucursal=? AND (LOWER(i.numero) LIKE ? ESCAPE '!' OR LOWER(o.tercero) LIKE ? ESCAPE '!')";
        let total: u64 = db.exec_first(format!("SELECT COUNT(*) {filtro}"), (a.empresa, a.sucursal, &patron, &patron))?.unwrap_or(0);
        let por_pagina = 100;
        let pagina = q.get("page").and_then(|valor| valor.parse::<u64>().ok()).unwrap_or(1)
            .clamp(1, total.div_ceil(por_pagina).clamp(1, 1_000_000));
        let fecha = db.sql("CAST(i.fecha AS CHAR)", "CAST(i.fecha AS TEXT)");
        let filas: Vec<FilaImportacion> = db.exec(format!("SELECT i.id,i.numero,o.numero,o.tercero,{fecha},i.estado,COALESCE((SELECT SUM(d.subtotal) FROM com_documentos_importacion v JOIN com_documentos d ON d.id_empresa=v.id_empresa AND d.id=v.id_documento WHERE v.id_empresa=i.id_empresa AND v.id_importacion=i.id AND d.anulado_at IS NULL),0) {filtro} ORDER BY i.id DESC LIMIT {por_pagina} OFFSET ?"), (a.empresa, a.sucursal, &patron, &patron, (pagina - 1) * por_pagina))?;
        let html = listado(&filas, busqueda, pagina, total, s.cuenta.permiso(ORDEN, "escribir"));
        s.pagina(db, "Importaciones de compras", MENU, &html)
    }).await
}

type FilaImportacion = (u64, String, String, String, String, String, u64);

fn listado(filas: &[FilaImportacion], busqueda: &str, pagina: u64, total: u64, puede_crear: bool) -> String {
    let nueva = if puede_crear {
        format!(r#"<a class="btn btn-primary listado-cabecera-alta" href="{BASE}/crear" aria-label="Nueva importación"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva importación</span></a>"#)
    } else { String::new() };
    let mut html = cabecera_listado("Importaciones de compras", "Compras internacionales", "bi-globe-americas", &nueva);
    write!(html, r#"<div class="app-content"><div class="container-fluid"><section class="card clientes-directorio" data-listado-tabla>
        <div class="card-header bg-body p-3"><form class="d-flex flex-wrap gap-2" method="get" action="{BASE}" role="search">
        <label class="visually-hidden" for="imp-buscar">Buscar importaciones</label><div class="input-group clientes-busqueda">
        <span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
        <input id="imp-buscar" name="q" type="search" maxlength="100" class="form-control" value="{}" placeholder="Expediente o proveedor">
        <button type="submit" class="btn btn-outline-primary">Buscar</button></div>"#, e(busqueda)).unwrap();
    if !busqueda.is_empty() {
        write!(html, r#"<a href="{BASE}" class="btn btn-outline-secondary">Limpiar</a>"#).unwrap();
    }
    write!(html, r#"</form></div><div class="px-3 py-2 small text-body-secondary border-bottom">{total} {}</div>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0"><caption class="visually-hidden">Importaciones de compras</caption>
        <thead class="clientes-tabla-cabecera"><tr><th scope="col">Expediente</th><th scope="col">Orden</th><th scope="col">Proveedor</th><th scope="col">Fecha</th><th scope="col">Estado</th><th scope="col" class="text-end">Costo documentado</th><th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#, if total == 1 { "importación" } else { "importaciones" }).unwrap();
    if filas.is_empty() {
        let (mensaje, ayuda) = if !busqueda.is_empty() {
            ("No hay coincidencias", "Prueba con otro número de expediente o proveedor.")
        } else if puede_crear {
            ("Todavía no hay importaciones", "Usa Nueva importación para agregar el primer expediente.")
        } else { ("Todavía no hay importaciones", "") };
        write!(html, r#"<tr><td colspan="7" class="text-center clientes-vacio"><span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi bi-globe-americas"></i></span><p class="fw-semibold mb-1">{mensaje}</p>"#).unwrap();
        if !ayuda.is_empty() {
            write!(html, r#"<p class="text-body-secondary mb-0">{ayuda}</p>"#).unwrap();
        }
        html.push_str("</td></tr>");
    }
    for (id, numero, orden, proveedor, fecha, estado, costo) in filas {
        let (color, etiqueta) = match estado.as_str() { "liquidada" => ("success", "Liquidada"), "cancelada" => ("secondary", "Cancelada"), _ => ("primary", "Abierta") };
        write!(html, r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td class="text-nowrap">{}</td><td><span class="badge text-bg-{color}">{etiqueta}</span></td><td class="text-end text-nowrap clientes-identificacion">{}</td><td class="text-end"><a href="{BASE}/{id}" class="btn btn-sm btn-outline-secondary accion-fila-icono" aria-label="Ver importación" title="Ver importación"><i class="bi bi-eye" aria-hidden="true"></i></a></td></tr>"#,e(numero),e(orden),e(proveedor),e(fecha),dinero(*costo)).unwrap();
    }
    let q = super::codificar_consulta(busqueda);
    let pie = super::paginacion_tabla(pagina, total, 100, filas.len(), |p| format!("{BASE}?q={q}&amp;page={p}"));
    write!(html, r#"</tbody></table></div><div class="card-footer">{pie}</div></section></div></div>"#).unwrap();
    html
}

async fn formulario(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"escribir"),false,move|db,s|{
    exigir(&s,&[(COMPRAS,"leer"),(INVENTARIO,"leer"),(CONTABILIDAD,"leer")])?;
    let (hoy,_)=fecha(db)?;
    let periodo=s.periodo(db)?;
    let mut html=cabecera_expediente("Nueva importación",&format!("Período {periodo} · USD"));
    write!(html,r#"<form action="{BASE}" method="post" class="factura-distribucion" data-importacion-compra>
    <div class="factura-cuerpo">
      <div class="alert alert-danger mb-0" role="alert" data-importacion-compra-error hidden></div>
      <section class="factura-seccion" aria-labelledby="imp-expediente"><h2 id="imp-expediente"><i class="bi bi-receipt" aria-hidden="true"></i> Orden de compra y expediente</h2>
        <div class="row g-3">
          <div class="col-md-7"><label class="form-label" for="imp-proveedor">Proveedor</label><select class="form-select" id="imp-proveedor" name="id_proveedor" data-importacion-proveedor data-select2-url="/comercial/terceros/importacion" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar por nombre o identificación" required><option value=""></option></select></div>
          <div class="col-md-5"><label class="form-label" for="imp-fecha">Fecha de apertura</label><input id="imp-fecha" type="date" name="fecha" value="{hoy}" max="{hoy}" class="form-control" required></div>
          <div class="col-md-7"><label class="form-label" for="imp-id_orden">Orden de compra</label><select class="form-select" id="imp-id_orden" name="id_orden" data-select2-url="{BASE}/opciones/ordenes" data-select2-filtro="id_proveedor" data-select2-min="0" data-select2-placeholder="Buscar orden aprobada" required><option value=""></option></select><div class="form-text">Selecciona una orden aprobada disponible del proveedor.</div></div>
          <div class="col-md-5"><label class="form-label" for="imp-numero">Referencia del expediente</label><input id="imp-numero" class="form-control" name="numero" maxlength="60" required placeholder="IMP-{periodo}-001"></div>
        </div>
      </section>
      <section class="factura-seccion factura-detalle" aria-labelledby="imp-logistica"><h2 id="imp-logistica"><i class="bi bi-globe-americas" aria-hidden="true"></i> Logística y destino</h2>
        <div class="row g-3">
          <div class="col-md-7">{}</div>
          <div class="col-md-5">{}</div>
          <div class="col-12"><label class="form-label" for="imp-embarque">Referencia de embarque o aduana <span class="text-body-secondary small">(opcional)</span></label><input id="imp-embarque" class="form-control" name="referencia_embarque" maxlength="120"></div>
        </div>
      </section>
      <section class="factura-seccion" aria-labelledby="imp-contabilizacion"><h2 id="imp-contabilizacion"><i class="bi bi-journal-text" aria-hidden="true"></i> Contabilización</h2>
        {}<div class="form-text">Cuenta de activo auxiliar donde se acumulan las facturas internacionales hasta su liquidación.</div>
      </section>
      <section class="factura-seccion"><label class="form-label" for="imp-observacion">Observación <span class="text-body-secondary small">(opcional)</span></label><textarea id="imp-observacion" class="form-control" rows="2" name="observacion" maxlength="500"></textarea></section>
    </div>
    <aside class="factura-resumen" aria-labelledby="imp-resumen"><section class="factura-seccion">
      <h2 id="imp-resumen"><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de la orden</h2>
      <dl class="factura-totales" aria-live="polite"><div><dt>Subtotal sin impuestos</dt><dd data-importacion-importe="subtotal">—</dd></div><div><dt>Impuesto</dt><dd data-importacion-importe="impuesto">—</dd></div><div class="factura-total"><dt>Total</dt><dd data-importacion-importe="total">—</dd></div></dl>
      <p class="small text-body-secondary">El costo definitivo se calcula con las facturas y gastos del expediente, después de su apertura.</p>
      <button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>Crear expediente</button>
    </section></aside></form></div></div>"#,
    seleccionar("id_bodega","Bodega de destino","bodegas"),seleccionar("id_pais","País / procedencia","paises"),seleccionar("id_cuenta_transito","Cuenta de mercadería en tránsito","cuentas")).unwrap();
    s.pagina(db,"Nueva importación",MENU,&html)
}).await
}
async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),false,move|db,s|{
    let a=ambito(&s)?;let Some((patron,offset,inicial))=selectores::consulta(&q)else{return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));};
    if catalogo=="ordenes" {
        let proveedor=q.get("id_proveedor").filter(|v|!v.is_empty()).map(|v| v.parse::<u64>().ok().filter(|id|(1..=i64::MAX as u64).contains(id)).ok_or(Error::Campo("id_proveedor","Selecciona un proveedor válido."))).transpose()?.unwrap_or(0);
        let filas:Vec<(u64,String,u64,String,u64,u64,u64)>=db.exec("SELECT d.id,d.numero,d.id_proveedor,d.tercero,d.subtotal,d.impuesto,d.total FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='ordenes-compra' AND d.id_proveedor IS NOT NULL AND (?=0 OR d.id_proveedor=?) AND d.anulado_at IS NULL AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada') AND NOT EXISTS(SELECT 1 FROM com_importaciones_compra i WHERE i.id_empresa=d.id_empresa AND i.id_orden=d.id) AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!') ORDER BY d.id DESC LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,proveedor,proveedor,&patron,&patron,offset))?;
        return Ok(selectores::respuesta_opciones(filas.into_iter().map(|(id,numero,id_proveedor,proveedor,subtotal,impuesto,total)|json!({"id":id.to_string(),"text":format!("{numero} · {proveedor}"),"id_proveedor":id_proveedor.to_string(),"proveedor":proveedor,"subtotal":dinero(subtotal),"impuesto":dinero(impuesto),"total":dinero(total)})).collect(),inicial));
    }
    let filas:Vec<(u64,String)>=match catalogo.as_str(){
        "paises"=>db.exec("SELECT id,nombre FROM paises WHERE LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!' ORDER BY nombre,id LIMIT 21 OFFSET ?",(&patron,&patron,offset))?,
        "bodegas"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,&patron,&patron,offset))?,
        "cuentas"=>{exigir(&s,&[(CONTABILIDAD,"leer")])?;db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar AND NOT efectivo AND clase='activo' AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo LIMIT 21 OFFSET ?",(a.empresa,&patron,&patron,offset))?},
        "proveedores"=>db.exec("SELECT id,CONCAT(identificacion,' · ',nombre) FROM erp_proveedores WHERE id_empresa=? AND activo AND deleted_at IS NULL AND (LOWER(identificacion) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre LIMIT 21 OFFSET ?",(a.empresa,&patron,&patron,offset))?,
        "gastos"=>{exigir(&s,&[(COMPRAS,"leer")])?;db.exec("SELECT d.id,CONCAT(d.numero,' · ',d.tercero) FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='documentos' AND d.anulado_at IS NULL AND NOT EXISTS(SELECT 1 FROM com_documentos_importacion v WHERE v.id_empresa=d.id_empresa AND v.id_documento=d.id) AND NOT EXISTS(SELECT 1 FROM com_lineas l WHERE l.id_empresa=d.id_empresa AND l.id_documento=d.id AND l.id_operacion IS NOT NULL) AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!') ORDER BY d.id DESC LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,&patron,&patron,offset))?},_=>return Err(NO_ENCONTRADO)};Ok(selectores::respuesta_catalogo(filas,inicial))
}).await
}

async fn crear(State(estado): State<Estado>, req: Request) -> Response {
    let headers = req.headers().clone();
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "escribir"),
        true,
        move |db, s| {
            exigir(
                &s,
                &[
                    (COMPRAS, "leer"),
                    (INVENTARIO, "leer"),
                    (CONTABILIDAD, "leer"),
                ],
            )?;
            let id = datos::crear(db, ambito(&s)?, &d)?;
            Ok(resultado(&s, id, true))
        },
    )
    .await
}
async fn operar(
    State(estado): State<Estado>,
    Path(id): Path<u64>,
    req: Request,
    accion: &'static str,
) -> Response {
    let headers = req.headers().clone();
    let d = if accion == "cancelar" {
        Value::Null
    } else {
        match administracion::datos(req).await {
            Ok(d) => d,
            Err(r) => return r,
        }
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "leer"),
        true,
        move |db, s| {
            let a = ambito(&s)?;
            match accion {
                "factura" => {
                    exigir(&s, &[(COMPRAS, "escribir"), (CONTABILIDAD, "escribir")])?;
                    datos::factura(db, a, id, &d)?;
                }
                "gasto" => {
                    exigir(&s, &[(COMPRAS, "escribir"), (CONTABILIDAD, "leer")])?;
                    datos::gasto(db, a, id, &d)?;
                }
                "liquidar" => {
                    exigir(
                        &s,
                        &[
                            (ORDEN, "actualizar"),
                            (COMPRAS, "escribir"),
                            (INVENTARIO, "escribir"),
                            (CONTABILIDAD, "escribir"),
                        ],
                    )?;
                    datos::liquidar(db, a, id, &d)?;
                }
                "cancelar" => {
                    exigir(&s, &[(ORDEN, "actualizar")])?;
                    datos::cancelar(db, a, id)?;
                }
                _ => return Err(NO_ENCONTRADO),
            }
            Ok(resultado(&s, id, false))
        },
    )
    .await
}
async fn retirar(
    State(estado): State<Estado>,
    Path((exp, doc)): Path<(u64, u64)>,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(COMPRAS, "actualizar"),
        true,
        move |db, s| {
            exigir(&s, &[(ORDEN, "leer"), (CONTABILIDAD, "escribir")])?;
            datos::retirar(db, ambito(&s)?, exp, doc, &d)?;
            Ok(resultado(&s, exp, false))
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),false,move|db,s|{
    exigir(&s,&[(COMPRAS,"leer")])?;let a=ambito(&s)?;let exp=datos::expediente(db,a,id,false)?;let docs=datos::documentos(db,a,id)?;let (mercaderia,gastos)=datos::totales(&docs);let (hoy,_)=fecha(db)?;let mut html=cabecera_expediente(&format!("Importación {}",exp.numero),"Expediente de compra internacional · USD");let origen:(String,String)=db.exec_first("SELECT numero,tercero FROM com_documentos WHERE id_empresa=? AND id=?",(a.empresa,exp.orden))?.ok_or(NO_ENCONTRADO)?;let bodega:String=db.exec_first("SELECT nombre FROM inv_bodegas WHERE id_empresa=? AND id=?",(a.empresa,exp.bodega))?.ok_or(NO_ENCONTRADO)?;let cuenta:String=db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id=?",(a.empresa,exp.transito))?.ok_or(NO_ENCONTRADO)?;
    let editar=exp.estado=="abierta"&&s.cuenta.permiso(COMPRAS,"escribir")&&s.cuenta.permiso(CONTABILIDAD,"escribir");let liquidar=editar&&s.cuenta.permiso(INVENTARIO,"escribir")&&s.cuenta.permiso(ORDEN,"actualizar");
    write!(html,r#"<div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-receipt" aria-hidden="true"></i> Orden y expediente</h2><div class="row g-3"><div class="col-md-6"><div class="small text-body-secondary">Orden de compra</div><a href="/compras/ordenes-compra/{}">{}</a></div><div class="col-md-6"><div class="small text-body-secondary">Proveedor</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Bodega</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Procedencia</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Fecha de apertura</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Embarque / aduana</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Cuenta de tránsito</div>{}</div><div class="col-md-6"><div class="small text-body-secondary">Estado</div><strong>{}</strong></div><div class="col-12"><div class="small text-body-secondary">Observación</div>{}</div></div></section>"#,exp.orden,e(&origen.0),e(&origen.1),e(&bodega),e(&exp.procedencia),e(&exp.fecha),e(exp.embarque.as_deref().unwrap_or("—")),e(&cuenta),match exp.estado.as_str(){"liquidada"=>"Liquidada","cancelada"=>"Cancelada",_=>"Abierta"},e(exp.observacion.as_deref().unwrap_or("—"))).unwrap();
    html.push_str(r#"<section class="factura-seccion factura-detalle"><h2><i class="bi bi-file-earmark-text" aria-hidden="true"></i> Facturas y gastos</h2><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Documento</th><th>Proveedor</th><th>Concepto</th><th>Fecha</th><th class="text-end">Base USD</th><th class="text-end">Impuesto</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
    if docs.is_empty(){html.push_str(r#"<tr><td colspan="7" class="text-center text-body-secondary py-3">Agrega las facturas de mercadería y los gastos relacionados.</td></tr>"#);}for d in &docs{let enlace=if d.tipo=="documentos"{format!("/compras/documentos/{}",d.id)}else{format!("{BASE}/documento/{}",d.id)};write!(html,r#"<tr><td><a href="{enlace}">{}</a>{}</td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">"#,e(&d.numero),if d.anulado{" <span class=\"badge text-bg-secondary\">Anulada</span>"}else{""},e(&d.tercero),if d.clase=="mercaderia"{"Mercadería"}else{"Gasto"},e(&d.fecha),dinero(d.base),dinero(d.impuesto)).unwrap();if editar&&s.cuenta.permiso(COMPRAS,"actualizar")&&!d.anulado{if d.tipo=="documentos"{write!(html,r#"<form method="post" action="{BASE}/{id}/documentos/{}/retirar"><button class="btn btn-sm btn-outline-danger" title="Desvincular gasto" aria-label="Desvincular gasto"><i class="bi bi-link-45deg"></i></button></form>"#,d.id).unwrap();}else{write!(html,r#"<details><summary>Revertir</summary><form method="post" action="{BASE}/{id}/documentos/{}/retirar"><input class="form-control form-control-sm mb-1" name="motivo" aria-label="Motivo de reversión" placeholder="Motivo" required maxlength="250"><button class="btn btn-sm btn-outline-danger">Revertir</button></form></details>"#,d.id).unwrap();}}html.push_str("</td></tr>");}html.push_str("</tbody></table></div></section>");
    if editar{formularios(&mut html,id,&hoy);}
    html.push_str(r#"<section class="factura-seccion factura-detalle"><h2><i class="bi bi-box-seam" aria-hidden="true"></i> Distribución del costo por mercancía</h2><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Producto</th><th class="text-end">Cantidad</th><th class="text-end">Mercadería</th><th class="text-end">Gastos</th><th class="text-end">Costo total</th><th class="text-end">Costo unitario</th></tr></thead><tbody>"#);
    if exp.estado=="liquidada"{let filas:Vec<(String,u64,u64,u64,u64)>=db.exec("SELECT p.nombre,l.cantidad,l.costo_mercaderia,l.costo_gastos,l.costo_unitario FROM com_partidas_importacion l JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto WHERE l.id_empresa=? AND l.id_importacion=? ORDER BY l.id",(a.empresa,id))?;for (nombre,cantidad,base,gasto,costo) in filas{fila_costo(&mut html,&nombre,cantidad,base,gasto,Some(costo));}}else if let Ok(partidas)=datos::partidas_orden(db,a,exp.orden){let pesos=partidas.iter().map(|p|p.peso).collect::<Vec<_>>();let bases=datos::repartir(&pesos,mercaderia);let cargos=datos::repartir(&pesos,gastos);for (i,p) in partidas.iter().enumerate(){fila_costo(&mut html,&p.nombre,p.cantidad,bases[i],cargos[i],datos::costo_unitario(p.cantidad,bases[i]+cargos[i]).ok());}}
    html.push_str("</tbody></table></div></section>");if exp.estado=="abierta"&&docs.iter().all(|d|d.anulado)&&s.cuenta.permiso(ORDEN,"actualizar"){write!(html,r#"<form class="mt-3" method="post" action="{BASE}/{id}/cancelar"><button class="btn btn-outline-secondary">Cancelar expediente</button></form>"#).unwrap();}html.push_str("</div>");
    write!(html,r#"<aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator" aria-hidden="true"></i> Resumen del costo</h2><dl class="factura-totales"><div><dt>Mercadería</dt><dd>${}</dd></div><div><dt>Gastos capitalizables</dt><dd>${}</dd></div><div class="factura-total"><dt>Costo total</dt><dd>${}</dd></div></dl>"#,dinero(mercaderia),dinero(gastos),dinero(mercaderia+gastos)).unwrap();
    if let Some(asiento)=exp.asiento{write!(html,r#"<a class="btn btn-outline-primary w-100 mt-3" href="/contabilidad/asientos/{asiento}">Ver asiento de liquidación</a>"#).unwrap();}else if liquidar{write!(html,r#"<form method="post" action="{BASE}/{id}/liquidar" class="mt-3"><label class="form-label" for="imp-fecha-liq">Fecha de ingreso</label><input id="imp-fecha-liq" name="fecha" type="date" class="form-control mb-2" value="{hoy}" max="{hoy}" required><button class="btn btn-primary w-100" {}><i class="bi bi-check2-circle me-1"></i>Liquidar e ingresar bodega</button></form>"#,if mercaderia==0{"disabled"}else{""}).unwrap();}html.push_str("</section></aside></div></div></div>");
    s.pagina(db,"Importación de compra",MENU,&html)
}).await
}
fn formularios(html: &mut String, id: u64, hoy: &str) {
    write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-receipt-cutoff" aria-hidden="true"></i> Registrar factura internacional</h2><form method="post" action="{BASE}/{id}/facturas"><div class="row g-3"><div class="col-md-6">{}</div><div class="col-md-6"><label class="form-label" for="imp-clase">Tipo de costo</label><select id="imp-clase" name="clase" class="form-select"><option value="mercaderia">Mercadería</option><option value="gasto">Flete, seguro u otro gasto</option></select></div><div class="col-md-6"><label class="form-label" for="imp-ref">Número de factura internacional</label><input id="imp-ref" name="referencia" class="form-control" maxlength="50" required></div><div class="col-md-6"><label class="form-label" for="imp-factura-fecha">Fecha</label><input id="imp-factura-fecha" name="fecha" type="date" class="form-control" value="{hoy}" max="{hoy}" required></div><div class="col-md-4"><label class="form-label" for="imp-moneda">Moneda original</label><input id="imp-moneda" name="moneda" class="form-control" value="USD" maxlength="3" required></div><div class="col-md-4"><label class="form-label" for="imp-importe">Importe original</label><input id="imp-importe" name="importe" type="number" class="form-control" min="0.01" step="0.01" required></div><div class="col-md-4"><label class="form-label" for="imp-cambio">USD por unidad de moneda</label><input id="imp-cambio" name="tipo_cambio" type="number" class="form-control" min="0.000001" step="0.000001" value="1" required></div><div class="col-md-6"><label class="form-label" for="imp-plazo">Plazo (días)</label><input id="imp-plazo" name="plazo_dias" type="number" value="0" min="0" max="365" class="form-control" required></div></div><div class="mt-3 d-flex justify-content-end"><button class="btn btn-primary"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>Registrar factura y asiento</button></div></form></section><section class="factura-seccion"><h2><i class="bi bi-link-45deg" aria-hidden="true"></i> Vincular gasto local</h2><form method="post" action="{BASE}/{id}/gastos">{}<p class="form-text">Factura contabilizada sin ingreso de inventario. Se capitaliza su base elegible.</p><div class="d-flex justify-content-end"><button class="btn btn-outline-primary">Vincular gasto</button></div></form></section>"#,seleccionar("id_proveedor","Proveedor","proveedores"),seleccionar("id_documento","Factura de gasto","gastos")).unwrap();
}
fn fila_costo(
    html: &mut String,
    nombre: &str,
    cantidad: u64,
    base: u64,
    gasto: u64,
    costo: Option<u64>,
) {
    write!(html,r#"<tr><td>{}</td><td class="text-end">{}.{:03}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,e(nombre),cantidad/1000,cantidad%1000,dinero(base),dinero(gasto),dinero(base+gasto),costo.map(|c|format!("{}.{:04}",c/10000,c%10000)).unwrap_or_else(||"—".into())).unwrap();
}
async fn documento_cartera(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(doc): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(COMPRAS,"leer"),false,move|db,s|{let a=ambito(&s)?;let fecha=db.sql("CAST(d.fecha AS CHAR)","CAST(d.fecha AS TEXT)");let (numero,tercero,fecha,tipo,total,anulada,asiento,exp,datos):(String,String,String,String,u64,bool,Option<u64>,Option<u64>,Option<String>)=db.exec_first(format!("SELECT d.numero,d.tercero,{fecha},d.tipo,d.total,d.anulado_at IS NOT NULL,(SELECT id FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='comercial.documento' AND a.id_origen=d.id LIMIT 1),(SELECT v.id_importacion FROM com_documentos_importacion v WHERE v.id_empresa=d.id_empresa AND v.id_documento=d.id LIMIT 1),d.datos_factura FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='compras' AND d.tipo IN ('saldos-iniciales','facturas-importacion')"),(a.empresa,a.sucursal,doc))?.ok_or(NO_ENCONTRADO)?;let mut html=cabecera(&numero,if tipo=="saldos-iniciales"{"Saldo inicial de proveedor"}else{"Factura internacional"});write!(html,r#"<section class="card"><div class="card-body"><p><strong>Proveedor</strong> {}</p><p><strong>Fecha</strong> {}</p><p><strong>Total en USD</strong> {}</p><p><strong>Estado</strong> {}</p>"#,e(&tercero),e(&fecha),dinero(total),if anulada{"Anulada"}else{"Registrada"}).unwrap();if let Some(datos)=datos.and_then(|d|serde_json::from_str::<Value>(&d).ok()){if let (Some(moneda),Some(importe),Some(cambio))=(datos["moneda_original"].as_str(),datos["importe_original"].as_u64(),datos["tipo_cambio"].as_u64()){write!(html,"<p>Moneda original {} · importe {} · cambio {}.{:06}</p>",e(moneda),dinero(importe),cambio/1_000_000,cambio%1_000_000).unwrap();}}if let Some(id)=asiento{write!(html,r#"<a href="/contabilidad/asientos/{id}" class="btn btn-outline-primary me-2">Asiento contable</a>"#).unwrap();}if let Some(id)=exp{write!(html,r#"<a href="{BASE}/{id}" class="btn btn-outline-secondary">Ver expediente</a>"#).unwrap();}html.push_str("</div></section></div></div>");s.pagina(db,&numero,MENU,&html)}).await
}
