//! Capturas con tarjeta y liquidaciones de adquirentes en el libro de tesorería.
mod disputas;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{compra, dominio::Ambito, recepcion::compatibilidad, xml_compra::decimal};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::{identificador, uuid_valido},
            persistencia::{self, marca},
        },
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const RUTA: &str = "/ventas/punto-de-venta/adquirentes";
const CUENTAS: &str = "caja-bancos.cuentas.index";
const COBROS: &str = "caja-bancos.movimientos.index";
const CONCILIACION: &str = "caja-bancos.conciliacion.index";
const INTEGRACION: &str = "contabilidad.integraciones.index";
const LIQUIDACION: &str = "liquidacion_pos";
const REEMBOLSO: &str = "reembolso_pos";
const CONTRACARGO: &str = "contracargo_pos";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(disputas::rutas())
        .route(RUTA, get(indice).post(crear))
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/liquidaciones",
            get(pendientes_web).post(liquidar),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/liquidaciones/{operacion}/revertir",
            axum::routing::post(revertir_liquidacion),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/cobros/{operacion}/revertir",
            axum::routing::post(revertir_cobro),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/cobros/{operacion}/ajustes",
            get(formulario_ajuste).post(registrar_ajuste),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/ajustes/{operacion}/revertir",
            axum::routing::post(revertir_ajuste),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/estado",
            axum::routing::post(cambiar_estado),
        )
}

fn ambito(db: &mut Conexion, sesion: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
        periodo: sesion.periodo(db)?,
    })
}

fn id_datos(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    administracion::entero(&datos[campo])
        .filter(|v| *v > 0 && *v <= i64::MAX as u64)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

fn texto<'a>(datos: &'a Value, campo: &'static str, maximo: usize) -> Result<&'a str, Error> {
    datos[campo]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.contains('\0') && v.chars().count() <= maximo)
        .ok_or(Error::Campo(
            campo,
            "Completa este campo con un valor válido.",
        ))
}

fn dinero(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    compra::numero(datos.get(campo), 2)
        .filter(|v| *v <= 100_000_000_000)
        .ok_or(Error::Campo(campo, "Ingresa un importe válido en USD."))
}

fn cuenta_auxiliar(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    clase: &str,
    efectivo: bool,
) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase=? AND activo AND auxiliar AND efectivo=? FOR UPDATE",(a.empresa,id,clase,efectivo))?.is_none() {
        return Err(Error::Campo("contabilidad", "Selecciona una cuenta auxiliar activa de la clase y naturaleza requeridas."));
    }
    Ok(())
}

struct Adquirente {
    nombre: String,
    banco: u64,
    saldo: u64,
    activo: bool,
}

fn adquirente(db: &mut Conexion, a: &Ambito, id: u64, bloquear: bool) -> Result<Adquirente, Error> {
    let sufijo = if bloquear { " FOR UPDATE" } else { "" };
    let (nombre,banco,saldo,activo):(String,u64,u64,bool)=db.exec_first(format!("SELECT nombre,id_cuenta_bancaria,saldo,activo FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo='adquirente' AND moneda='USD'{sufijo}"),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Adquirente {
        nombre,
        banco,
        saldo,
        activo,
    })
}

fn configuracion(
    db: &mut Conexion,
    a: &Ambito,
    hoy: &str,
) -> Result<persistencia::Integracion, Error> {
    let vigente=db.exec_first::<bool,_>("SELECT activa AND fecha_inicio IS NOT NULL AND fecha_inicio<=? FROM co_integraciones WHERE id_empresa=? FOR UPDATE",(hoy,a.empresa))?.unwrap_or(false);
    if !vigente {
        return Err(Error::Conflicto(
            "Activa la integración contable para la fecha de la operación.",
        ));
    }
    Ok(persistencia::integracion(db, a.empresa)?)
}

fn mapeo(config: &persistencia::Integracion, id: u64) -> Result<u64, Error> {
    compra::id_regla(
        config
            .tesoreria
            .get(&id.to_string())
            .unwrap_or(&Value::Null),
    )
    .ok_or(Error::Campo(
        "contabilidad",
        "La cuenta operativa requiere una cuenta contable vinculada.",
    ))
}

pub(super) fn opciones_pos(db: &mut Conexion, a: &Ambito) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT c.id,c.nombre FROM cb_cuentas c JOIN cb_cuentas b ON b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id=c.id_cuenta_bancaria WHERE c.id_empresa=? AND c.id_sucursal=? AND c.tipo='adquirente' AND c.activo AND c.moneda='USD' AND b.tipo='banco' AND b.activo AND b.moneda='USD' ORDER BY c.nombre,c.id",(a.empresa,a.sucursal))?)
}

pub(super) fn validar_captura(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    hoy: &str,
) -> Result<(), Error> {
    let cuenta = adquirente(db, a, id, true)?;
    if !cuenta.activo || db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo='banco' AND activo AND moneda='USD' FOR UPDATE",(a.empresa,a.sucursal,cuenta.banco))?.is_none(){return Err(Error::Campo("pagos","El adquirente y su banco receptor deben estar activos."));}
    let config = configuracion(db, a, hoy)?;
    let pendiente = mapeo(&config, id)?;
    cuenta_auxiliar(db, a, pendiente, "activo", false)?;
    let efectivo = mapeo(&config, cuenta.banco)?;
    cuenta_auxiliar(db, a, efectivo, "activo", true)?;
    if compra::id_regla(config.reglas.get("clientes").unwrap_or(&Value::Null)) == Some(pendiente) {
        return Err(Error::Campo(
            "contabilidad",
            "La cuenta por cobrar al adquirente debe ser independiente de clientes.",
        ));
    }
    Ok(())
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CUENTAS,"escribir"),true,move|db,s|{
        if !s.cuenta.permiso(INTEGRACION,"actualizar") {return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let a=ambito(db,&s)?;
        let codigo=texto(&datos,"codigo",40)?.to_ascii_uppercase();
        let nombre=texto(&datos,"nombre",160)?;
        let banco=id_datos(&datos,"id_banco")?;
        let contable=id_datos(&datos,"id_cuenta_contable")?;
        let (hoy,_)=fecha(db)?;
        let id=db.escritura::<_,Error>(|db|{
            compra::bloquear_contexto(db,&a).map_err(compatibilidad)?;
            if db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND codigo=?",(a.empresa,&codigo))?.is_some(){return Err(Error::Conflicto("El código de cuenta ya existe en esta empresa."));}
            if db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo='banco' AND activo AND moneda='USD' FOR UPDATE",(a.empresa,a.sucursal,banco))?.is_none(){return Err(Error::Campo("id_banco","Selecciona un banco activo de esta sucursal."));}
            let mut config=configuracion(db,&a,&hoy)?;
            cuenta_auxiliar(db,&a,contable,"activo",false)?;
            cuenta_auxiliar(db,&a,mapeo(&config,banco)?,"activo",true)?;
            if config.tesoreria.values().chain(config.reglas.values()).any(|v|compra::id_regla(v)==Some(contable)){
                return Err(Error::Campo("id_cuenta_contable","Elige una cuenta exclusiva para las cobranzas de este adquirente."));
            }
            let saldo:(u64,u64)=db.exec_first("SELECT COALESCE(SUM(debe),0),COALESCE(SUM(haber),0) FROM co_lineas WHERE id_empresa=? AND id_cuenta=?",(a.empresa,contable))?.unwrap_or_default();
            if saldo.0!=saldo.1 {return Err(Error::Campo("id_cuenta_contable","La cuenta por cobrar al adquirente debe comenzar en cero."));}
            let ahora=marca(db);
            let id=insertar_id(db,&format!("INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,id_cuenta_bancaria,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,'adquirente','USD',?,?,{ahora},{ahora})"),(a.empresa,a.sucursal,&codigo,nombre,banco,s.cuenta.usuario.id))?;
            config.tesoreria.insert(id.to_string(),json!(contable));
            persistencia::guardar_integracion(db,a.empresa,s.cuenta.usuario.id,config)?;
            Ok(id)
        })?;
        Ok(if s.json {(StatusCode::CREATED,Json(json!({"data":{"id":id}}))).into_response()}else{Redirect::to(RUTA).into_response()})
    }).await
}

async fn cambiar_estado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CUENTAS,"actualizar"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let activo=match &datos["activo"]{Value::Bool(v)=>*v,Value::String(v) if v=="1"=>true,Value::String(v) if v=="0"=>false,_=>return Err(Error::Campo("activo","Indica el estado del adquirente."))};
        let (hoy,_)=fecha(db)?;
        db.escritura::<_,Error>(|db|{
            compra::bloquear_contexto(db,&a).map_err(compatibilidad)?;
            let cuenta=adquirente(db,&a,id,true)?;
            if !activo&&cuenta.saldo!=0 {return Err(Error::Conflicto("Liquida los cobros pendientes antes de desactivar al adquirente."));}
            db.exec_drop(&format!("UPDATE cb_cuentas SET activo=?,id_usuario_modificacion=?,updated_at={} WHERE id_empresa=? AND id_sucursal=? AND id=?",marca(db)),(activo,s.cuenta.usuario.id,a.empresa,a.sucursal,id))?;
            if activo {validar_captura(db,&a,id,&hoy)?;}
            Ok(())
        })?;
        Ok(if s.json {Json(json!({"data":{"id":id,"activo":activo}})).into_response()}else{Redirect::to(RUTA).into_response()})
    }).await
}

fn opciones(html: &mut String, filas: &[(u64, String)]) {
    for (id, nombre) in filas {
        write!(html, "<option value=\"{id}\">{}</option>", e(nombre)).unwrap();
    }
}

fn cabecera(titulo: &str, subtitulo: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between align-items-center gap-2"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-credit-card"></i></span><div><h1 class="fs-3 fw-semibold mb-0">{}</h1><p class="text-body-secondary mb-0">{}</p></div></div><a class="btn btn-outline-primary" href="/ventas/punto-de-venta" title="Punto de venta"><i class="bi bi-arrow-left"></i> POS</a></div></div><div class="app-content"><div class="container-fluid">"#,
        e(titulo),
        e(subtitulo)
    )
}

async fn indice(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CUENTAS,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let filas:Vec<(u64,String,String,String,u64,bool)>=db.exec("SELECT c.id,c.codigo,c.nombre,b.nombre,c.saldo,c.activo FROM cb_cuentas c JOIN cb_cuentas b ON b.id_empresa=c.id_empresa AND b.id=c.id_cuenta_bancaria WHERE c.id_empresa=? AND c.id_sucursal=? AND c.tipo='adquirente' ORDER BY c.nombre,c.id",(a.empresa,a.sucursal))?;
        if s.json {return Ok(Json(json!({"data":filas.iter().map(|(id,codigo,nombre,banco,saldo,activo)|json!({"id":id,"codigo":codigo,"nombre":nombre,"banco":banco,"pendiente":decimal(*saldo,2),"activo":activo})).collect::<Vec<_>>()})).into_response());}
        let mut html=cabecera("Adquirentes POS","Cobros con tarjeta pendientes de depósito bancario");
        let crear=s.cuenta.permiso(CUENTAS,"escribir")&&s.cuenta.permiso(INTEGRACION,"actualizar");
        if crear {
            let bancos:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND tipo='banco' AND activo AND moneda='USD' ORDER BY nombre,id",(a.empresa,a.sucursal))?;
            let contables:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase='activo' AND activo AND auxiliar AND NOT efectivo ORDER BY codigo",(a.empresa,))?;
            write!(html,r#"<section class="card mb-3"><div class="card-header fw-semibold">Nuevo adquirente</div><form data-pos-adquirente-form method="post" action="{RUTA}" class="card-body row g-3"><label class="col-md-3">Código<input class="form-control" name="codigo" maxlength="40" required></label><label class="col-md-3">Nombre del adquirente<input class="form-control" name="nombre" maxlength="160" required></label><label class="col-md-6">Banco receptor<select class="form-select" name="id_banco" data-select2-min="0" required><option value="">Seleccionar banco</option>"#).unwrap();
            opciones(&mut html,&bancos);html.push_str(r#"</select></label><label class="col-md-6">Cuenta por cobrar al adquirente<select class="form-select" name="id_cuenta_contable" data-select2-min="0" required><option value="">Seleccionar cuenta de activo</option>"#);opciones(&mut html,&contables);
            html.push_str(r#"</select><small class="text-body-secondary">Cuenta auxiliar exclusiva, sin saldo inicial ni efectivo.</small></label><div class="col-auto align-self-end"><button class="btn btn-primary" type="submit"><i class="bi bi-plus-lg"></i> Registrar adquirente</button></div></form></section>"#);
        }
        html.push_str(r#"<section class="card"><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Código</th><th>Adquirente</th><th>Banco receptor</th><th>Estado</th><th class="text-end">Pendiente USD</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        for(id,codigo,nombre,banco,saldo,activo)in filas{
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td><span class="badge text-bg-{}">{}</span></td><td class="text-end fw-semibold">{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{id}/liquidaciones"><i class="bi bi-wallet2"></i> Liquidaciones</a>"#,e(&codigo),e(&nombre),e(&banco),if activo{"success"}else{"secondary"},if activo{"Activo"}else{"Inactivo"},decimal(saldo,2)).unwrap();
            if s.cuenta.permiso(CUENTAS,"actualizar") {write!(html,r#" <form data-pos-adquirente-form class="d-inline" method="post" action="{RUTA}/{id}/estado"><input type="hidden" name="activo" value="{}"><button type="submit" class="btn btn-sm btn-outline-secondary">{}</button></form>"#,if activo{"0"}else{"1"},if activo{"Desactivar"}else{"Activar"}).unwrap();}
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div></section></div></div>");
        s.pagina(db,"Adquirentes POS","ventas.pos.index",&html)
    }).await
}

// Las operaciones de cobro son el submayor. El documento POS guarda las referencias a cada liquidación.
struct Captura {
    id: u64,
    factura: u64,
    numero: String,
    fecha: String,
    referencia: String,
    importe: u64,
    pendiente: u64,
    disponible_banco: u64,
    devuelto: u64,
    comisiones: u64,
    fiscal: Value,
    posicion: usize,
}

fn referencia_ajuste(id: u64, referencia: &str) -> String {
    format!("ADQ-{id} | {referencia}")
}

fn ajustes_vigentes(db: &mut Conexion, a: &Ambito, id: u64) -> Result<BTreeSet<u64>, Error> {
    Ok(db.exec::<u64,_>("SELECT o.id FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_sucursal=? AND o.tipo IN ('reembolso_pos','contracargo_pos') AND o.referencia LIKE ? AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id)",(a.empresa,a.sucursal,referencia_ajuste(id,"%")))?.into_iter().collect())
}

fn liquidaciones_vigentes(db: &mut Conexion, a: &Ambito, id: u64) -> Result<BTreeSet<u64>, Error> {
    Ok(db.exec::<u64,_>("SELECT o.id FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id WHERE o.id_empresa=? AND o.id_sucursal=? AND o.tipo='liquidacion_pos' AND m.id_cuenta=? AND m.variacion<0 AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id)",(a.empresa,a.sucursal,id))?.into_iter().collect())
}

fn leer_captura(
    fila: (u64, u64, String, String, String, u64, String),
    vigentes: &BTreeSet<u64>,
    ajustes: &BTreeSet<u64>,
) -> Result<Captura, Error> {
    let (id, factura, numero, fecha, referencia, importe, fiscal) = fila;
    let fiscal: Value = serde_json::from_str(&fiscal).map_err(|_| Error::Base)?;
    let pagos = fiscal["pos"]["cobros"].as_array().ok_or(Error::Base)?;
    let posicion = pagos
        .iter()
        .position(|p| p["id"].as_u64() == Some(id) && p["adquirente"] == true)
        .ok_or(Error::Base)?;
    let aplicado = pagos[posicion]["liquidaciones"]
        .as_array()
        .ok_or(Error::Base)?
        .iter()
        .try_fold(0u64, |suma, l| {
            let liquidacion = l["id"].as_u64().ok_or(Error::Base)?;
            let monto = l["importe"].as_u64().ok_or(Error::Base)?;
            suma.checked_add(if vigentes.contains(&liquidacion) {
                monto
            } else {
                0
            })
            .ok_or(Error::Base)
        })?;
    let mut consumido_pendiente = 0u64;
    let mut devuelto_banco = 0u64;
    let mut devuelto = 0u64;
    let mut comisiones = 0u64;
    let mut comisiones_pendientes = 0u64;
    if let Some(eventos) = pagos[posicion]["ajustes"].as_array() {
        for evento in eventos {
            let operacion = evento["id"].as_u64().ok_or(Error::Base)?;
            if !ajustes.contains(&operacion) {
                continue;
            }
            let pendiente = evento["pendiente"].as_u64().ok_or(Error::Base)?;
            let banco = evento["banco"].as_u64().ok_or(Error::Base)?;
            let comision_pendiente = evento["comision_pendiente"].as_u64().ok_or(Error::Base)?;
            let comision_banco = evento["comision_banco"].as_u64().ok_or(Error::Base)?;
            consumido_pendiente = consumido_pendiente
                .checked_add(pendiente)
                .and_then(|v| v.checked_add(comision_pendiente))
                .ok_or(Error::Base)?;
            devuelto_banco = devuelto_banco.checked_add(banco).ok_or(Error::Base)?;
            devuelto = devuelto
                .checked_add(pendiente)
                .and_then(|v| v.checked_add(banco))
                .ok_or(Error::Base)?;
            comisiones_pendientes = comisiones_pendientes
                .checked_add(comision_pendiente)
                .ok_or(Error::Base)?;
            comisiones = comisiones
                .checked_add(comision_pendiente)
                .and_then(|v| v.checked_add(comision_banco))
                .ok_or(Error::Base)?;
        }
    }
    let pendiente = importe
        .checked_sub(aplicado)
        .and_then(|v| v.checked_sub(consumido_pendiente))
        .ok_or(Error::Base)?;
    let disponible_banco = aplicado
        .checked_add(comisiones_pendientes)
        .and_then(|v| v.checked_sub(devuelto_banco))
        .ok_or(Error::Base)?;
    if devuelto > importe {
        return Err(Error::Base);
    }
    Ok(Captura {
        id,
        factura,
        numero,
        fecha,
        referencia,
        importe,
        pendiente,
        disponible_banco,
        devuelto,
        comisiones,
        fiscal,
        posicion,
    })
}

fn capturas(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Captura>, Error> {
    let vigentes = liquidaciones_vigentes(db, a, id)?;
    let ajustes = ajustes_vigentes(db, a, id)?;
    let fecha = db.sql("CAST(o.fecha AS CHAR)", "CAST(o.fecha AS TEXT)");
    let filas:Vec<(u64,u64,String,String,String,u64,String)>=db.exec(format!("SELECT o.id,d.id,d.numero,{fecha},COALESCE(o.referencia,''),o.importe,d.datos_factura FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id JOIN com_documentos d ON d.id_empresa=o.id_empresa AND d.id=o.id_factura_venta AND d.id_sucursal=o.id_sucursal WHERE o.id_empresa=? AND o.id_sucursal=? AND m.id_cuenta=? AND o.tipo='ingreso' AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id) ORDER BY o.fecha,o.id"),(a.empresa,a.sucursal,id))?;
    filas
        .into_iter()
        .map(|fila| leer_captura(fila, &vigentes, &ajustes))
        .collect()
}

fn bloquear_factura(db: &mut Conexion, a: &Ambito, factura: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",(a.empresa,a.sucursal,factura))?.is_none(){return Err(NO_ENCONTRADO);}
    Ok(())
}

/// El metadato POS comparte el documento electrónico. Bloquea las facturas afectadas
/// antes de leerlo para conservar las modificaciones concurrentes del circuito fiscal.
fn bloquear_facturas_capturas(
    db: &mut Conexion,
    a: &Ambito,
    adquirente: u64,
    ids: impl IntoIterator<Item = u64>,
) -> Result<(), Error> {
    let mut facturas = BTreeSet::new();
    for id in ids {
        let factura:u64=db.exec_first("SELECT o.id_factura_venta FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id=? AND o.tipo='ingreso' AND m.id_cuenta=? AND o.id_factura_venta IS NOT NULL",(a.empresa,a.sucursal,id,adquirente))?.ok_or(NO_ENCONTRADO)?;
        facturas.insert(factura);
    }
    for factura in facturas {
        bloquear_factura(db, a, factura)?;
    }
    Ok(())
}

pub(super) fn liquidado_por_banco(
    db: &mut Conexion,
    a: &Ambito,
    factura: u64,
) -> Result<Vec<(u64, String, u64)>, Error> {
    let cuentas:Vec<(u64,u64,String)>=db.exec("SELECT DISTINCT c.id,b.id,b.nombre FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id JOIN cb_cuentas c ON c.id_empresa=m.id_empresa AND c.id=m.id_cuenta JOIN cb_cuentas b ON b.id_empresa=c.id_empresa AND b.id=c.id_cuenta_bancaria AND b.id_sucursal=c.id_sucursal WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id_factura_venta=? AND o.tipo='ingreso' AND c.tipo='adquirente' AND b.tipo='banco' AND b.activo AND b.moneda='USD'",(a.empresa,a.sucursal,factura))?;
    let mut resultado = Vec::new();
    for (id, banco, nombre) in cuentas {
        let monto = capturas(db, a, id)?
            .into_iter()
            .filter(|c| c.factura == factura)
            .try_fold(0u64, |suma, c| {
                suma.checked_add(c.disponible_banco).ok_or(Error::Base)
            })?;
        if monto > 0 {
            resultado.push((banco, nombre, monto));
        }
    }
    Ok(resultado)
}

fn fecha_movimiento(db: &mut Conexion, a: &Ambito, id: u64, fecha: &str) -> Result<(), Error> {
    let columna = db.sql("CAST(o.fecha AS CHAR)", "CAST(o.fecha AS TEXT)");
    let ultima:Option<String>=db.exec_first(format!("SELECT {columna} FROM cb_asientos m JOIN cb_operaciones o ON o.id_empresa=m.id_empresa AND o.id=m.id_operacion WHERE o.id_empresa=? AND o.id_sucursal=? AND m.id_cuenta=? ORDER BY m.id DESC LIMIT 1"),(a.empresa,a.sucursal,id))?;
    if ultima.as_deref().is_some_and(|ultima| fecha < ultima) {
        return Err(Error::Campo(
            "fecha",
            "La fecha debe ser igual o posterior al último movimiento de la cuenta.",
        ));
    }
    Ok(())
}

async fn pendientes_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let cuenta=adquirente(db,&a,id,false)?;
        let capturas=capturas(db,&a,id)?;
        let (hoy,_)=fecha(db)?;
        let nombre_banco:String=db.exec_first("SELECT nombre FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=?",(a.empresa,a.sucursal,cuenta.banco))?.ok_or(NO_ENCONTRADO)?;
        let fecha_sql=db.sql("CAST(o.fecha AS CHAR)","CAST(o.fecha AS TEXT)");
        let historial:Vec<(u64,String,String,u64,u64,bool)>=db.exec(format!("SELECT o.id,{fecha_sql},COALESCE(o.referencia,''),o.importe,COALESCE((SELECT SUM(z.variacion) FROM cb_asientos z WHERE z.id_empresa=o.id_empresa AND z.id_operacion=o.id AND z.variacion>0),0),EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id) FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id WHERE o.id_empresa=? AND o.id_sucursal=? AND o.tipo='liquidacion_pos' AND m.id_cuenta=? AND m.variacion<0 ORDER BY o.id DESC"),(a.empresa,a.sucursal,id))?;
        let ajustes:Vec<(u64,String,String,String,String,u64,u64,bool)>=db.exec(format!("SELECT o.id,{fecha_sql},o.tipo,o.referencia,d.numero,o.importe,COALESCE((SELECT SUM(-z.variacion) FROM cb_asientos z WHERE z.id_empresa=o.id_empresa AND z.id_operacion=o.id),0),EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id) FROM cb_operaciones o JOIN com_documentos d ON d.id_empresa=o.id_empresa AND d.id=o.id_factura_venta AND d.id_sucursal=o.id_sucursal WHERE o.id_empresa=? AND o.id_sucursal=? AND o.tipo IN ('reembolso_pos','contracargo_pos') AND o.referencia LIKE ? ORDER BY o.id DESC"),(a.empresa,a.sucursal,referencia_ajuste(id,"%")))?;
        if s.json {
            return Ok(Json(json!({"data":{"id":id,"nombre":cuenta.nombre,"banco":nombre_banco,"saldo":decimal(cuenta.saldo,2),"capturas":capturas.iter().map(|c|json!({"id":c.id,"factura":c.factura,"numero":c.numero,"fecha":c.fecha,"referencia":c.referencia,"importe":decimal(c.importe,2),"pendiente":decimal(c.pendiente,2),"disponible_banco":decimal(c.disponible_banco,2),"devuelto":decimal(c.devuelto,2),"comisiones":decimal(c.comisiones,2)})).collect::<Vec<_>>(),"liquidaciones":historial.iter().map(|(id,fecha,referencia,bruto,neto,revertida)|json!({"id":id,"fecha":fecha,"referencia":referencia,"bruto":decimal(*bruto,2),"neto":decimal(*neto,2),"revertida":revertida})).collect::<Vec<_>>(),"ajustes":ajustes.iter().map(|(id,fecha,tipo,referencia,factura,principal,total,revertido)|json!({"id":id,"fecha":fecha,"tipo":tipo,"referencia":referencia,"factura":factura,"principal":decimal(*principal,2),"comision":decimal(total.saturating_sub(*principal),2),"revertido":revertido})).collect::<Vec<_>>()}})).into_response());
        }
        let editable=s.cuenta.permiso(CONCILIACION,"actualizar")&&s.cuenta.permiso(COBROS,"escribir");
        let mut html=cabecera(&cuenta.nombre,"Liquidaciones de tarjetas y conciliación bancaria");
        write!(html,r#"<div class="mb-3 d-flex gap-2 align-items-center flex-wrap"><a class="btn btn-outline-secondary" href="{RUTA}">Adquirentes</a><a class="btn btn-outline-primary" href="{RUTA}/{id}/disputas"><i class="bi bi-folder2-open"></i> Disputas</a><div class="border rounded bg-body p-2">Pendiente por cobrar <strong>USD {}</strong></div><span class="text-body-secondary">Banco receptor: {}</span></div>"#,decimal(cuenta.saldo,2),e(&nombre_banco)).unwrap();
        let clave=identificador().ok_or(Error::Base)?;
        write!(html,r#"<section class="card mb-3"><form data-pos-adquirente-form data-pos-liquidacion method="post" action="{RUTA}/{id}/liquidaciones"><input type="hidden" name="clave_operacion" value="{clave}"><div class="card-header fw-semibold">Capturas por liquidar</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Fecha</th><th>Factura</th><th>Autorización</th><th class="text-end">Bruto USD</th><th class="text-end">Pendiente USD</th><th>Importe a liquidar USD</th></tr></thead><tbody>"#).unwrap();
        for c in capturas.iter().filter(|c|c.pendiente>0){
            write!(html,r#"<tr><td>{}</td><td><a href="/ventas/documentos/{}">{}</a></td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td><input type="number" min="0" max="{}" step="0.01" name="cobros[{}]" class="form-control form-control-sm" aria-label="Importe a liquidar de {}" placeholder="0,00" {}></td></tr>"#,e(&c.fecha),c.factura,e(&c.numero),e(&c.referencia),decimal(c.importe,2),decimal(c.pendiente,2),decimal(c.pendiente,2),c.id,e(&c.numero),if editable&&cuenta.activo{""}else{"disabled"}).unwrap();
        }
        if !capturas.iter().any(|c|c.pendiente>0){html.push_str(r#"<tr><td colspan="6" class="text-center text-body-secondary py-4">Sin cobros pendientes de liquidar.</td></tr>"#);}
        html.push_str("</tbody></table></div>");
        if editable&&cuenta.activo&&capturas.iter().any(|c|c.pendiente>0){
            let cuentas:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar AND clase='activo' AND NOT efectivo ORDER BY codigo",(a.empresa,))?;
            write!(html,r#"<div class="card-body border-top row g-3"><label class="col-md-3">Fecha del abono<input type="date" name="fecha" class="form-control" value="{}" max="{}" required></label><label class="col-md-5">Referencia de liquidación<input class="form-control" name="referencia" maxlength="120" required></label><label class="col-md-4">Neto acreditado en banco<input type="number" min="0" step="0.01" name="neto" class="form-control" required></label><label class="col-md-3">Comisión descontada<input type="number" min="0" step="0.01" name="comision" value="0.00" class="form-control" required></label><label class="col-md-3">Otras deducciones por conciliar<input type="number" min="0" step="0.01" name="deducciones" value="0.00" class="form-control" required></label><label class="col-md-6">Cuenta de deducciones por conciliar<select name="cuenta_deduccion" class="form-select" data-select2-min="0"><option value="">Solo si hay otras deducciones</option>"#,e(&hoy),e(&hoy)).unwrap();opciones(&mut html,&cuentas);
            html.push_str(r#"</select></label><label class="col-md-8">Referencia del sustento de otras deducciones<input class="form-control" name="sustento" maxlength="120"></label><div class="col-auto align-self-end"><button type="submit" class="btn btn-primary"><i class="bi bi-check-circle"></i> Registrar liquidación</button></div><div class="col-12 rounded bg-body-tertiary px-3 py-2"><div class="d-flex flex-wrap justify-content-between gap-2"><span>Bruto seleccionado <strong data-pos-bruto>USD 0,00</strong></span><span>Importe por ajustar <strong data-pos-diferencia>USD 0,00</strong></span></div></div><div class="small text-body-secondary">Los importes elegidos deben sumar el neto bancario más la comisión y las otras deducciones. Registra los comprobantes tributarios de las deducciones mediante su proceso fiscal.</div></div>"#);
        }
        html.push_str(r#"</form></section><section class="card mb-3"><div class="card-header fw-semibold">Historial de liquidaciones</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Fecha</th><th>Referencia</th><th class="text-end">Bruto USD</th><th class="text-end">Neto USD</th><th class="text-end">Descuentos USD</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
        for (operacion,fecha,referencia,bruto,neto,revertida) in historial{
            write!(html,"<tr><td>{}</td><td>{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td>{}</td><td>",e(&fecha),e(&referencia),decimal(bruto,2),decimal(neto,2),decimal(bruto.saturating_sub(neto),2),if revertida{"Revertida"}else{"Registrada"}).unwrap();
            if editable&&!revertida{write!(html,r#"<details><summary class="btn btn-sm btn-outline-secondary">Revertir</summary><form data-pos-adquirente-form class="mt-2" method="post" action="{RUTA}/{id}/liquidaciones/{operacion}/revertir"><input class="form-control form-control-sm mb-2" name="motivo" maxlength="250" placeholder="Motivo de reversión" required><button type="submit" class="btn btn-sm btn-outline-danger">Confirmar reversión</button></form></details>"#).unwrap();}
            html.push_str("</td></tr>");
        }
        html.push_str(r#"</tbody></table></div></section><section class="card mb-3"><div class="card-header fw-semibold">Reembolsos y contracargos de tarjetas</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Factura / captura</th><th class="text-end">Pendiente USD</th><th class="text-end">Principal ajustado USD</th><th class="text-end">Comisiones USD</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        for c in capturas.iter().filter(|c|c.importe>c.devuelto){
            write!(html,r#"<tr><td><a href="/ventas/documentos/{}">{}</a><small class="d-block text-body-secondary">{}</small></td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">"#,c.factura,e(&c.numero),e(&c.referencia),decimal(c.pendiente,2),decimal(c.devuelto,2),decimal(c.comisiones,2)).unwrap();
            if editable&&cuenta.activo{write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}/{id}/cobros/{}/ajustes" title="Registrar ajuste" aria-label="Registrar ajuste"><i class="bi bi-arrow-left-right"></i> Ajustar</a>"#,c.id).unwrap();}
            write!(html,r#" <a class="btn btn-sm btn-outline-secondary" href="{RUTA}/{id}/cobros/{}/disputas" title="Disputas de la captura" aria-label="Disputas de la captura"><i class="bi bi-folder2-open"></i> Disputas</a>"#,c.id).unwrap();
            html.push_str("</td></tr>");
        }
        if !capturas.iter().any(|c|c.importe>c.devuelto){html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary py-4">Sin capturas disponibles.</td></tr>"#);}
        html.push_str(r#"</tbody></table></div></section><section class="card mb-3"><div class="card-header fw-semibold">Historial de ajustes</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Fecha</th><th>Factura</th><th>Tipo / referencia</th><th class="text-end">Principal USD</th><th class="text-end">Comisión USD</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
        for (operacion,fecha,tipo,referencia,factura,principal,total,revertido) in ajustes{
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}<small class="d-block text-body-secondary">{}</small></td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td class="text-end"><a class="btn btn-sm btn-outline-secondary" title="Ver movimiento" aria-label="Ver movimiento" href="/caja-bancos/movimientos/{operacion}"><i class="bi bi-eye"></i></a>"#,e(&fecha),e(&factura),if tipo==REEMBOLSO{"Reembolso"}else{"Contracargo"},e(&referencia),decimal(principal,2),decimal(total.saturating_sub(principal),2),if revertido{"Revertido"}else{"Registrado"}).unwrap();
            if editable&&!revertido{write!(html,r#"<details class="mt-1"><summary class="btn btn-sm btn-outline-secondary">Revertir</summary><form data-pos-adquirente-form method="post" action="{RUTA}/{id}/ajustes/{operacion}/revertir" class="mt-2"><input class="form-control form-control-sm mb-2" name="motivo" maxlength="250" placeholder="Motivo y referencia externa de reversión" required><label class="small d-block mb-2"><input type="checkbox" name="confirmada" value="1" required> El adquirente confirmó la reversión</label><button type="submit" class="btn btn-sm btn-outline-danger">Confirmar</button></form></details>"#).unwrap();}
            html.push_str("</td></tr>");
        }
        html.push_str(r#"</tbody></table></div></section><section class="card"><div class="card-header fw-semibold">Cancelación de capturas</div><div class="card-body"><p class="small text-body-secondary">Confirma la anulación con el adquirente antes de revertir una captura aún sin liquidar.</p>"#);
        for c in capturas.iter().filter(|c|c.pendiente==c.importe&&c.importe>0){
            write!(html,r#"<div class="d-flex justify-content-between align-items-center gap-2 border-bottom py-2"><span>{} · {} · USD {}</span>"#,e(&c.numero),e(&c.referencia),decimal(c.importe,2)).unwrap();
            if editable {write!(html,r#"<details><summary class="btn btn-sm btn-outline-secondary">Revertir cobro</summary><form data-pos-adquirente-form class="mt-2" method="post" action="{RUTA}/{id}/cobros/{}/revertir"><input class="form-control form-control-sm mb-2" name="motivo" maxlength="250" placeholder="Motivo y referencia de cancelación" required><label class="small d-block mb-2"><input name="confirmada" value="1" type="checkbox" required> El adquirente confirmó la cancelación</label><button type="submit" class="btn btn-sm btn-outline-danger">Confirmar</button></form></details>"#,c.id).unwrap();}
            html.push_str("</div>");
        }
        html.push_str("</div></section></div></div>");
        s.pagina(db,"Liquidaciones de adquirentes","ventas.pos.index",&html)
    }).await
}

fn importes_cobros(datos: &Value) -> Result<BTreeMap<u64, u64>, Error> {
    let mapa = datos["cobros"].as_object().ok_or(Error::Campo(
        "cobros",
        "Selecciona los cobros que contiene la liquidación.",
    ))?;
    if mapa.len() > 5000 {
        return Err(Error::Campo(
            "cobros",
            "Selecciona hasta 5.000 cobros por liquidación.",
        ));
    }
    let mut importes = BTreeMap::new();
    for (id, valor) in mapa {
        if valor.is_null() || valor.as_str().is_some_and(|v| v.trim().is_empty()) {
            continue;
        }
        let id = id
            .parse::<u64>()
            .ok()
            .filter(|v| v.to_string() == *id && *v > 0 && *v <= i64::MAX as u64)
            .ok_or(Error::Campo("cobros", "Revisa los cobros seleccionados."))?;
        let monto = compra::numero(Some(valor), 2)
            .filter(|v| *v <= 10_000_000_000)
            .ok_or(Error::Campo("cobros", "Revisa los importes a liquidar."))?;
        if monto > 0 {
            importes.insert(id, monto);
        }
    }
    if importes.is_empty() {
        return Err(Error::Campo(
            "cobros",
            "Selecciona al menos un importe pendiente.",
        ));
    }
    Ok(importes)
}

fn guardar_liquidacion(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    hoy: &str,
    datos: &Value,
) -> Result<u64, Error> {
    let fecha = texto(datos, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha)
        || fecha > hoy
        || fecha[..4].parse::<u16>() != Ok(a.periodo)
    {
        return Err(Error::Campo(
            "fecha",
            "Selecciona una fecha del ejercicio activo hasta hoy.",
        ));
    }
    let referencia = texto(datos, "referencia", 120)?.to_ascii_uppercase();
    let clave = texto(datos, "clave_operacion", 36)?.to_ascii_lowercase();
    if !uuid_valido(&clave) {
        return Err(Error::Campo(
            "clave_operacion",
            "Abre de nuevo el formulario de liquidación.",
        ));
    }
    let importes = importes_cobros(datos)?;
    let bruto = importes.values().try_fold(0u64, |suma, monto| {
        suma.checked_add(*monto).ok_or(Error::Base)
    })?;
    let neto = dinero(datos, "neto")?;
    let comision = dinero(datos, "comision")?;
    let deducciones = dinero(datos, "deducciones")?;
    if neto
        .checked_add(comision)
        .and_then(|v| v.checked_add(deducciones))
        != Some(bruto)
    {
        return Err(Error::Campo(
            "neto",
            "El neto más la comisión y otras deducciones debe igualar los cobros seleccionados.",
        ));
    }
    let cuenta_deduccion = if deducciones > 0 {
        Some(id_datos(datos, "cuenta_deduccion")?)
    } else {
        None
    };
    let sustento = if deducciones > 0 {
        Some(texto(datos, "sustento", 120)?)
    } else {
        None
    };
    let huella=format!("{:x}",Sha256::digest(json!({"adquirente":id,"fecha":fecha,"referencia":referencia,"cobros":importes,"neto":neto,"comision":comision,"deducciones":deducciones,"cuenta_deduccion":cuenta_deduccion,"sustento":sustento}).to_string()));
    db.escritura::<_,Error>(|db|{
        compra::bloquear_contexto(db,a).map_err(compatibilidad)?;
        if let Some((operacion,sucursal,tipo,anterior))=db.exec_first::<(u64,Option<u64>,String,Option<String>),_>("SELECT id,id_sucursal,tipo,huella FROM cb_operaciones WHERE id_empresa=? AND clave_operacion=?",(a.empresa,&clave))?{
            if sucursal==Some(a.sucursal)&&tipo==LIQUIDACION&&anterior.as_deref()==Some(&huella){return Ok(operacion);}
            return Err(Error::Conflicto("La referencia de operación pertenece a otra liquidación."));
        }
        validar_captura(db,a,id,fecha)?;
        let cuenta=adquirente(db,a,id,true)?;
        bloquear_facturas_capturas(db,a,id,importes.keys().copied()).map_err(|error|match error{
            Error::Estado(StatusCode::NOT_FOUND)=>Error::Campo("cobros","Un cobro no pertenece al adquirente o ya está revertido."),
            otro=>otro,
        })?;
        let banco=cuenta.banco;
        let saldo_banco:u64=db.exec_first("SELECT saldo FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo='banco' AND activo AND moneda='USD' FOR UPDATE",(a.empresa,a.sucursal,banco))?.ok_or(NO_ENCONTRADO)?;
        let nuevo_pendiente=cuenta.saldo.checked_sub(bruto).ok_or(Error::Conflicto("La liquidación supera el saldo por cobrar al adquirente."))?;
        let nuevo_banco=saldo_banco.checked_add(neto).filter(|v|*v<=100_000_000_000).ok_or(Error::Campo("neto","El saldo del banco superaría el máximo admitido."))?;
        fecha_movimiento(db,a,id,fecha)?;
        if neto>0{fecha_movimiento(db,a,banco,fecha)?;}
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id WHERE o.id_empresa=? AND o.id_sucursal=? AND m.id_cuenta=? AND o.tipo='liquidacion_pos' AND o.referencia=? AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id))",(a.empresa,a.sucursal,id,&referencia))?.unwrap_or(false){return Err(Error::Conflicto("La referencia de liquidación ya fue registrada para este adquirente."));}
        let disponibles:BTreeMap<_,_>=capturas(db,a,id)?.into_iter().map(|c|(c.id,c)).collect();
        let total_pendiente=disponibles.values().try_fold(0u64,|suma,c|suma.checked_add(c.pendiente).ok_or(Error::Base))?;
        if total_pendiente!=cuenta.saldo{return Err(Error::Conflicto("El saldo del adquirente difiere de los cobros pendientes. Revisa la conciliación antes de liquidar."));}
        let mut documentos=BTreeMap::<u64,Value>::new();
        for(&op,&monto)in &importes{
            let c=disponibles.get(&op).ok_or(Error::Campo("cobros","Un cobro no pertenece al adquirente o ya está revertido."))?;
            if monto>c.pendiente||fecha<c.fecha.as_str(){return Err(Error::Campo("cobros","La liquidación supera el saldo pendiente o precede a la fecha de captura."));}
            documentos.entry(c.factura).or_insert_with(||c.fiscal.clone());
        }
        let config=configuracion(db,a,fecha)?;
        let puente=mapeo(&config,id)?;let cuenta_banco=mapeo(&config,banco)?;
        let mut partidas=vec![(puente,0,bruto)];let mut efectivo=Vec::new();
        if neto>0{partidas.push((cuenta_banco,neto,0));efectivo.push(cuenta_banco);}
        if comision>0 {
            let gasto=compra::id_regla(config.reglas.get("comisiones").unwrap_or(&Value::Null)).ok_or(Error::Campo("contabilidad","Configura la cuenta de gasto de comisiones bancarias."))?;
            cuenta_auxiliar(db,a,gasto,"gasto",false)?;partidas.push((gasto,comision,0));
        }
        if let Some(deduccion)=cuenta_deduccion {
            if config.tesoreria.values().chain(config.reglas.values()).any(|v|compra::id_regla(v)==Some(deduccion)){return Err(Error::Campo("cuenta_deduccion","Utiliza una cuenta independiente para deducciones pendientes de conciliar."));}
            cuenta_auxiliar(db,a,deduccion,"activo",false)?;partidas.push((deduccion,deducciones,0));
        }
        let concepto=match sustento{Some(s)=>format!("Liquidación POS · {} · Sustento: {}",cuenta.nombre.chars().take(90).collect::<String>(),s),None=>format!("Liquidación POS · {}",cuenta.nombre)};
        let ahora=marca(db);
        let operacion=insertar_id(db,&format!("INSERT INTO cb_operaciones(id_empresa,id_sucursal,tipo,fecha,moneda,importe,concepto,referencia,clave_operacion,huella,flujo_contable,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'liquidacion_pos',?,'USD',?,?,?,?,?,'operacion',?,{ahora},{ahora})"),(a.empresa,a.sucursal,fecha,bruto,&concepto,&referencia,&clave,&huella,usuario))?;
        for (cuenta_id,variacion,anterior,saldo) in [(id,-(bruto as i64),cuenta.saldo,nuevo_pendiente),(banco,neto as i64,saldo_banco,nuevo_banco)] {
            if variacion==0{continue;}
            db.exec_drop("INSERT INTO cb_asientos(id_empresa,id_operacion,id_cuenta,variacion,saldo_anterior,saldo) VALUES (?,?,?,?,?,?)",(a.empresa,operacion,cuenta_id,variacion,anterior,saldo))?;
            db.exec_drop(&format!("UPDATE cb_cuentas SET saldo=?,id_usuario_modificacion=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(saldo,usuario,a.empresa,a.sucursal,cuenta_id))?;
        }
        compra::asiento_operativo(db,a.empresa,usuario,operacion,fecha,&concepto,partidas,"tesoreria.operacion",&efectivo,if neto>0{Some("operacion")}else{None},false).map_err(compatibilidad)?;
        for (op,monto) in importes{
            let captura=&disponibles[&op];
            let fiscal=documentos.get_mut(&captura.factura).ok_or(Error::Base)?;
            fiscal["pos"]["cobros"][captura.posicion]["liquidaciones"].as_array_mut().ok_or(Error::Base)?.push(json!({"id":operacion,"importe":monto}));
        }
        for (factura,fiscal) in documentos {db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(fiscal.to_string(),a.empresa,a.sucursal,factura))?;}
        Ok(operacion)
    })
}

async fn liquidar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CONCILIACION, "actualizar"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(COBROS, "escribir") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            let operacion = guardar_liquidacion(db, &a, s.cuenta.usuario.id, id, &hoy, &datos)?;
            Ok(if s.json {
                Json(json!({"data":{"id":operacion}})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}/liquidaciones")).into_response()
            })
        },
    )
    .await
}

fn guardar_ajuste(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    captura_id: u64,
    hoy: &str,
    datos: &Value,
) -> Result<u64, Error> {
    let tipo = match datos["tipo"].as_str() {
        Some("reembolso") => REEMBOLSO,
        Some("contracargo") => CONTRACARGO,
        _ => return Err(Error::Campo("tipo", "Selecciona reembolso o contracargo.")),
    };
    if datos["confirmada"] != true && datos["confirmada"] != "1" {
        return Err(Error::Campo(
            "confirmada",
            "Confirma que el adquirente ejecutó el ajuste.",
        ));
    }
    let fecha = texto(datos, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha)
        || fecha > hoy
        || fecha[..4].parse::<u16>() != Ok(a.periodo)
    {
        return Err(Error::Campo(
            "fecha",
            "Selecciona una fecha del ejercicio activo hasta hoy.",
        ));
    }
    let referencia = referencia_ajuste(id, &texto(datos, "referencia", 90)?.to_ascii_uppercase());
    let motivo = texto(datos, "motivo", 140)?;
    let clave = texto(datos, "clave_operacion", 36)?.to_ascii_lowercase();
    if !uuid_valido(&clave) {
        return Err(Error::Campo(
            "clave_operacion",
            "Abre de nuevo el formulario de ajuste.",
        ));
    }
    let pendiente = dinero(datos, "pendiente")?;
    let banco = dinero(datos, "banco")?;
    let comision_pendiente = dinero(datos, "comision_pendiente")?;
    let comision_banco = dinero(datos, "comision_banco")?;
    let principal = pendiente
        .checked_add(banco)
        .filter(|v| *v > 0 && *v <= 10_000_000_000)
        .ok_or(Error::Campo(
            "pendiente",
            "Ingresa un importe principal positivo.",
        ))?;
    let cargo_pendiente = pendiente
        .checked_add(comision_pendiente)
        .ok_or(Error::Base)?;
    let cargo_banco = banco.checked_add(comision_banco).ok_or(Error::Base)?;
    let comision = comision_pendiente
        .checked_add(comision_banco)
        .ok_or(Error::Base)?;
    let caso = disputas::caso_solicitado(datos, tipo)?;
    let mut solicitud = json!({"adquirente":id,"captura":captura_id,"tipo":tipo,"fecha":fecha,"referencia":referencia,"motivo":motivo,"pendiente":pendiente,"banco":banco,"comision_pendiente":comision_pendiente,"comision_banco":comision_banco});
    if let Some(caso) = caso.as_deref() {
        solicitud["caso"] = json!(caso);
    }
    let huella = format!("{:x}", Sha256::digest(solicitud.to_string()));

    db.escritura::<_,Error>(|db|{
        compra::bloquear_contexto(db,a).map_err(compatibilidad)?;
        if let Some((operacion,sucursal,anterior_tipo,anterior))=db.exec_first::<(u64,Option<u64>,String,Option<String>),_>("SELECT id,id_sucursal,tipo,huella FROM cb_operaciones WHERE id_empresa=? AND clave_operacion=?",(a.empresa,&clave))?{
            if sucursal==Some(a.sucursal)&&anterior_tipo==tipo&&anterior.as_deref()==Some(&huella){return Ok(operacion);}
            return Err(Error::Conflicto("La clave de operación pertenece a otro ajuste."));
        }
        validar_captura(db,a,id,fecha)?;
        let cuenta=adquirente(db,a,id,true)?;
        bloquear_facturas_capturas(db,a,id,[captura_id])?;
        let capturas=capturas(db,a,id)?;
        let total_pendiente=capturas.iter().try_fold(0u64,|suma,c|suma.checked_add(c.pendiente).ok_or(Error::Base))?;
        if total_pendiente!=cuenta.saldo{return Err(Error::Conflicto("Revisa el saldo pendiente del adquirente antes de registrar el ajuste."));}
        let captura=capturas.into_iter().find(|c|c.id==captura_id).ok_or(NO_ENCONTRADO)?;
        if fecha<captura.fecha.as_str(){return Err(Error::Campo("fecha","El ajuste no puede preceder a la captura."));}
        if cargo_pendiente>captura.pendiente{return Err(Error::Campo("pendiente","El ajuste y su comisión superan el importe pendiente de liquidar de esta captura."));}
        if principal>captura.importe-captura.devuelto || banco>captura.disponible_banco {return Err(Error::Campo("banco","El ajuste supera el importe principal disponible de esta captura."));}
        if tipo==CONTRACARGO {disputas::validar_debito(&captura,caso.as_deref(),fecha,principal)?;}
        let total:u64=db.exec_first("SELECT total FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='documentos' AND anulado_at IS NULL FOR UPDATE",(a.empresa,a.sucursal,captura.factura))?.ok_or(NO_ENCONTRADO)?;
        if tipo==REEMBOLSO {
            if captura.fiscal["cliente"]["tipo_sri"]=="07" {return Err(Error::Conflicto("La factura a consumidor final requiere revisión fiscal para emitir una nota de crédito."));}
            super::tesoreria::operaciones::validar_reembolso_pos(db,a,captura.factura,total,principal)?;
        }
        // A bank refund already registered against this invoice also consumes the settled principal.
        if banco>0{
            let disponible=super::tesoreria::operaciones::cuentas_reembolso_pos(db,a,captura.factura)?.into_iter().find(|v|v.0==cuenta.banco).map_or(0,|v|v.2);
            if banco>disponible{return Err(Error::Campo("banco","El saldo liquidado ya fue utilizado por otro ajuste o reembolso de esta factura."));}
        }
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND tipo IN ('reembolso_pos','contracargo_pos') AND referencia=?)",(a.empresa,a.sucursal,&referencia))?.unwrap_or(false){
            return Err(Error::Conflicto("La referencia externa del ajuste ya fue registrada para este adquirente."));
        }
        let saldo_nuevo=cuenta.saldo.checked_sub(cargo_pendiente).ok_or(Error::Campo("pendiente","El adquirente tiene saldo insuficiente."))?;
        let saldo_banco:u64=db.exec_first("SELECT saldo FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? AND tipo='banco' AND activo AND moneda='USD' FOR UPDATE",(a.empresa,a.sucursal,cuenta.banco))?.ok_or(NO_ENCONTRADO)?;
        let saldo_banco_nuevo=saldo_banco.checked_sub(cargo_banco).ok_or(Error::Campo("banco","El banco receptor tiene saldo insuficiente para el cargo confirmado."))?;
        if cargo_pendiente>0{fecha_movimiento(db,a,id,fecha)?;}
        if cargo_banco>0{fecha_movimiento(db,a,cuenta.banco,fecha)?;}
        let config=configuracion(db,a,fecha)?;
        let puente=mapeo(&config,id)?;
        let cuenta_banco=mapeo(&config,cuenta.banco)?;
        let cliente:u64=db.exec_first("SELECT l.id_cuenta FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? AND l.haber=? AND l.debe=0 AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id)",(a.empresa,captura.id,captura.importe))?.ok_or(Error::Conflicto("No se encontró la cuenta por cobrar del asiento de captura."))?;
        cuenta_auxiliar(db,a,cliente,"activo",false)?;
        if cliente==puente{return Err(Error::Conflicto("La cuenta del cliente debe ser distinta de la cuenta del adquirente."));}
        let mut partidas=vec![(cliente,principal,0)];
        if comision>0{
            let gasto=compra::id_regla(config.reglas.get("comisiones").unwrap_or(&Value::Null)).ok_or(Error::Campo("contabilidad","Configura la cuenta de gasto de comisiones bancarias."))?;
            cuenta_auxiliar(db,a,gasto,"gasto",false)?;
            partidas.push((gasto,comision,0));
        }
        if cargo_pendiente>0{partidas.push((puente,0,cargo_pendiente));}
        let efectivo=if cargo_banco>0{partidas.push((cuenta_banco,0,cargo_banco));vec![cuenta_banco]}else{Vec::new()};
        let etiqueta=if tipo==REEMBOLSO{"Reembolso POS por adquirente"}else{"Contracargo POS"};
        let concepto=format!("{etiqueta} · {} · {motivo}",captura.numero);
        let ahora=marca(db);
        let flujo=if cargo_banco>0{Some("operacion")}else{None};
        let operacion=insertar_id(db,&format!("INSERT INTO cb_operaciones(id_empresa,id_sucursal,tipo,fecha,moneda,importe,concepto,referencia,clave_operacion,huella,flujo_contable,id_factura_venta,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,'USD',?,?,?,?,?,?,?,?,{ahora},{ahora})"),(a.empresa,a.sucursal,tipo,fecha,principal,&concepto,&referencia,&clave,&huella,flujo,captura.factura,usuario))?;
        for (cuenta_id,cargo,anterior,saldo) in [(id,cargo_pendiente,cuenta.saldo,saldo_nuevo),(cuenta.banco,cargo_banco,saldo_banco,saldo_banco_nuevo)] {
            if cargo==0{continue;}
            db.exec_drop("INSERT INTO cb_asientos(id_empresa,id_operacion,id_cuenta,variacion,saldo_anterior,saldo) VALUES (?,?,?,?,?,?)",(a.empresa,operacion,cuenta_id,-(cargo as i64),anterior,saldo))?;
            db.exec_drop(&format!("UPDATE cb_cuentas SET saldo=?,id_usuario_modificacion=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(saldo,usuario,a.empresa,a.sucursal,cuenta_id))?;
        }
        compra::asiento_operativo(db,a.empresa,usuario,operacion,fecha,&concepto,partidas,"tesoreria.operacion",&efectivo,flujo,false).map_err(compatibilidad)?;
        let mut fiscal=captura.fiscal;
        let ajustes=&mut fiscal["pos"]["cobros"][captura.posicion]["ajustes"];
        if ajustes.is_null(){*ajustes=json!([]);}
        let mut ajuste=json!({"id":operacion,"tipo":tipo,"pendiente":pendiente,"banco":banco,"comision_pendiente":comision_pendiente,"comision_banco":comision_banco});
        if let Some(caso)=caso.as_deref(){ajuste["caso"]=json!(caso);}
        ajustes.as_array_mut().ok_or(Error::Base)?.push(ajuste);
        if let Some(caso)=caso.as_deref(){disputas::vincular_debito(db,&mut fiscal,captura.posicion,caso,operacion,principal,fecha,usuario,motivo,&referencia)?;}
        db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(fiscal.to_string(),a.empresa,a.sucursal,captura.factura))?;
        Ok(operacion)
    })
}

async fn formulario_ajuste(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, captura)): Path<(u64, u64)>,
    axum::extract::Query(consulta): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"actualizar"),false,move|db,s|{
        if !s.cuenta.permiso(COBROS,"escribir"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let a=ambito(db,&s)?;
        let cuenta=adquirente(db,&a,id,false)?;
        let c=capturas(db,&a,id)?.into_iter().find(|c|c.id==captura).ok_or(NO_ENCONTRADO)?;
        let banco=super::tesoreria::operaciones::cuentas_reembolso_pos(db,&a,c.factura)?.into_iter().find(|v|v.0==cuenta.banco).map_or(0,|v|v.2).min(c.disponible_banco);
        let(hoy,_)=fecha(db)?;
        let seleccionado=consulta.get("caso").map(String::as_str);
        let(opciones_casos, casos)=disputas::opciones_activas(&c,seleccionado)?;
        if seleccionado.is_some_and(|id|!casos.iter().any(|c|c["id"].as_str()==Some(id))){return Err(Error::Campo("caso","La disputa indicada no está abierta en esta captura."));}
        let contracargo_seleccionado=if seleccionado.is_some(){"selected"}else{""};
        if s.json{return Ok(Json(json!({"data":{"captura":c.id,"factura":c.factura,"pendiente":decimal(c.pendiente,2),"banco":decimal(banco,2),"principal_disponible":decimal(c.importe-c.devuelto,2),"disputas":casos}})).into_response());}
        let clave=identificador().ok_or(Error::Base)?;
        let mut html=cabecera("Ajuste de cobro con tarjeta",&format!("{} · {}",cuenta.nombre,c.numero));
        write!(html,r#"<div class="mb-3"><a class="btn btn-outline-secondary" href="{RUTA}/{id}/liquidaciones"><i class="bi bi-arrow-left"></i> Liquidaciones y ajustes</a></div><div class="row g-3"><div class="col-lg-8"><section class="card"><div class="card-header fw-semibold">Ajuste confirmado por el adquirente</div><form data-pos-adquirente-form method="post" action="{RUTA}/{id}/cobros/{captura}/ajustes" class="card-body row g-3"><input type="hidden" name="clave_operacion" value="{clave}"><label class="col-md-6">Tipo de ajuste<select name="tipo" class="form-select" required><option value="">Seleccionar</option><option value="reembolso">Reembolso por nota de crédito</option><option value="contracargo" {contracargo_seleccionado}>Contracargo confirmado</option></select></label><label class="col-md-6">Disputa asociada<select name="caso" class="form-select"><option value="">Sin disputa previa / reembolso</option>{opciones_casos}</select></label><label class="col-md-6">Fecha del ajuste<input type="date" name="fecha" class="form-control" value="{}" min="{}" max="{}" required></label><label class="col-md-6">Referencia externa<input name="referencia" maxlength="90" class="form-control" required></label><label class="col-md-6">Motivo / sustento<input name="motivo" maxlength="140" class="form-control" required></label><div class="col-12"><h3 class="h6 mb-0">Principal a devolver o recuperar</h3></div><label class="col-md-6">Descuento de lo pendiente por liquidar<input type="number" name="pendiente" min="0" max="{}" step="0.01" value="0.00" class="form-control" required></label><label class="col-md-6">Débito efectivo en banco<input type="number" name="banco" min="0" max="{}" step="0.01" value="0.00" class="form-control" required></label><div class="col-12"><h3 class="h6 mb-0">Comisiones del ajuste</h3></div><label class="col-md-6">Descontada del saldo por liquidar<input type="number" name="comision_pendiente" min="0" max="{}" step="0.01" value="0.00" class="form-control" required></label><label class="col-md-6">Cargada efectivamente al banco<input type="number" name="comision_banco" min="0" step="0.01" value="0.00" class="form-control" required></label><div class="col-12"><p class="small text-body-secondary mb-2">El reembolso requiere una nota de crédito autorizada con saldo a favor. El contracargo reabre el saldo por cobrar y registra la comisión por separado.</p><label><input type="checkbox" name="confirmada" value="1" required> El adquirente confirmó y ejecutó estos valores.</label></div><div class="col-auto"><button type="submit" class="btn btn-primary" {}>Registrar ajuste y contabilizar</button></div></form></section></div><aside class="col-lg-4"><section class="card"><div class="card-header fw-semibold">Resumen de la captura</div><div class="card-body"><p>Autorización <strong>{}</strong></p><dl><div class="d-flex justify-content-between"><dt>Principal original</dt><dd>USD {}</dd></div><div class="d-flex justify-content-between"><dt>Por liquidar</dt><dd>USD {}</dd></div><div class="d-flex justify-content-between"><dt>Liquidado disponible</dt><dd>USD {}</dd></div><div class="d-flex justify-content-between"><dt>Principal ajustado</dt><dd>USD {}</dd></div><div class="d-flex justify-content-between"><dt>Comisiones de ajustes</dt><dd>USD {}</dd></div></dl></div></section></aside></div></div></div>"#,e(&hoy),e(&c.fecha),e(&hoy),decimal(c.pendiente,2),decimal(banco,2),decimal(c.pendiente,2),if cuenta.activo&&c.importe>c.devuelto{""}else{"disabled"},e(&c.referencia),decimal(c.importe,2),decimal(c.pendiente,2),decimal(banco,2),decimal(c.devuelto,2),decimal(c.comisiones,2)).unwrap();
        s.pagina(db,"Ajuste de cobro POS","ventas.pos.index",&html)
    }).await
}

async fn registrar_ajuste(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, captura)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CONCILIACION, "actualizar"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(COBROS, "escribir") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            let operacion = guardar_ajuste(db, &a, s.cuenta.usuario.id, id, captura, &hoy, &datos)?;
            Ok(if s.json {
                Json(json!({"data":{"id":operacion,"url":format!("{RUTA}/{id}/liquidaciones")}}))
                    .into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}/liquidaciones")).into_response()
            })
        },
    )
    .await
}

async fn revertir_ajuste(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, operacion)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"actualizar"),true,move|db,s|{
        if !s.cuenta.permiso(COBROS,"actualizar"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        if datos["confirmada"]!=true&&datos["confirmada"]!="1"{return Err(Error::Campo("confirmada","Confirma que el adquirente revirtió efectivamente el ajuste."));}
        let a=ambito(db,&s)?;let(hoy,_)=fecha(db)?;let motivo=texto(&datos,"motivo",250)?;
        let reversion=db.escritura::<_,Error>(|db|{
            compra::bloquear_contexto(db,&a).map_err(compatibilidad)?;
            let cuenta=adquirente(db,&a,id,true)?;
            let factura:u64=db.exec_first("SELECT o.id_factura_venta FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id=? AND o.tipo IN ('reembolso_pos','contracargo_pos') AND o.referencia LIKE ? AND o.id_factura_venta IS NOT NULL FOR UPDATE",(a.empresa,a.sucursal,operacion,referencia_ajuste(id,"%")))?.ok_or(NO_ENCONTRADO)?;
            if let Some(previa)=db.exec_first::<u64,_>("SELECT id FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id_reversa_de=?",(a.empresa,a.sucursal,operacion))?{return Ok(previa);}
            bloquear_factura(db,&a,factura)?;
            let capturas=capturas(db,&a,id)?;
            let (captura,evento)=capturas.iter().find_map(|c|c.fiscal["pos"]["cobros"][c.posicion]["ajustes"].as_array().and_then(|v|v.iter().find(|evento|evento["id"].as_u64()==Some(operacion))).map(|evento|(c,evento))).ok_or(Error::Conflicto("El ajuste carece de su vínculo a la captura original."))?;
            let comision=evento["comision_pendiente"].as_u64().ok_or(Error::Base)?;
            if comision>0{
                let disponible=super::tesoreria::operaciones::cuentas_reembolso_pos(db,&a,captura.factura)?.into_iter().find(|v|v.0==cuenta.banco).map_or(0,|v|v.2);
                if comision>captura.disponible_banco||comision>disponible{return Err(Error::Conflicto("Revierte primero los reembolsos o cargos que utilizaron el importe compensado de esta comisión."));}
            }
            let reversion=super::tesoreria::operaciones::revertir_adquirente(db,&a,s.cuenta.usuario.id,operacion,&hoy,motivo)?;
            if let Some(caso)=evento["caso"].as_str(){disputas::vincular_reversion(db,&a,captura,caso,operacion,reversion,&hoy,s.cuenta.usuario.id,motivo)?;}
            Ok(reversion)
        })?;
        Ok(if s.json{Json(json!({"data":{"id":reversion}})).into_response()}else{Redirect::to(&format!("{RUTA}/{id}/liquidaciones")).into_response()})
    }).await
}

async fn revertir_liquidacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, operacion)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    revertir(estado, headers, id, operacion, request, true).await
}

async fn revertir_cobro(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, operacion)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    revertir(estado, headers, id, operacion, request, false).await
}

async fn revertir(
    estado: Estado,
    headers: HeaderMap,
    id: u64,
    operacion: u64,
    request: Request,
    liquidacion: bool,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"actualizar"),true,move|db,s|{
        if !s.cuenta.permiso(COBROS,"actualizar"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let a=ambito(db,&s)?;let(hoy,_)=fecha(db)?;let motivo=texto(&datos,"motivo",250)?;
        let reversion=db.escritura::<_,Error>(|db|{
            compra::bloquear_contexto(db,&a).map_err(compatibilidad)?;
            adquirente(db,&a,id,true)?;
            let (tipo,factura):(String,Option<u64>)=db.exec_first("SELECT o.tipo,o.id_factura_venta FROM cb_operaciones o JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id=? AND m.id_cuenta=? FOR UPDATE",(a.empresa,a.sucursal,operacion,id))?.ok_or(NO_ENCONTRADO)?;
            if liquidacion && tipo!=LIQUIDACION || !liquidacion && tipo!="ingreso"{return Err(NO_ENCONTRADO);}
            if let Some(previa)=db.exec_first::<u64,_>("SELECT id FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id_reversa_de=?",(a.empresa,a.sucursal,operacion))?{return Ok(previa);}
            if liquidacion {
                for captura in capturas(db,&a,id)? {
                    if captura.fiscal["pos"]["cobros"][captura.posicion]["liquidaciones"].as_array().is_some_and(|v|v.iter().any(|l|l["id"].as_u64()==Some(operacion))) && db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_factura_venta=? AND (o.tipo='egreso' OR o.tipo IN ('reembolso_pos','contracargo_pos') AND EXISTS(SELECT 1 FROM cb_asientos m JOIN cb_cuentas c ON c.id_empresa=m.id_empresa AND c.id=m.id_cuenta WHERE m.id_empresa=o.id_empresa AND m.id_operacion=o.id AND m.variacion<0 AND c.tipo='banco')) AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id))",(a.empresa,captura.factura))?.unwrap_or(false){return Err(Error::Conflicto("Revierte los reembolsos y contracargos bancarios vinculados antes de revertir esta liquidación."));}
                }
            } else {
                if datos["confirmada"]!=true&&datos["confirmada"]!="1"{return Err(Error::Campo("confirmada","Confirma la cancelación del cobro en el adquirente."));}
                let captura=capturas(db,&a,id)?.into_iter().find(|c|c.id==operacion).ok_or(NO_ENCONTRADO)?;
                if disputas::tiene_activa(&captura)?{return Err(Error::Conflicto("Resuelve las disputas abiertas antes de cancelar la captura."));}
                if captura.pendiente!=captura.importe{return Err(Error::Conflicto("Revierte primero las liquidaciones activas de este cobro cuando corresponda a un abono revertido."));}
                if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_factura_venta=? AND o.tipo IN ('egreso','reembolso_pos','contracargo_pos') AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id))",(a.empresa,factura))?.unwrap_or(false){return Err(Error::Conflicto("Revisa los ajustes de cobro registrados antes de cancelar esta captura."));}
            }
            super::tesoreria::operaciones::revertir_adquirente(db,&a,s.cuenta.usuario.id,operacion,&hoy,motivo)
        })?;
        Ok(if s.json {Json(json!({"data":{"id":reversion}})).into_response()}else{Redirect::to(&format!("{RUTA}/{id}/liquidaciones")).into_response()})
    }).await
}
