use super::{cobro, compra, dominio::Ambito, pos_adquirentes, venta, xml_compra::decimal};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::{identificador, uuid_valido},
        },
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write,
};

const RUTA: &str = "/ventas/punto-de-venta";
const VENTA: &str = "ventas.documentos.index";
const COBRO: &str = "caja-bancos.movimientos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(pos_adquirentes::rutas())
        .route(RUTA, get(pantalla).post(cobrar))
        .route("/ventas/punto-de-venta/terminal", get(terminal))
        .route("/ventas/punto-de-venta/terminal/preparar", get(preparar_terminal))
        .route("/ventas/punto-de-venta/terminal/conciliar", axum::routing::post(conciliar_terminal))
        .route("/ventas/punto-de-venta/terminal/conciliar/revisar", axum::routing::post(revisar_conciliacion))
        .route("/ventas/punto-de-venta/productos", get(productos))
        .route("/ventas/punto-de-venta/historial", get(historial))
        .route("/ventas/punto-de-venta/operaciones/{clave}", get(estado_operacion))
        .route("/ventas/punto-de-venta/cajas/{cierre}/resumen", get(resumen_caja))
        .route("/ventas/punto-de-venta/{id}/ticket", get(ticket))
        .route(
            "/ventas/punto-de-venta/{id}/reembolsos",
            get(formulario_reembolso).post(guardar_reembolso),
        )
}
fn ambito(db: &mut Conexion, s: &Sesion) -> Result<Ambito, Error> {
    if !s.cuenta.permiso(COBRO, "escribir") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        periodo: s.periodo(db)?,
    })
}

fn contexto_pos(a:&Ambito,usuario:u64)->String {
    format!("{}:{}:{}",a.empresa,a.sucursal,usuario)
}

fn cajas_pos(db: &mut Conexion, a: &Ambito, s: &Sesion) -> Result<Vec<(u64, u64, String, u64)>, Error> {
    Ok(db.exec("SELECT r.id,c.id,c.nombre,c.saldo FROM cb_cierres r JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta WHERE c.id_empresa=? AND c.id_sucursal=? AND c.tipo='caja' AND c.activo AND c.moneda='USD' AND r.cerrado_at IS NULL AND (r.id_usuario_creacion=? OR ?) ORDER BY c.nombre,r.id",(a.empresa,a.sucursal,s.cuenta.usuario.id,s.cuenta.usuario.administrador))?)
}

fn bodegas_pos(db: &mut Conexion, a: &Ambito) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT id,nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY es_principal DESC,nombre,id",(a.empresa,a.sucursal))?)
}

async fn pantalla(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (hoy,_)=fecha(db)?;
        let sesiones=cajas_pos(db,&a,&s)?;
        let bancos:Vec<(u64,String)>=db.exec("SELECT id,nombre FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND tipo='banco' AND activo AND moneda='USD' ORDER BY nombre,id",(a.empresa,a.sucursal))?;
        let adquirentes=pos_adquirentes::opciones_pos(db,&a)?;
        let bodegas=bodegas_pos(db,&a)?;
        let contexto=contexto_pos(&a,s.cuenta.usuario.id);
        let puede_emitir=s.cuenta.permiso(super::electronicos::PERMISO,"leer")&&s.cuenta.permiso(VENTA,"actualizar");
        let clave=identificador().ok_or(Error::Base)?;
        let html=format!("<link rel=\"stylesheet\" href=\"/factura-venta.css\">{}", renderizar_pos(&contexto,&hoy,a.periodo,&sesiones,&bancos,&adquirentes,&bodegas,puede_emitir,&clave));
        s.pagina(db,"Punto de venta","ventas.pos.index",&html)
    }).await
}

// La terminal es una plantilla pública sin datos de sesión. La preparación del
// catálogo y las operaciones requieren los mismos permisos del POS normal.
async fn terminal() -> Html<String> {
    Html(include_str!("terminal_pos.html").replace("{{pos}}", &renderizar_pos("", "", 0, &[], &[], &[], &[], false, "")))
}

async fn preparar_terminal(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (hoy,anio)=fecha(db)?;
        let cajas=cajas_pos(db,&a,&s)?;
        let bodegas=bodegas_pos(db,&a)?;
        let empresa:String=db.exec_first("SELECT razon_social FROM erp_empresas WHERE id=?",(a.empresa,))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let sucursal:String=db.exec_first("SELECT nombre FROM erp_sucursales WHERE id_empresa=? AND id=?",(a.empresa,a.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let periodo_abierto=a.periodo==anio && db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=?)",(a.empresa,&hoy,&hoy))?.unwrap_or(false);
        let identidad=json!({"contexto":contexto_pos(&a,s.cuenta.usuario.id),"empresa":empresa,"sucursal":sucursal,"cajero":s.cuenta.nombre,"fecha":hoy,"periodo":a.periodo,"periodo_abierto":periodo_abierto});
        let cajas_json=cajas.iter().map(|(id,cuenta,nombre,saldo)|json!({"id":id,"cuenta":cuenta,"nombre":nombre,"saldo":saldo})).collect::<Vec<_>>();
        let bodegas_json=bodegas.iter().map(|(id,nombre)|json!({"id":id,"nombre":nombre})).collect::<Vec<_>>();
        if !q.contains_key("cierre") && !q.contains_key("bodega") {
            return Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({"data":{"identidad":identidad,"cajas":cajas_json,"bodegas":bodegas_json}}))).into_response());
        }
        let cierre=q.get("cierre").and_then(|v|v.parse::<u64>().ok()).filter(|id|*id>0).ok_or(Error::Campo("id_cierre","Selecciona una caja abierta."))?;
        let bodega=q.get("bodega").and_then(|v|v.parse::<u64>().ok()).filter(|id|*id>0).ok_or(Error::Campo("id_bodega","Selecciona una bodega activa."))?;
        let caja=cajas_json.into_iter().find(|c|c["id"]==cierre).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let deposito=bodegas_json.into_iter().find(|b|b["id"]==bodega).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !periodo_abierto { return Err(Error::Conflicto("Selecciona un período contable abierto que incluya la fecha operativa para preparar la terminal.")); }
        // Un catálogo local contiene únicamente datos de la empresa, stock de la bodega
        // seleccionada y los datos de identificación necesarios para facturar.
        let tasas=venta::tarifas_venta(db,a.empresa,&hoy).map_err(super::recepcion::compatibilidad)?;
        let texto=db.sql("CHAR","TEXT");
        let disponible=crate::modulos::inventarios::wms::disponibilidad_sql(db);
        let filas:Vec<(u64,String,String,Option<String>,String,String,Option<u64>,bool,u64)>=db.exec(format!("SELECT p.id,p.codigo,p.nombre,p.codigo_barras,CAST(p.precio_venta AS {texto}),p.tipo_producto,p.iva_codigo,COALESCE(p.tipo_producto='servicio' AND p.iva_turistico,FALSE),{disponible}
            FROM inv_productos p LEFT JOIN inv_existencias e ON e.id_empresa=p.id_empresa AND e.id_producto=p.id AND e.id_bodega=?
            WHERE p.id_empresa=? AND p.activo AND p.precio_venta>0 AND (p.tipo_producto<>'producto' OR ({disponible})>0)
            ORDER BY p.id LIMIT 50001"),(bodega,a.empresa))?;
        let clientes:Vec<(u64,String,String)>=db.exec("SELECT c.id,p.identificacion,TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL AND p.identificacion IS NOT NULL AND p.identificacion<>'' ORDER BY c.id LIMIT 50001",(a.empresa,))?;
        if filas.len()>50000 || clientes.len()>50000 {return Err(Error::Conflicto("El catálogo de esta terminal supera 50.000 productos o clientes. Reduce el catálogo operativo antes de prepararla."));}
        let productos=filas.into_iter().filter_map(|(id,codigo,nombre,barras,precio,tipo,iva,turistico,stock)|{
            let precio=compra::numero(Some(&json!(precio)),2).filter(|p|*p>0)?;
            let tarifa=iva.and_then(|v|tasas.producto(v,turistico)).map(|(_,t)|t*100)?;
            Some(json!({"id":id,"codigo":codigo,"nombre":nombre,"codigo_barras":barras,"precio":precio,"iva":tarifa,"inventariable":tipo=="producto","stock":(tipo=="producto").then_some(stock),"bodega":bodega}))
        }).collect::<Vec<_>>();
        let clientes=clientes.into_iter().map(|(id,identificacion,nombre)|json!({"id":id,"text":format!("{identificacion} · {nombre}")})).collect::<Vec<_>>();
        let puede_emitir=s.cuenta.permiso(super::electronicos::PERMISO,"leer")&&s.cuenta.permiso(VENTA,"actualizar");
        Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({"data":{"identidad":identidad,"caja":caja,"bodega":deposito,"productos":productos,"clientes":clientes,"puede_emitir":puede_emitir}}))).into_response())
    }).await
}


fn renderizar_pos(
    contexto: &str, hoy: &str, periodo: u16,
    sesiones: &[(u64,u64,String,u64)], bancos: &[(u64,String)], adquirentes:&[(u64,String)], bodegas: &[(u64,String)],
    puede_emitir: bool, clave: &str,
) -> String {
        let mut html=format!(r#"<main class="app-content factura-venta py-3" data-pos data-contexto="{contexto}" data-fecha="{hoy}"><div class="container-fluid">
          <header class="factura-cabecera d-flex justify-content-between"><div><a href="/ventas/documentos"><i class="bi bi-arrow-left"></i> Ventas</a><h1>Punto de venta</h1><p data-pos-periodo>{hoy} · Período {periodo} · USD</p></div><div class="d-flex flex-wrap gap-2 align-items-start"><a class="btn btn-outline-primary" href="{RUTA}/terminal" target="_blank" rel="noopener" data-pos-terminal-enlace><i class="bi bi-shield-lock me-md-1"></i> Terminal sin conexión</a><a class="btn btn-outline-primary" href="{RUTA}/adquirentes" title="Liquidaciones de tarjetas" aria-label="Liquidaciones de tarjetas" data-pos-adquirentes-enlace><i class="bi bi-credit-card me-md-1"></i><span class="d-none d-md-inline">Adquirentes</span></a><a class="btn btn-outline-primary" href="{RUTA}/historial" title="Historial de ventas" aria-label="Historial de ventas"><i class="bi bi-clock-history me-md-1"></i><span class="d-none d-md-inline">Historial</span></a><a class="btn btn-outline-primary" href="/caja-bancos/cierres" title="Cajas y arqueos" aria-label="Cajas y arqueos"><i class="bi bi-wallet2 me-md-1"></i><span class="d-none d-md-inline">Cajas y arqueos</span></a><a class="btn btn-outline-primary" href="/caja-bancos/cierres/crear" title="Abrir caja" aria-label="Abrir caja"><i class="bi bi-unlock me-md-1"></i><span class="d-none d-md-inline">Abrir caja</span></a></div></header>
          <div class="alert alert-info d-flex flex-wrap justify-content-between align-items-center gap-2 py-2" data-pos-conexion><div><i class="bi bi-wifi me-1" aria-hidden="true"></i><strong data-pos-estado-conexion>Conectado</strong><span class="ms-2" data-pos-numero-pendientes></span></div><button type="button" class="btn btn-sm btn-outline-primary" data-pos-sincronizar><i class="bi bi-arrow-repeat me-1"></i>Sincronizar pendientes</button></div>
          <section class="factura-seccion" data-pos-panel-pendientes hidden><h2><i class="bi bi-clock-history"></i> Ventas pendientes de confirmación</h2><div data-pos-pendientes></div></section>
          <div class="row g-3"><div class="col-xl-8"><section class="factura-seccion"><h2><i class="bi bi-shop"></i> Atención al cliente</h2><div class="row g-3">
          <label class="col-md-6">Caja abierta<select class="form-select mt-2" data-pos-caja required><option value="">Selecciona tu caja</option>"#);
        for (id,cuenta,nombre,saldo) in sesiones{write!(html,r#"<option value="{id}" data-cuenta="{cuenta}">{} · Saldo USD {}</option>"#,e(nombre),decimal(*saldo,2)).unwrap();}
        html.push_str(r#"</select></label><label class="col-md-6">Bodega<select class="form-select mt-2" data-pos-bodega><option value="">Selecciona bodega</option>"#);
        for (i,(id,nombre)) in bodegas.iter().enumerate(){write!(html,r#"<option value="{id}" {}>{}</option>"#,if i==0{"selected"}else{""},e(nombre)).unwrap();}
        html.push_str(r#"</select></label><div class="col-12"><div class="border rounded p-2 small text-body-secondary" data-pos-resumen-caja>Selecciona una caja para consultar el turno.</div></div><div class="col-12"><div class="form-check form-switch mb-2"><input class="form-check-input" id="pos-consumidor-final" type="checkbox" data-pos-consumidor-final><label class="form-check-label fw-semibold" for="pos-consumidor-final">Consumidor final</label></div><div class="form-text mb-2">Para ventas inmediatas de hasta USD 50,00 sin identificación fiscal del comprador. Una vez transmitida al SRI, la factura a consumidor final queda sin opción de anulación o nota de crédito.</div><label class="d-block" data-pos-cliente-label>Cliente<select class="form-select mt-2" data-pos-cliente data-select2-url="/comercial/terceros/pos" data-tercero-vincular="cliente" data-select2-placeholder="Buscar cliente por nombre o identificación" data-select2-min="0"><option value=""></option>"#);
        write!(html,r#"</select></label></div></div></section><section class="factura-seccion"><h2><i class="bi bi-upc-scan"></i> Productos y servicios</h2>
          <label class="form-label" for="pos-buscar">Buscar por nombre, código o código de barras</label><input id="pos-buscar" class="form-control" autocomplete="off" data-pos-buscar placeholder="Escanea o escribe y presiona Enter"><div class="row g-2 mt-2" data-pos-resultados></div></section>
          <section class="factura-seccion"><h2><i class="bi bi-cart3"></i> Carrito</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Producto</th><th style="width:95px">Cantidad</th><th class="text-end">Precio</th><th class="text-end">Total</th><th></th></tr></thead><tbody data-pos-carrito></tbody></table></div></section></div>
          <aside class="col-xl-4"><section class="factura-seccion factura-resumen"><h2><i class="bi bi-calculator"></i> Cobro</h2>
          <dl class="d-flex justify-content-between"><dt>Subtotal</dt><dd data-pos-subtotal>$0,00</dd></dl><dl class="d-flex justify-content-between"><dt>IVA</dt><dd data-pos-iva>$0,00</dd></dl><dl class="d-flex justify-content-between border-top pt-3 fs-4"><dt>Total</dt><dd data-pos-total>$0,00</dd></dl>
          <div data-pos-pagos></div><button type="button" class="btn btn-sm btn-outline-primary w-100 mb-3" data-pos-agregar-pago><i class="bi bi-plus"></i> Agregar forma de pago</button>
          <dl class="d-flex justify-content-between"><dt>Pendiente</dt><dd data-pos-pendiente>$0,00</dd></dl>
          <div class="alert alert-danger" role="alert" data-pos-error hidden></div><div class="form-check mb-2" {}><input class="form-check-input" type="checkbox" id="pos-emitir-sri" data-pos-emitir-sri {}><label class="form-check-label" for="pos-emitir-sri">Enviar comprobante al SRI al confirmar la venta</label></div><button type="button" class="btn btn-primary w-100 py-2" data-pos-cobrar><i class="bi bi-check-circle me-1"></i>Registrar venta y cobro</button>
          <div class="mt-3" data-pos-comprobante hidden></div></section></aside></div>
          <template data-pos-plantilla-pago><div class="border rounded p-2 mb-2" data-pos-pago><div class="d-flex justify-content-between align-items-center"><label class="form-label mb-1">Forma de pago</label><button type="button" class="btn btn-sm btn-outline-danger" data-pos-retirar-pago aria-label="Quitar forma de pago"><i class="bi bi-trash"></i></button></div><select class="form-select mb-2" data-pos-forma>"#,if puede_emitir{""}else{"hidden"},if puede_emitir{""}else{"disabled"}).unwrap();
        for (codigo,nombre) in compra::PAGOS.iter().filter(|(codigo,_)|matches!(*codigo,"01"|"16"|"17"|"18"|"19"|"20")){write!(html,r#"<option value="{codigo}">{}</option>"#,e(nombre)).unwrap();}
        html.push_str(r#"</select><label class="form-label mb-1" data-pos-cuenta-label>Destino del cobro<select class="form-select" data-pos-cuenta><option value="">Selecciona banco o adquirente</option>"#);
        for (id,nombre) in bancos{write!(html,r#"<option value="{id}">Banco acreditado · {}</option>"#,e(&nombre)).unwrap();}
        for (id,nombre) in adquirentes{write!(html,r#"<option value="{id}" data-adquirente>Por liquidar · {}</option>"#,e(nombre)).unwrap();}
        html.push_str(r#"</select></label><label class="form-label mb-1 mt-2" data-pos-referencia-label>Referencia de autorización o transferencia<input class="form-control" autocomplete="off" maxlength="64" data-pos-referencia placeholder="Código de operación confirmado"></label><label class="form-label mb-1">Importe USD<input type="number" class="form-control" min="0.01" step="0.01" data-pos-importe value="0.00"></label><label class="form-label mb-1" data-pos-entregado-label>Recibido en efectivo<input type="number" class="form-control" min="0" step="0.01" data-pos-entregado></label><p class="small mb-0 text-body-secondary" data-pos-cambio></p></div></template>"#);
        if sesiones.is_empty() && !contexto.is_empty(){html.push_str(r#"<div class="alert alert-warning">Para registrar ventas abre primero una caja de la sucursal.</div>"#);}
        html.push_str(r#"<dialog class="pos-dialogo-conciliar" data-pos-dialogo-conciliar aria-labelledby="pos-conciliar-titulo"><form data-pos-formulario-conciliar>
          <header class="d-flex justify-content-between align-items-center p-3 border-bottom"><h2 id="pos-conciliar-titulo" class="h5 mb-0">Conciliar venta pendiente</h2><button class="btn-close" type="button" data-pos-cerrar-conciliar aria-label="Cerrar"></button></header>
          <div class="p-3"><div class="alert alert-info small" data-pos-detalle-conciliar role="status"></div><div class="alert alert-danger small" data-pos-error-conciliar hidden role="alert"></div>
          <label class="form-label d-block mb-3">Caja receptora<select class="form-select mt-1" name="id_cierre_destino" required></select></label>
          <fieldset class="mb-3"><legend class="form-label fs-6">¿El efectivo se incluyó en el arqueo original?</legend><div class="form-check"><input id="pos-arqueo-si" class="form-check-input" type="radio" name="incluido_arqueo" value="si" required><label class="form-check-label" for="pos-arqueo-si">Sí, se contó como sobrante de caja.</label></div><div class="form-check"><input id="pos-arqueo-no" class="form-check-input" type="radio" name="incluido_arqueo" value="no" required><label class="form-check-label" for="pos-arqueo-no">No, se mantuvo separado del arqueo.</label></div></fieldset>
          <label class="form-label d-block mb-3">Motivo y referencia del arqueo o entrega<textarea name="motivo" class="form-control mt-1" minlength="10" maxlength="250" rows="3" required></textarea></label>
          <div class="form-check mb-2"><input type="checkbox" name="efectivo_verificado" class="form-check-input" id="pos-efectivo-verificado" required><label class="form-check-label" for="pos-efectivo-verificado">Verifiqué la venta original, la entrega física del efectivo a la caja receptora y que este efectivo aún no se contabilizó.</label></div></div>
          <footer class="d-flex justify-content-end gap-2 flex-wrap border-top p-3"><button class="btn btn-outline-secondary" type="button" data-pos-cancelar-conciliar>Cancelar</button><button class="btn btn-primary" type="submit" data-pos-confirmar-conciliar>Confirmar conciliación</button></footer>
          </form></dialog>"#);
        write!(html,r#"<input type="hidden" data-pos-clave value="{clave}"></div></main>"#).unwrap();
    html
}

fn marca_pos(db: &Conexion) -> &'static str {
    db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.pos.clave'))",
        "d.datos_factura->'pos'->>'clave'",
    )
}

fn cajero_pos(db: &Conexion) -> &'static str {
    db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.pos.usuario'))",
        "d.datos_factura->'pos'->>'usuario'",
    )
}

pub(super) fn detalle_conciliaciones(db:&mut Conexion,a:&Ambito,cierre:u64,ver_ventas:bool)->Result<String,Error> {
    let (_,diferencia):(u64,Option<i64>)=db.exec_first("SELECT r.id,r.diferencia FROM cb_cierres r JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta WHERE r.id_empresa=? AND c.id_sucursal=? AND r.id=?",(a.empresa,a.sucursal,cierre))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let origen=db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.pos.conciliacion.cierre_original'))","d.datos_factura->'pos'->'conciliacion'->>'cierre_original'");
    let filas:Vec<(u64,String,u64,bool,String,Option<String>)>=db.exec(format!("SELECT d.id,d.numero,d.total,d.anulado_at IS NOT NULL,d.datos_factura,u.name FROM com_documentos d LEFT JOIN users u ON u.id=d.id_usuario_creacion WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo='documentos' AND {origen}=? ORDER BY d.id"),(a.empresa,a.sucursal,cierre.to_string()))?;
    if filas.is_empty(){return Ok(String::new());}
    let mut html=String::from(r#"<section class="border rounded p-3 mt-3"><h2 class="h6">Ventas POS conciliadas después de la captura</h2><div class="table-responsive"><table class="table table-sm align-middle"><thead><tr><th>Venta</th><th>Fecha de cobro</th><th>Turno receptor</th><th>Supervisor y motivo</th><th>Incluido en arqueo</th><th class="text-end">USD</th></tr></thead><tbody>"#);
    let mut total=0u64;
    let mut explicado=0u64;
    for (id,numero,monto,anulada,fiscal,supervisor) in filas {
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        let c=&fiscal["pos"]["conciliacion"];
        let incluido=c["incluido_arqueo"]==true;
        total=total.checked_add(monto).ok_or(Error::Base)?;
        if incluido{explicado=explicado.checked_add(monto).ok_or(Error::Base)?;}
        html.push_str("<tr><td>");
        if ver_ventas{write!(html,r#"<a href="/ventas/documentos/{id}">{}</a>"#,e(&numero)).unwrap();}else{html.push_str(&e(&numero));}
        if anulada{html.push_str(r#" <span class="badge text-bg-secondary">Anulada</span>"#);}
        write!(html,"</td><td>{}</td><td>#{}</td><td>{}<div class=\"small text-body-secondary\">{}</div></td><td>{}</td><td class=\"text-end\">{}</td></tr>",e(c["fecha_cobro"].as_str().unwrap_or_default()),c["cierre_destino"].as_u64().unwrap_or_default(),e(supervisor.as_deref().unwrap_or("—")),e(c["motivo"].as_str().unwrap_or_default()),if incluido{"Sí"}else{"No"},decimal(monto,2)).unwrap();
    }
    write!(html,"</tbody></table></div><p class=\"mb-1\">Efectivo conciliado: <strong>USD {}</strong></p><p class=\"mb-1\">Sobrante del arqueo explicado: <strong>USD {}</strong></p>",decimal(total,2),decimal(explicado,2)).unwrap();
    if let Some(sobrante)=diferencia.and_then(|d|u64::try_from(d).ok()) {write!(html,"<p class=\"mb-1\">Sobrante pendiente de explicar: <strong>USD {}</strong></p>",decimal(sobrante.saturating_sub(explicado),2)).unwrap();}
    html.push_str("<p class=\"small text-body-secondary mb-0\">Se conserva el arqueo histórico y se identifican por separado los cobros registrados en los turnos receptores.</p></section>");
    Ok(html)
}

type VentaPos = (
    String,
    String,
    String,
    u64,
    u64,
    u64,
    bool,
    String,
    Option<String>,
);

fn venta_pos(db: &mut Conexion, a: &Ambito, s: &Sesion, id: u64) -> Result<VentaPos, Error> {
    let fecha = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
    let marca = marca_pos(db);
    let cajero = cajero_pos(db);
    db.exec_first(format!("SELECT d.numero,{fecha},d.tercero,d.subtotal,d.impuesto,d.total,d.anulado_at IS NOT NULL,d.datos_factura,
        (SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id ORDER BY CASE WHEN c.estado='ANULADO' THEN 0 WHEN c.estado IN ('AUTORIZADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO') THEN 1 WHEN c.estado='VIGENCIA_ERROR' THEN 3 ELSE 2 END,c.id DESC LIMIT 1)
        FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='ventas' AND d.tipo='documentos'
        AND {marca} IS NOT NULL AND (d.id_usuario_creacion=? OR {cajero}=? OR ?)"),(a.empresa,a.sucursal,id,s.cuenta.usuario.id,s.cuenta.usuario.id.to_string(),s.cuenta.usuario.administrador))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn historial(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let filtros=super::http::filtros(&q).ok_or(Error::Campo("q","Revisa la búsqueda."))?;
        let pagina=filtros.pagina;
        let salto=(pagina-1)*20;
        let patron=crate::modulos::selectores::patron(filtros.q);
        let fecha=db.sql("CAST(d.fecha AS CHAR)","CAST(d.fecha AS TEXT)");
        let marca=marca_pos(db);
        let cajero=cajero_pos(db);
        let filas:Vec<(u64,String,String,String,u64,bool,Option<String>,String)>=db.exec(format!("SELECT d.id,d.numero,{fecha},d.tercero,d.total,d.anulado_at IS NOT NULL,
            (SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id ORDER BY CASE WHEN c.estado='ANULADO' THEN 0 WHEN c.estado IN ('AUTORIZADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO') THEN 1 WHEN c.estado='VIGENCIA_ERROR' THEN 3 ELSE 2 END,c.id DESC LIMIT 1),d.datos_factura
            FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo='documentos' AND {marca} IS NOT NULL
            AND (d.id_usuario_creacion=? OR {cajero}=? OR ?) AND d.fecha BETWEEN ? AND ? AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!')
            ORDER BY d.fecha DESC,d.id DESC LIMIT 21 OFFSET ?"),(a.empresa,a.sucursal,s.cuenta.usuario.id,s.cuenta.usuario.id.to_string(),s.cuenta.usuario.administrador,format!("{}-01-01",a.periodo),format!("{}-12-31",a.periodo),&patron,&patron,salto))?;
        let ids=filas.iter().map(|f|f.0).collect::<Vec<_>>();
        let cartera=cobro::cartera(db,&a,&ids)?;
        let termino=q.get("q").map(String::as_str).unwrap_or_default();
        let mut html=format!(r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center justify-content-between gap-2"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-clock-history"></i></span><div><h1 class="fs-3 fw-semibold mb-0">Historial del punto de venta</h1><p class="text-body-secondary mb-0">Ventas · Período {}</p></div></div><a class="btn btn-primary" href="{RUTA}" title="Nueva venta" aria-label="Nueva venta"><i class="bi bi-plus-lg me-md-1"></i><span class="d-none d-md-inline">Nueva venta</span></a></div></div><div class="app-content"><div class="container-fluid"><section class="card clientes-directorio"><form method="get" class="d-flex gap-2 p-3 border-bottom" action="{RUTA}/historial"><input class="form-control" type="search" name="q" value="{}" placeholder="Número o cliente" aria-label="Buscar venta"><button class="btn btn-outline-primary">Buscar</button></form><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Número</th><th>Fecha</th><th>Cliente</th><th class="text-end">Total USD</th><th class="text-end">Saldo a favor</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,a.periodo,e(termino));
        for (id,numero,fecha,tercero,total,anulada,estado,datos) in filas.iter().take(20){
            let fiscal:Value=serde_json::from_str(datos).map_err(|_|Error::Base)?;
            let cuenta_cartera=cartera.get(id).copied().unwrap_or_default();
            let saldo=cuenta_cartera.saldo(*total);
            let (etiqueta,clase)=if *anulada{("Anulada","text-bg-secondary")}else{super::sri::etiqueta(estado.as_deref().unwrap_or("PENDIENTE"))};
            let conciliada=if fiscal["pos"]["conciliacion"].is_object(){r#" <span class="badge text-bg-info">Conciliada</span>"#}else{""};
            write!(html,r#"<tr><td><a href="/ventas/documentos/{id}">{}</a>{conciliada}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td><span class="badge {clase}">{}</span></td><td class="text-end"><div class="d-inline-flex gap-1"><a href="{RUTA}/{id}/ticket" target="_blank" class="btn btn-sm btn-outline-primary" title="Imprimir ticket" aria-label="Imprimir ticket"><i class="bi bi-printer"></i></a><a href="/tributario/comprobantes-electronicos/facturas/{id}" class="btn btn-sm btn-outline-primary" title="Comprobante electrónico" aria-label="Comprobante electrónico"><i class="bi bi-file-earmark-check"></i></a>"#,e(numero),e(fecha),e(tercero),decimal(*total,2),decimal(if *anulada{0}else{(-saldo).max(0) as u64},2),e(etiqueta)).unwrap();
            if !anulada && estado.as_deref()==Some("AUTORIZADO") && fiscal["cliente"]["tipo_sri"]!="07" && s.cuenta.permiso("ventas.notas-credito.index","escribir") && s.cuenta.permiso(super::electronicos::PERMISO,"leer") {
                write!(html,r#"<a href="/ventas/documentos/{id}/nota-credito" class="btn btn-sm btn-outline-secondary" title="Nota de crédito o devolución" aria-label="Nota de crédito o devolución"><i class="bi bi-arrow-return-left"></i></a>"#).unwrap();
            }
            if !anulada && saldo<0 && cuenta_cartera.acreditado>0 && fiscal["cliente"]["tipo_sri"]!="07" {write!(html,r#"<a href="{RUTA}/{id}/reembolsos" class="btn btn-sm btn-outline-success" title="Registrar reembolso" aria-label="Registrar reembolso"><i class="bi bi-cash-coin"></i></a>"#).unwrap();}
            html.push_str("</div></td></tr>");
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="7" class="text-center py-5"><i class="bi bi-receipt fs-3 text-primary d-block"></i><p class="fw-semibold mt-2 mb-0">No hay ventas del punto de venta</p></td></tr>"#);}
        html.push_str("</tbody></table></div><div class=\"card-footer d-flex gap-2 align-items-center\">");
        let q=super::codificar_consulta(termino);
        if pagina>1{write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}/historial?q={q}&amp;page={}">Anterior</a>"#,pagina-1).unwrap();}
        write!(html,"<span class=\"small text-body-secondary\">Página {pagina} · {} registros</span>",filas.len().min(20)).unwrap();
        if filas.len()>20{write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}/historial?q={q}&amp;page={}">Siguiente</a>"#,pagina+1).unwrap();}
        html.push_str("</div></section></div></div>");
        s.pagina(db,"Historial del punto de venta","ventas.pos.index",&html)
    }).await
}

async fn ticket(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>, Query(q):Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (numero,fecha,tercero,subtotal,iva,total,anulada,fiscal,estado)=venta_pos(db,&a,&s,id)?;
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        let texto=|clave:&str|fiscal["emisor"][clave].as_str().unwrap_or_default();
        let (etiqueta,_)=if anulada {("ANULADA","text-bg-secondary")}else{super::sri::etiqueta(estado.as_deref().unwrap_or("PENDIENTE"))};
        let ancho=if q.get("ancho").map(String::as_str)==Some("58") {58} else {80};
        let mut html=format!(r#"<!doctype html><html lang="es" class="ticket-{ancho}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Ticket {}</title><link rel="stylesheet" href="/pos-ticket.css"><script src="/pos-nativo.js?v=20261220-contingencia" defer></script></head><body><main><header><h1>{}</h1><p>RUC {}</p><p>{}</p><h2>Comprobante de cobro</h2><p>{} · {}</p><p>Cliente: {}</p><strong>{}</strong></header><table><thead><tr><th>Detalle</th><th>Importe</th></tr></thead><tbody>"#,e(&numero),e(texto("razon_social")),e(texto("ruc")),e(texto("direccion")),e(&numero),e(&fecha),e(&tercero),e(etiqueta));
        let filas:Vec<(String,u64,u64,u64)>=db.exec("SELECT descripcion,cantidad,precio,total FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(a.empresa,id))?;
        for (nombre,cantidad,precio,total) in filas {write!(html,"<tr><td>{}<small>{} × {}</small></td><td>{}</td></tr>",e(&nombre),decimal(cantidad,3),decimal(precio,4),decimal(total,2)).unwrap();}
        write!(html,"</tbody></table><dl><div><dt>Subtotal</dt><dd>{}</dd></div><div><dt>IVA</dt><dd>{}</dd></div><div class=\"total\"><dt>Total USD</dt><dd>{}</dd></div></dl><h2>Pagos registrados</h2>",decimal(subtotal,2),decimal(iva,2),decimal(total,2)).unwrap();
        if let Some(pagos)=fiscal["pos"]["cobros"].as_array(){ for pago in pagos {let codigo=pago["forma_pago"].as_str().unwrap_or("");let nombre=compra::PAGOS.iter().find(|(c,_)|*c==codigo).map(|(_,n)|*n).unwrap_or("Pago");let importe=pago["importe"].as_str().unwrap_or("");let cambio=pago["cambio"].as_str().unwrap_or("0.00");let id_pago=pago["id"].as_u64().unwrap_or_default();let revertido=db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones WHERE id_empresa=? AND id_reversa_de=?)",(a.empresa,id_pago))?.unwrap_or_default();write!(html,"<dl><div><dt>{}{}</dt><dd>{}</dd></div>",e(nombre),if revertido{" (revertido)"}else{""},e(importe)).unwrap();if codigo=="01"{write!(html,"<div><dt>Cambio</dt><dd>{}</dd></div>",e(cambio)).unwrap();}else if let Some(referencia)=pago["referencia"].as_str(){write!(html,"<div><dt>Referencia</dt><dd>{}</dd></div>",e(referencia)).unwrap();}html.push_str("</dl>");}}
        let reembolsos:Vec<(String,u64,bool,String)>=db.exec("SELECT COALESCE(o.referencia,o.concepto),o.importe,EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id),o.tipo FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id_factura_venta=? AND o.tipo IN ('egreso','reembolso_pos','contracargo_pos') ORDER BY o.fecha,o.id",(a.empresa,a.sucursal,id))?;
        if !reembolsos.is_empty(){html.push_str("<h2>Reembolsos y contracargos</h2><dl>");for (referencia,monto,revertido,tipo) in reembolsos{write!(html,"<div><dt>{} · {}{}</dt><dd>-{}</dd></div>",if tipo=="contracargo_pos"{"Contracargo"}else{"Reembolso"},e(&referencia),if revertido{" (revertido)"}else{""},decimal(monto,2)).unwrap();}html.push_str("</dl>");}
        if let Some(clave)=fiscal["clave_acceso"].as_str(){write!(html,"<p class=\"clave\">Clave de acceso: {}</p>",e(clave)).unwrap();}
        if let Some(conciliacion)=fiscal["pos"]["conciliacion"].as_object(){
            write!(html,"<p class=\"informacion\">Venta conciliada. Fecha de registro del cobro: {}. Referencia original: {}</p>",e(conciliacion.get("fecha_cobro").and_then(Value::as_str).unwrap_or_default()),e(fiscal["pos"]["clave"].as_str().unwrap_or_default())).unwrap();
        }
        html.push_str(r#"<p class="informacion">Constancia informativa de cobro. El comprobante tributario y su RIDE se consultan en Aitrol.</p><div class="acciones"><button type="button" data-pos-imprimir>Imprimir ticket</button>"#);
        if estado.as_deref()==Some("AUTORIZADO") && !anulada && s.cuenta.permiso(super::electronicos::PERMISO,"leer"){write!(html,r#"<a href="/tributario/comprobantes-electronicos/facturas/{id}">Consultar factura electrónica</a>"#).unwrap();}
        write!(html,r#"<div>Formato <a href="{RUTA}/{id}/ticket?ancho=58">58 mm</a> · <a href="{RUTA}/{id}/ticket?ancho=80">80 mm</a></div></div></main></body></html>"#).unwrap();
        Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],Html(html)).into_response())
    }).await
}

async fn formulario_reembolso(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (numero,_,cliente,_,_,total,anulada,fiscal,_)=venta_pos(db,&a,&s,id)?;
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        if anulada || fiscal["cliente"]["tipo_sri"]=="07" {return Err(Error::Conflicto("La factura no admite reembolso por nota de crédito."));}
        let cartera=cobro::cartera(db,&a,&[id])?.remove(&id).unwrap_or_default();
        let favor=if cartera.acreditado>0 {(-cartera.saldo(total)).max(0) as u64}else{0};
        let cuentas=super::tesoreria::operaciones::cuentas_reembolso_pos(db,&a,id)?;
        let clave=identificador().ok_or(Error::Base)?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}/historial"><i class="bi bi-arrow-left"></i> Historial POS</a><h1>Reembolsar venta</h1><p>{} · {}</p></div></header><div class="row g-3"><div class="col-lg-8"><section class="factura-seccion"><h2><i class="bi bi-cash-coin"></i> Entrega al cliente</h2><form data-pos-reembolso method="post" action="{RUTA}/{id}/reembolsos"><input type="hidden" name="clave_operacion" value="{clave}"><div class="alert alert-danger" role="alert" data-pos-reembolso-error hidden></div><div class="row g-3"><label class="col-md-7">Caja o banco de cobro o liquidación<select name="id_cuenta" class="form-select mt-2" required><option value="">Selecciona cuenta</option>"#,e(&numero),e(&cliente));
        for (cuenta,nombre,disponible) in cuentas{let max=disponible.min(favor);write!(html,r#"<option value="{cuenta}" data-maximo="{}">{} · Disponible USD {}</option>"#,decimal(max,2),e(&nombre),decimal(max,2)).unwrap();}
        write!(html,r#"</select></label><label class="col-md-5">Importe USD<input type="number" required name="importe" class="form-control mt-2" min="0.01" step="0.01" max="{}"></label><label class="col-12">Referencia de la entrega<input class="form-control mt-2" name="referencia" maxlength="120" required placeholder="Ej. constancia de transferencia o devolución de efectivo"></label></div><p class="text-body-secondary mt-3">Confirma el reembolso después de entregar el importe al cliente. Aitrol registra el egreso y cancela el saldo a favor. Para un reembolso compensado por el adquirente, utiliza <a href="/ventas/punto-de-venta/adquirentes">Adquirentes POS</a>.</p><button type="submit" class="btn btn-primary" {}><i class="bi bi-check-circle me-1"></i>Registrar reembolso</button></form></section></div><aside class="col-lg-4"><section class="factura-seccion factura-resumen"><h2>Resumen de la venta</h2><dl class="d-flex justify-content-between"><dt>Venta</dt><dd>USD {}</dd></dl><dl class="d-flex justify-content-between"><dt>Notas de crédito aplicadas</dt><dd>USD {}</dd></dl><dl class="d-flex justify-content-between border-top pt-3"><dt>Saldo a favor</dt><dd class="fw-bold">USD {}</dd></dl><a href="/ventas/documentos/{id}/trazabilidad">Ver trazabilidad de la factura</a></section></aside></div></div></main>"#,decimal(favor,2),if favor==0{"disabled"}else{""},decimal(total,2),decimal(cartera.acreditado,2),decimal(favor,2)).unwrap();
        s.pagina(db,"Reembolso POS","ventas.pos.index",&html)
    }).await
}

async fn guardar_reembolso(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    solicitud: Request,
) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"leer"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let (hoy,_)=fecha(db)?;
        let operacion=super::tesoreria::operaciones::reembolsar_pos(db,&a,s.cuenta.usuario.id,s.cuenta.usuario.administrador,id,&hoy,&datos)?;
        let destino=format!("/caja-bancos/movimientos/{operacion}");
        Ok(if s.json{Json(json!({"message":"Reembolso contabilizado.","data":{"id":operacion,"url":destino}})).into_response()}else{Redirect::to(&destino).into_response()})
    }).await
}

type Producto = (
    u64,
    String,
    String,
    Option<String>,
    String,
    String,
    Option<u64>,
    bool,
);
fn producto(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Producto, Error> {
    let texto = db.sql("CHAR", "TEXT");
    db.exec_first(format!("SELECT id,codigo,nombre,codigo_barras,CAST(COALESCE(precio_venta,0) AS {texto}),tipo_producto,iva_codigo,COALESCE(tipo_producto='servicio' AND iva_turistico,FALSE) FROM inv_productos WHERE id_empresa=? AND id=? AND activo FOR UPDATE"),(a.empresa,id))?.ok_or(Error::Campo("producto","El producto ya no está activo."))
}
async fn productos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (patron,salto,inicial)=crate::modulos::selectores::consulta(&q).ok_or(Error::Campo("q","Escribe un código o nombre válido."))?;
        let texto=db.sql("CHAR","TEXT");
        let (hoy,_)=fecha(db)?;
        let tasas=venta::tarifas_venta(db,a.empresa,&hoy).map_err(super::recepcion::compatibilidad)?;
        let termino=q.get("q").map(|v|v.trim().to_lowercase()).unwrap_or_default();
        let id_bodega=q.get("bodega").and_then(|v|v.parse::<u64>().ok()).unwrap_or_default();
        if id_bodega!=0 && !db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo)",(a.empresa,a.sucursal,id_bodega))?.unwrap_or(false) { return Err(Error::Campo("bodega","Selecciona una bodega activa de la sucursal.")); }
        let disponible=crate::modulos::inventarios::wms::disponibilidad_sql(db);
        let filas:Vec<(u64,String,String,Option<String>,String,String,Option<u64>,bool,u64)>=db.exec(format!("SELECT p.id,p.codigo,p.nombre,p.codigo_barras,CAST(COALESCE(p.precio_venta,0) AS {texto}),p.tipo_producto,p.iva_codigo,COALESCE(p.tipo_producto='servicio' AND p.iva_turistico,FALSE),{disponible} FROM inv_productos p LEFT JOIN inv_existencias e ON e.id_empresa=p.id_empresa AND e.id_producto=p.id AND e.id_bodega=? WHERE p.id_empresa=? AND p.activo AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(COALESCE(p.codigo_barras,'')) LIKE ? ESCAPE '!') ORDER BY CASE WHEN LOWER(p.codigo)=? OR LOWER(COALESCE(p.codigo_barras,''))=? THEN 0 ELSE 1 END,p.nombre,p.id LIMIT 21 OFFSET ?"),(id_bodega,a.empresa,&patron,&patron,&patron,&termino,&termino,salto))?;
        let resultados=filas.iter().take(20).map(|(id,codigo,nombre,barras,precio,tipo,iva,turistico,stock)|json!({"id":id,"codigo":codigo,"nombre":nombre,"codigo_barras":barras,"precio":compra::numero(Some(&json!(precio)),2),"inventariable":tipo=="producto","iva":iva.and_then(|iva|tasas.producto(iva,*turistico)).map(|(_,t)|t*100),"stock":(id_bodega!=0&&tipo=="producto").then_some(*stock),"bodega":id_bodega})).collect::<Vec<_>>();
        Ok(Json(json!({"results":resultados,"pagination":{"more":filas.len()>20},"inicial":inicial})).into_response())
    }).await
}

async fn resumen_caja(State(estado):State<Estado>,headers:HeaderMap,Path(cierre):Path<u64>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let apertura:Option<(u64,u64,u64)>=db.exec_first("SELECT c.id,r.saldo_apertura,c.saldo FROM cb_cierres r JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta
            WHERE r.id_empresa=? AND c.id_sucursal=? AND r.id=? AND r.cerrado_at IS NULL AND c.activo AND c.tipo='caja' AND c.moneda='USD' AND (r.id_usuario_creacion=? OR ?)",
            (a.empresa,a.sucursal,cierre,s.cuenta.usuario.id,s.cuenta.usuario.administrador))?;
        let Some((cuenta,saldo_apertura,saldo))=apertura else {return Err(Error::Estado(StatusCode::NOT_FOUND));};
        let (ingresos,egresos):(u64,u64)=db.exec_first("SELECT COALESCE(SUM(CASE WHEN variacion>0 THEN variacion ELSE 0 END),0),COALESCE(SUM(CASE WHEN variacion<0 THEN -variacion ELSE 0 END),0)
            FROM cb_asientos WHERE id_empresa=? AND id_cuenta=? AND id_cierre=?",(a.empresa,cuenta,cierre))?.unwrap_or_default();
        let marca=db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.pos.id_cierre'))","d.datos_factura->'pos'->>'id_cierre'");
        let (ventas,total):(u64,u64)=db.exec_first(format!("SELECT COUNT(*),COALESCE(SUM(d.total),0) FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo='documentos' AND d.anulado_at IS NULL AND {marca}=?"),(a.empresa,a.sucursal,cierre.to_string()))?.unwrap_or_default();
        Ok(Json(json!({"data":{"ventas":ventas,"ventas_total":decimal(total,2),"apertura":decimal(saldo_apertura,2),"ingresos":decimal(ingresos,2),"egresos":decimal(egresos,2),"saldo":decimal(saldo,2)}})).into_response())
    }).await
}

async fn estado_operacion(State(estado):State<Estado>,headers:HeaderMap,Path(clave):Path<String>,Query(q):Query<HashMap<String,String>>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let actor=s.cuenta.usuario.id;
        if !uuid_valido(&clave) || q.get("contexto")!=Some(&contexto_pos(&a,actor)) {
            return Err(Error::Conflicto("Selecciona la empresa, sucursal y caja de la operación original."));
        }
        let marca=marca_pos(db);
        let fila:Option<(u64,u64,String,String,u64)>=db.exec_first(format!("SELECT d.id,d.id_sucursal,d.datos_factura,d.numero,d.total
            FROM com_documentos d WHERE d.id_empresa=? AND d.modulo='ventas' AND d.tipo='documentos' AND {marca}=?"),(a.empresa,clave.to_ascii_lowercase()))?;
        let Some((id,sucursal,fiscal,numero,total))=fila else {return Err(Error::Estado(StatusCode::NOT_FOUND));};
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        if sucursal!=a.sucursal || fiscal["pos"]["usuario"].as_u64()!=Some(actor) {return Err(Error::Conflicto("La referencia pertenece a otra operación."));}
        Ok(Json(json!({"data":{"id":id,"numero":numero,"total":decimal(total,2),"requiere_revision_fiscal":fiscal["pos"]["conciliacion"]["requiere_revision_fiscal"]==true}})).into_response())
    }).await
}

async fn cobrar(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let config = estado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(VENTA, "escribir"),
        true,
        move |db, s| {
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            let respuesta = db.escritura(|db| registrar(db, &a, &s, &hoy, &datos, &config, None))?;
            Ok(
                Json(json!({"message":"Venta y cobro registrados.","data":respuesta}))
                    .into_response(),
            )
        },
    )
    .await
}

struct Conciliacion<'a> {
    cierre_destino: u64,
    motivo: &'a str,
    incluido_arqueo: bool,
}

async fn conciliar_terminal(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let config = estado.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),true,move|db,s|{
        let a=ambito(db,&s)?;
        if !s.cuenta.usuario.administrador { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let (hoy,anio)=fecha(db)?;
        if a.periodo!=anio { return Err(Error::Conflicto("Selecciona el ejercicio actual para recibir el efectivo conciliado.")); }
        let original=datos.get("venta").filter(|v|v.is_object()).ok_or(Error::Campo("venta","Selecciona la venta pendiente original."))?;
        let cierre_destino=administracion::entero(&datos["id_cierre_destino"]).filter(|v|*v>0).ok_or(Error::Campo("id_cierre_destino","Selecciona una caja abierta receptora."))?;
        let motivo=datos["motivo"].as_str().map(str::trim).filter(|v|(10..=250).contains(&v.chars().count())).ok_or(Error::Campo("motivo","Explica la conciliación en 10 a 250 caracteres."))?;
        let incluido_arqueo=datos["incluido_arqueo"].as_bool().ok_or(Error::Campo("incluido_arqueo","Indica si el efectivo formó parte del arqueo original."))?;
        if datos["efectivo_verificado"]!=true {return Err(Error::Campo("efectivo_verificado","Confirma la entrega del efectivo pendiente y que todavía no fue contabilizado."));}
        let conciliacion=Conciliacion{cierre_destino,motivo,incluido_arqueo};
        let respuesta=db.escritura(|db|registrar(db,&a,&s,&hoy,original,&config,Some(&conciliacion)))?;
        Ok(Json(json!({"message":"Venta pendiente conciliada.","data":respuesta})).into_response())
    }).await
}

fn cajero_original(a: &Ambito, datos: &Value) -> Result<u64, Error> {
    let contexto=datos["contexto"].as_str().unwrap_or_default();
    let mut partes=contexto.split(':');
    let empresa=partes.next().and_then(|v|v.parse::<u64>().ok());
    let sucursal=partes.next().and_then(|v|v.parse::<u64>().ok());
    let usuario=partes.next().and_then(|v|v.parse::<u64>().ok()).filter(|v|*v>0);
    if empresa!=Some(a.empresa) || sucursal!=Some(a.sucursal) || partes.next().is_some() || usuario.is_none() {
        return Err(Error::Estado(StatusCode::NOT_FOUND));
    }
    Ok(usuario.unwrap())
}

fn turno_original(db:&mut Conexion,a:&Ambito,cierre:u64,usuario:u64,bloquear:bool)->Result<(String,String,Option<String>,Option<i64>),Error> {
    let apertura=db.sql("DATE_FORMAT(r.created_at - INTERVAL 5 HOUR,'%Y-%m-%d')","to_char(r.created_at - INTERVAL '5 hours','YYYY-MM-DD')");
    let clausura=db.sql("DATE_FORMAT(r.cerrado_at - INTERVAL 5 HOUR,'%Y-%m-%d')","to_char(r.cerrado_at - INTERVAL '5 hours','YYYY-MM-DD')");
    let bloqueo=if bloquear {" FOR UPDATE"} else {""};
    db.exec_first(format!("SELECT c.nombre,{apertura},{clausura},r.diferencia FROM cb_cierres r JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta
        WHERE r.id_empresa=? AND c.id_sucursal=? AND r.id=? AND c.tipo='caja' AND c.moneda='USD'
        AND EXISTS(SELECT 1 FROM users u WHERE u.id=? AND (u.id_empresa=r.id_empresa OR (u.id_empresa IS NULL AND u.is_admin)) AND (u.id=r.id_usuario_creacion OR u.is_admin)){bloqueo}"),(a.empresa,a.sucursal,cierre,usuario))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn revisar_conciliacion(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos=match administracion::datos(solicitud).await {Ok(v)=>v,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTA,"escribir"),true,move|db,s|{
        let a=ambito(db,&s)?;
        if !s.cuenta.usuario.administrador {return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let cajero=cajero_original(&a,&datos)?;
        let clave=datos["clave_operacion"].as_str().filter(|v|uuid_valido(v)).ok_or(Error::Campo("clave_operacion","Selecciona una venta pendiente válida."))?.to_ascii_lowercase();
        let marca=marca_pos(db);
        let anterior:Option<(u64,u64,String,u64,String)>=db.exec_first(format!("SELECT d.id,d.id_sucursal,d.numero,d.total,d.datos_factura FROM com_documentos d WHERE d.id_empresa=? AND d.modulo='ventas' AND d.tipo='documentos' AND {marca}=?"),(a.empresa,&clave))?;
        if let Some((id,sucursal,numero,total,fiscal))=anterior {
            let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
            if sucursal!=a.sucursal || fiscal["pos"]["usuario"].as_u64()!=Some(cajero) || fiscal["pos"]["huella"]!=format!("{:x}",Sha256::digest(datos.to_string())) {
                return Err(Error::Conflicto("La referencia del punto de venta corresponde a otra operación."));
            }
            return Ok(Json(json!({"data":{"registrada":{"id":id,"numero":numero,"total":decimal(total,2),"requiere_revision_fiscal":fiscal["pos"]["conciliacion"]["requiere_revision_fiscal"]==true}}})).into_response());
        }
        let cierre=administracion::entero(&datos["id_cierre"]).filter(|v|*v>0).ok_or(Error::Campo("id_cierre","Revisa el turno original."))?;
        let (nombre,apertura,clausura,diferencia)=turno_original(db,&a,cierre,cajero,false)?;
        let (hoy,anio)=fecha(db)?;
        let fecha_venta=datos["fecha_operacion"].as_str().filter(|v|aitrol::fiscal::fecha_iso_valida(v)&&*v<=hoy.as_str()).ok_or(Error::Campo("fecha_operacion","Revisa la fecha de captura."))?;
        if fecha_venta<apertura.as_str() || clausura.as_deref().is_some_and(|f|fecha_venta>f) {return Err(Error::Campo("fecha_operacion","La fecha de captura no pertenece al turno original."));}
        let periodo_abierto=a.periodo==anio && db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=?) AND EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=?)",(a.empresa,&hoy,&hoy,a.empresa,fecha_venta,fecha_venta))?.unwrap_or(false);
        let cajas=cajas_pos(db,&a,&s)?.iter().map(|(id,cuenta,nombre,saldo)|json!({"id":id,"cuenta":cuenta,"nombre":nombre,"saldo":saldo})).collect::<Vec<_>>();
        Ok(Json(json!({"data":{"caja_original":nombre,"cierre_original":cierre,"cerrada":clausura.is_some(),"diferencia":diferencia,"fecha_cobro":hoy,"periodo_abierto":periodo_abierto,"cajas":cajas,"requiere_revision_fiscal":fecha_venta!=hoy}})).into_response())
    }).await
}

fn validar_conciliacion(db:&mut Conexion,a:&Ambito,datos:&Value,usuario:u64,hoy:&str,fecha_venta:&str,cierre:u64,conciliacion:&Conciliacion<'_>)->Result<Value,Error>{
    let (_,apertura,clausura,diferencia)=turno_original(db,a,cierre,usuario,true)?;
    if fecha_venta<apertura.as_str() || clausura.as_deref().is_some_and(|fin|fecha_venta>fin) {
        return Err(Error::Campo("fecha_operacion","La fecha de captura no pertenece al turno original."));
    }
    if clausura.is_none() && fecha_venta==hoy && conciliacion.cierre_destino!=cierre {
        return Err(Error::Conflicto("El turno original continúa abierto. Concilia en esa caja y registra cualquier traslado de efectivo por separado."));
    }
    let pagos=datos["pagos"].as_array().filter(|v|(1..=8).contains(&v.len())).ok_or(Error::Campo("pagos","Revisa los cobros originales."))?;
    let efectivo=pagos.iter().try_fold(0u64,|total,pago| {
        if pago["forma_pago"]!="01" {return Err(Error::Campo("pagos","Este flujo concilia únicamente efectivo recibido sin conexión."));}
        let importe=compra::numero(pago.get("importe"),2).filter(|v|(1..=10_000_000_000).contains(v)).ok_or(Error::Campo("pagos","Revisa el efectivo recibido."))?;
        total.checked_add(importe).ok_or(Error::Base)
    })?;
    if conciliacion.incluido_arqueo {
        let disponible=diferencia.and_then(|v|u64::try_from(v).ok()).ok_or(Error::Conflicto("El arqueo original no registró un sobrante de efectivo."))?;
        let cierre_sql=db.sql("JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.pos.conciliacion.cierre_original'))","datos_factura->'pos'->'conciliacion'->>'cierre_original'");
        let incluido_sql=db.sql("JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.pos.conciliacion.incluido_arqueo'))","datos_factura->'pos'->'conciliacion'->>'incluido_arqueo'");
        let aplicado:u64=db.exec_first(format!("SELECT COALESCE(SUM(total),0) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='ventas' AND tipo='documentos' AND {cierre_sql}=? AND {incluido_sql}='true'"),(a.empresa,a.sucursal,cierre.to_string()))?.unwrap_or(0);
        if efectivo>disponible.saturating_sub(aplicado) {return Err(Error::Conflicto("El efectivo supera el sobrante pendiente de explicar del arqueo original."));}
    }
    Ok(json!({"cierre_original":cierre,"cierre_destino":conciliacion.cierre_destino,"fecha_venta":fecha_venta,"fecha_cobro":hoy,"motivo":conciliacion.motivo,"incluido_arqueo":conciliacion.incluido_arqueo,"diferencia_original":diferencia,"monto_efectivo":efectivo,"requiere_revision_fiscal":fecha_venta!=hoy}))
}

fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    s: &Sesion,
    hoy: &str,
    datos: &Value,
    config: &Estado,
    conciliacion: Option<&Conciliacion<'_>>,
) -> Result<Value, Error> {
    let error = super::recepcion::compatibilidad;
    compra::bloquear_contexto(db, a).map_err(error)?;
    let clave = datos["clave_operacion"]
        .as_str()
        .filter(|v| uuid_valido(v))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el punto de venta.",
        ))?
        .to_ascii_lowercase();
    let huella = format!("{:x}", Sha256::digest(datos.to_string()));
    let actor = s.cuenta.usuario.id;
    let cajero = if conciliacion.is_some(){cajero_original(a,datos)?}else{actor};
    if datos.get("contexto").is_some() && datos["contexto"].as_str()!=Some(contexto_pos(a,cajero).as_str()) {
        return Err(Error::Conflicto("La venta pertenece a otra empresa, sucursal o cajero. Selecciona su contexto original."));
    }
    let campo = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.pos.clave'))",
        "datos_factura->'pos'->>'clave'",
    );
    let anterior:Option<(u64,u64,String,String)>=db.exec_first(format!("SELECT id,id_sucursal,numero,datos_factura FROM com_documentos WHERE id_empresa=? AND modulo='ventas' AND tipo='documentos' AND {campo}=? FOR UPDATE"),(a.empresa,&clave))?;
    if let Some((id, sucursal, numero, fiscal)) = anterior {
        let fiscal: Value = serde_json::from_str(&fiscal).map_err(|_| Error::Base)?;
        if sucursal != a.sucursal
            || fiscal["pos"]["huella"] != huella
            || fiscal["pos"]["usuario"].as_u64() != Some(cajero)
        {
            return Err(Error::Conflicto(
                "La referencia del punto de venta corresponde a otra operación.",
            ));
        }
        return Ok(
            json!({"id":id,"numero":numero,"total":fiscal["total_pago_centavos"].as_u64().map(|n|decimal(n,2)),"cobros":fiscal["pos"]["cobros"],"requiere_revision_fiscal":fiscal["pos"]["conciliacion"]["requiere_revision_fiscal"]==true}),
        );
    }
    if conciliacion.is_none() && datos.get("fecha_operacion").is_some() && datos["fecha_operacion"].as_str()!=Some(hoy) {
        return Err(Error::Conflicto("La fecha de captura ya no coincide con la fecha operativa. Revisa la venta pendiente antes de contabilizarla."));
    }
    let cierre_original = administracion::entero(&datos["id_cierre"])
        .filter(|v| *v > 0)
        .ok_or(Error::Campo("id_cierre", "Selecciona una caja abierta."))?;
    let fecha_venta=if conciliacion.is_some(){datos["fecha_operacion"].as_str().filter(|v|aitrol::fiscal::fecha_iso_valida(v)&&*v<=hoy).ok_or(Error::Campo("fecha_operacion","Conserva una fecha de captura válida hasta hoy."))?}else{hoy};
    let mut evidencia=if let Some(c)=conciliacion {let mut evidencia=validar_conciliacion(db,a,datos,cajero,hoy,fecha_venta,cierre_original,c)?;evidencia["supervisor"]=json!(actor);Some(evidencia)}else{None};
    let cierre=conciliacion.map_or(cierre_original,|c|c.cierre_destino);
    let caja:u64=db.exec_first("SELECT c.id FROM cb_cierres r JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta WHERE r.id_empresa=? AND c.id_sucursal=? AND r.id=? AND r.cerrado_at IS NULL AND c.activo AND c.tipo='caja' AND c.moneda='USD' AND (r.id_usuario_creacion=? OR ?) FOR UPDATE",(a.empresa,a.sucursal,cierre,actor,s.cuenta.usuario.administrador))?.ok_or(Error::Campo("id_cierre","La caja está cerrada o no pertenece a tu sesión."))?;
    let consumidor_final = datos["consumidor_final"] == true;
    let cliente = administracion::entero(&datos["id_cliente"]).filter(|v| *v > 0);
    if consumidor_final == cliente.is_some() {
        return Err(Error::Campo(
            "id_cliente",
            "Selecciona un cliente identificado o consumidor final.",
        ));
    }
    let bodega = administracion::entero(&datos["id_bodega"]).filter(|v| *v > 0);
    let items = datos["lineas"]
        .as_array()
        .filter(|v| (1..=100).contains(&v.len()))
        .ok_or(Error::Campo(
            "lineas",
            "Agrega al menos un producto o servicio.",
        ))?;
    let mut ids = BTreeSet::new();
    let mut lineas = Vec::new();
    let tasas=venta::tarifas_venta(db,a.empresa,fecha_venta).map_err(error)?;
    for item in items {
        let id = administracion::entero(&item["id_producto"])
            .filter(|v| ids.insert(*v) && *v > 0)
            .ok_or(Error::Campo("lineas", "Revisa los productos del carrito."))?;
        let cantidad = compra::numero(item.get("cantidad"), 3)
            .filter(|n| (1..=1_000_000_000).contains(n))
            .ok_or(Error::Campo("lineas", "Revisa la cantidad."))?;
        let (_, _, _, _, precio_catalogo, tipo, iva, turistico) = producto(db, a, id)?;
        let precio=compra::numero(item.get("precio"),2).filter(|v|*v>0).ok_or(Error::Campo("lineas","Revisa el precio pactado en la venta."))?;
        if conciliacion.is_none() {
            let precio_catalogo=compra::numero(Some(&json!(precio_catalogo)),2).filter(|v|*v>0).ok_or(Error::Campo("lineas","Configura el precio de venta del producto."))?;
            if precio!=precio_catalogo {return Err(Error::Conflicto("El precio del catálogo cambió. Actualiza el carrito."));}
        }
        if (conciliacion.is_some() || item.get("iva").is_some()) && item["iva"].as_u64()!=iva.and_then(|codigo|tasas.producto(codigo,turistico)).map(|(_,tasa)|tasa*100) {
            return Err(Error::Conflicto("El IVA del catálogo cambió. Revisa el carrito antes de registrar la venta."));
        }
        let mut linea =
            json!({"id_producto":id,"cantidad":decimal(cantidad,3),"precio":decimal(precio,2)});
        if tipo == "producto" {
            linea["id_bodega"] =
                json!(bodega.ok_or(Error::Campo("id_bodega", "Selecciona la bodega de salida."))?);
        }
        lineas.push(linea);
    }
    let pagos = datos["pagos"]
        .as_array()
        .filter(|p| (1..=8).contains(&p.len()))
        .ok_or(Error::Campo(
            "pagos",
            "Registra al menos una forma de pago.",
        ))?;
    let mut pagos_fiscales = BTreeMap::<String, u64>::new();
    let mut cobros = Vec::new();
    let mut referencias = BTreeSet::new();
    for pago in pagos {
        let forma = pago["forma_pago"]
            .as_str()
            .filter(|v| matches!(*v, "01" | "16" | "17" | "18" | "19" | "20"))
            .ok_or(Error::Campo(
                "pagos",
                "Selecciona una forma de cobro válida.",
            ))?;
        let importe = compra::numero(pago.get("importe"), 2)
            .filter(|v| (1..=10_000_000_000).contains(v))
            .ok_or(Error::Campo("pagos", "Ingresa un importe positivo."))?;
        let (cuenta,adquirente) = if forma == "01" {
            (caja,false)
        } else {
            let cuenta = administracion::entero(&pago["id_cuenta"])
                .filter(|v| *v > 0)
                .ok_or(Error::Campo(
                    "pagos",
                    "Selecciona la cuenta bancaria de destino.",
                ))?;
            let tipo:String=db.exec_first("SELECT tipo FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo IN ('banco','adquirente') AND moneda='USD' AND activo",(a.empresa,a.sucursal,cuenta))?.ok_or(Error::Campo("pagos","Selecciona un banco o adquirente activo de la sucursal."))?;
            if tipo=="adquirente" {
                if forma=="20" {return Err(Error::Campo("pagos","Las transferencias bancarias requieren un banco acreditado."));}
                pos_adquirentes::validar_captura(db,a,cuenta,hoy)?;
            }
            (cuenta,tipo=="adquirente")
        };
        if forma == "01" {
            let recibido = compra::numero(pago.get("recibido"), 2)
                .filter(|v| *v >= importe)
                .ok_or(Error::Campo(
                    "pagos",
                    "El efectivo recibido debe cubrir el importe cobrado.",
                ))?;
            cobros.push((forma.to_owned(), cuenta, importe, recibido - importe, None,false));
        } else {
            let referencia=pago["referencia"].as_str().map(str::trim).filter(|v|!v.is_empty());
            if referencia.is_none() && (matches!(forma,"16"|"17"|"18"|"19") || datos.get("contexto").is_some()) {
                return Err(Error::Campo("pagos","Ingresa la referencia de la operación confirmada por la terminal o el banco."));
            }
            let referencia=referencia.map(|v|v.to_uppercase());
            if let Some(referencia)=referencia.as_deref() {
                if referencia.len()>64 || !referencia.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'|b'/'|b' ')) || !referencias.insert((cuenta,referencia.to_owned())) {
                    return Err(Error::Campo("pagos","Revisa las referencias de pago. Deben ser únicas y contener hasta 64 letras, números o separadores."));
                }
                let registrada=db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones o JOIN cb_asientos a ON a.id_empresa=o.id_empresa AND a.id_operacion=o.id WHERE o.id_empresa=? AND a.id_cuenta=? AND o.tipo='ingreso' AND o.referencia=?)",(a.empresa,cuenta,format!("POS REF {referencia}")))?.unwrap_or(false);
                if registrada { return Err(Error::Conflicto("La referencia de pago ya fue registrada en esta cuenta. Verifica la venta anterior.")); }
            }
            cobros.push((forma.to_owned(), cuenta, importe, 0, referencia,adquirente));
        }
        *pagos_fiscales.entry(forma.into()).or_default() += importe;
    }
    let pagos_fiscales = pagos_fiscales
        .into_iter()
        .map(|(forma, importe)| json!({"forma_pago":forma,"importe":decimal(importe,2)}))
        .collect::<Vec<_>>();
    let factura = json!({"fecha":fecha_venta,"id_tercero":cliente,"forma_pago":pagos_fiscales[0]["forma_pago"],"plazo_dias":0,"lineas":lineas,"pagos_fiscales":pagos_fiscales});
    let ambito_venta=Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:fecha_venta[..4].parse().map_err(|_|Error::Base)?};
    let venta = venta::guardar_pos_en_transaccion(
        db,
        &ambito_venta,
        actor,
        hoy,
        config.fiscal,
        &factura,
        &config.raiz_proyecto,
        consumidor_final,
    )
    .map_err(error)?;
    let mut operaciones = Vec::new();
    for (forma, cuenta, importe, cambio, referencia_pago,adquirente) in cobros {
        let referencia = identificador().ok_or(Error::Base)?;
        let operacion=cobro::guardar_pos_en_transaccion(db,a,venta.id,actor,hoy,&json!({"id_cuenta":cuenta,"importe":decimal(importe,2),"fecha":hoy,"referencia":referencia_pago.as_ref().map(|v|format!("POS REF {v}")).unwrap_or_else(||format!("POS {} {forma}",venta.numero)),"clave_operacion":referencia}),adquirente).map_err(error)?.ok_or(Error::Base)?;
        if forma=="01" && db.exec_first::<u64,_>("SELECT id_cierre FROM cb_asientos WHERE id_empresa=? AND id_operacion=? AND id_cuenta=?",(a.empresa,operacion,cuenta))?!=Some(cierre) {
            return Err(Error::Conflicto("Cambió el turno de caja mientras se registraba el cobro. Reintenta la operación."));
        }
        let mut pago=json!({"id":operacion,"forma_pago":forma,"id_cuenta":cuenta,"importe":decimal(importe,2),"cambio":decimal(cambio,2),"referencia":referencia_pago});
        if adquirente {pago["adquirente"]=json!(true);pago["liquidaciones"]=json!([]);}
        operaciones.push(pago);
    }
    let mut fiscal: Value = serde_json::from_str(
        &db.exec_first::<String, _>(
            "SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",
            (a.empresa, venta.id),
        )?
        .ok_or(Error::Base)?,
    )
    .map_err(|_| Error::Base)?;
    fiscal["pos"] = json!({"clave":clave,"huella":huella,"usuario":cajero,"id_cierre":cierre,"cobros":operaciones});
    if let Some(evidencia)=evidencia.take() {fiscal["pos"]["conciliacion"]=evidencia;}
    db.exec_drop(
        "UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?",
        (fiscal.to_string(), a.empresa, venta.id),
    )?;
    Ok(
        json!({"id":venta.id,"numero":venta.numero,"total":decimal(venta.total,2),"cobros":operaciones,"requiere_revision_fiscal":fecha_venta!=hoy}),
    )
}
