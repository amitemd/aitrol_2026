use crate::{
    modulos::{
        comercial::compra::Error, configuracion::persistencia::marca, empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

#[derive(Clone, Copy)]
pub(in crate::modulos) struct Movimiento {
    pub empresa: u64,
    pub usuario: u64,
    pub producto: u64,
    pub bodega: u64,
    pub operacion: u64,
    pub cantidad: u64,
    pub anterior: u64,
}

const DESCUADRE: &str = "La existencia física WMS no coincide con el kárdex. Revisa la conciliación en Gestión de almacenes.";
const INSUFICIENTE: &str = "No hay existencia física disponible suficiente. Identifica los ingresos pendientes y revisa los lotes, caducidades y ubicaciones.";
const ORIGEN_INSUFICIENTE: &str = "Las unidades originales ya no están disponibles físicamente en la bodega para revertir este movimiento.";

pub(super) fn reservadas(db: &mut Conexion, empresa: u64, existencia: u64) -> Result<u64, Error> {
    Ok(db.exec_first("SELECT COALESCE(SUM(cantidad-despachada-liberada),0) FROM inv_wms_reservas WHERE id_empresa=? AND id_existencia=?",(empresa,existencia))?.unwrap_or_default())
}

pub(super) fn candidatos(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
    bodega: u64,
) -> Result<Vec<(u64, u64)>, Error> {
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    Ok(db.exec(format!("SELECT e.id,GREATEST(e.cantidad-COALESCE((SELECT SUM(r.cantidad-r.despachada-r.liberada) FROM inv_wms_reservas r WHERE r.id_empresa=e.id_empresa AND r.id_existencia=e.id),0),0)
        FROM inv_wms_existencias e JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza
        JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
        WHERE e.id_empresa=? AND e.id_producto=? AND e.id_bodega=? AND e.cantidad>0
          AND NOT t.bloqueada AND (t.caducidad IS NULL OR t.caducidad>={hoy}) AND u.activa AND u.tipo IN ('almacen','preparacion')
        ORDER BY CASE WHEN t.caducidad IS NULL THEN 1 ELSE 0 END,t.caducidad,e.id FOR UPDATE"),(empresa,producto,bodega))?)
}

/// Disponibilidad comercial en la bodega de una existencia agregada (alias e, producto p).
pub(in crate::modulos) fn disponibilidad_sql(db: &mut Conexion) -> String {
    disponibilidad_en_bodega(db, "p.id_empresa", "p.id", "e.id_bodega", "e.cantidad")
}

pub(in crate::modulos) fn disponibilidad_en_bodega(
    db: &mut Conexion,
    empresa: &str,
    producto: &str,
    bodega: &str,
    cantidad: &str,
) -> String {
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    format!("CASE WHEN EXISTS(SELECT 1 FROM inv_wms_productos w WHERE w.id_empresa={empresa} AND w.id_producto={producto})
        THEN COALESCE((SELECT SUM(GREATEST(fisica.cantidad-COALESCE((SELECT SUM(r.cantidad-r.despachada-r.liberada) FROM inv_wms_reservas r WHERE r.id_empresa=fisica.id_empresa AND r.id_existencia=fisica.id),0),0))
        FROM inv_wms_existencias fisica JOIN inv_wms_trazas t ON t.id_empresa=fisica.id_empresa AND t.id=fisica.id_traza JOIN inv_wms_ubicaciones u ON u.id_empresa=fisica.id_empresa AND u.id=fisica.id_ubicacion
        WHERE fisica.id_empresa={empresa} AND fisica.id_producto={producto} AND fisica.id_bodega={bodega} AND NOT t.bloqueada AND (t.caducidad IS NULL OR t.caducidad>={hoy}) AND u.activa AND u.tipo IN ('almacen','preparacion')),0)
        ELSE COALESCE({cantidad},0) END")
}

pub(super) fn modo(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
) -> Result<Option<String>, Error> {
    Ok(db.exec_first(
        "SELECT modo FROM inv_wms_productos WHERE id_empresa=? AND id_producto=?",
        (empresa, producto),
    )?)
}

pub(super) fn saldo_fisico(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
    bodega: u64,
) -> Result<u64, Error> {
    Ok(db.exec_first(
        "SELECT COALESCE((SELECT SUM(cantidad) FROM inv_wms_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?),0)
          + COALESCE((SELECT SUM(saldo) FROM inv_wms_pendientes WHERE id_empresa=? AND id_producto=? AND id_bodega=?),0)",
        (empresa, producto, bodega, empresa, producto, bodega),
    )?.unwrap_or_default())
}

fn comprobar(db: &mut Conexion, m: Movimiento, esperado: u64) -> Result<(), Error> {
    if saldo_fisico(db, m.empresa, m.producto, m.bodega)? != esperado {
        return Err(Error::Conflicto(DESCUADRE));
    }
    Ok(())
}

pub(super) fn pendiente(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    producto: u64,
    bodega: u64,
    operacion: Option<u64>,
    traza: Option<u64>,
    origen: Option<u64>,
    cantidad: u64,
    tipo: &str,
) -> Result<u64, Error> {
    let marca = marca(db);
    Ok(insertar_id(db, &format!("INSERT INTO inv_wms_pendientes
        (id_empresa,id_producto,id_bodega,id_operacion,id_traza,id_movimiento_origen,cantidad,saldo,tipo,creado_por,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
        (empresa, producto, bodega, operacion, traza, origen, cantidad, cantidad, tipo, usuario))?)
}

pub(in crate::modulos) fn entrada(
    db: &mut Conexion,
    m: Movimiento,
    original: Option<u64>,
) -> Result<(), Error> {
    let Some(modo) = modo(db, m.empresa, m.producto)? else {
        return Ok(());
    };
    if modo == "serie" && m.cantidad % 1000 != 0 {
        return Err(Error::Conflicto(
            "Los productos serializados requieren cantidades enteras.",
        ));
    }
    comprobar(db, m, m.anterior)?;
    let mut restante = m.cantidad;
    if let Some(original) = original {
        let filas: Vec<(u64, Option<u64>, u64, u64)> = db.exec(
            "SELECT v.id,COALESCE(e.id_traza,p.id_traza),-v.variacion,
              COALESCE((SELECT SUM(r.cantidad) FROM inv_wms_pendientes r WHERE r.id_empresa=v.id_empresa AND r.id_movimiento_origen=v.id),0)
             FROM inv_wms_movimientos v
             LEFT JOIN inv_wms_existencias e ON e.id_empresa=v.id_empresa AND e.id=v.id_existencia
             LEFT JOIN inv_wms_pendientes p ON p.id_empresa=v.id_empresa AND p.id=v.id_pendiente
             WHERE v.id_empresa=? AND v.id_operacion=? AND v.variacion<0
               AND COALESCE(e.id_producto,p.id_producto)=?
             ORDER BY v.id",
            (m.empresa, original, m.producto),
        )?;
        let trazado = !filas.is_empty();
        for (origen, traza, cantidad, devuelta) in filas {
            let asignada = restante.min(
                cantidad
                    .checked_sub(devuelta)
                    .ok_or(Error::Conflicto(DESCUADRE))?,
            );
            if asignada > 0 {
                pendiente(
                    db,
                    m.empresa,
                    m.usuario,
                    m.producto,
                    m.bodega,
                    Some(m.operacion),
                    traza,
                    Some(origen),
                    asignada,
                    "devolucion",
                )?;
                restante -= asignada;
            }
            if restante == 0 {
                break;
            }
        }
        if trazado && restante != 0 {
            return Err(Error::Conflicto(
                "La devolución supera las unidades trazadas del movimiento original.",
            ));
        }
    }
    if restante > 0 {
        pendiente(
            db,
            m.empresa,
            m.usuario,
            m.producto,
            m.bodega,
            Some(m.operacion),
            None,
            None,
            restante,
            "recepcion",
        )?;
    }
    comprobar(
        db,
        m,
        m.anterior
            .checked_add(m.cantidad)
            .ok_or(Error::Conflicto(DESCUADRE))?,
    )
}

pub(super) fn evento(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    existencia: Option<u64>,
    pendiente: Option<u64>,
    operacion: Option<u64>,
    origen: Option<u64>,
    variacion: i64,
    tipo: &str,
    motivo: &str,
    clave: Option<(&str, &str)>,
) -> Result<u64, Error> {
    let marca = marca(db);
    let uuid = db.sql("?", "CAST(? AS UUID)");
    Ok(insertar_id(db, &format!("INSERT INTO inv_wms_movimientos
        (id_empresa,id_existencia,id_pendiente,id_operacion,id_movimiento_origen,tipo,variacion,motivo,clave_operacion,huella,creado_por,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,{uuid},?,?,{marca},{marca})"),
        (empresa, existencia, pendiente, operacion, origen, tipo, variacion, motivo, clave.map(|v|v.0), clave.map(|v|v.1), usuario))?)
}

pub(in crate::modulos) fn salida(
    db: &mut Conexion,
    m: Movimiento,
    origen: Option<u64>,
) -> Result<(), Error> {
    if let Some(origen) = origen {
        salida_origenes(db, m, &[(origen, m.cantidad)])
    } else {
        preparar_salida(db, m, &[])
    }
}

pub(in crate::modulos) fn salida_origenes(
    db: &mut Conexion,
    m: Movimiento,
    origenes: &[(u64, u64)],
) -> Result<(), Error> {
    if origenes.is_empty() || origenes.iter().map(|p| p.1).sum::<u64>() != m.cantidad {
        return Err(Error::Conflicto(
            "Revisa los movimientos originales antes de revertir.",
        ));
    }
    preparar_salida(db, m, origenes)
}

fn preparar_salida(db: &mut Conexion, m: Movimiento, origenes: &[(u64, u64)]) -> Result<(), Error> {
    let Some(modo) = modo(db, m.empresa, m.producto)? else {
        return Ok(());
    };
    if modo == "serie" && m.cantidad % 1000 != 0 {
        return Err(Error::Conflicto(
            "Los productos serializados requieren cantidades enteras.",
        ));
    }
    comprobar(db, m, m.anterior)?;
    if origenes.is_empty() {
        retirar(db, m, None, m.cantidad)?;
    } else {
        for &(origen, cantidad) in origenes {
            retirar(db, m, Some(origen), cantidad)?;
        }
    }
    comprobar(
        db,
        m,
        m.anterior
            .checked_sub(m.cantidad)
            .ok_or(Error::Conflicto(DESCUADRE))?,
    )
}

fn retirar(
    db: &mut Conexion,
    m: Movimiento,
    origen: Option<u64>,
    cantidad: u64,
) -> Result<(), Error> {
    let mut restante = cantidad;
    // Una reversión de recepción puede retirar también unidades que aún no se han ubicado.
    let origen_tiene_traza = if let Some(origen) = origen {
        let filas:Vec<(u64,u64)> = db.exec(
            "SELECT id,saldo FROM inv_wms_pendientes WHERE id_empresa=? AND id_producto=? AND id_bodega=? AND id_operacion=? ORDER BY id FOR UPDATE",
            (m.empresa,m.producto,m.bodega,origen),
        )?;
        let trazado = !filas.is_empty();
        for (pendiente, saldo) in filas {
            let retirar = restante.min(saldo);
            if retirar == 0 {
                continue;
            }
            db.exec_drop(
                "UPDATE inv_wms_pendientes SET saldo=saldo-? WHERE id_empresa=? AND id=?",
                (retirar, m.empresa, pendiente),
            )?;
            evento(
                db,
                m.empresa,
                m.usuario,
                None,
                Some(pendiente),
                Some(m.operacion),
                None,
                -(retirar as i64),
                "reversion",
                "Retiro de ingreso pendiente",
                None,
            )?;
            restante -= retirar;
            if restante == 0 {
                break;
            }
        }
        trazado
    } else {
        false
    };
    let filas: Vec<(u64, u64)> = if origen_tiene_traza {
        db.exec("SELECT e.id,GREATEST(e.cantidad-COALESCE((SELECT SUM(r.cantidad-r.despachada-r.liberada) FROM inv_wms_reservas r WHERE r.id_empresa=e.id_empresa AND r.id_existencia=e.id),0),0) FROM inv_wms_existencias e JOIN inv_wms_pendientes p
            ON p.id_empresa=e.id_empresa AND p.id=e.id_pendiente
            WHERE e.id_empresa=? AND e.id_producto=? AND e.id_bodega=? AND p.id_operacion=? AND e.cantidad>0
            ORDER BY e.id FOR UPDATE", (m.empresa,m.producto,m.bodega,origen))?
    } else if origen.is_some() {
        // Si el ingreso precede a la activación WMS, no se presume una procedencia concreta.
        return Err(Error::Conflicto(
            "El movimiento de origen es anterior a la trazabilidad física. Identifica y ajusta los lotes antes de realizar su reversión.",
        ));
    } else {
        candidatos(db, m.empresa, m.producto, m.bodega)?
    };
    for (id, saldo) in filas {
        let retirar = restante.min(saldo);
        if retirar == 0 {
            continue;
        }
        db.exec_drop(
            "UPDATE inv_wms_existencias SET cantidad=cantidad-? WHERE id_empresa=? AND id=?",
            (retirar, m.empresa, id),
        )?;
        evento(
            db,
            m.empresa,
            m.usuario,
            Some(id),
            None,
            Some(m.operacion),
            None,
            -(retirar as i64),
            "salida",
            "Salida de kárdex",
            None,
        )?;
        restante -= retirar;
        if restante == 0 {
            break;
        }
    }
    if restante != 0 {
        return Err(Error::Conflicto(if origen.is_some() {
            ORIGEN_INSUFICIENTE
        } else {
            INSUFICIENTE
        }));
    }
    Ok(())
}

pub(in crate::modulos) fn salida_reservada(
    db: &mut Conexion,
    m: Movimiento,
    reservas: &[(u64, u64)],
) -> Result<(), Error> {
    if reservas.is_empty() || reservas.iter().map(|r| r.1).sum::<u64>() != m.cantidad {
        return Err(Error::Conflicto(
            "Las unidades reservadas no coinciden con la partida del despacho.",
        ));
    }
    let modo = modo(db, m.empresa, m.producto)?.ok_or(Error::Conflicto(
        "Activa la trazabilidad del producto reservado.",
    ))?;
    comprobar(db, m, m.anterior)?;
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let mut procesadas = std::collections::BTreeSet::new();
    for &(reserva, cantidad) in reservas {
        if !procesadas.insert(reserva) || cantidad == 0 || (modo == "serie" && cantidad != 1000) {
            return Err(Error::Conflicto(
                "Revisa las cantidades reservadas para el despacho.",
            ));
        }
        let (existencia,saldo,pendiente,empacada):(u64,u64,u64,u64)=db.exec_first(format!("SELECT e.id,e.cantidad,r.cantidad-r.despachada-r.liberada,r.empacada-r.despachada
            FROM inv_wms_reservas r JOIN inv_wms_existencias e ON e.id_empresa=r.id_empresa AND e.id=r.id_existencia
            JOIN inv_wms_pedidos p ON p.id_empresa=r.id_empresa AND p.id=r.id_pedido
            JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza
            JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
            WHERE r.id_empresa=? AND r.id=? AND e.id_producto=? AND e.id_bodega=? AND p.estado='confirmado'
            AND NOT t.bloqueada AND (t.caducidad IS NULL OR t.caducidad>={hoy}) AND u.activa AND u.tipo IN ('almacen','preparacion') FOR UPDATE"),(m.empresa,reserva,m.producto,m.bodega))?.ok_or(Error::Conflicto("La reserva empacada está bloqueada, caducada o fuera de la bodega del despacho."))?;
        if cantidad > saldo || cantidad > pendiente || cantidad > empacada {
            return Err(Error::Conflicto(
                "Las unidades empacadas ya no están disponibles para este despacho.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_existencias SET cantidad=cantidad-?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,m.empresa,existencia))?;
        db.exec_drop(&format!("UPDATE inv_wms_reservas SET despachada=despachada+?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,m.empresa,reserva))?;
        let registro = evento(
            db,
            m.empresa,
            m.usuario,
            Some(existencia),
            None,
            Some(m.operacion),
            None,
            -(cantidad as i64),
            "despacho",
            "Salida de pedido empacado",
            None,
        )?;
        db.exec_drop(
            "UPDATE inv_wms_movimientos SET id_reserva=? WHERE id_empresa=? AND id=?",
            (reserva, m.empresa, registro),
        )?;
    }
    comprobar(
        db,
        m,
        m.anterior
            .checked_sub(m.cantidad)
            .ok_or(Error::Conflicto(DESCUADRE))?,
    )
}

pub(in crate::modulos) fn ajuste_fisico(
    db: &mut Conexion,
    m: Movimiento,
    ubicacion: u64,
    traza: u64,
    entrada: bool,
    original: Option<u64>,
) -> Result<(), Error> {
    let modo = modo(db, m.empresa, m.producto)?.ok_or(Error::Conflicto(
        "El producto del conteo carece de trazabilidad.",
    ))?;
    if modo == "serie" && m.cantidad != 1000 {
        return Err(Error::Conflicto(
            "El ajuste de una serie individual requiere una unidad.",
        ));
    }
    comprobar(db, m, m.anterior)?;
    if db.exec_first::<u64,_>("SELECT id FROM inv_wms_ubicaciones WHERE id_empresa=? AND id_bodega=? AND id=? FOR UPDATE",(m.empresa,m.bodega,ubicacion))?.is_none()
        || db.exec_first::<u64,_>("SELECT id FROM inv_wms_trazas WHERE id_empresa=? AND id_producto=? AND id=? FOR UPDATE",(m.empresa,m.producto,traza))?.is_none(){return Err(Error::Conflicto("La posición del ajuste no corresponde al producto y bodega."));}
    let marca = marca(db);
    if entrada {
        if modo == "serie" {
            let ocupacion:u64=db.exec_first("SELECT COALESCE((SELECT SUM(cantidad) FROM inv_wms_existencias WHERE id_empresa=? AND id_producto=? AND id_traza=?),0)+COALESCE((SELECT SUM(saldo) FROM inv_wms_pendientes WHERE id_empresa=? AND id_producto=? AND id_traza=?),0)",(m.empresa,m.producto,traza,m.empresa,m.producto,traza))?.unwrap_or_default();
            if ocupacion > 0 {
                return Err(Error::Conflicto(
                    "La serie encontrada ya se encuentra en otra posición o ingreso pendiente.",
                ));
            }
        }
        let pendiente = pendiente(
            db,
            m.empresa,
            m.usuario,
            m.producto,
            m.bodega,
            Some(m.operacion),
            Some(traza),
            None,
            m.cantidad,
            "ajuste",
        )?;
        db.exec_drop(
            "UPDATE inv_wms_pendientes SET saldo=0 WHERE id_empresa=? AND id=?",
            (m.empresa, pendiente),
        )?;
        let existencia = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_wms_existencias(id_empresa,id_producto,id_bodega,id_ubicacion,id_traza,id_pendiente,cantidad,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                m.empresa, m.producto, m.bodega, ubicacion, traza, pendiente, m.cantidad,
            ),
        )?;
        evento(
            db,
            m.empresa,
            m.usuario,
            Some(existencia),
            Some(pendiente),
            Some(m.operacion),
            None,
            m.cantidad as i64,
            "ajuste",
            "Diferencia de conteo físico",
            None,
        )?;
    } else {
        let filas:Vec<(u64,u64)>=db.exec("SELECT e.id,GREATEST(e.cantidad-COALESCE((SELECT SUM(r.cantidad-r.despachada-r.liberada) FROM inv_wms_reservas r WHERE r.id_empresa=e.id_empresa AND r.id_existencia=e.id),0),0) FROM inv_wms_existencias e JOIN inv_wms_pendientes p ON p.id_empresa=e.id_empresa AND p.id=e.id_pendiente
            WHERE e.id_empresa=? AND e.id_producto=? AND e.id_bodega=? AND e.id_ubicacion=? AND e.id_traza=? AND e.cantidad>0 AND (?=0 OR p.id_operacion=?) ORDER BY e.id FOR UPDATE",(m.empresa,m.producto,m.bodega,ubicacion,traza,original.unwrap_or(0),original.unwrap_or(0)))?;
        let mut restante = m.cantidad;
        for (existencia, saldo) in filas {
            let cantidad = restante.min(saldo);
            if cantidad == 0 {
                continue;
            }
            db.exec_drop(&format!("UPDATE inv_wms_existencias SET cantidad=cantidad-?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,m.empresa,existencia))?;
            evento(
                db,
                m.empresa,
                m.usuario,
                Some(existencia),
                None,
                Some(m.operacion),
                None,
                -(cantidad as i64),
                "ajuste",
                "Diferencia de conteo físico",
                None,
            )?;
            restante -= cantidad;
            if restante == 0 {
                break;
            }
        }
        if restante != 0 {
            return Err(Error::Conflicto(
                "Las unidades del ajuste están reservadas o su posición original cambió.",
            ));
        }
    }
    comprobar(
        db,
        m,
        if entrada {
            m.anterior.checked_add(m.cantidad)
        } else {
            m.anterior.checked_sub(m.cantidad)
        }
        .ok_or(Error::Conflicto(DESCUADRE))?,
    )
}
