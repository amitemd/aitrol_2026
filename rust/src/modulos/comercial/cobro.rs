use std::collections::BTreeMap;

use mysql::{Params, Value as SqlValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::{
        configuracion::persistencia::marca, empresas::insertar_id, panel::infraestructura::existe,
    },
    persistencia::{Conexion, Consulta},
};

use super::{
    compra::{Error, bloquear_contexto, campo, id_regla, importe, publicar_cobro, requerido},
    dominio::{Ambito, CarteraVenta, Documento, DatosAcciones},
};

pub(super) fn cartera(
    db: &mut Conexion,
    ambito: &Ambito,
    ids: &[u64],
) -> mysql::Result<BTreeMap<u64, CarteraVenta>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let marcas = vec!["?"; ids.len()].join(",");
    let valores = || {
        Params::Positional(
            [ambito.empresa, ambito.sucursal]
                .into_iter()
                .chain(ids.iter().copied())
                .map(SqlValue::from)
                .collect(),
        )
    };
    let entero = db.sql("SIGNED", "BIGINT");
    let aplicada = super::nota_credito::aplicada_sql(db,"n");
    let debito_aplicado = super::nota_debito::aplicada_sql(db,"n");
    let ajustes: Vec<(u64,i64,u64)> = db.exec(format!("SELECT id_documento_origen,
        CAST(SUM(CASE WHEN tipo='notas-debito' THEN CAST(total AS {entero}) ELSE -CAST(total AS {entero}) END) AS {entero}),
        CAST(SUM(CASE WHEN tipo='notas-credito' THEN total ELSE 0 END) AS {entero})
        FROM com_documentos n WHERE id_empresa=? AND id_sucursal=? AND id_documento_origen IN ({marcas})
          AND modulo='ventas' AND tipo IN ('notas-debito','notas-credito','retenciones') AND anulado_at IS NULL
          AND (tipo<>'notas-credito' OR {aplicada})
          AND (tipo<>'notas-debito' OR {debito_aplicado})
        GROUP BY id_documento_origen"),valores())?;
    let mut cartera: BTreeMap<_, _> = ajustes
        .into_iter()
        .map(|(id, ajuste_documentos, acreditado)| (id, CarteraVenta { ajuste_documentos, acreditado, cobrado: 0 }))
        .collect();
    if existe(db, "cb_operaciones", Some("id_sucursal"))? {
        let cobros:Vec<(u64,u64)>=db.exec(format!("SELECT op.id_factura_venta,CAST(SUM(CASE WHEN op.tipo='ingreso' THEN CAST(op.importe AS {entero}) ELSE -CAST(op.importe AS {entero}) END) AS {entero})
            FROM cb_operaciones op WHERE op.id_empresa=? AND op.id_sucursal=? AND op.id_factura_venta IN ({marcas}) AND op.tipo IN ('ingreso','egreso','reembolso_pos','contracargo_pos')
            AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=op.id_empresa AND r.id_reversa_de=op.id)
            GROUP BY op.id_factura_venta"),valores())?;
        for (id, importe) in cobros {
            cartera.entry(id).or_default().cobrado = importe;
        }
    }
    Ok(cartera)
}

pub(super) fn cuentas(
    db: &mut Conexion,
    ambito: &Ambito,
) -> mysql::Result<Vec<(u64, String, String)>> {
    db.exec(
        "SELECT id,codigo,nombre FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND activo
        AND tipo IN ('caja','banco') AND moneda='USD' ORDER BY codigo,id",
        (ambito.empresa, ambito.sucursal),
    )
}

pub(super) fn clave_nueva() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| Error::Conflicto("No se pudo preparar una referencia de operación."))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hexadecimal = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hexadecimal[..8],
        &hexadecimal[8..12],
        &hexadecimal[12..16],
        &hexadecimal[16..20],
        &hexadecimal[20..]
    ))
}

pub(super) fn documento_cobrable(db:&mut Conexion,ambito:&Ambito,id:u64,hoy:&str)->Result<Option<Documento>,Error>{
    let fecha=db.sql("CAST(d.fecha AS CHAR)","CAST(d.fecha AS TEXT)");
    let fila:Option<(String,String,String,u64,u64,u64,bool,bool)>=db.exec_first(format!("SELECT d.numero,{fecha},d.tercero,d.subtotal,d.impuesto,d.total,d.anulado_at IS NOT NULL,EXISTS(SELECT 1 FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='comercial.documento' AND a.id_origen=d.id AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id)) FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo IN ('documentos','saldos-iniciales') AND d.id=?"),(ambito.empresa,ambito.sucursal,id))?;
    let Some((numero,fecha,tercero,subtotal,impuesto,total,anulado,asiento))=fila else{return Ok(None);};
    if anulado {return Err(Error::Conflicto("La factura está anulada."));}
    if !asiento {return Err(Error::Conflicto("Contabiliza la factura antes de registrar el cobro."));}
    if fecha.as_str()>hoy {return Err(Error::Conflicto("La fecha de emisión de la factura es posterior a hoy."));}
    let acciones=DatosAcciones{cartera:cartera(db,ambito,&[id])?.remove(&id).unwrap_or_default(),..Default::default()};
    Ok(Some(Documento{id,numero,fecha,tercero,subtotal,impuesto,total,anulado,acciones}))
}

pub(super) fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    documento: u64,
    usuario: u64,
    hoy: &str,
    datos: &Value,
) -> Result<Option<u64>, Error> {
    db.escritura(|db|guardar_en_transaccion(db,ambito,documento,usuario,hoy,datos))
}

pub(super) fn guardar_en_transaccion(
    db:&mut Conexion,ambito:&Ambito,documento:u64,usuario:u64,hoy:&str,datos:&Value,
)->Result<Option<u64>,Error>{
    guardar_pos_en_transaccion(db,ambito,documento,usuario,hoy,datos,false)
}

pub(super) fn guardar_pos_en_transaccion(
    db:&mut Conexion,ambito:&Ambito,documento:u64,usuario:u64,hoy:&str,datos:&Value,adquirente:bool,
)->Result<Option<u64>,Error>{
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("importe", "Completa los datos del cobro."))?;
    let cuenta = importe(datos, "id_cuenta", 0, 1, i64::MAX as u64, false)?.unwrap();
    let monto = importe(datos, "importe", 2, 1, 10_000_000_000, false)?.unwrap();
    let fecha = requerido(datos, "fecha", 10)?;
    let referencia = requerido(datos, "referencia", 120)?;
    let clave = requerido(datos, "clave_operacion", 36)?.to_ascii_lowercase();
    if !crate::modulos::configuracion::importaciones::uuid_valido(&clave) {
        return Err(campo(
            "clave_operacion",
            "Abre nuevamente el formulario de cobro.",
        ));
    }
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy {
        return Err(campo(
            "fecha",
            "Elige una fecha válida hasta el día de hoy.",
        ));
    }
    {
        bloquear_contexto(db,ambito)?;
        let empresa=ambito.empresa;
        let sucursal=ambito.sucursal;
        let fecha_sql=db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let factura:Option<(String,String,u64,bool)>=db.exec_first(format!("SELECT numero,{fecha_sql},total,anulado_at IS NOT NULL
             FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo IN ('documentos','saldos-iniciales')
             FOR UPDATE"),(empresa,sucursal,documento))?;
        let Some((numero,fecha_factura,total,anulada))=factura else {return Ok(None);};
        if anulada {return Err(Error::Conflicto("La factura está anulada."));}
        let existente:Option<(u64,Option<u64>,Option<u64>,String,String,u64,Option<String>,Option<u64>)>=db.exec_first(
            format!("SELECT o.id,o.id_sucursal,o.id_factura_venta,o.tipo,{},o.importe,o.referencia,a.id_cuenta FROM cb_operaciones o
            LEFT JOIN cb_asientos a ON a.id_empresa=o.id_empresa AND a.id_operacion=o.id
            WHERE o.id_empresa=? AND o.clave_operacion=? ORDER BY a.id LIMIT 1",
                db.sql("CAST(o.fecha AS CHAR)","CAST(o.fecha AS TEXT)")),(empresa,&clave))?;
        if let Some((id,suc,origen,tipo,dia,importe,referencia_anterior,destino))=existente {
            if suc==Some(sucursal) && origen==Some(documento) && tipo=="ingreso" && dia==fecha
                && importe==monto && referencia_anterior.as_deref()==Some(referencia) && destino==Some(cuenta) {
                return Ok(Some(id));
            }
            return Err(Error::Conflicto("La referencia de operación corresponde a otro movimiento."));
        }
        if fecha < fecha_factura.as_str() {
            return Err(campo("fecha","El cobro debe tener fecha igual o posterior a la factura."));
        }
        let saldo = cartera(db, ambito, &[documento])?.remove(&documento).unwrap_or_default().saldo(total);
        if i128::from(monto) > saldo {
            return Err(campo("importe","El cobro supera el saldo pendiente de la factura."));
        }
        let destino:Option<(String,u64)>=db.exec_first("SELECT tipo,saldo FROM cb_cuentas WHERE id_empresa=?
            AND id_sucursal=? AND id=? AND activo AND moneda='USD' AND (tipo IN ('caja','banco') OR (? AND tipo='adquirente')) FOR UPDATE",
            (empresa,sucursal,cuenta,adquirente))?;
        let (tipo,saldo)=destino.ok_or_else(||campo("id_cuenta","Selecciona un medio de cobro activo en USD de la sucursal."))?;
        if adquirente != (tipo=="adquirente") {return Err(campo("id_cuenta","Selecciona el adquirente confirmado para este cobro."));}
        let saldo_nuevo=saldo.checked_add(monto).filter(|s|*s<=100_000_000_000)
            .ok_or_else(||campo("importe","El saldo de la cuenta superaría el máximo admitido."))?;
        let fecha_mov=db.sql("CAST(o.fecha AS CHAR)","CAST(o.fecha AS TEXT)");
        let ultima:Option<String>=db.exec_first(format!("SELECT {fecha_mov} FROM cb_asientos a JOIN cb_operaciones o
            ON o.id_empresa=a.id_empresa AND o.id=a.id_operacion WHERE a.id_empresa=? AND a.id_cuenta=? ORDER BY a.id DESC LIMIT 1"),
            (empresa,cuenta))?;
        if ultima.is_some_and(|ultima| fecha<ultima.as_str()) {
            return Err(campo("fecha","El cobro debe tener fecha igual o posterior al último movimiento de la cuenta."));
        }
        let mut cierre=None;
        if tipo=="caja" {
            let apertura=db.sql("DATE_FORMAT(created_at - INTERVAL 5 HOUR,'%Y-%m-%d')","to_char(created_at - INTERVAL '5 hours','YYYY-MM-DD')");
            let (id,inicio):(u64,String)=db.exec_first(format!("SELECT id,{apertura} FROM cb_cierres
                WHERE id_empresa=? AND id_cuenta=? AND cerrado_at IS NULL ORDER BY id DESC LIMIT 1 FOR UPDATE"),(empresa,cuenta))?
                .ok_or(Error::Conflicto("Abre la caja antes de registrar el cobro."))?;
            if fecha<inicio.as_str() {return Err(campo("fecha","El cobro no puede ser anterior a la apertura de caja."));}
            cierre=Some(id);
        }
        let inicio=db.sql("CAST(fecha_inicio AS CHAR)","CAST(fecha_inicio AS TEXT)");
        let config:Option<(String,String)>=db.exec_first(format!("SELECT reglas,tesoreria FROM co_integraciones
            WHERE id_empresa=? AND activa AND {inicio} IS NOT NULL AND fecha_inicio<=? FOR UPDATE"),(empresa,fecha))?;
        let (reglas,tesoreria)=config.ok_or_else(||campo("contabilidad","Activa la contabilización automática para la fecha del cobro."))?;
        let reglas:Value=serde_json::from_str(&reglas).unwrap_or_default();
        let tesoreria:Value=serde_json::from_str(&tesoreria).unwrap_or_default();
        let cliente=id_regla(&reglas["clientes"]).ok_or_else(||campo("contabilidad","Configura la cuenta por cobrar de clientes."))?;
        let efectivo=id_regla(&tesoreria[cuenta.to_string()]).ok_or_else(||campo("contabilidad","Configura la cuenta contable de la caja o banco."))?;
        let partida:Option<u64>=db.exec_first("SELECT l.id FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            WHERE a.id_empresa=? AND a.id_origen=? AND a.origen='comercial.documento' AND l.id_cuenta=? AND l.debe>0
            AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id) LIMIT 1",
            (empresa,documento,cliente))?;
        if partida.is_none() {
            return Err(campo("contabilidad","Genera el asiento de la factura y verifica su cuenta por cobrar antes de registrar el cobro."));
        }
        let huella=format!("{:x}",Sha256::digest(json!([documento,cuenta,fecha,monto,referencia]).to_string()));
        let concepto=format!("Cobro de factura {numero}");
        let marca=marca(db);
        let operacion=insertar_id(db,&format!("INSERT INTO cb_operaciones
            (id_empresa,id_sucursal,tipo,fecha,moneda,importe,concepto,referencia,clave_operacion,huella,id_factura_venta,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,'ingreso',?,'USD',?,?,?,?,?,?,?,{marca},{marca})"),
            (empresa,sucursal,fecha,monto,&concepto,referencia,&clave,huella,documento,usuario))?;
        db.exec_drop("INSERT INTO cb_asientos (id_empresa,id_operacion,id_cuenta,id_cierre,variacion,saldo_anterior,saldo)
            VALUES (?,?,?,?,?,?,?)",(empresa,operacion,cuenta,cierre,monto,saldo,saldo_nuevo))?;
        db.exec_drop(&format!("UPDATE cb_cuentas SET saldo=?,id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
            (saldo_nuevo,usuario,empresa,cuenta))?;
        if adquirente {
            super::compra::asiento_operativo(db,empresa,usuario,operacion,fecha,&concepto,
                vec![(efectivo,monto,0),(cliente,0,monto)],"tesoreria.operacion",&[],None,true)?;
        } else {
            publicar_cobro(db,empresa,usuario,operacion,fecha,&concepto,monto,efectivo,cliente)?;
        }
        Ok(Some(operacion))
    }
}
