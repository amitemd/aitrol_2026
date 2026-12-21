use std::collections::{BTreeMap, HashMap};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    super::{
        anulacion, cartera_proveedores, cobro, compra, dominio::Ambito, http::id_documento, recepcion::compatibilidad,
    },
    cuentas::{self, TARJETA_CREDITO, TARJETA_DEBITO},
    listados::ambito,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::asientos::php_json_texto,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const ORIGEN_CONTABLE: &str = "tesoreria.operacion";

struct Seccion {
    clave: &'static str,
    ruta: &'static str,
    permiso: &'static str,
    alta: &'static str,
    tipo: &'static str,
    cuentas: &'static str,
    destino: Option<&'static str>,
}

const SECCIONES_OPERATIVAS: &[Seccion] = &[
    Seccion {
        clave: "movimientos",
        ruta: "/caja-bancos/movimientos",
        permiso: "caja-bancos.movimientos.index",
        alta: "Nuevo movimiento",
        tipo: "",
        cuentas: "pagos",
        destino: None,
    },
    Seccion {
        clave: "transferencias",
        ruta: "/caja-bancos/transferencias",
        permiso: "caja-bancos.transferencias.index",
        alta: "Nueva transferencia",
        tipo: "transferencia",
        cuentas: "todas",
        destino: Some("destinos"),
    },
    Seccion {
        clave: "depositos",
        ruta: "/caja-bancos/depositos",
        permiso: "caja-bancos.depositos.index",
        alta: "Nuevo depósito",
        tipo: "deposito",
        cuentas: "caja",
        destino: Some("banco"),
    },
    Seccion {
        clave: "notas-debito",
        ruta: "/caja-bancos/notas-debito",
        permiso: "caja-bancos.notas-debito.index",
        alta: "Nueva nota de débito",
        tipo: "debito",
        cuentas: "banco",
        destino: None,
    },
    Seccion {
        clave: "notas-credito",
        ruta: "/caja-bancos/notas-credito",
        permiso: "caja-bancos.notas-credito.index",
        alta: "Nueva nota de crédito",
        tipo: "credito",
        cuentas: "banco",
        destino: None,
    },
];

fn seccion(clave: &str) -> Option<&'static Seccion> {
    SECCIONES_OPERATIVAS
        .iter()
        .find(|seccion| seccion.clave == clave)
}

pub(super) fn alta(clave: &str) -> Option<&'static str> {
    seccion(clave).map(|seccion| seccion.alta)
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        // La ruta de detalle /movimientos/{registro} gana a /{seccion}/crear en Axum.
        .route("/caja-bancos/movimientos/crear", get(|estado:State<Estado>,headers:HeaderMap| {
            formulario_alta(estado,headers,Path("movimientos".to_owned()))
        }))
        .route("/caja-bancos/{seccion}/crear", get(formulario_alta))
        .route("/caja-bancos/{seccion}/opciones/{tipo}", get(opciones))
        .route(
            "/caja-bancos/{seccion}/{registro}/revertir",
            get(formulario_reversion).post(revertir),
        )
}

struct Movimiento<'a> {
    tipo: &'a str,
    fecha: &'a str,
    importe: u64,
    concepto: &'a str,
    referencia: Option<&'a str>,
    flujo: Option<&'a str>,
    clave: Option<String>,
    reversa: Option<u64>,
    compra: Option<u64>,
    venta: Option<u64>,
    tarjeta_debito: Option<u64>,
}

fn entrada<'a>(
    seccion: &'static Seccion,
    datos: &'a Value,
    hoy: &str,
) -> Result<(Movimiento<'a>, BTreeMap<u64, i64>), Error> {
    let tipo = if seccion.tipo.is_empty() {
        datos["tipo"]
            .as_str()
            .filter(|tipo| matches!(*tipo, "ingreso" | "egreso"))
            .ok_or(Error::Campo("tipo", "Elige ingreso o egreso."))?
    } else {
        seccion.tipo
    };
    let flujo = if seccion.tipo.is_empty() || seccion.tipo=="transferencia" {
        let flujo = opcional(&datos["flujo_contable"], "flujo_contable", 20)?;
        if flujo
            .is_some_and(|f| !matches!(f, "operacion" | "inversion" | "financiacion" | "apertura"))
        {
            return Err(Error::Campo(
                "flujo_contable",
                "Selecciona una actividad contable válida.",
            ));
        }
        flujo
    } else {
        None
    };
    let fecha = cuentas::requerido(datos, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy {
        return Err(Error::Campo("fecha", "Indica una fecha válida hasta hoy."));
    }
    let importe = cuentas::dinero(datos, "importe", 1)?;
    let origen = cuentas::id_cuenta(datos)?;
    let monto = importe as i64;
    let variacion = if matches!(tipo, "ingreso" | "credito") {
        monto
    } else {
        -monto
    };
    let mut partidas = BTreeMap::from([(origen, variacion)]);
    if seccion.destino.is_some() {
        let destino = entero(&datos["id_destino"])
            .filter(|id| *id > 0 && *id <= i64::MAX as u64 && *id != origen)
            .ok_or(Error::Campo(
                "id_destino",
                "Selecciona una cuenta distinta del origen.",
            ))?;
        partidas.insert(destino, monto);
    }
    let clave = opcional(&datos["clave_operacion"], "clave_operacion", 36)?;
    if clave.is_some_and(|clave| !uuid_valido(clave)) {
        return Err(Error::Campo(
            "clave_operacion",
            "La clave de operación no es válida.",
        ));
    }
    Ok((
        Movimiento {
            tipo,
            fecha,
            importe,
            flujo,
            clave: clave.map(str::to_ascii_lowercase),
            concepto: cuentas::requerido(datos, "concepto", 250)?,
            referencia: opcional(&datos["referencia"], "referencia", 120)?,
            reversa: None,
            compra: None,
            venta: None,
            tarjeta_debito:None,
        },
        partidas,
    ))
}

type Partidas = BTreeMap<u64, i64>;

// Una tarjeta de débito utiliza exclusivamente el saldo y la cuenta contable de su banco.
fn resolver_tarjeta_debito(db:&mut Conexion,contexto:&Ambito,movimiento:&mut Movimiento<'_>,cambios:&mut Partidas)->Result<(),Error>{
    if cambios.len()!=1 || movimiento.tipo!="egreso" || movimiento.venta.is_some(){return Ok(());}
    let (&id,&importe)=cambios.first_key_value().ok_or(Error::Base)?;
    let tarjeta=cuentas::cuenta(db,contexto,id,true)?;
    if tarjeta.tipo!=TARJETA_DEBITO {return Ok(());}
    let banco=tarjeta.id_cuenta_bancaria.ok_or(Error::Campo("id_cuenta","La tarjeta requiere una cuenta bancaria vinculada."))?;
    let cuenta=cuentas::cuenta(db,contexto,banco,true)?;
    if cuenta.tipo!="banco" || cuenta.moneda!=tarjeta.moneda{return Err(Error::Campo("id_cuenta","Revisa la cuenta bancaria vinculada a la tarjeta."));}
    movimiento.tarjeta_debito=Some(id);
    *cambios=BTreeMap::from([(banco,importe)]);
    Ok(())
}

fn huella(datos: &Movimiento<'_>, cambios: &Partidas) -> String {
    let flujo = datos.flujo.map_or_else(String::new, |s| {
        format!(",\"flujo_contable\":{}", php_json_texto(Some(s)))
    });
    let factura = datos.compra.map_or_else(String::new, |id| format!(",\"id_factura_compra\":{id}"));
    let venta = datos.venta.map_or_else(String::new, |id| format!(",\"id_factura_venta\":{id}"));
    let tarjeta = datos.tarjeta_debito.map_or_else(String::new,|id|format!(",\"id_tarjeta_debito\":{id}"));
    let mut asientos: Vec<_> = cambios.iter().collect();
    if asientos.len() > 1 {
        asientos.sort_by_key(|(_, monto)| **monto);
    }
    let asientos = asientos
        .into_iter()
        .map(|(id, monto)| format!("\"{id}\":{monto}"))
        .collect::<Vec<_>>()
        .join(",");
    let contenido = format!(
        r#"[{{"tipo":{},"fecha":{},"importe":{},"concepto":{},"referencia":{}{flujo}{factura}{venta}{tarjeta}}},{{{asientos}}}]"#,
        php_json_texto(Some(datos.tipo)),
        php_json_texto(Some(datos.fecha)),
        datos.importe,
        php_json_texto(Some(datos.concepto)),
        php_json_texto(datos.referencia)
    );
    format!("{:x}", Sha256::digest(contenido.as_bytes()))
}

fn partidas(db: &mut Conexion, contexto: &Ambito, id: u64) -> Result<Partidas, Error> {
    let filas: Vec<(u64, i64)> = db.exec(
        "SELECT a.id_cuenta,a.variacion FROM cb_asientos a
        JOIN cb_cuentas c ON c.id_empresa=a.id_empresa AND c.id=a.id_cuenta
        WHERE a.id_empresa=? AND c.id_sucursal=? AND a.id_operacion=? ORDER BY a.id",
        (contexto.empresa, contexto.sucursal, id),
    )?;
    Ok(filas.into_iter().collect())
}

fn repetida(
    db: &mut Conexion,
    contexto: &Ambito,
    datos: &Movimiento<'_>,
    cambios: &Partidas,
) -> Result<Option<u64>, Error> {
    let Some(clave) = &datos.clave else {
        return Ok(None);
    };
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let original: Option<(
        u64,
        Option<u64>,
        String,
        String,
        u64,
        String,
        Option<String>,
        Option<String>,
        bool,
        Option<u64>,
        Option<u64>,
        Option<u64>,
    )> = db.exec_first(
        format!(
            "SELECT id,id_sucursal,tipo,{fecha},importe,concepto,referencia,flujo_contable,
            id_reversa_de IS NULL,id_factura_compra,id_factura_venta,id_tarjeta_debito
            FROM cb_operaciones WHERE id_empresa=? AND clave_operacion=?"
        ),
        (contexto.empresa, clave),
    )?;
    let Some((id, sucursal, tipo, fecha, importe, concepto, referencia, flujo, directa, compra, venta, tarjeta)) = original
    else {
        return Ok(None);
    };
    if !directa
        || sucursal != Some(contexto.sucursal)
        || compra != datos.compra
        || venta != datos.venta
        || tarjeta != datos.tarjeta_debito
        || tipo != datos.tipo
        || fecha != datos.fecha
        || importe != datos.importe
        || concepto != datos.concepto
        || referencia.as_deref() != datos.referencia
        || flujo.as_deref() != datos.flujo
        || partidas(db, contexto, id)? != *cambios
    {
        return Err(Error::Conflicto("La clave ya se utilizó con otros datos."));
    }
    Ok(Some(id))
}

pub(in crate::modulos::comercial) fn pagar_factura(
    db: &mut Conexion, contexto: &Ambito, usuario: u64, factura: u64, hoy: &str, datos: &Value,
) -> Result<(u64,bool), Error> {
    let fecha = cuentas::requerido(datos,"fecha",10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy {
        return Err(Error::Campo("fecha","Indica una fecha válida hasta hoy."));
    }
    let referencia = cuentas::requerido(datos,"referencia",120)?;
    let importe = cuentas::dinero(datos,"importe",1)?;
    if importe > 10_000_000_000 {
        return Err(Error::Campo("importe","Ingresa un importe de hasta USD 100000000."));
    }
    let cuenta = cuentas::id_cuenta(datos)?;
    let clave = cuentas::requerido(datos,"clave_operacion",36)?;
    if !uuid_valido(clave) { return Err(Error::Campo("clave_operacion","La clave de operación no es válida.")); }
    db.escritura(|db| {
        cuentas::bloquear_empresa(db,contexto)?;
        let (tipo,impuesto,fiscal):(String,u64,Option<String>)=db.exec_first("SELECT tipo,impuesto,datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=?
            AND modulo='compras' AND tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones') AND anulado_at IS NULL FOR UPDATE",
            (contexto.empresa,contexto.sucursal,factura))?.ok_or(NO_ENCONTRADO)?;
        let cabecera = cartera_proveedores::factura(db,contexto,factura,hoy)?;
        let reembolso=tipo=="liquidaciones" && fiscal.as_deref().and_then(|v|serde_json::from_str::<Value>(v).ok()).is_some_and(|v|v["reembolso"].is_object());
        let concepto = format!("{} · {}",if reembolso{"Reembolso al empleado"}else{"Pago a proveedor"}, cabecera.numero);
        let mut cambios = BTreeMap::from([(cuenta,-(importe as i64))]);
        let mut movimiento = Movimiento { tipo:"egreso",fecha,importe,concepto:&concepto,referencia:Some(referencia),
            flujo:None,clave:Some(clave.to_ascii_lowercase()),reversa:None,compra:Some(factura),venta:None,tarjeta_debito:None };
        resolver_tarjeta_debito(db,contexto,&mut movimiento,&mut cambios)?;
        if let Some(id) = repetida(db,contexto,&movimiento,&cambios)? { return Ok((id,false)); }
        if reembolso {
            let estados=super::super::sri::estados(db,contexto.empresa,&[factura])?;
            if !estados.get(&factura).is_some_and(|(estado,xml)|estado=="AUTORIZADO" && *xml) {
                return Err(Error::Conflicto("Autoriza la liquidación de reembolso en el SRI antes de registrar su pago."));
            }
        }
        if tipo=="liquidaciones" && !reembolso && impuesto>0 {
            let entero=db.sql("SIGNED","BIGINT");
            let retenido:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(l.total),0) AS {entero}) FROM com_documentos r
                JOIN com_lineas l ON l.id_empresa=r.id_empresa AND l.id_documento=r.id
                WHERE r.id_empresa=? AND r.id_sucursal=? AND r.id_documento_origen=? AND r.modulo='compras' AND r.tipo='retenciones'
                AND r.anulado_at IS NULL AND r.fecha<=? AND l.tipo_retencion='iva'
                AND EXISTS (SELECT 1 FROM co_asientos a WHERE a.id_empresa=r.id_empresa AND a.id_origen=r.id AND a.origen='comercial.documento')"),
                (contexto.empresa,contexto.sucursal,factura,fecha))?.unwrap_or_default();
            if retenido!=impuesto { return Err(Error::Conflicto("Registra y contabiliza la retención de IVA de la liquidación antes de pagarla.")); }
        }
        if fecha < cabecera.fecha.as_str() {
            return Err(Error::Campo("fecha","La fecha del pago debe ser igual o posterior a la factura."));
        }
        let saldo = if fecha == hoy { cabecera.saldo }
            else { cabecera.saldo.min(cartera_proveedores::factura(db,contexto,factura,fecha)?.saldo) };
        if (importe as i64) > saldo {
            return Err(Error::Campo("importe","El pago supera el saldo pendiente de la factura."));
        }
        Ok((aplicar(db,contexto,usuario,&movimiento,&cambios)?,true))
    })
}

pub(in crate::modulos::comercial) fn cuentas_reembolso_pos(db: &mut Conexion, contexto: &Ambito, factura: u64) -> Result<Vec<(u64,String,u64)>,Error> {
    let entero=db.sql("SIGNED","BIGINT");
    let directos:Vec<(u64,String,i64)>=db.exec(format!("SELECT c.id,c.nombre,CAST(SUM(a.variacion) AS {entero}) FROM cb_operaciones o JOIN cb_asientos a ON a.id_empresa=o.id_empresa AND a.id_operacion=o.id
        JOIN cb_cuentas c ON c.id_empresa=a.id_empresa AND c.id=a.id_cuenta WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id_factura_venta=? AND o.tipo IN ('ingreso','egreso')
        AND c.id_sucursal=o.id_sucursal AND c.activo AND c.moneda='USD' AND c.tipo IN ('caja','banco')
        AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id)
        GROUP BY c.id,c.nombre ORDER BY c.nombre,c.id"),(contexto.empresa,contexto.sucursal,factura))?;
    let mut cuentas:BTreeMap<u64,(String,i64)>=directos.into_iter().map(|(id,nombre,monto)|(id,(nombre,monto))).collect();
    for (id,nombre,monto) in super::super::pos_adquirentes::liquidado_por_banco(db,contexto,factura)? {
        let cuenta=cuentas.entry(id).or_insert((nombre,0));
        cuenta.1=cuenta.1.checked_add(i64::try_from(monto).map_err(|_|Error::Base)?).ok_or(Error::Base)?;
    }
    let mut resultado:Vec<_>=cuentas.into_iter().filter_map(|(id,(nombre,monto))|(monto>0).then_some((id,nombre,monto as u64))).collect();
    resultado.sort_by(|a,b|a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    Ok(resultado)
}

pub(in crate::modulos::comercial) fn validar_reembolso_pos(db: &mut Conexion, contexto: &Ambito, factura: u64, total: u64, importe: u64) -> Result<(),Error> {
        let cartera=cobro::cartera(db,contexto,&[factura])?.remove(&factura).unwrap_or_default();
        let saldo=cartera.saldo(total);
        if cartera.acreditado==0 || saldo>=0 || i128::from(importe)>-saldo {return Err(Error::Campo("importe","El reembolso debe corresponder al saldo a favor de una nota de crédito aplicada."));}
        let entero=db.sql("SIGNED","BIGINT");
        let aplicada=super::super::nota_credito::aplicada_sql(db,"n");
        let credito_autorizado:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(n.total),0) AS {entero}) FROM com_documentos n WHERE n.id_empresa=? AND n.id_sucursal=? AND n.id_documento_origen=? AND n.modulo='ventas' AND n.tipo='notas-credito' AND n.anulado_at IS NULL AND {aplicada}
            AND (SELECT s.estado FROM com_sri_consultas s WHERE s.id_empresa=n.id_empresa AND s.id_documento=n.id ORDER BY CASE WHEN s.estado='ANULADO' THEN 0 WHEN s.estado IN ('AUTORIZADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO') THEN 1 WHEN s.estado='VIGENCIA_ERROR' THEN 3 ELSE 2 END,s.id DESC LIMIT 1)='AUTORIZADO'
            AND EXISTS(SELECT 1 FROM co_asientos a WHERE a.id_empresa=n.id_empresa AND a.id_origen=n.id AND a.origen='comercial.documento' AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id))"),(contexto.empresa,contexto.sucursal,factura))?.unwrap_or_default();
        let reembolsado:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(o.importe),0) AS {entero}) FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_factura_venta=? AND o.tipo IN ('egreso','reembolso_pos') AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id)"),(contexto.empresa,factura))?.unwrap_or_default();
        if reembolsado.saturating_add(importe)>credito_autorizado{return Err(Error::Campo("importe","El reembolso excede el importe de las notas de crédito autorizadas y contabilizadas."));}
    Ok(())
}

pub(in crate::modulos::comercial) fn reembolsar_pos(db: &mut Conexion, contexto: &Ambito, usuario: u64, administrador: bool, factura: u64, hoy: &str, datos: &Value) -> Result<u64,Error> {
    let cuenta=cuentas::id_cuenta(datos)?;
    let importe=cuentas::dinero(datos,"importe",1)?;
    let referencia=cuentas::requerido(datos,"referencia",120)?;
    let clave=cuentas::requerido(datos,"clave_operacion",36)?;
    if !uuid_valido(clave){return Err(Error::Campo("clave_operacion","Abre nuevamente la ficha del reembolso."));}
    db.escritura(|db| {
        cuentas::bloquear_empresa(db,contexto)?;
        let (numero,total,fiscal,actor):(String,u64,String,Option<u64>)=db.exec_first("SELECT numero,total,datos_factura,id_usuario_creacion FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='documentos' AND anulado_at IS NULL FOR UPDATE",(contexto.empresa,contexto.sucursal,factura))?.ok_or(NO_ENCONTRADO)?;
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        if !fiscal["pos"]["clave"].is_string() || (!administrador && actor!=Some(usuario)){return Err(NO_ENCONTRADO);}
        if fiscal["cliente"]["tipo_sri"]=="07" {return Err(Error::Conflicto("La factura a consumidor final requiere revisión fiscal y no admite este reembolso por nota de crédito."));}
        let concepto=format!("Reembolso POS · {numero}");
        let cambios=BTreeMap::from([(cuenta,-(importe as i64))]);
        let movimiento=Movimiento{tipo:"egreso",fecha:hoy,importe,concepto:&concepto,referencia:Some(referencia),flujo:Some("operacion"),clave:Some(clave.to_ascii_lowercase()),reversa:None,compra:None,venta:Some(factura),tarjeta_debito:None};
        if let Some(id)=repetida(db,contexto,&movimiento,&cambios)? {return Ok(id);}
        validar_reembolso_pos(db,contexto,factura,total,importe)?;
        let disponible=cuentas_reembolso_pos(db,contexto,factura)?.into_iter().find(|v|v.0==cuenta).map_or(0,|v|v.2);
        if importe>disponible{return Err(Error::Campo("id_cuenta","Elige una cuenta del cobro original con importe suficiente por devolver."));}
        let origen=cuentas::cuenta(db,contexto,cuenta,true)?;
        if origen.tipo=="caja" && !db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_cierres WHERE id_empresa=? AND id_cuenta=? AND cerrado_at IS NULL AND (id_usuario_creacion=? OR ?))",(contexto.empresa,cuenta,usuario,administrador))?.unwrap_or_default(){return Err(Error::Conflicto("Abre la caja del cobro original antes de registrar el reembolso."));}
        aplicar(db,contexto,usuario,&movimiento,&cambios)
    })
}

fn contabilizar(
    db: &mut Conexion,
    contexto: &Ambito,
    usuario: u64,
    id: u64,
    datos: &Movimiento<'_>,
    moneda: &str,
    cambios: &Partidas,
) -> Result<(), Error> {
    if let Some(original) = datos.reversa {
        let revertido = anulacion::revertir_asiento_vinculado(
            db,
            contexto.empresa,
            usuario,
            datos.fecha,
            original,
            datos.concepto,
            (ORIGEN_CONTABLE, ORIGEN_CONTABLE),
            id,
        )
        .map_err(compatibilidad)?;
        if !revertido {
            return Err(Error::Conflicto("El movimiento no tiene asiento de origen. Revisa su contabilización antes de revertirlo."));
        }
        return Ok(());
    }
    let inicio = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let config: Option<(String, String)> = db.exec_first(
        format!(
            "SELECT reglas,tesoreria FROM co_integraciones
        WHERE id_empresa=? AND activa AND {inicio} IS NOT NULL AND fecha_inicio<=? FOR UPDATE"
        ),
        (contexto.empresa, datos.fecha),
    )?;
    let Some((reglas, tesoreria)) = config else {
        return Err(Error::Campo("contabilidad","Activa la contabilización automática para la fecha del movimiento de caja o bancos."));
    };
    if moneda != "USD" {
        return Err(Error::Campo(
            "contabilidad",
            "La contabilidad automática usa USD. Esta operación requiere conversión contable.",
        ));
    }
    let reglas: Value = serde_json::from_str(&reglas).map_err(|_| Error::Base)?;
    let tesoreria: Value = serde_json::from_str(&tesoreria).map_err(|_| Error::Base)?;
    let cuenta_por_pagar = if let Some(factura) = datos.compra {
        let (tipo,fiscal):(String,Option<String>)=db.exec_first("SELECT tipo,datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND anulado_at IS NULL",
            (contexto.empresa,contexto.sucursal,factura))?.ok_or(NO_ENCONTRADO)?;
        let fiscal:Value=fiscal.as_deref().and_then(|v|serde_json::from_str(v).ok()).unwrap_or_default();
        let reembolso=tipo=="liquidaciones" && fiscal["reembolso"].is_object();
        let proveedores = compra::id_regla(if reembolso{&fiscal["reembolso"]["cuenta_pasivo"]}else{&reglas["proveedores"]}).ok_or(Error::Campo(
            "contabilidad","Configura la cuenta por pagar vinculada a la compra.",
        ))?;
        if reembolso && db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND NOT efectivo AND clase='pasivo'",(contexto.empresa,proveedores))?.is_none() {
            return Err(Error::Campo("contabilidad","La cuenta por pagar del empleado debe estar activa y ser auxiliar de pasivo."));
        }
        let coincide = db.exec_first::<u64,_>("SELECT l.id FROM co_asientos a JOIN co_lineas l
            ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.id_origen=?
            AND a.origen='comercial.documento' AND l.id_cuenta=? AND l.haber>0
            AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id) LIMIT 1",
            (contexto.empresa,factura,proveedores))?.is_some();
        if !coincide {
            return Err(Error::Campo("contabilidad","La cuenta por pagar debe coincidir con la del asiento de origen de la compra."));
        }
        Some(proveedores)
    } else { None };
    if let Some(factura) = datos.venta {
        let cliente = compra::id_regla(&reglas["clientes"]).ok_or(Error::Campo("contabilidad","Configura la cuenta por cobrar de clientes."))?;
        let coincide=db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='comercial.documento' AND l.id_cuenta=? AND l.debe>0 AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id))",(contexto.empresa,factura,cliente))?.unwrap_or_default();
        if !coincide {return Err(Error::Campo("contabilidad","La cuenta de clientes debe coincidir con el asiento de la factura de venta."));}
    }
    let traslado = cambios.len() == 2;
    let mut lineas = Vec::new();
    let mut efectivo = Vec::new();
    let mut tarjeta_credito=false;
    let partida = |id, monto: i64| (id, monto.max(0) as u64, (-monto).max(0) as u64);
    for (&cuenta, &monto) in cambios {
        let cuenta_operativa=cuentas::cuenta(db,contexto,cuenta,false)?;
        let id=if cuenta_operativa.tipo==TARJETA_CREDITO {
            tarjeta_credito=true;
            let id=cuenta_operativa.id_cuenta_pasivo.ok_or(Error::Campo("contabilidad","Configura la cuenta de pasivo de la tarjeta."))?;
            if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase='pasivo' AND NOT efectivo",(contexto.empresa,id))?.is_none(){
                return Err(Error::Campo("contabilidad","La cuenta de pasivo de la tarjeta debe estar activa y ser auxiliar."));
            }
            id
        }else{
            let id=compra::id_regla(&tesoreria[cuenta.to_string()]).ok_or_else(||Error::CampoDetallado("contabilidad".into(),format!("Configura la cuenta contable de la caja o banco {cuenta}.")))?;
            efectivo.push(id);
            id
        };
        lineas.push(partida(id, monto));
        if !traslado {
            let regla = match datos.tipo {
                _ if datos.compra.is_some() => "proveedores",
                _ if datos.venta.is_some() => "clientes",
                "debito" => "comisiones",
                "credito" => "abonos",
                _ => "puente_tesoreria",
            };
            let contrapartida = cuenta_por_pagar.or_else(||compra::id_regla(&reglas[regla])).ok_or(Error::Campo(
                "contabilidad",
                "Configura la contrapartida de tesorería.",
            ))?;
            lineas.push(partida(contrapartida, -monto));
        }
    }
    let flujo = if traslado && !tarjeta_credito {
        "traslado"
    } else {
        datos.flujo.unwrap_or("operacion")
    };
    compra::asiento_operativo(
        db,
        contexto.empresa,
        usuario,
        id,
        datos.fecha,
        datos.concepto,
        lineas,
        ORIGEN_CONTABLE,
        &efectivo,
        Some(flujo),
        false,
    )
    .map_err(compatibilidad)?;
    Ok(())
}

fn aplicar(
    db: &mut Conexion,
    contexto: &Ambito,
    usuario: u64,
    datos: &Movimiento<'_>,
    cambios: &Partidas,
) -> Result<u64, Error> {
    let mut moneda = String::new();
    let mut filas = Vec::new();
    let fecha = db.sql("CAST(o.fecha AS CHAR)", "CAST(o.fecha AS TEXT)");
    let apertura = db.sql(
        "CAST(DATE(created_at - INTERVAL 5 HOUR) AS CHAR)",
        "CAST(DATE(created_at - INTERVAL '5 hours') AS TEXT)",
    );
    if let Some(id)=datos.tarjeta_debito.filter(|_|datos.reversa.is_none()){
        let tarjeta=cuentas::cuenta(db,contexto,id,true)?;
        if !tarjeta.activo || tarjeta.tipo!=TARJETA_DEBITO || tarjeta.id_cuenta_bancaria.is_none_or(|banco|!cambios.contains_key(&banco)){
            return Err(Error::Campo("id_cuenta","Selecciona una tarjeta de débito activa con su banco vinculado."));
        }
    }
    for (&id, &variacion) in cambios {
        let cuenta = cuentas::cuenta(db, contexto, id, true)?;
        if cuenta.tipo=="adquirente" && datos.reversa.is_none() {
            return Err(Error::Campo("id_cuenta","Los cobros y liquidaciones de adquirentes se registran desde Punto de venta."));
        }
        if (datos.compra.is_some() || datos.venta.is_some()) && (cuenta.moneda != "USD" || !matches!(cuenta.tipo.as_str(),"caja" | "banco" | TARJETA_CREDITO) || (datos.venta.is_some() && cuenta.tipo==TARJETA_CREDITO)) {
            return Err(Error::Campo("id_cuenta","Selecciona un medio de pago válido en USD de la sucursal activa."));
        }
        if cuenta.tipo==TARJETA_DEBITO {
            return Err(Error::Campo("id_cuenta","La tarjeta de débito se utiliza para egresos y pagos mediante su banco vinculado."));
        }
        if cuenta.tipo==TARJETA_CREDITO && datos.reversa.is_none() &&
            !(datos.tipo=="egreso" || datos.tipo=="transferencia" && variacion>0) {
            return Err(Error::Campo("id_cuenta","Usa la tarjeta de crédito para egresos o selecciona la tarjeta como destino de su pago."));
        }
        if cuenta.tipo==TARJETA_CREDITO && datos.flujo==Some("apertura") {
            return Err(Error::Campo("flujo_contable","El consumo o pago de la tarjeta no es una apertura."));
        }
        if !cuenta.activo {
            return Err(Error::Campo(
                "id_cuenta",
                "Todas las cuentas de la operación deben estar activas.",
            ));
        }
        if moneda.is_empty() {
            moneda.clone_from(&cuenta.moneda);
        }
        if moneda != cuenta.moneda {
            return Err(Error::Campo(
                "id_destino",
                "El origen y el destino deben usar la misma moneda.",
            ));
        }
        if datos.tipo == "deposito" && cuenta.tipo != if variacion < 0 { "caja" } else { "banco" } {
            return Err(Error::Campo(
                "id_cuenta",
                "El depósito debe salir de una caja e ingresar a una cuenta bancaria.",
            ));
        }
        if matches!(datos.tipo, "debito" | "credito") && cuenta.tipo != "banco" {
            return Err(Error::Campo(
                "id_cuenta",
                "Las notas bancarias requieren una cuenta bancaria.",
            ));
        }
        let variacion_saldo=if cuenta.tipo==TARJETA_CREDITO{-variacion}else{variacion};
        let saldo = cuenta
            .saldo
            .checked_add_signed(variacion_saldo)
            .filter(|saldo| *saldo <= cuentas::SALDO_MAXIMO)
            .ok_or_else(|| {
                Error::CampoDetallado(
                    "importe".into(),
                    if cuenta.tipo==TARJETA_CREDITO && variacion_saldo<0 {
                        format!("El pago supera la deuda registrada de la tarjeta {}.",cuenta.codigo)
                    } else {format!(
                        "La cuenta {} tiene saldo insuficiente o superaría el máximo admitido.",
                        cuenta.codigo
                    )},
                )
            })?;
        if cuenta.tipo==TARJETA_CREDITO && datos.reversa.is_none() && variacion_saldo>0 && cuenta.limite_credito.is_some_and(|limite|saldo>limite) {
            return Err(Error::Campo("importe","El consumo supera el cupo disponible de la tarjeta de crédito."));
        }
        let ultima: Option<String> = db.exec_first(format!("SELECT {fecha} FROM cb_asientos a JOIN cb_operaciones o
            ON o.id_empresa=a.id_empresa AND o.id=a.id_operacion WHERE a.id_empresa=? AND a.id_cuenta=? AND o.id_sucursal=?
            ORDER BY a.id DESC LIMIT 1"),(contexto.empresa,id,contexto.sucursal))?;
        if ultima.is_some_and(|ultima| datos.fecha < ultima.as_str()) {
            return Err(Error::Campo(
                "fecha",
                "La fecha debe ser igual o posterior al último movimiento.",
            ));
        }
        let cierre = if cuenta.tipo == "caja" {
            let (cierre,inicio): (u64,String) = db.exec_first(format!("SELECT id,{apertura} FROM cb_cierres
                WHERE id_empresa=? AND id_cuenta=? AND cerrado_at IS NULL ORDER BY id DESC LIMIT 1 FOR UPDATE"),
                (contexto.empresa,id))?.ok_or(Error::Conflicto("La caja debe estar abierta."))?;
            if datos.fecha < inicio.as_str() {
                return Err(Error::Campo(
                    "fecha",
                    "La fecha no puede ser anterior a la apertura de caja.",
                ));
            }
            Some(cierre)
        } else {
            None
        };
        filas.push((id, cierre, variacion, cuenta.saldo, saldo));
    }
    let huella = datos.reversa.is_none().then(|| huella(datos, cambios));
    let marca = marca(db);
    let valores = mysql::Params::Positional(vec![
        contexto.empresa.into(),
        contexto.sucursal.into(),
        datos.tipo.into(),
        datos.fecha.into(),
        moneda.as_str().into(),
        datos.importe.into(),
        datos.concepto.into(),
        datos.referencia.into(),
        datos.clave.as_deref().into(),
        huella.into(),
        datos.flujo.into(),
        datos.reversa.into(),
        datos.compra.into(),
        datos.venta.into(),
        datos.tarjeta_debito.into(),
        usuario.into(),
    ]);
    let id = insertar_id(db,&format!("INSERT INTO cb_operaciones
        (id_empresa,id_sucursal,tipo,fecha,moneda,importe,concepto,referencia,clave_operacion,huella,flujo_contable,
        id_reversa_de,id_factura_compra,id_factura_venta,id_tarjeta_debito,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),valores)?;
    for (cuenta, cierre, variacion, anterior, saldo) in filas {
        db.exec_drop("INSERT INTO cb_asientos (id_empresa,id_operacion,id_cuenta,id_cierre,variacion,saldo_anterior,saldo)
            VALUES (?,?,?,?,?,?,?)",(contexto.empresa,id,cuenta,cierre,variacion,anterior,saldo))?;
        db.exec_drop(
            &format!(
                "UPDATE cb_cuentas SET saldo=?,id_usuario_modificacion=?,updated_at={marca}
            WHERE id_empresa=? AND id_sucursal=? AND id=?"
            ),
            (saldo, usuario, contexto.empresa, contexto.sucursal, cuenta),
        )?;
    }
    contabilizar(db, contexto, usuario, id, datos, &moneda, cambios)?;
    Ok(id)
}

fn responder(
    json: bool,
    ruta: &str,
    id: u64,
    estado: StatusCode,
    mensaje: &'static str,
) -> Response {
    if json {
        (estado, Json(json!({"message":mensaje,"data":{"id":id}}))).into_response()
    } else {
        Redirect::to(ruta).into_response()
    }
}

pub(super) async fn crear(estado: Estado, clave: &str, request: Request) -> Response {
    let Some(seccion) = seccion(clave) else {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(seccion.permiso, "escribir"),
        true,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            let (id, nuevo) = registrar_operacion(db, &contexto, sesion.cuenta.usuario.id, seccion.clave, &datos)?;
            let (estado, mensaje) = if nuevo {
                (StatusCode::CREATED, "Registro guardado.")
            } else {
                (StatusCode::OK, "La operación ya estaba registrada.")
            };
            Ok(responder(sesion.json, seccion.ruta, id, estado, mensaje))
        },
    )
    .await
}

pub(super) fn registrar_operacion(db: &mut Conexion, contexto: &Ambito, usuario: u64, clave: &str, datos: &Value) -> Result<(u64,bool),Error> {
    let seccion=seccion(clave).ok_or(NO_ENCONTRADO)?;
    let (hoy, _) = fecha(db)?;
    let (mut movimiento, mut cambios) = entrada(seccion, datos, &hoy)?;
    db.escritura::<_, Error>(|db| {
        cuentas::bloquear_empresa(db, contexto)?;
        resolver_tarjeta_debito(db,contexto,&mut movimiento,&mut cambios)?;
        if movimiento.tipo=="transferencia" {
            let destino=cambios.iter().find(|(_,monto)|**monto>0).map(|(id,_)|*id).ok_or(Error::Base)?;
            let cuenta=cuentas::cuenta(db,contexto,destino,true)?;
            if cuenta.tipo==TARJETA_CREDITO {
                movimiento.flujo=Some(movimiento.flujo.unwrap_or("operacion"));
            } else {movimiento.flujo=None;}
        }
        if let Some(id) = repetida(db, contexto, &movimiento, &cambios)? {
            return Ok((id, false));
        }
        Ok((aplicar(db, contexto, usuario, &movimiento, &cambios)?, true))
    })
}

fn original(
    db: &mut Conexion,
    contexto: &Ambito,
    seccion: &Seccion,
    id: u64,
) -> Result<(u64, Option<u64>), Error> {
    let (tipo,importe,compra,venta): (String,u64,Option<u64>,Option<u64>) = db.exec_first(
        "SELECT tipo,importe,id_factura_compra,id_factura_venta FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id=?",
        (contexto.empresa,contexto.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    if !(tipo == seccion.tipo
        || seccion.tipo.is_empty() && matches!(tipo.as_str(), "ingreso" | "egreso" | "reversa"))
    {
        return Err(NO_ENCONTRADO);
    }
    if tipo == "reversa" {
        return Err(Error::Conflicto("Las reversiones quedan en el historial."));
    }
    if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_asientos l JOIN cb_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE l.id_empresa=? AND l.id_operacion=? AND c.tipo='adquirente')",(contexto.empresa,id))?.unwrap_or_default(){
        return Err(Error::Conflicto("Gestiona la reversión del cobro o la liquidación desde Adquirentes POS."));
    }
    if tipo=="ingreso" && let Some(venta)=venta {
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM cb_operaciones o WHERE o.id_empresa=? AND o.id_factura_venta=? AND o.tipo IN ('egreso','reembolso_pos','contracargo_pos') AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id))",(contexto.empresa,venta))?.unwrap_or_default(){
            return Err(Error::Conflicto("Revierte primero los reembolsos asociados a la factura antes de revertir un cobro."));
        }
    }
    if db.exec_first::<u64,_>("SELECT id FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id_reversa_de=?",
        (contexto.empresa,contexto.sucursal,id))?.is_some() {
        return Err(Error::Conflicto("La operación ya fue revertida."));
    }
    Ok((importe, compra))
}

async fn revertir(
    State(estado): State<Estado>,
    Path((clave, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (Some(seccion), Some(id)) = (seccion(&clave), id_documento(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(seccion.permiso,"actualizar"),true,move |db,sesion| {
        let contexto = ambito(db,&sesion)?;
        let reversa = revertir_operacion(db,&contexto,sesion.cuenta.usuario.id,&clave,id,&datos)?;
        Ok(responder(sesion.json,seccion.ruta,reversa,StatusCode::OK,"Cambio registrado."))
    }).await
}

pub(super) fn revertir_operacion(db:&mut Conexion,contexto:&Ambito,usuario:u64,clave:&str,id:u64,datos:&Value)->Result<u64,Error> {
    let seccion=seccion(clave).ok_or(NO_ENCONTRADO)?;
    let motivo = datos["motivo"].as_str().map(str::trim).filter(|s| !s.is_empty() && !s.contains('\0') && s.chars().count()<=250)
            .ok_or(Error::Campo("motivo","Indica un motivo de hasta 250 caracteres."))?;
        let (hoy,_) = fecha(db)?;
        db.escritura::<_,Error>(|db| {
            cuentas::bloquear_empresa(db,contexto)?;
            let (importe,compra) = original(db,contexto,seccion,id)?;
            let mut cambios = partidas(db,contexto,id)?;
            if cambios.is_empty() { return Err(Error::Conflicto("La operación carece de partidas para revertir.")); }
            for (&cuenta,variacion) in &mut cambios {
                cuentas::cuenta(db,contexto,cuenta,true)?;
                *variacion = variacion.checked_neg().ok_or(Error::Base)?;
            }
            if db.exec_first::<u64,_>("SELECT x.id FROM cb_lineas_extracto x JOIN cb_asientos a
                ON a.id_empresa=x.id_empresa AND a.id=x.id_asiento WHERE a.id_empresa=? AND a.id_operacion=? LIMIT 1",
                (contexto.empresa,id))?.is_some() {
                return Err(Error::Conflicto("Se debe desconciliar la operación antes de revertirla."));
            }
            let referencia = format!("Operación {id}");
            let tarjeta:Option<(u64,Option<u64>)>=db.exec_first("SELECT id,id_tarjeta_debito FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id=?",(contexto.empresa,contexto.sucursal,id))?;
            let movimiento = Movimiento { tipo:"reversa", fecha:&hoy, importe, concepto:motivo, referencia:Some(&referencia),
                flujo:None, clave:None, reversa:Some(id), compra, venta:None,tarjeta_debito:tarjeta.and_then(|r|r.1) };
            aplicar(db,contexto,usuario,&movimiento,&cambios)
        })
}

pub(in crate::modulos::comercial) fn revertir_adquirente(db:&mut Conexion,contexto:&Ambito,usuario:u64,id:u64,hoy:&str,motivo:&str)->Result<u64,Error>{
    let (tipo,importe):(String,u64)=db.exec_first("SELECT tipo,importe FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",(contexto.empresa,contexto.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    if !matches!(tipo.as_str(),"ingreso"|"liquidacion_pos"|"reembolso_pos"|"contracargo_pos"){return Err(NO_ENCONTRADO);}
    if let Some(previa)=db.exec_first::<u64,_>("SELECT id FROM cb_operaciones WHERE id_empresa=? AND id_sucursal=? AND id_reversa_de=?",(contexto.empresa,contexto.sucursal,id))?{return Ok(previa);}
    if db.exec_first::<u64,_>("SELECT x.id FROM cb_lineas_extracto x JOIN cb_asientos a ON a.id_empresa=x.id_empresa AND a.id=x.id_asiento WHERE a.id_empresa=? AND a.id_operacion=? LIMIT 1",(contexto.empresa,id))?.is_some(){return Err(Error::Conflicto("Desconcilia primero el abono bancario antes de revertir la liquidación."));}
    let mut cambios=partidas(db,contexto,id)?;
    if cambios.is_empty(){return Err(Error::Conflicto("La operación carece de movimientos de origen."));}
    for variacion in cambios.values_mut(){*variacion=variacion.checked_neg().ok_or(Error::Base)?;}
    let referencia=format!("Adquirente · Operación {id}");
    let movimiento=Movimiento{tipo:"reversa",fecha:hoy,importe,concepto:motivo,referencia:Some(&referencia),flujo:None,clave:None,reversa:Some(id),compra:None,venta:None,tarjeta_debito:None};
    aplicar(db,contexto,usuario,&movimiento,&cambios)
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, tipo)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(seccion) = seccion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    cuentas::opciones(estado, headers, tipo, query, seccion.permiso).await
}

async fn formulario_alta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    let Some(seccion) = seccion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(seccion.permiso,"escribir"),false,move |db,sesion| {
        let (hoy,_) = fecha(db)?;
        let clave = cobro::clave_nueva().map_err(compatibilidad)?;
        let mut campos = cuentas::selector_cuenta(seccion.ruta,seccion.cuentas,
            if seccion.destino.is_some() {"Cuenta de origen"} else {"Cuenta o tarjeta"});
        if seccion.tipo.is_empty() {
            campos=campos.replace("data-select2-url=", "data-select2-filtro=\"tipo\" data-select2-url=");
        }
        if let Some(tipo) = seccion.destino {
            campos.push_str(&cuentas::selector(seccion.ruta,tipo,"Cuenta de destino","id_destino"));
        } else if seccion.tipo.is_empty() {
            campos.push_str(r#"<div class="col-sm-6"><label for="cb-tipo" class="form-label">Tipo</label>
                <select id="cb-tipo" name="tipo" class="form-select" data-select2-notificar data-cb-movimiento-tipo required>
                <option value="ingreso">Ingreso</option><option value="egreso">Egreso</option></select></div>"#);
        }
        campos.push_str(&format!(r#"<input type="hidden" name="clave_operacion" value="{clave}">
            <div class="col-sm-6"><label for="cb-fecha" class="form-label">Fecha</label><input id="cb-fecha" name="fecha"
            type="date" class="form-control" value="{}" required></div><div class="col-sm-6">
            <label for="cb-importe" class="form-label">Importe</label><input id="cb-importe" name="importe" class="form-control"
            type="number" min="0.01" max="1000000000" step="0.01" required></div>
            <div class="col-12"><label for="cb-concepto" class="form-label">Concepto</label>
            <input id="cb-concepto" name="concepto" maxlength="250" class="form-control" required></div>
            <div class="col-12"><label for="cb-referencia" class="form-label">Referencia</label>
            <input id="cb-referencia" name="referencia" maxlength="120" class="form-control"></div>"#,e(&hoy)));
        if seccion.tipo.is_empty() {
            campos.push_str(r#"<div class="col-sm-6"><label for="cb-flujo" class="form-label">Actividad contable</label>
                <select id="cb-flujo" name="flujo_contable" class="form-select">
                <option value="">Operación (predeterminada)</option><option value="inversion">Inversión</option>
                <option value="financiacion">Financiación</option><option value="apertura">Saldos iniciales</option></select></div>"#);
        } else if seccion.tipo=="transferencia" {
            campos.push_str(r#"<div class="col-sm-6"><label for="cb-flujo" class="form-label">Actividad del pago a tarjeta</label>
                <select id="cb-flujo" name="flujo_contable" class="form-select">
                <option value="operacion">Operación (predeterminada)</option><option value="inversion">Inversión</option>
                <option value="financiacion">Financiación</option></select>
                <div class="form-text">Para pagar una tarjeta de crédito, selecciónala como destino. Este campo clasifica ese pago.</div></div>"#);
        }
        let html = cuentas::formulario(seccion.alta,seccion.ruta,seccion.ruta,&campos,"Guardar",None);
        sesion.pagina(db,seccion.alta,seccion.permiso,&html)
    }).await
}

async fn formulario_reversion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
) -> Response {
    let (Some(seccion), Some(id)) = (seccion(&clave), id_documento(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(seccion.permiso,"actualizar"),false,move |db,sesion| {
        let contexto = ambito(db,&sesion)?;
        original(db,&contexto,seccion,id)?;
        let campos = r#"<div class="col-12"><p class="text-body-secondary">Se registrará una operación inversa y se conservará la original.</p>
            <label for="cb-motivo" class="form-label">Motivo</label><textarea id="cb-motivo" name="motivo"
            class="form-control" maxlength="250" rows="3" required></textarea></div>"#;
        let ruta = seccion.ruta;
        let html = cuentas::formulario("Revertir operación",ruta,&format!("{ruta}/{id}/revertir"),campos,"Confirmar",None);
        sesion.pagina(db,"Revertir operación",seccion.permiso,&html)
    }).await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_partidas_signos_y_destinos() {
        let mut datos = json!({"id_cuenta":8,"id_destino":3,"fecha":"2026-12-06","importe":"2.51","concepto":"Depósito / Caja"});
        let depositos = seccion("depositos").unwrap();
        let (movimiento, cambios) = entrada(depositos, &datos, "2026-12-06").unwrap();
        assert_eq!(movimiento.tipo, "deposito");
        assert_eq!(cambios, BTreeMap::from([(3, 251), (8, -251)]));
        assert_eq!(
            huella(&movimiento, &cambios),
            "487982260f8255361b00d31314f2aa7d8a66532fe9c75bf0e168024ff542aabf"
        );
        datos["id_destino"] = json!(8);
        assert!(matches!(
            entrada(depositos, &datos, "2026-12-06"),
            Err(Error::Campo("id_destino", _))
        ));
        datos["tipo"] = json!("ingreso");
        let (_, cambios) = entrada(seccion("movimientos").unwrap(), &datos, "2026-12-06").unwrap();
        assert_eq!(cambios, BTreeMap::from([(8, 251)]));
        assert!(matches!(
            entrada(depositos, &datos, "2026-12-05"),
            Err(Error::Campo("fecha", _))
        ));
    }
}
