use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::existencias;
use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra},
        configuracion::{
            administracion::{Error, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

#[derive(Clone, Copy)]
pub(super) struct Contexto {
    pub empresa: u64,
    pub sucursal: u64,
    pub usuario: u64,
}

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const CLAVE: Error = Error::Conflicto("La referencia de operación ya corresponde a otra acción.");

pub(super) fn id(d: &Value, campo: &'static str) -> Result<u64, Error> {
    entero(&d[campo])
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .ok_or(Error::Campo(campo, "Selecciona una opción válida."))
}

pub(super) fn texto<'a>(d: &'a Value, campo: &'static str, max: usize) -> Result<&'a str, Error> {
    opcional(&d[campo], campo, max)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

pub(super) fn cantidad(d: &Value) -> Result<u64, Error> {
    compra::numero(d.get("cantidad"), 3)
        .filter(|c| *c > 0 && *c <= 1_000_000_000)
        .ok_or(Error::Campo(
            "cantidad",
            "Ingresa una cantidad positiva de hasta tres decimales.",
        ))
}

pub(super) fn clave(d: &Value) -> Result<&str, Error> {
    texto(d, "clave_operacion", 36).and_then(|c| {
        if uuid_valido(c) {
            Ok(c)
        } else {
            Err(Error::Campo(
                "clave_operacion",
                "Abre nuevamente el formulario.",
            ))
        }
    })
}

pub(super) fn huella(d: Value) -> String {
    format!("{:x}", Sha256::digest(d.to_string().as_bytes()))
}

pub(super) fn producto(db: &mut Conexion, c: Contexto, id: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto' FOR UPDATE",(c.empresa,id))?.is_none(){
        return Err(Error::Campo("id_producto","Selecciona un producto inventariable activo."));
    }
    Ok(())
}

pub(super) fn bodega(db: &mut Conexion, c: Contexto, id: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo FOR UPDATE",(c.empresa,c.sucursal,id))?.is_none(){
        return Err(Error::Campo("id_bodega","Selecciona una bodega activa de la sucursal."));
    }
    Ok(())
}

fn ubicacion(db: &mut Conexion, c: Contexto, bodega: u64, id: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND id=? AND activa FOR UPDATE",(c.empresa,bodega,id))?.is_none(){
        return Err(Error::Campo("id_ubicacion","Selecciona una ubicación activa de la bodega."));
    }
    Ok(())
}

pub(super) fn activar(db: &mut Conexion, c: Contexto, d: &Value) -> Result<(u64, bool), Error> {
    let id = id(d, "id_producto")?;
    let modo = texto(d, "modo", 15)?;
    if !matches!(modo, "ubicacion" | "lote" | "serie") {
        return Err(Error::Campo("modo", "Selecciona el tipo de trazabilidad."));
    }
    transaccion_empresa(db, c.empresa, |db| {
        producto(db, c, id)?;
        if let Some(previo) =
            existencias::modo(db, c.empresa, id).map_err(compatibilidad_contable)?
        {
            return if previo == modo {
                Ok((id, false))
            } else {
                Err(Error::Conflicto(
                    "El producto ya tiene un método de trazabilidad activo.",
                ))
            };
        }
        let stocks:Vec<(u64,u64)>=db.exec("SELECT id_bodega,cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND cantidad>0 ORDER BY id_bodega FOR UPDATE",(c.empresa,id))?;
        if modo == "serie" && stocks.iter().any(|(_, cantidad)| cantidad % 1000 != 0) {
            return Err(Error::Campo(
                "modo",
                "La trazabilidad por serie requiere existencias en unidades enteras.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("INSERT INTO inv_wms_productos (id_empresa,id_producto,modo,creado_por,created_at,updated_at) VALUES (?,?,?,?,{marca},{marca})"),(c.empresa,id,modo,c.usuario))?;
        for (bodega, cantidad) in stocks {
            existencias::pendiente(
                db, c.empresa, c.usuario, id, bodega, None, None, None, cantidad, "apertura",
            )
            .map_err(compatibilidad_contable)?;
        }
        Ok((id, true))
    })
}

pub(super) fn crear_ubicacion(
    db: &mut Conexion,
    c: Contexto,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let id_bodega = id(d, "id_bodega")?;
    let codigo = texto(d, "codigo", 60)?.to_uppercase();
    let nombre = texto(d, "nombre", 120)?;
    let tipo = texto(d, "tipo", 20)?;
    if !matches!(tipo, "almacen" | "recepcion" | "preparacion" | "cuarentena") {
        return Err(Error::Campo("tipo", "Selecciona un tipo de ubicación."));
    }
    transaccion_empresa(db, c.empresa, |db| {
        bodega(db, c, id_bodega)?;
        if let Some((id,n,t))=db.exec_first::<(u64,String,String),_>("SELECT id,nombre,tipo FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND codigo=?",(c.empresa,id_bodega,&codigo))?{
            return if n==nombre&&t==tipo{Ok((id,false))}else{Err(Error::Campo("codigo","Ya existe este código en la bodega."))};
        }
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_wms_ubicaciones (id_empresa,id_bodega,codigo,nombre,tipo,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,{marca},{marca})"
            ),
            (c.empresa, id_bodega, codigo, nombre, tipo, c.usuario),
        )?;
        Ok((id, true))
    })
}

pub(super) fn saldo_total(
    db: &mut Conexion,
    c: Contexto,
    producto: u64,
    bodega: u64,
) -> Result<u64, Error> {
    let saldo=db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=? FOR UPDATE",(c.empresa,producto,bodega))?.unwrap_or(0);
    let fisico = existencias::saldo_fisico(db, c.empresa, producto, bodega)
        .map_err(compatibilidad_contable)?;
    if saldo != fisico {
        return Err(Error::Conflicto(
            "La existencia física no coincide con el kárdex. Revisa la conciliación.",
        ));
    }
    Ok(saldo)
}

fn clave_previa(
    db: &mut Conexion,
    c: Contexto,
    clave: &str,
    huella: &str,
) -> Result<Option<u64>, Error> {
    let uuid = db.sql("?", "CAST(? AS UUID)");
    let anterior: Option<(u64, String, Option<u64>)> = db.exec_first(
        format!(
            "SELECT v.id,v.huella,b.id_sucursal FROM inv_wms_movimientos v
        LEFT JOIN inv_wms_existencias e ON e.id_empresa=v.id_empresa AND e.id=v.id_existencia
        LEFT JOIN inv_wms_pendientes p ON p.id_empresa=v.id_empresa AND p.id=v.id_pendiente
        JOIN inv_bodegas b ON b.id_empresa=v.id_empresa AND b.id=COALESCE(e.id_bodega,p.id_bodega)
        WHERE v.id_empresa=? AND v.clave_operacion={uuid}"
        ),
        (c.empresa, clave),
    )?;
    match anterior {
        Some((id, h, Some(s))) if h == huella && s == c.sucursal => Ok(Some(id)),
        Some(_) => Err(CLAVE),
        None => Ok(None),
    }
}

fn traza(
    db: &mut Conexion,
    c: Contexto,
    producto: u64,
    modo: &str,
    pendiente: u64,
    conocida: Option<u64>,
    d: &Value,
    cantidad: u64,
) -> Result<u64, Error> {
    let codigo = if modo == "ubicacion" {
        "SIN LOTE".to_owned()
    } else {
        texto(d, "codigo", 120)?.to_uppercase()
    };
    let caducidad = opcional(&d["caducidad"], "caducidad", 10)?;
    if caducidad.is_some_and(|f| !aitrol::fiscal::fecha_iso_valida(f))
        || (modo == "ubicacion" && caducidad.is_some())
    {
        return Err(Error::Campo(
            "caducidad",
            "Indica una caducidad válida para el lote o serie.",
        ));
    }
    let fecha = db.sql("CAST(caducidad AS CHAR)", "CAST(caducidad AS TEXT)");
    let id=if let Some(traza)=conocida{
        let (codigo_real,caducidad_real):(String,Option<String>)=db.exec_first(format!("SELECT codigo,{fecha} FROM inv_wms_trazas WHERE id_empresa=? AND id_producto=? AND id=? FOR UPDATE"),(c.empresa,producto,traza))?.ok_or(NO_ENCONTRADO)?;
        if codigo!=codigo_real || (caducidad.is_some()&&caducidad_real.as_deref()!=caducidad){return Err(Error::Campo("codigo","Usa el código y caducidad del lote o serie de origen."));}
        traza
    }else if let Some((id,fecha_real))=db.exec_first::<(u64,Option<String>),_>(format!("SELECT id,{fecha} FROM inv_wms_trazas WHERE id_empresa=? AND id_producto=? AND codigo=? FOR UPDATE"),(c.empresa,producto,&codigo))?{
        if fecha_real.as_deref()!=caducidad{return Err(Error::Campo("caducidad","El lote o serie ya tiene otra fecha de caducidad registrada."));}
        id
    }else{
        let marca=marca(db);
        let parametro=db.sql("?","CAST(? AS DATE)");
        insertar_id(db,&format!("INSERT INTO inv_wms_trazas (id_empresa,id_producto,codigo,caducidad,creado_por,created_at,updated_at) VALUES (?,?,?,{parametro},?,{marca},{marca})"),(c.empresa,producto,codigo,caducidad,c.usuario))?
    };
    if modo == "serie" {
        if cantidad != 1000 {
            return Err(Error::Campo(
                "cantidad",
                "Asigna exactamente una unidad por número de serie.",
            ));
        }
        let ocupacion:u64=db.exec_first("SELECT COALESCE((SELECT SUM(cantidad) FROM inv_wms_existencias WHERE id_empresa=? AND id_producto=? AND id_traza=?),0)
            + COALESCE((SELECT SUM(saldo) FROM inv_wms_pendientes WHERE id_empresa=? AND id_producto=? AND id_traza=? AND id<>?),0)",
            (c.empresa,producto,id,c.empresa,producto,id,pendiente))?.unwrap_or(0);
        if ocupacion > 0 {
            return Err(Error::Campo(
                "codigo",
                "El número de serie ya se encuentra en una bodega o traslado.",
            ));
        }
    }
    Ok(id)
}

fn agregar_existencia(
    db: &mut Conexion,
    c: Contexto,
    pendiente: u64,
    producto: u64,
    bodega: u64,
    ubicacion: u64,
    traza: u64,
    cantidad: u64,
) -> Result<u64, Error> {
    let anterior:Option<u64>=db.exec_first("SELECT id FROM inv_wms_existencias WHERE id_empresa=? AND id_pendiente=? AND id_ubicacion=? AND id_traza=? FOR UPDATE",(c.empresa,pendiente,ubicacion,traza))?;
    let marca = marca(db);
    if let Some(id) = anterior {
        db.exec_drop(&format!("UPDATE inv_wms_existencias SET cantidad=cantidad+?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,id))?;
        Ok(id)
    } else {
        Ok(insertar_id(db,&format!("INSERT INTO inv_wms_existencias (id_empresa,id_producto,id_bodega,id_ubicacion,id_traza,id_pendiente,cantidad,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,{marca},{marca})"),(c.empresa,producto,bodega,ubicacion,traza,pendiente,cantidad))?)
    }
}

pub(super) fn asignar(
    db: &mut Conexion,
    c: Contexto,
    pendiente: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let ubicacion_id = id(d, "id_ubicacion")?;
    let cantidad = cantidad(d)?;
    let clave = clave(d)?;
    let codigo = opcional(&d["codigo"], "codigo", 120)?
        .unwrap_or("")
        .to_uppercase();
    let caducidad = opcional(&d["caducidad"], "caducidad", 10)?;
    let huella = huella(json!([
        "asignar",
        pendiente,
        ubicacion_id,
        cantidad,
        codigo,
        caducidad
    ]));
    transaccion_empresa(db, c.empresa, |db| {
        if let Some(id) = clave_previa(db, c, clave, &huella)? {
            return Ok((id, false));
        }
        let (producto,id_bodega,conocida,operacion,saldo,modo):(u64,u64,Option<u64>,Option<u64>,u64,String)=db.exec_first("SELECT p.id_producto,p.id_bodega,p.id_traza,p.id_operacion,p.saldo,w.modo
            FROM inv_wms_pendientes p JOIN inv_bodegas b ON b.id_empresa=p.id_empresa AND b.id=p.id_bodega
            JOIN inv_wms_productos w ON w.id_empresa=p.id_empresa AND w.id_producto=p.id_producto
            WHERE p.id_empresa=? AND b.id_sucursal=? AND p.id=? FOR UPDATE",(c.empresa,c.sucursal,pendiente))?.ok_or(NO_ENCONTRADO)?;
        if cantidad > saldo {
            return Err(Error::Campo(
                "cantidad",
                "La cantidad supera el saldo pendiente de ubicar.",
            ));
        }
        if let Some(operacion) = operacion {
            let en_transito:Option<u64>=db.exec_first("SELECT id FROM inv_operaciones WHERE id_empresa=? AND id=? AND tipo='transferencia' AND id_traslado_original IS NULL AND recibido_at IS NULL",(c.empresa,operacion))?;
            if en_transito.is_some() {
                return Err(Error::Conflicto(
                    "Confirma la recepción del traslado antes de ubicar sus unidades.",
                ));
            }
            let novedad:Option<u64>=db.exec_first("SELECT id FROM inv_operaciones WHERE id_empresa=? AND id=? AND tipo='transferencia' AND estado_recepcion='con_novedades'",(c.empresa,operacion))?;
            if novedad.is_some() && db.exec_first::<u64,_>("SELECT id FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND id=? AND tipo='cuarentena' AND activa",(c.empresa,id_bodega,ubicacion_id))?.is_none(){
                return Err(Error::Campo("id_ubicacion","Ubica en cuarentena las unidades recibidas con novedades hasta revisar su estado."));
            }
        }
        saldo_total(db, c, producto, id_bodega)?;
        bodega(db, c, id_bodega)?;
        ubicacion(db, c, id_bodega, ubicacion_id)?;
        let traza = traza(db, c, producto, &modo, pendiente, conocida, d, cantidad)?;
        let existencia = agregar_existencia(
            db,
            c,
            pendiente,
            producto,
            id_bodega,
            ubicacion_id,
            traza,
            cantidad,
        )?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_pendientes SET saldo=saldo-?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,pendiente))?;
        let registro = existencias::evento(
            db,
            c.empresa,
            c.usuario,
            Some(existencia),
            Some(pendiente),
            operacion,
            None,
            cantidad as i64,
            "ubicacion",
            "Identificación y ubicación del ingreso",
            Some((clave, &huella)),
        )
        .map_err(compatibilidad_contable)?;
        saldo_total(db, c, producto, id_bodega)?;
        Ok((registro, true))
    })
}

pub(super) fn trasladar(
    db: &mut Conexion,
    c: Contexto,
    existencia: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let destino = id(d, "id_ubicacion")?;
    let cantidad = cantidad(d)?;
    let clave = clave(d)?;
    let motivo = texto(d, "motivo", 250)?;
    let huella = huella(json!(["trasladar", existencia, destino, cantidad, motivo]));
    transaccion_empresa(db, c.empresa, |db| {
        if let Some(id) = clave_previa(db, c, clave, &huella)? {
            return Ok((id, false));
        }
        let (producto,bodega_id,origen,traza,pendiente,saldo):(u64,u64,u64,u64,u64,u64)=db.exec_first("SELECT e.id_producto,e.id_bodega,e.id_ubicacion,e.id_traza,e.id_pendiente,e.cantidad
            FROM inv_wms_existencias e JOIN inv_bodegas b ON b.id_empresa=e.id_empresa AND b.id=e.id_bodega
            WHERE e.id_empresa=? AND b.id_sucursal=? AND e.id=? FOR UPDATE",(c.empresa,c.sucursal,existencia))?.ok_or(NO_ENCONTRADO)?;
        if origen == destino {
            return Err(Error::Campo(
                "id_ubicacion",
                "Selecciona una ubicación diferente.",
            ));
        }
        if cantidad > saldo {
            return Err(Error::Campo(
                "cantidad",
                "La cantidad supera la existencia de origen.",
            ));
        }
        let reservadas =
            existencias::reservadas(db, c.empresa, existencia).map_err(compatibilidad_contable)?;
        if cantidad > saldo.saturating_sub(reservadas) {
            return Err(Error::Conflicto(
                "Libera la reserva del pedido antes de reubicar sus unidades.",
            ));
        }
        if existencias::modo(db, c.empresa, producto)
            .map_err(compatibilidad_contable)?
            .as_deref()
            == Some("serie")
            && cantidad != 1000
        {
            return Err(Error::Campo(
                "cantidad",
                "Traslada una unidad completa por número de serie.",
            ));
        }
        saldo_total(db, c, producto, bodega_id)?;
        bodega(db, c, bodega_id)?;
        ubicacion(db, c, bodega_id, destino)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_existencias SET cantidad=cantidad-?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,existencia))?;
        let salida = existencias::evento(
            db,
            c.empresa,
            c.usuario,
            Some(existencia),
            None,
            None,
            None,
            -(cantidad as i64),
            "reubicacion",
            motivo,
            Some((clave, &huella)),
        )
        .map_err(compatibilidad_contable)?;
        let entrada = agregar_existencia(
            db, c, pendiente, producto, bodega_id, destino, traza, cantidad,
        )?;
        existencias::evento(
            db,
            c.empresa,
            c.usuario,
            Some(entrada),
            None,
            None,
            Some(salida),
            cantidad as i64,
            "reubicacion",
            motivo,
            None,
        )
        .map_err(compatibilidad_contable)?;
        saldo_total(db, c, producto, bodega_id)?;
        Ok((salida, true))
    })
}

pub(super) fn cambiar_bloqueo(
    db: &mut Conexion,
    c: Contexto,
    traza: u64,
    d: &Value,
) -> Result<(), Error> {
    let estado = texto(d, "estado", 15)?;
    if !matches!(estado, "bloqueada" | "disponible") {
        return Err(Error::Campo("estado", "Selecciona un estado válido."));
    }
    let motivo = texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let id_producto: u64 = db
            .exec_first(
                "SELECT id_producto FROM inv_wms_trazas WHERE id_empresa=? AND id=? FOR UPDATE",
                (c.empresa, traza),
            )?
            .ok_or(NO_ENCONTRADO)?;
        producto(db, c, id_producto)?;
        let existencia:Option<u64>=db.exec_first("SELECT e.id FROM inv_wms_existencias e JOIN inv_bodegas b ON b.id_empresa=e.id_empresa AND b.id=e.id_bodega WHERE e.id_empresa=? AND b.id_sucursal=? AND e.id_traza=? ORDER BY e.id LIMIT 1",(c.empresa,c.sucursal,traza))?;
        let pendiente:Option<u64>=db.exec_first("SELECT p.id FROM inv_wms_pendientes p JOIN inv_bodegas b ON b.id_empresa=p.id_empresa AND b.id=p.id_bodega WHERE p.id_empresa=? AND b.id_sucursal=? AND p.id_traza=? ORDER BY p.id LIMIT 1",(c.empresa,c.sucursal,traza))?;
        if existencia.is_none() && pendiente.is_none() {
            return Err(NO_ENCONTRADO);
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_trazas SET bloqueada=?,motivo_bloqueo=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(estado=="bloqueada",motivo,c.empresa,traza))?;
        existencias::evento(
            db,
            c.empresa,
            c.usuario,
            existencia,
            pendiente,
            None,
            None,
            0,
            if estado == "bloqueada" {
                "bloqueo"
            } else {
                "liberacion"
            },
            motivo,
            None,
        )
        .map_err(compatibilidad_contable)?;
        Ok(())
    })
}
