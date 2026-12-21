use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

use super::{compra, dominio::Ambito, recepcion::compatibilidad};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const ORDEN: &str = "compras.ordenes-compra.index";
const APROBACION: &str = "compras.aprobaciones.index";
const FACTURAS: &str = "compras.documentos.index";
const RUTA_ORDENES: &str = "/compras/ordenes-compra";
const ESTADOS: &[(&str, &str)] = &[
    ("pendiente", "Pendiente de aprobación"),
    ("aprobada", "Aprobada"),
    ("rechazada", "Rechazada"),
    ("anulada", "Anulada"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/compras/ordenes-compra/crear", get(nueva))
        .route("/compras/ordenes-compra", post(guardar))
        .route("/compras/ordenes-compra/opciones/{catalogo}", get(opciones))
        .route("/compras/ordenes-compra/historial-precios/{producto}", get(historial_precios))
        .route("/compras/ordenes-compra/aprobaciones", get(bandeja))
        .route(
            "/compras/ordenes-compra/{orden}/aprobacion",
            get(detalle).post(decidir),
        )
        .route(
            "/compras/ordenes-compra/politica-aprobacion",
            get(politica).put(guardar_politica).post(guardar_politica),
        )
        .layer(DefaultBodyLimit::max(128 * 1024))
}

struct PropuestaMrp {
    producto: u64,
    nombre: String,
    cantidad: u64,
    id_bodega: u64,
    bodega: String,
    necesaria: String,
}

async fn nueva(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"escribir"),false,move|db,sesion| {
        let periodo=sesion.periodo(db)?;
        let (hoy,anio)=fecha(db)?;
        let emision=if periodo==anio {hoy} else {format!("{periodo}-01-01")};
        use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
        let extension=predeterminados::renderizar(db,sesion.empresa,&sesion.cuenta,Base::OrdenCompra,"orden-compra")?;
        let propuesta=if let Some(id)=q.get("producto") {
            let producto=id.parse::<u64>().map_err(|_|Error::Campo("producto","Selecciona un producto válido."))?;
            let nombre=db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto'",(sesion.empresa,producto))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let id_bodega=q.get("bodega").and_then(|b|b.parse::<u64>().ok()).ok_or(Error::Campo("bodega","Selecciona la bodega de la necesidad."))?;
            let bodega=db.exec_first("SELECT nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo",(sesion.empresa,sesion.sucursal()?,id_bodega))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let cantidad=q.get("cantidad").and_then(|n|compra::numero(Some(&json!(n)),3)).filter(|n|*n>0&&*n<=1_000_000_000).ok_or(Error::Campo("cantidad","Indica una cantidad válida."))?;
            let necesaria=q.get("necesaria").filter(|f|aitrol::fiscal::fecha_iso_valida(f)).cloned().ok_or(Error::Campo("necesaria","Indica la fecha de necesidad."))?;
            Some(PropuestaMrp{producto,nombre,cantidad,id_bodega,bodega,necesaria})
        }else{None};
        sesion.pagina(db,"Nueva orden de compra",ORDEN,&formulario_con_historial(&emision, periodo, &extension, sesion.cuenta.permiso(FACTURAS,"leer"), propuesta.as_ref(),sesion.cuenta.permiso("proyectos.index","leer")))
    }).await
}

pub(in crate::modulos) fn formulario(emision: &str, periodo: u16, extension: &crate::modulos::configuracion::formularios::predeterminados::Secciones) -> String {
    formulario_con_historial(emision, periodo, extension, false, None,false)
}

fn formulario_con_historial(emision: &str, periodo: u16, extension: &crate::modulos::configuracion::formularios::predeterminados::Secciones, historial: bool, propuesta: Option<&PropuestaMrp>,puede_proyectos:bool) -> String {
    let selector_proyecto=crate::modulos::proyectos::comercial::selector(puede_proyectos);
    let recursos = extension.recursos();
    let (cabecera, lineas, pie, adicional) = (extension.zona("cabecera"), extension.zona("lineas"), extension.zona("pie"), extension.al_final());
    let fecha_entrega=propuesta.map_or("",|p|p.necesaria.as_str().max(emision));
    let elegida=propuesta.map_or(String::new(),|p|format!(r#"<option value="{}" selected>{}</option>"#,p.id_bodega,e(&p.bodega)));
    let datos = format!(r#"<div class="row g-3">
        <div class="col-md-7"><label class="form-label" for="orden-proveedor">Proveedor</label><select id="orden-proveedor" class="form-select" name="id_tercero" required data-orden-catalogo="proveedores" data-select2-url="/comercial/terceros/orden-compra" data-tercero-vincular="proveedor"><option></option></select></div>
        <div class="col-sm-6 col-md-5"><label class="form-label" for="orden-fecha">Fecha de emisión</label><input id="orden-fecha" class="form-control" type="date" name="fecha" required value="{}" min="{periodo}-01-01" max="{periodo}-12-31"></div>
        <div class="col-md-6"><label class="form-label" for="orden-numero">Número de orden</label><input id="orden-numero" class="form-control" name="numero" required maxlength="60"></div>
        <div class="col-md-6"><label class="form-label" for="orden-entrega">Entrega prevista (opcional)</label><input id="orden-entrega" class="form-control" type="date" name="fecha_entrega" value="{}"><div class="form-text">Fecha acordada de recepción; se utiliza en la planificación de materiales.</div></div>
        <div class="col-md-6"><label class="form-label" for="orden-bodega-entrega">Bodega de destino</label><select id="orden-bodega-entrega" class="form-select" name="id_bodega_entrega" data-select2-url="/compras/ordenes-compra/opciones/bodegas" data-select2-placeholder="Selecciona la bodega"><option></option>{elegida}</select></div>
      {selector_proyecto}</div>{cabecera}"#, e(emision),e(fecha_entrega));
    let nota=propuesta.map_or(String::new(),|p|e(&format!("Necesidad MRP al {} · Bodega {}",p.necesaria,p.bodega)));
    let observacion = format!(r#"<label class="form-label" for="orden-observacion">Observación</label><textarea id="orden-observacion" class="form-control" name="observacion" rows="2" maxlength="500">{nota}</textarea>{pie}"#);
    captura_con_linea(Captura { titulo:"Nueva orden de compra", regreso:RUTA_ORDENES, etiqueta_regreso:"Lista de órdenes de compra", periodo, accion:RUTA_ORDENES, titulo_datos:"Proveedor y orden de compra", datos:&datos, lineas:&lineas, observacion:&observacion, adicional:&adicional, recursos:&recursos, resumen:"Resumen de la orden", resumen_extra:"", guardar:"Guardar orden", descuento:true, historial }, propuesta)
}

pub(super) fn formulario_solicitud(id: u64, centro: &str, periodo: u16, fecha: &str, disponible: u64, historial: bool) -> String {
    let datos = format!(r#"<input type="hidden" name="id_presupuesto" value="{id}"><div class="row g-3">
      <div class="col-md-7"><label class="form-label" for="solicitud-centro">Centro de costo</label><input id="solicitud-centro" class="form-control" value="{}" readonly></div>
      <div class="col-sm-6 col-md-5"><label class="form-label" for="solicitud-fecha">Fecha de solicitud</label><input id="solicitud-fecha" class="form-control" name="fecha" type="date" value="{}" min="{periodo}-01-01" max="{periodo}-12-31" required></div></div>"#, e(centro), e(fecha));
    let extra = format!(r#"<dl class="factura-totales border-top pt-2 mb-2" data-orden-presupuesto="{disponible}">
      <div><dt>Disponible actual</dt><dd>USD {}</dd></div><div><dt>Disponible estimado</dt><dd data-orden-disponible>USD {}</dd></div></dl>
      <div class="alert alert-warning py-2 small" role="status" data-orden-aviso-presupuesto hidden>El total excede el presupuesto disponible. Requiere capacidad suficiente al aprobar.</div>
      <p class="small text-body-secondary">El presupuesto se reserva al aprobar la solicitud.</p>"#,super::xml_compra::decimal(disponible,2),super::xml_compra::decimal(disponible,2));
    captura(Captura { titulo:"Nueva solicitud de compra", regreso:"/compras/presupuestos", etiqueta_regreso:"Presupuestos de compra", periodo, accion:"/compras/solicitudes", titulo_datos:"Presupuesto de compra", datos:&datos, lineas:"", observacion:r#"<label class="form-label" for="solicitud-motivo">Motivo de la solicitud</label><textarea id="solicitud-motivo" class="form-control" name="motivo" rows="2" maxlength="500" required></textarea>"#, adicional:"", recursos:"", resumen:"Resumen de la solicitud", resumen_extra:&extra, guardar:"Enviar a revisión", descuento:false, historial })
}

pub(super) fn formulario_cotizacion(emision: &str, periodo: u16,puede_proyectos:bool) -> String {
    let proyecto=crate::modulos::proyectos::comercial::selector(puede_proyectos);
    let datos=format!(r#"<div class="row g-3">
      <div class="col-md-7"><label class="form-label" for="cotizacion-cliente">Cliente</label><select id="cotizacion-cliente" class="form-select" name="id_tercero" required data-select2-url="/comercial/terceros/cotizacion" data-tercero-vincular="cliente" data-select2-min="0"><option></option></select></div>
      <div class="col-sm-6 col-md-5"><label class="form-label" for="cotizacion-fecha">Fecha de emisión</label><input id="cotizacion-fecha" class="form-control" name="fecha" type="date" value="{}" min="{periodo}-01-01" max="{periodo}-12-31" required></div>
      <div class="col-md-6"><label class="form-label" for="cotizacion-numero">Número de cotización</label><input id="cotizacion-numero" class="form-control" name="numero" maxlength="60" required></div>{proyecto}</div>"#,e(emision));
    captura(Captura { titulo:"Nueva cotización", regreso:"/ventas/cotizaciones", etiqueta_regreso:"Lista de cotizaciones", periodo, accion:"/ventas/cotizaciones", titulo_datos:"Cliente y cotización", datos:&datos, lineas:"", observacion:r#"<label class="form-label" for="cotizacion-observacion">Observación</label><textarea id="cotizacion-observacion" class="form-control" name="observacion" rows="2" maxlength="500"></textarea>"#, adicional:"", recursos:"", resumen:"Resumen de la cotización", resumen_extra:"", guardar:"Guardar cotización", descuento:false, historial:false })
}

struct Captura<'a> {
    titulo: &'a str, regreso: &'a str, etiqueta_regreso: &'a str, periodo: u16, accion: &'a str,
    titulo_datos: &'a str, datos: &'a str, lineas: &'a str, observacion: &'a str, adicional: &'a str,
    recursos: &'a str, resumen: &'a str, resumen_extra: &'a str, guardar: &'a str, descuento: bool, historial: bool,
}

fn captura(c: Captura<'_>) -> String {
    captura_con_linea(c,None)
}

fn captura_con_linea(c: Captura<'_>, propuesta: Option<&PropuestaMrp>) -> String {
    let Captura { titulo, regreso, etiqueta_regreso, periodo, accion, titulo_datos, datos, lineas, observacion, adicional, recursos, resumen, resumen_extra, guardar, descuento, historial } = c;
    let cotizacion=regreso=="/ventas/cotizaciones";
    let inicial = fila(descuento, historial, cotizacion, propuesta);
    let fila = fila(descuento, historial, cotizacion,None);
    format!(r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
      <header class="factura-cabecera"><div><a href="{regreso}" data-workspace-link="{clave_regreso}" data-workspace-label="{etiqueta_regreso}" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> {etiqueta_regreso}</a><h1>{titulo}</h1><p>Período {periodo} · USD</p></div></header>
      <form class="factura-distribucion" method="post" action="{accion}" data-orden-compra data-formulario-extension>
        <div class="factura-cuerpo"><div class="alert alert-danger mb-0" role="alert" data-orden-error hidden></div>
          <section class="factura-seccion" aria-labelledby="orden-datos"><h2 id="orden-datos"><i class="bi bi-receipt" aria-hidden="true"></i> {titulo_datos}</h2>{datos}</section>
          <section class="factura-seccion factura-detalle" aria-labelledby="orden-detalle"><div class="factura-seccion-barra mb-3"><h2 id="orden-detalle"><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2><button class="btn btn-sm btn-outline-primary" type="button" data-orden-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar línea</button></div>
            <div class="d-grid gap-2" data-orden-lineas>{inicial}</div><template data-orden-plantilla>{fila}</template>{lineas}</section>
          <section class="factura-seccion">{observacion}</section>{adicional}
        </div>
        <aside class="factura-resumen" aria-labelledby="orden-resumen"><section class="factura-seccion"><h2 id="orden-resumen"><i class="bi bi-calculator" aria-hidden="true"></i> {resumen}</h2>
          <dl class="factura-totales" aria-live="polite"><div><dt>Subtotal sin impuestos</dt><dd data-orden-total="subtotal">$0,00</dd></div><div><dt>Impuesto</dt><dd data-orden-total="impuesto">$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-orden-total="total">$0,00</dd></div></dl>{resumen_extra}
          <button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>{guardar}</button></section></aside>
      </form></div></div>{recursos}"#, clave_regreso=if regreso==RUTA_ORDENES {ORDEN} else if cotizacion {"ventas.cotizaciones.index"} else {"compras.presupuestos.index"})
}

fn fila(con_descuento: bool, historial: bool, cotizacion: bool, propuesta: Option<&PropuestaMrp>) -> String {
    let descuento = if con_descuento { r#"<div><label class="form-label">Descuento USD</label><input class="form-control" aria-label="Descuento USD" data-orden-campo="descuento" type="number" min="0" step="0.01" value="0"></div>"# } else { "" };
    let precios = if historial { format!(r#"<button class="btn btn-sm btn-outline-secondary mt-2" type="button" data-orden-historial {}><i class="bi bi-clock-history me-1" aria-hidden="true"></i>Historial de precios</button>"#,if propuesta.is_none(){"disabled"}else{""}) } else {String::new()};
    let resultados = if historial {r#"<div class="mt-2" data-orden-historial-resultados hidden aria-live="polite"></div>"#} else {""};
    let sin_descuento = if con_descuento { "" } else { " factura-linea-sin-descuento" };
    let selector = if cotizacion { r#" data-select2-url="/ventas/cotizaciones/opciones/productos""# } else { "" };
    let elegido=propuesta.map_or(String::new(),|p|format!(r#"<option value="{}" selected>{}</option>"#,p.producto,e(&p.nombre)));
    let cantidad=propuesta.map_or("1".to_owned(),|p|super::xml_compra::decimal(p.cantidad,3));
    let concepto=propuesta.map_or(String::new(),|p|e(&p.nombre));
    format!(r#"<fieldset class="factura-linea" data-orden-linea>
      <div class="factura-linea-conceptos"><div><label class="w-100"><span class="form-label d-block">Producto o servicio</span><select class="form-select" data-orden-catalogo="productos" data-orden-campo="id_producto"{selector}><option></option>{elegido}</select></label>{precios}</div>
        <label><span class="form-label d-block">Concepto</span><input class="form-control" data-orden-campo="descripcion" maxlength="255" value="{concepto}"></label></div>
      <div class="factura-linea-importes{sin_descuento}">
        <div><label class="form-label">Cantidad</label><input class="form-control" aria-label="Cantidad" data-orden-campo="cantidad" type="number" min="0.001" max="1000000" step="0.001" value="{cantidad}" required></div>
        <div><label class="form-label">Precio unitario</label><input class="form-control" aria-label="Precio unitario" data-orden-campo="precio" type="number" min="0.0001" max="100000" step="0.0001" required></div>
        <div><label class="form-label">IVA (%)</label><input class="form-control" aria-label="IVA (%)" data-orden-campo="tasa" type="number" min="0" max="100" step="0.01" value="0"></div>
        {descuento}
        <div class="factura-linea-total"><span class="form-label">Total</span><strong data-orden-linea-total>$0,00</strong></div><div class="factura-linea-accion"><button class="btn btn-outline-danger" data-orden-quitar type="button" aria-label="Quitar línea"><i class="bi bi-trash3" aria-hidden="true"></i></button></div>
      </div>{resultados}</fieldset>"#)
}

async fn historial_precios(State(estado):State<Estado>,headers:HeaderMap,Path(producto):Path<String>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"escribir"),false,move |db,sesion| {
        if !sesion.cuenta.permiso(FACTURAS,"leer") {return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let producto=id_orden(&producto)?;
        if db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND id=? AND activo",(sesion.empresa,producto))?.is_none(){return Err(Error::Estado(StatusCode::NOT_FOUND));}
        let fecha=db.sql("CAST(d.fecha AS CHAR)","CAST(d.fecha AS TEXT)");
        type Fila=(u64,String,String,String,u64,u64,u64);
        let filas: Vec<Fila>=db.exec(format!("SELECT id,numero,fecha,tercero,cantidad,precio,subtotal FROM (
            SELECT d.id,d.numero,{fecha} fecha,d.tercero,l.cantidad,l.precio,l.subtotal,
            ROW_NUMBER() OVER (PARTITION BY d.id_proveedor,CASE WHEN d.id_proveedor IS NULL THEN d.tercero ELSE '' END ORDER BY d.fecha DESC,d.id DESC,l.id DESC) posicion
            FROM com_documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='documentos' AND d.anulado_at IS NULL AND l.id_producto=?
            ) precios WHERE posicion=1 ORDER BY fecha DESC,id DESC LIMIT 12"),(sesion.empresa,sesion.sucursal()?,producto))?;
        let dec=super::xml_compra::decimal;
        let precios:Vec<_>=filas.into_iter().map(|(id,numero,fecha,tercero,cantidad,precio,subtotal)|json!({"id":id,"numero":numero,"fecha":fecha,"proveedor":tercero,"cantidad":dec(cantidad,3),"precio":dec(precio,4),"subtotal":dec(subtotal,2)})).collect();
        Ok(Json(json!({"data":precios})).into_response())
    }).await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"escribir"),false,move |db,sesion| {
        let base=match catalogo.as_str() {
            "proveedores"|"terceros"=>"SELECT id,CONCAT(nombre,' · ',identificacion) FROM erp_proveedores WHERE id_empresa=? AND activo AND deleted_at IS NULL AND
                (LOWER(nombre) LIKE ? OR LOWER(identificacion) LIKE ?) ORDER BY nombre,id",
            "productos"=>"SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND activo AND
                (LOWER(nombre) LIKE ? OR LOWER(codigo) LIKE ?) ORDER BY nombre,id",
            "bodegas"=>"SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo AND
                (LOWER(nombre) LIKE ? OR LOWER(codigo) LIKE ?) ORDER BY nombre,id",
            _=>return Err(Error::Estado(StatusCode::NOT_FOUND)),
        };
        let texto=filtros.get("q").map_or("",String::as_str).trim();
        if texto.chars().count()>120 {return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let patron=format!("%{}%",texto.to_lowercase().replace(['%','_','\\']," "));
        let pagina=filtros.get("page").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,1000);
        let consulta=format!("{base} LIMIT 21 OFFSET ?");
        let filas:Vec<(u64,String)>=if catalogo=="bodegas" {db.exec(consulta,(sesion.empresa,sesion.sucursal()?,&patron,&patron,(pagina-1)*20))?}else{db.exec(consulta,(sesion.empresa,&patron,&patron,(pagina-1)*20))?};
        let results:Vec<_>=filas.iter().take(20).map(|(id,texto)|json!({"id":id.to_string(),"text":texto})).collect();
        Ok(Json(json!({"results":results,"pagination":{"more":filas.len()>20}})).into_response())
    }).await
}

async fn guardar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "escribir"),
        true,
        move |db, sesion| {
            let ambito = Ambito {
                empresa: sesion.empresa,
                sucursal: sesion.sucursal()?,
                periodo: sesion.periodo(db)?,
            };
            let (id, pendiente) = compra::guardar_orden(
                db,
                &ambito,
                sesion.cuenta.usuario.id,
                &sesion.cuenta.nombre,
                &datos,
            )
            .map_err(compatibilidad)?;
            let ruta = if pendiente {
                format!("{RUTA_ORDENES}/{id}/aprobacion")
            } else {
                format!("{RUTA_ORDENES}/{id}")
            };
            Ok(if sesion.json {
                (
                    StatusCode::CREATED,
                    Json(json!({"data":{"id":id,"pendiente":pendiente,"url":ruta}})),
                )
                    .into_response()
            } else {
                Redirect::to(&ruta).into_response()
            })
        },
    )
    .await
}

fn estado_etiqueta(estado: &str) -> &str {
    ESTADOS
        .iter()
        .find(|(clave, _)| *clave == estado)
        .map_or("Aprobación no requerida", |(_, valor)| *valor)
}

async fn bandeja(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),false,move |db,sesion| {
        let estado=filtros.get("estado").map_or("pendiente",String::as_str);
        let q=filtros.get("q").map_or("",String::as_str).trim();
        if !ESTADOS.iter().any(|(clave,_)| *clave==estado) || q.chars().count()>120 {
            return Err(Error::Campo("estado","Revisa los filtros de la bandeja."));
        }
        let patron=format!("%{}%",q.to_lowercase().replace(['%','_','\\']," "));
        let offset=filtros.get("pagina").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,100000);
        let fecha=db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let orden=if estado=="pendiente" {"ASC"} else {"DESC"};
        let filas: Vec<(u64,String,String,String,u64)>=db.exec(format!(
            "SELECT id,numero,{fecha},tercero,total FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras'
             AND tipo='ordenes-compra' AND estado_aprobacion IS NOT NULL AND
             ((?='anulada' AND anulado_at IS NOT NULL) OR (anulado_at IS NULL AND estado_aprobacion=?))
             AND (LOWER(numero) LIKE ? OR LOWER(tercero) LIKE ?) ORDER BY id {orden} LIMIT 26 OFFSET ?"),
             (sesion.empresa,sesion.sucursal()?,estado,estado,&patron,&patron,25*(offset-1)))?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA_ORDENES}"><i class="bi bi-arrow-left" aria-hidden="true"></i> Órdenes de compra</a><h1>Aprobaciones de compras</h1></div><div class="d-flex gap-2 flex-wrap"><a class="btn btn-outline-primary" href="/compras/seguimiento">Seguimiento</a>"#);
        if sesion.cuenta.usuario.administrador {
            write!(html,r#"<a class="btn btn-outline-primary mb-3" href="{RUTA_ORDENES}/politica-aprobacion">Política de aprobación</a>"#).unwrap();
        }
        html.push_str(r#"</div></header><div class="card clientes-directorio"><form class="card-header d-flex gap-2 align-items-end flex-wrap" method="get">
          <label>Estado<select class="form-select" name="estado">"#);
        for (clave,etiqueta) in ESTADOS {
            let seleccionado=if estado==*clave {" selected"}else{""};
            write!(html,r#"<option value="{clave}"{seleccionado}>{etiqueta}</option>"#).unwrap();
        }
        write!(html,r#"</select></label><label>Buscar<input class="form-control" name="q" maxlength="120" value="{}"></label>
          <button class="btn btn-primary">Filtrar</button></form><div class="table-responsive"><table class="table align-middle table-hover mb-0">
          <thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Fecha</th><th>Proveedor</th><th class="text-end">Total USD</th><th>Acción</th></tr></thead><tbody>"#,e(q)).unwrap();
        if filas.is_empty() {html.push_str(r#"<tr><td colspan="5">Sin órdenes para esta selección.</td></tr>"#);}
        for (id,numero,fecha,tercero,total) in filas.iter().take(25) {
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td><a class="btn btn-sm btn-outline-primary" href="{RUTA_ORDENES}/{id}/aprobacion">Ver aprobación</a></td></tr>"#,
                e(numero),e(fecha),e(tercero),super::xml_compra::decimal(*total,2)).unwrap();
        }
        html.push_str("</tbody></table></div></div>");
        for (pagina,nombre) in [(offset-1,"Anterior"),(offset+1,"Siguiente")] {
            if (nombre=="Anterior" && offset>1) || (nombre=="Siguiente" && filas.len()>25) {
                let q:String=q.bytes().map(|byte|format!("%{byte:02X}")).collect();
                write!(html,r#"<a class="btn btn-sm btn-outline-secondary my-2 me-2" href="?estado={estado}&amp;q={q}&amp;pagina={pagina}">{nombre}</a>"#).unwrap();
            }
        }
        html.push_str("</div></div>");
        sesion.pagina(db,"Aprobaciones de compras",ORDEN,&html)
    }).await
}

struct Revision {
    numero: String,
    tercero: String,
    total: u64,
    autor: Option<u64>,
    estado: String,
}
fn revision(
    db: &mut Conexion,
    sesion: &Sesion,
    id: u64,
) -> Result<Revision, Error> {
    let sql="SELECT numero,tercero,total,id_usuario_creacion,
        CASE WHEN anulado_at IS NOT NULL THEN 'anulada' ELSE COALESCE(estado_aprobacion,'no_requerida') END
        FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra'";
    let (numero, tercero, total, autor, estado) = db
        .exec_first(
            sql,
            (sesion.empresa, sesion.sucursal()?, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(Revision {
        numero,
        tercero,
        total,
        autor,
        estado,
    })
}
fn id_orden(orden: &str) -> Result<u64, Error> {
    orden
        .parse()
        .ok()
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(orden): Path<String>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),false,move |db,sesion| {
        let id=id_orden(&orden)?;
        let orden=revision(db,&sesion,id)?;
        let empresa=sesion.empresa;
        let fecha=db.sql("CAST(created_at AS CHAR)","CAST(created_at AS TEXT)");
        let historial: Vec<(String,String,Option<String>,Option<u64>,String)>=db.exec(format!(
            "SELECT estado,responsable,motivo,monto_minimo,{fecha} FROM com_decisiones_orden_compra WHERE id_empresa=? AND id_orden=? ORDER BY id"),(empresa,id))?;
        let lineas:Vec<(String,u64,u64,u64)>=db.exec("SELECT descripcion,cantidad,precio,total FROM com_lineas
            WHERE id_empresa=? AND id_documento=? ORDER BY id",(empresa,id))?;
        let fiscal: Option<String> = db.exec_first("SELECT datos_factura FROM com_documentos
            WHERE id_empresa=? AND id_sucursal=? AND id=? AND datos_factura IS NOT NULL",
            (empresa,sesion.sucursal()?,id))?;
        let dec=super::xml_compra::decimal;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA_ORDENES}/aprobaciones"><i class="bi bi-arrow-left" aria-hidden="true"></i> Aprobaciones de compras</a><h1>Orden {}</h1><p>{} · {}</p></div><a class="btn btn-outline-primary" href="{RUTA_ORDENES}/{id}">Ver documento</a></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2>
            <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Concepto</th><th>Cantidad</th><th>Precio</th><th>Total</th></tr></thead><tbody>"#,
            e(&orden.numero),e(&orden.tercero),estado_etiqueta(&orden.estado));
        for (descripcion,cantidad,precio,total) in lineas {
            write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",e(&descripcion),dec(cantidad,3),dec(precio,4),dec(total,2)).unwrap();
        }
        html.push_str("</tbody></table></div>");
        if let Some(fiscal) = fiscal.and_then(|dato| serde_json::from_str(&dato).ok()) {
            crate::modulos::configuracion::formularios::predeterminados::detalle(&mut html, &fiscal);
        }
        html.push_str("</section><section class=\"factura-seccion\"><h2>Historial de aprobación</h2><ul>");
        for (estado,responsable,motivo,umbral,fecha) in historial {
            write!(html,"<li>{} · {} · {}",estado_etiqueta(&estado),e(&responsable),e(&fecha)).unwrap();
            if let Some(umbral)=umbral {write!(html," · Umbral USD {}",dec(umbral,2)).unwrap();}
            if let Some(motivo)=motivo {write!(html,"<p>{}</p>",e(&motivo)).unwrap();}
            html.push_str("</li>");
        }
        html.push_str("</ul></section>");
        if orden.estado=="pendiente" && sesion.cuenta.permiso(APROBACION,"actualizar") {
            if orden.autor==Some(sesion.cuenta.usuario.id) {
                html.push_str(r#"<p class="alert alert-info">La revisión corresponde a otra persona con permiso de aprobación.</p>"#);
            } else {
                write!(html,r#"<section class="factura-seccion"><h2>Decisión de aprobación</h2><form method="post" action="{RUTA_ORDENES}/{id}/aprobacion">
                    <label class="d-block mb-2">Motivo de la decisión<textarea name="motivo" class="form-control" maxlength="500"></textarea></label>
                    <button class="btn btn-primary" name="decision" value="aprobada">Aprobar orden</button>
                    <button class="btn btn-outline-danger" name="decision" value="rechazada">Rechazar orden</button></form></section>"#).unwrap();
            }
        }
        write!(html,r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de la orden</h2><dl class="factura-totales"><div><dt>Estado</dt><dd>{}</dd></div><div class="factura-total"><dt>Total</dt><dd>USD {}</dd></div></dl></section></aside></div></div></div>"#,estado_etiqueta(&orden.estado),dec(orden.total,2)).unwrap();
        sesion.pagina(db,"Aprobación de orden",ORDEN,&html)
    }).await
}

async fn decidir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(orden): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),true,move |db,sesion| {
        if !sesion.cuenta.permiso(APROBACION,"actualizar") {return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let id=id_orden(&orden)?;
        let decision=decidir_orden(db,sesion.empresa,sesion.sucursal()?,sesion.cuenta.usuario.id,&sesion.cuenta.nombre,id,&datos)?;
        Ok(if sesion.json {Json(json!({"data":{"id":id,"estado":decision}})).into_response()}
            else {Redirect::to(&format!("{RUTA_ORDENES}/{id}/aprobacion")).into_response()})
    }).await
}

pub(super) fn decidir_orden<'a>(db:&mut Conexion,empresa:u64,sucursal:u64,actor:u64,responsable:&str,id:u64,datos:&'a serde_json::Value)->Result<&'a str,Error> {
    let decision=datos["decision"].as_str().filter(|d|matches!(*d,"aprobada"|"rechazada"))
        .ok_or(Error::Campo("decision","Selecciona aprobar o rechazar."))?;
    let motivo=administracion::opcional(&datos["motivo"],"motivo",500)?;
    if decision=="rechazada" && motivo.is_none() {return Err(Error::Campo("motivo","Indica el motivo del rechazo."));}
    transaccion_empresa(db,empresa,|db| {
            let (estado,autor,solicitud):(String,Option<u64>,Option<u64>)=db.exec_first("SELECT CASE WHEN anulado_at IS NOT NULL THEN 'anulada' ELSE COALESCE(estado_aprobacion,'no_requerida') END,
                id_usuario_creacion,id_solicitud_compra FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra' FOR UPDATE",(empresa,sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if estado!="pendiente" {return Err(Error::Conflicto("La orden no está pendiente de aprobación."));}
            if autor==Some(actor) {return Err(Error::Estado(StatusCode::FORBIDDEN));}
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE com_documentos SET estado_aprobacion=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                (decision,empresa,id))?;
            db.exec_drop(&format!("INSERT INTO com_decisiones_orden_compra (id_empresa,id_orden,estado,motivo,id_usuario,responsable,created_at)
                VALUES (?,?,?,?,?,?,{marca})"),(empresa,id,decision,motivo,actor,responsable))?;
            if decision=="rechazada" && let Some(solicitud)=solicitud {
                let estado: Option<String>=db.exec_first("SELECT estado FROM com_solicitudes_compra
                    WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",(empresa,sucursal,solicitud))?;
                match estado.as_deref() {
                    Some("cancelada") => {}
                    Some("convertida") => {
                        db.exec_drop(&format!("UPDATE com_solicitudes_compra SET estado='cancelada',updated_at={marca}
                           WHERE id_empresa=? AND id_sucursal=? AND id=?"),(empresa,sucursal,solicitud))?;
                        db.exec_drop(&format!("INSERT INTO com_eventos_solicitud_compra (id_empresa,id_solicitud,id_usuario,responsable,estado,motivo,created_at)
                           VALUES (?,?,?,?,'cancelada',?,{marca})"),(empresa,solicitud,actor,responsable,motivo))?;
                    }
                    _ => return Err(Error::Conflicto("El estado de la solicitud cambió. Consulta su detalle.")),
                }
            }
            Ok(())
    })?;
    Ok(decision)
}

const RUTA_POLITICA: &str = "/compras/ordenes-compra/politica-aprobacion";

async fn politica(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,|db,sesion| {
        let (activa,monto):(bool,u64)=db.exec_first("SELECT activa,monto_minimo FROM com_politicas_aprobacion_compra WHERE id_empresa=?",
            (sesion.empresa,))?.unwrap_or_default();
        let (si,no)=if activa {(" selected","")}else{(""," selected")};
        let monto=super::xml_compra::decimal(monto,2);
        let html=format!(r#"<div class="app-content py-3"><div class="container-fluid"><a href="{RUTA_ORDENES}/aprobaciones">Volver a aprobaciones</a>
            <form class="card my-3" action="{RUTA_POLITICA}" method="post">
              <h1 class="card-header h5">Política de aprobación</h1>
              <div class="card-body"><p>Las órdenes que alcancen el monto mínimo requieren la revisión de otra persona.</p>
              <label>Estado<select class="form-select" name="activa"><option value="1"{si}>Activa</option><option value="0"{no}>Inactiva</option></select></label>
              <label class="d-block my-3">Monto mínimo USD<input class="form-control" type="number" name="monto_minimo" min="0"
                max="10000000000000" step="0.01" value="{monto}"></label>
              <button class="btn btn-primary">Guardar política</button></div></form></div></div>"#);
        sesion.pagina(db,"Política de aprobación",ORDEN,&html)
    }).await
}

async fn guardar_politica(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move |db,sesion| {
        let politica = guardar_politica_datos(db,sesion.empresa,sesion.cuenta.usuario.id,&datos)?;
        Ok(if sesion.json {Json(json!({"data":politica})).into_response()}
            else {Redirect::to(RUTA_POLITICA).into_response()})
    }).await
}

pub(super) fn politica_json(db:&mut Conexion,empresa:u64)->Result<serde_json::Value,Error> {
    let (activa,monto):(bool,u64)=db.exec_first("SELECT activa,monto_minimo FROM com_politicas_aprobacion_compra WHERE id_empresa=?",(empresa,))?.unwrap_or_default();
    Ok(json!({"activa":activa,"monto_minimo":super::xml_compra::decimal(monto,2)}))
}

pub(super) fn guardar_politica_datos(db:&mut Conexion,empresa:u64,usuario:u64,datos:&serde_json::Value)->Result<serde_json::Value,Error> {
    let activa=datos["activa"].as_bool().or_else(|| match administracion::entero(&datos["activa"]) {Some(0)=>Some(false),Some(1)=>Some(true),_=>None})
            .ok_or(Error::Campo("activa","Selecciona el estado de la política."))?;
        let monto=if !activa && (datos["monto_minimo"].is_null() || datos["monto_minimo"].as_str()==Some("")) {0}
            else {compra::numero(datos.get("monto_minimo"),2).filter(|monto|*monto<=1_000_000_000_000_000)
                .ok_or(Error::Campo("monto_minimo","Indica un monto válido con hasta dos decimales."))?};
        transaccion_empresa(db,empresa,|db| {
            let marca=marca(db);
            let actualizar=db.sql("ON DUPLICATE KEY UPDATE activa=VALUES(activa),monto_minimo=VALUES(monto_minimo),id_usuario=VALUES(id_usuario),updated_at=VALUES(updated_at)",
                "ON CONFLICT (id_empresa) DO UPDATE SET activa=EXCLUDED.activa,monto_minimo=EXCLUDED.monto_minimo,id_usuario=EXCLUDED.id_usuario,updated_at=EXCLUDED.updated_at");
            db.exec_drop(&format!("INSERT INTO com_politicas_aprobacion_compra
                (id_empresa,activa,monto_minimo,id_usuario,created_at,updated_at) VALUES (?,?,?,?,{marca},{marca}) {actualizar}"),
                (empresa,activa,monto,usuario))?;
            Ok(())
        })?;
    Ok(json!({"activa":activa,"monto_minimo":super::xml_compra::decimal(monto,2)}))
}
