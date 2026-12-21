use axum::http::StatusCode;
use serde_json::{Value, json};

use super::super::{datos as wms, existencias};
use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra},
        configuracion::{
            administracion::{Error, opcional},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        inventarios::traslados,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use wms::Contexto;

pub(super) const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

pub(super) struct Conteo {
    pub id: u64,
    pub bodega: u64,
    pub ubicacion: Option<u64>,
    pub numero: String,
    pub fecha: String,
    pub estado: String,
    pub motivo: String,
}

#[derive(Clone, Copy)]
pub(super) struct Posicion {
    pub producto: u64,
    pub ubicacion: u64,
    pub traza: u64,
}

pub(super) fn conteo(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    bloquear: bool,
) -> Result<Conteo, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let (bodega,ubicacion,numero,fecha,estado,motivo):(u64,Option<u64>,String,String,String,String)=db.exec_first(format!("SELECT id_bodega,id_ubicacion,numero,{fecha},estado,motivo FROM inv_wms_conteos WHERE id_empresa=? AND id_sucursal=? AND id=?{bloqueo}"),(c.empresa,c.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Conteo {
        id,
        bodega,
        ubicacion,
        numero,
        fecha,
        estado,
        motivo,
    })
}
fn abierto(conteo: &Conteo) -> Result<(), Error> {
    if conteo.estado != "abierto" {
        return Err(Error::Conflicto("El conteo ya fue cerrado."));
    }
    Ok(())
}

fn evento(
    db: &mut Conexion,
    c: Contexto,
    conteo: u64,
    linea: Option<u64>,
    tipo: &str,
    detalle: &str,
    anterior: Option<u64>,
    nueva: Option<u64>,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(&format!("INSERT INTO inv_wms_conteo_eventos(id_empresa,id_conteo,id_linea,tipo,detalle,cantidad_anterior,cantidad_nueva,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"),(c.empresa,conteo,linea,tipo,detalle,anterior,nueva,c.usuario))?;
    Ok(())
}

pub(super) fn posicion(
    db: &mut Conexion,
    c: Contexto,
    bodega: u64,
    p: Posicion,
) -> Result<(u64, Option<u64>), Error> {
    let cantidad:u64=db.exec_first("SELECT COALESCE(SUM(cantidad),0) FROM inv_wms_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=? AND id_ubicacion=? AND id_traza=?",(c.empresa,p.producto,bodega,p.ubicacion,p.traza))?.unwrap_or_default();
    let ultimo:Option<u64>=db.exec_first::<u64,_>("SELECT COALESCE(MAX(v.id),0) FROM inv_wms_movimientos v JOIN inv_wms_existencias e ON e.id_empresa=v.id_empresa AND e.id=v.id_existencia WHERE e.id_empresa=? AND e.id_producto=? AND e.id_bodega=? AND e.id_ubicacion=? AND e.id_traza=? AND v.variacion<>0",(c.empresa,p.producto,bodega,p.ubicacion,p.traza))?.filter(|id|*id>0);
    Ok((cantidad, ultimo))
}

fn insertar_linea(
    db: &mut Conexion,
    c: Contexto,
    conteo: &Conteo,
    p: Posicion,
) -> Result<u64, Error> {
    let (esperada, ultimo) = posicion(db, c, conteo.bodega, p)?;
    let marca = marca(db);
    Ok(insertar_id(
        db,
        &format!(
            "INSERT INTO inv_wms_conteo_lineas(id_empresa,id_conteo,id_producto,id_bodega,id_ubicacion,id_traza,esperada,id_ultimo_movimiento,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"
        ),
        (
            c.empresa,
            conteo.id,
            p.producto,
            conteo.bodega,
            p.ubicacion,
            p.traza,
            esperada,
            ultimo,
        ),
    )?)
}

fn validar_ubicacion(
    db: &mut Conexion,
    c: Contexto,
    bodega: u64,
    ubicacion: u64,
) -> Result<(), Error> {
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND id=?",
            (c.empresa, bodega, ubicacion),
        )?
        .is_none()
    {
        return Err(Error::Campo(
            "id_ubicacion",
            "Selecciona una ubicación de la bodega del conteo.",
        ));
    }
    Ok(())
}

pub(super) fn crear(
    db: &mut Conexion,
    c: Contexto,
    periodo: u16,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let bodega = wms::id(d, "id_bodega")?;
    let ubicacion = if d["id_ubicacion"].is_null()
        || d["id_ubicacion"]
            .as_str()
            .is_some_and(|s| s.trim().is_empty())
    {
        None
    } else {
        Some(wms::id(d, "id_ubicacion")?)
    };
    let motivo = wms::texto(d, "motivo", 250)?;
    let clave = wms::clave(d)?;
    let huella = wms::huella(json!([bodega, ubicacion, motivo]));
    transaccion_empresa(db, c.empresa, |db| {
        let uuid = db.sql("?", "CAST(? AS UUID)");
        if let Some((id,sucursal,h))=db.exec_first::<(u64,u64,String),_>(format!("SELECT id,id_sucursal,huella FROM inv_wms_conteos WHERE id_empresa=? AND clave_operacion={uuid}"),(c.empresa,clave))?{
            return if sucursal==c.sucursal&&h==huella{Ok((id,false))}else{Err(Error::Conflicto("La referencia de operación ya está en uso."))};
        }
        let (hoy, anio) = fecha(db)?;
        if anio != periodo {
            return Err(Error::Campo("fecha", "Selecciona el período actual."));
        }
        wms::bodega(db, c, bodega)?;
        if let Some(ubicacion) = ubicacion {
            validar_ubicacion(db, c, bodega, ubicacion)?;
        }
        let filas:Vec<(u64,u64,u64)>=db.exec("SELECT id_producto,id_ubicacion,id_traza FROM inv_wms_existencias WHERE id_empresa=? AND id_bodega=? AND (?=0 OR id_ubicacion=?) GROUP BY id_producto,id_ubicacion,id_traza HAVING SUM(cantidad)>0 ORDER BY id_ubicacion,id_producto,id_traza LIMIT 501",(c.empresa,bodega,ubicacion.unwrap_or(0),ubicacion.unwrap_or(0)))?;
        if filas.len() > 500 {
            return Err(Error::Campo(
                "id_ubicacion",
                "Selecciona una ubicación para contar hasta 500 posiciones en cada sesión.",
            ));
        }
        let secuencia: u64 = db
            .exec_first(
                "SELECT COUNT(*)+1 FROM inv_wms_conteos WHERE id_empresa=?",
                (c.empresa,),
            )?
            .unwrap_or(1);
        let numero = format!("CC-{periodo}-{secuencia:06}");
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_wms_conteos(id_empresa,id_sucursal,id_bodega,id_ubicacion,numero,fecha,motivo,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{uuid},?,?,{marca},{marca})"
            ),
            (
                c.empresa, c.sucursal, bodega, ubicacion, &numero, &hoy, motivo, clave, huella,
                c.usuario,
            ),
        )?;
        let conteo = Conteo {
            id,
            bodega,
            ubicacion,
            numero,
            fecha: hoy,
            estado: "abierto".into(),
            motivo: motivo.into(),
        };
        for (producto, ubicacion, traza) in filas {
            insertar_linea(
                db,
                c,
                &conteo,
                Posicion {
                    producto,
                    ubicacion,
                    traza,
                },
            )?;
        }
        evento(db, c, id, None, "creado", motivo, None, None)?;
        Ok((id, true))
    })
}

pub(super) fn encontrado(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let producto = wms::id(d, "id_producto")?;
    let ubicacion = wms::id(d, "id_ubicacion")?;
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        abierto(&conteo)?;
        if conteo.ubicacion.is_some_and(|u| u != ubicacion) {
            return Err(Error::Campo(
                "id_ubicacion",
                "La posición está fuera del alcance del conteo.",
            ));
        }
        validar_ubicacion(db, c, conteo.bodega, ubicacion)?;
        wms::producto(db, c, producto)?;
        let modo = existencias::modo(db, c.empresa, producto)
            .map_err(compatibilidad_contable)?
            .ok_or(Error::Campo(
                "id_producto",
                "Activa primero la trazabilidad del producto.",
            ))?;
        let codigo = if modo == "ubicacion" {
            "SIN LOTE".to_owned()
        } else {
            wms::texto(d, "codigo", 120)?.to_uppercase()
        };
        let caducidad = opcional(&d["caducidad"], "caducidad", 10)?;
        if caducidad.is_some_and(|f| !aitrol::fiscal::fecha_iso_valida(f))
            || (modo == "ubicacion" && caducidad.is_some())
        {
            return Err(Error::Campo("caducidad", "Indica una caducidad válida."));
        }
        let fecha = db.sql("CAST(caducidad AS CHAR)", "CAST(caducidad AS TEXT)");
        let traza=if let Some((id,previa))=db.exec_first::<(u64,Option<String>),_>(format!("SELECT id,{fecha} FROM inv_wms_trazas WHERE id_empresa=? AND id_producto=? AND codigo=? FOR UPDATE"),(c.empresa,producto,&codigo))?{
            if previa.as_deref()!=caducidad{return Err(Error::Campo("caducidad","El lote ya tiene una fecha registrada."));}id
        }else{
            let marca=marca(db);let parametro=db.sql("?","CAST(? AS DATE)");
            insertar_id(db,&format!("INSERT INTO inv_wms_trazas(id_empresa,id_producto,codigo,caducidad,creado_por,created_at,updated_at) VALUES (?,?,?,{parametro},?,{marca},{marca})"),(c.empresa,producto,codigo,caducidad,c.usuario))?
        };
        if let Some(registro)=db.exec_first::<u64,_>("SELECT id FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=? AND id_ubicacion=? AND id_traza=?",(c.empresa,id,ubicacion,traza))?{return Ok((registro,false));}
        let total: u64 = db
            .exec_first(
                "SELECT COUNT(*) FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=?",
                (c.empresa, id),
            )?
            .unwrap_or_default();
        if total >= 500 {
            return Err(Error::Conflicto("El conteo admite hasta 500 posiciones."));
        }
        let registro = insertar_linea(
            db,
            c,
            &conteo,
            Posicion {
                producto,
                ubicacion,
                traza,
            },
        )?;
        evento(
            db,
            c,
            id,
            Some(registro),
            "encontrado",
            "Posición encontrada durante el conteo",
            None,
            None,
        )?;
        Ok((registro, true))
    })
}

pub(super) fn contar(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    linea: u64,
    d: &Value,
) -> Result<(), Error> {
    let cantidad = compra::numero(d.get("cantidad"), 3)
        .filter(|n| *n <= 1_000_000_000)
        .ok_or(Error::Campo(
            "cantidad",
            "Ingresa una cantidad no negativa.",
        ))?;
    let costo = if d["costo_unitario"].is_null() || d["costo_unitario"].as_str() == Some("") {
        None
    } else {
        Some(
            compra::numero(d.get("costo_unitario"), 4)
                .filter(|n| *n > 0 && *n <= 1_000_000_000)
                .ok_or(Error::Campo(
                    "costo_unitario",
                    "Ingresa el costo unitario válido.",
                ))?,
        )
    };
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        abierto(&conteo)?;
        let (producto,previa,costo_previo):(u64,Option<u64>,Option<u64>)=db.exec_first("SELECT id_producto,contada,costo_unitario FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=? AND id=? FOR UPDATE",(c.empresa,id,linea))?.ok_or(NO_ENCONTRADO)?;
        if existencias::modo(db, c.empresa, producto)
            .map_err(compatibilidad_contable)?
            .as_deref()
            == Some("serie")
            && cantidad > 0
            && cantidad != 1000
        {
            return Err(Error::Campo(
                "cantidad",
                "Una serie individual admite cero o una unidad.",
            ));
        }
        if previa == Some(cantidad) && costo_previo == costo {
            return Ok(());
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_conteo_lineas SET contada=?,costo_unitario=?,contado_por=?,contado_at={marca},updated_at={marca} WHERE id_empresa=? AND id_conteo=? AND id=?"),(cantidad,costo,c.usuario,c.empresa,id,linea))?;
        evento(
            db,
            c,
            id,
            Some(linea),
            "conteo",
            "Cantidad física registrada",
            previa,
            Some(cantidad),
        )?;
        Ok(())
    })
}

pub(super) fn refrescar(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    linea: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = wms::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        abierto(&conteo)?;
        let (producto,ubicacion,traza,esperada):(u64,u64,u64,u64)=db.exec_first("SELECT id_producto,id_ubicacion,id_traza,esperada FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=? AND id=? FOR UPDATE",(c.empresa,id,linea))?.ok_or(NO_ENCONTRADO)?;
        let (nueva, ultimo) = posicion(
            db,
            c,
            conteo.bodega,
            Posicion {
                producto,
                ubicacion,
                traza,
            },
        )?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_conteo_lineas SET esperada=?,id_ultimo_movimiento=?,contada=NULL,costo_unitario=NULL,contado_at=NULL,contado_por=NULL,updated_at={marca} WHERE id_empresa=? AND id=?"),(nueva,ultimo,c.empresa,linea))?;
        evento(
            db,
            c,
            id,
            Some(linea),
            "recuento",
            motivo,
            Some(esperada),
            Some(nueva),
        )?;
        Ok(())
    })
}

pub(super) fn aprobar(
    db: &mut Conexion,
    c: Contexto,
    periodo: u16,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = wms::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        if conteo.estado == "aprobado" {
            return Ok(());
        }
        abierto(&conteo)?;
        let (_, anio) = fecha(db)?;
        if anio != periodo {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período actual para contabilizar el conteo.",
            ));
        }
        let filas:Vec<(u64,u64,u64,u64,u64,Option<u64>,Option<u64>,Option<u64>)>=db.exec("SELECT id,id_producto,id_ubicacion,id_traza,esperada,contada,id_ultimo_movimiento,costo_unitario FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=? ORDER BY id_producto,id_ubicacion,id_traza FOR UPDATE",(c.empresa,id))?;
        if filas.is_empty() || filas.iter().any(|f| f.5.is_none()) {
            return Err(Error::Conflicto(
                "Registra el conteo físico de todas las posiciones antes de aprobar.",
            ));
        }
        for &(linea, producto, ubicacion, traza, esperada, contada, ultimo, costo) in &filas {
            let posicion_fisica = Posicion {
                producto,
                ubicacion,
                traza,
            };
            if posicion(db, c, conteo.bodega, posicion_fisica)? != (esperada, ultimo) {
                return Err(Error::Conflicto(
                    "Una posición cambió desde la toma del conteo. Actualiza su saldo y realiza un recuento.",
                ));
            }
            let variacion = contada.ok_or(Error::Base)? as i64 - esperada as i64;
            if variacion == 0 {
                continue;
            }
            let contexto = traslados::Contexto {
                empresa: c.empresa,
                sucursal: c.sucursal,
                actor: c.usuario,
            };
            let (operacion, asiento, unitario) = traslados::ajuste_wms(
                db,
                contexto,
                conteo.bodega,
                producto,
                ubicacion,
                traza,
                variacion,
                costo,
                None,
                &format!("Conteo {} · partida {linea}", conteo.numero),
                &motivo,
            )?;
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE inv_wms_conteo_lineas SET id_operacion=?,id_asiento=?,costo_unitario=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(operacion,asiento,unitario,c.empresa,linea))?;
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_conteos SET estado='aprobado',aprobado_por=?,aprobado_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(c.usuario,c.empresa,id))?;
        evento(db, c, id, None, "aprobado", motivo, None, None)?;
        Ok(())
    })
}

pub(super) fn anular(db: &mut Conexion, c: Contexto, id: u64, d: &Value) -> Result<(), Error> {
    let motivo = wms::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        if conteo.estado == "anulado" {
            return Ok(());
        }
        abierto(&conteo)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_conteos SET estado='anulado',updated_at={marca} WHERE id_empresa=? AND id=?"),(c.empresa,id))?;
        evento(db, c, id, None, "anulado", motivo, None, None)?;
        Ok(())
    })
}

pub(super) fn revertir(
    db: &mut Conexion,
    c: Contexto,
    periodo: u16,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = wms::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let conteo = conteo(db, c, id, true)?;
        if conteo.estado == "revertido" {
            return Ok(());
        }
        if conteo.estado != "aprobado" {
            return Err(Error::Conflicto(
                "Solo un conteo aprobado se puede revertir.",
            ));
        }
        let (_, anio) = fecha(db)?;
        if anio != periodo {
            return Err(Error::Campo("fecha", "Selecciona el período actual."));
        }
        let filas:Vec<(u64,u64,u64,u64,u64,u64,u64,u64)>=db.exec("SELECT id,id_producto,id_ubicacion,id_traza,esperada,contada,id_operacion,costo_unitario FROM inv_wms_conteo_lineas WHERE id_empresa=? AND id_conteo=? AND id_operacion IS NOT NULL ORDER BY id_producto,id DESC FOR UPDATE",(c.empresa,id))?;
        for (linea, producto, ubicacion, traza, esperada, contada, original, costo) in filas {
            let posicion_fisica = Posicion {
                producto,
                ubicacion,
                traza,
            };
            let ultimo: Option<u64> = db
                .exec_first::<u64, _>(
                    "SELECT COALESCE(MAX(id),0) FROM inv_wms_movimientos WHERE id_empresa=? AND id_operacion=?",
                    (c.empresa, original),
                )?
                .filter(|id|*id>0);
            if posicion(db, c, conteo.bodega, posicion_fisica)? != (contada, ultimo) {
                return Err(Error::Conflicto(
                    "La posición cambió después del conteo. Registra un nuevo conteo para corregir la existencia actual.",
                ));
            }
            let contexto = traslados::Contexto {
                empresa: c.empresa,
                sucursal: c.sucursal,
                actor: c.usuario,
            };
            let (operacion, asiento, _) = traslados::ajuste_wms(
                db,
                contexto,
                conteo.bodega,
                producto,
                ubicacion,
                traza,
                esperada as i64 - contada as i64,
                Some(costo),
                Some(original),
                &format!("Reversión conteo {} · partida {linea}", conteo.numero),
                motivo,
            )?;
            db.exec_drop("UPDATE inv_wms_conteo_lineas SET id_operacion_reversa=?,id_asiento_reversa=? WHERE id_empresa=? AND id=?",(operacion,asiento,c.empresa,linea))?;
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_conteos SET estado='revertido',revertido_por=?,revertido_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(c.usuario,c.empresa,id))?;
        evento(db, c, id, None, "revertido", motivo, None, None)?;
        Ok(())
    })
}
