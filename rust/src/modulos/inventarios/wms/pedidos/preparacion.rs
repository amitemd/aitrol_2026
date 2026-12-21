use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

use super::super::{datos as wms, existencias, vista::cantidad as unidades};
use super::{
    consultas,
    datos::{self, NO_ENCONTRADO, abierto, evento, pedido, previo},
};
use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra, dominio::Ambito, venta},
        configuracion::{
            administracion::{Error, entero},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use wms::Contexto;

pub(super) fn reservar(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let clave = wms::clave(d)?;
    let huella = wms::huella(json!([id, "reservar"]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if let Some((evento, _)) = previo(db, c, id, "reserva", clave, &huella)? {
            return Ok((evento, false));
        }
        abierto(&p)?;
        let lineas = consultas::partidas(db, c, id)?;
        let mut total = 0_u64;
        for partida in lineas {
            let mut pendiente = partida
                .cantidad
                .checked_sub(partida.entregada + partida.reservada)
                .ok_or(Error::Conflicto(
                    "El saldo de la partida no coincide con las reservas vigentes.",
                ))?;
            if pendiente == 0 {
                continue;
            }
            datos::validar_producto(db, c, partida.id_producto, partida.cantidad)?;
            wms::saldo_total(db, c, partida.id_producto, p.bodega)?;
            let candidatos = existencias::candidatos(db, c.empresa, partida.id_producto, p.bodega)
                .map_err(compatibilidad_contable)?;
            for (existencia, disponible) in candidatos {
                let cantidad = pendiente.min(disponible);
                if cantidad == 0 {
                    continue;
                }
                let marca = marca(db);
                db.exec_drop(&format!("INSERT INTO inv_wms_reservas(id_empresa,id_pedido,id_partida,id_existencia,cantidad,creado_por,created_at,updated_at)
                    VALUES (?,?,?,?,?,?,{marca},{marca})"),(c.empresa,id,partida.id,existencia,cantidad,c.usuario))?;
                pendiente -= cantidad;
                total += cantidad;
                if pendiente == 0 {
                    break;
                }
            }
        }
        if total == 0 {
            return Err(Error::Conflicto(
                "No hay unidades disponibles para nuevas reservas. Revisa las existencias y el saldo del pedido.",
            ));
        }
        let registro = evento(
            db,
            c,
            id,
            "reserva",
            None,
            &format!("Reservadas {} unidades", unidades(total)),
            Some((clave, &huella)),
        )?;
        Ok((registro, true))
    })
}

pub(super) fn recoger(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    reserva: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let cantidad = wms::cantidad(d)?;
    let escaneo = wms::texto(d, "escaneo", 120)?.to_uppercase();
    let ubicacion = wms::texto(d, "ubicacion", 60)?.to_uppercase();
    let clave = wms::clave(d)?;
    let huella = wms::huella(json!([id, reserva, cantidad, escaneo, ubicacion]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if let Some((evento, _)) = previo(db, c, id, "recogida", clave, &huella)? {
            return Ok((evento, false));
        }
        abierto(&p)?;
        let r = consultas::reservas(db, c, id)?
            .into_iter()
            .find(|r| r.id == reserva)
            .ok_or(NO_ENCONTRADO)?;
        if !r.disponible {
            return Err(Error::Conflicto(
                "La ubicación o el lote ya no están disponibles para la preparación.",
            ));
        }
        let codigo_valido = if r.modo == "ubicacion" {
            escaneo == r.codigo_producto.to_uppercase()
                || r.barras
                    .as_ref()
                    .is_some_and(|b| b.to_uppercase() == escaneo)
        } else {
            escaneo == r.traza.to_uppercase()
        };
        if !codigo_valido {
            return Err(Error::Campo(
                "escaneo",
                "El código escaneado no coincide con el producto, lote o serie reservado.",
            ));
        }
        if ubicacion != r.ubicacion.to_uppercase() {
            return Err(Error::Campo(
                "ubicacion",
                "La ubicación escaneada no coincide con la reserva.",
            ));
        }
        if cantidad > r.cantidad.saturating_sub(r.recogida + r.liberada)
            || (r.modo == "serie" && cantidad != 1000)
        {
            return Err(Error::Campo(
                "cantidad",
                "La cantidad supera las unidades pendientes de recoger o la serie requiere una unidad completa.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_reservas SET recogida=recogida+?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,reserva))?;
        let ev = evento(
            db,
            c,
            id,
            "recogida",
            Some(reserva),
            &format!(
                "Confirmada recogida de {} · {}",
                unidades(cantidad),
                escaneo
            ),
            Some((clave, &huella)),
        )?;
        Ok((ev, true))
    })
}

pub(super) fn ajustar_reserva(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    reserva: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let accion = wms::texto(d, "accion", 20)?;
    let cantidad = wms::cantidad(d)?;
    let motivo = wms::texto(d, "motivo", 250)?;
    let clave = wms::clave(d)?;
    if !matches!(accion, "deshacer" | "liberar") {
        return Err(Error::Campo("accion", "Selecciona una acción válida."));
    }
    let huella = wms::huella(json!([id, reserva, accion, cantidad, motivo]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if let Some((ev, _)) = previo(db, c, id, accion, clave, &huella)? {
            return Ok((ev, false));
        }
        abierto(&p)?;
        let r = consultas::reservas(db, c, id)?
            .into_iter()
            .find(|r| r.id == reserva)
            .ok_or(NO_ENCONTRADO)?;
        let (columna, operador, limite) = if accion == "deshacer" {
            ("recogida", "-", r.recogida.saturating_sub(r.empacada))
        } else {
            (
                "liberada",
                "+",
                r.cantidad.saturating_sub(r.recogida + r.liberada),
            )
        };
        if cantidad > limite || (r.modo == "serie" && cantidad != 1000) {
            return Err(Error::Campo(
                "cantidad",
                "La cantidad supera las unidades disponibles para esta acción.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_reservas SET {columna}={columna}{operador}?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,reserva))?;
        let ev = evento(
            db,
            c,
            id,
            accion,
            Some(reserva),
            motivo,
            Some((clave, &huella)),
        )?;
        Ok((ev, true))
    })
}

pub(super) fn empacar(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let codigo = wms::texto(d, "codigo", 60)?.to_uppercase();
    let clave = wms::clave(d)?;
    let filas = d["lineas"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 100)
        .ok_or(Error::Campo(
            "lineas",
            "Selecciona al menos una reserva recogida.",
        ))?;
    let mut lineas = BTreeMap::new();
    for fila in filas {
        let cantidad = compra::numero(fila.get("cantidad"), 3).ok_or(Error::Campo(
            "cantidad",
            "Revisa las cantidades para empacar.",
        ))?;
        if cantidad == 0 {
            continue;
        }
        let reserva = wms::id(fila, "id_reserva")?;
        if lineas.insert(reserva, cantidad).is_some() {
            return Err(Error::Campo("lineas", "Una reserva está repetida."));
        }
    }
    if lineas.is_empty() {
        return Err(Error::Campo("lineas", "Ingresa una cantidad para empacar."));
    }
    let huella = wms::huella(json!([id, codigo, lineas]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if let Some((_, registro)) = previo(db, c, id, "empacado", clave, &huella)? {
            return Ok((registro.ok_or(Error::Base)?, false));
        }
        abierto(&p)?;
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM inv_wms_paquetes WHERE id_empresa=? AND id_pedido=? AND codigo=?",
                (c.empresa, id, &codigo),
            )?
            .is_some()
        {
            return Err(Error::Campo(
                "codigo",
                "El código del paquete ya está registrado.",
            ));
        }
        let reservas: BTreeMap<_, _> = consultas::reservas(db, c, id)?
            .into_iter()
            .map(|r| (r.id, r))
            .collect();
        for (&id, &cantidad) in &lineas {
            let r = reservas.get(&id).ok_or(NO_ENCONTRADO)?;
            if !r.disponible
                || cantidad > r.recogida.saturating_sub(r.empacada)
                || (r.modo == "serie" && cantidad != 1000)
            {
                return Err(Error::Conflicto(
                    "El paquete supera las unidades recogidas o incluye lotes o series no disponibles.",
                ));
            }
        }
        let marca = marca(db);
        let paquete=insertar_id(db,&format!("INSERT INTO inv_wms_paquetes(id_empresa,id_pedido,codigo,creado_por,created_at,updated_at)
            VALUES (?,?,?,?,{marca},{marca})"),(c.empresa,id,&codigo,c.usuario))?;
        for (reserva, cantidad) in lineas {
            db.exec_drop("INSERT INTO inv_wms_paquete_lineas(id_empresa,id_pedido,id_paquete,id_reserva,cantidad) VALUES (?,?,?,?,?)",(c.empresa,id,paquete,reserva,cantidad))?;
            db.exec_drop(&format!("UPDATE inv_wms_reservas SET empacada=empacada+?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,reserva))?;
        }
        evento(
            db,
            c,
            id,
            "empacado",
            Some(paquete),
            &codigo,
            Some((clave, &huella)),
        )?;
        Ok((paquete, true))
    })
}

pub(super) fn anular_paquete(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    paquete: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = wms::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        abierto(&p)?;
        let estado:String=db.exec_first("SELECT estado FROM inv_wms_paquetes WHERE id_empresa=? AND id_pedido=? AND id=? FOR UPDATE",(c.empresa,id,paquete))?.ok_or(NO_ENCONTRADO)?;
        if estado == "anulado" {
            return Ok(());
        }
        if estado != "empacado" {
            return Err(Error::Conflicto(
                "Solo puedes desarmar un paquete pendiente de despacho.",
            ));
        }
        let lineas:Vec<(u64,u64)>=db.exec("SELECT id_reserva,cantidad FROM inv_wms_paquete_lineas WHERE id_empresa=? AND id_paquete=?",(c.empresa,paquete))?;
        let marca = marca(db);
        for (reserva, cantidad) in lineas {
            db.exec_drop(&format!("UPDATE inv_wms_reservas SET empacada=empacada-?,updated_at={marca} WHERE id_empresa=? AND id=?"),(cantidad,c.empresa,reserva))?;
        }
        db.exec_drop(&format!("UPDATE inv_wms_paquetes SET estado='anulado',updated_at={marca} WHERE id_empresa=? AND id=?"),(c.empresa,paquete))?;
        evento(db, c, id, "paquete_anulado", Some(paquete), motivo, None)?;
        Ok(())
    })
}

pub(super) fn despachar(
    db: &mut Conexion,
    c: Contexto,
    periodo: u16,
    id: u64,
    paquete: u64,
    d: &Value,
    fiscal: venta::Fiscal,
    raiz: &Path,
) -> Result<(u64, bool), Error> {
    let forma = wms::texto(d, "forma_pago", 2)?;
    let plazo = entero(&d["plazo_dias"]).unwrap_or(0);
    let clave = wms::clave(d)?;
    let huella = wms::huella(json!([id, paquete, forma, plazo]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if let Some((_, recibo)) = previo(db, c, id, "despachado", clave, &huella)? {
            return Ok((recibo.ok_or(Error::Base)?, false));
        }
        abierto(&p)?;
        let (codigo,estado,factura):(String,String,Option<u64>)=db.exec_first("SELECT codigo,estado,id_documento FROM inv_wms_paquetes WHERE id_empresa=? AND id_pedido=? AND id=? FOR UPDATE",(c.empresa,id,paquete))?.ok_or(NO_ENCONTRADO)?;
        if factura.is_some() || estado != "empacado" {
            return Err(Error::Conflicto("El paquete ya fue despachado o anulado."));
        }
        let (hoy, anio) = fecha(db)?;
        if anio != periodo {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período actual para facturar.",
            ));
        }
        let filas:Vec<(u64,u64,u64,u64,u64)>=db.exec("SELECT r.id,r.id_partida,p.id_producto,p.precio,l.cantidad FROM inv_wms_paquete_lineas l
            JOIN inv_wms_reservas r ON r.id_empresa=l.id_empresa AND r.id=l.id_reserva
            JOIN inv_wms_partidas p ON p.id_empresa=r.id_empresa AND p.id=r.id_partida
            WHERE l.id_empresa=? AND l.id_paquete=? ORDER BY p.id,r.id",(c.empresa,paquete))?;
        let mut partidas: BTreeMap<u64, (u64, u64, u64, Vec<(u64, u64)>)> = BTreeMap::new();
        for (reserva, partida, producto, precio, cantidad) in filas {
            let fila = partidas
                .entry(partida)
                .or_insert((producto, precio, 0, vec![]));
            fila.2 += cantidad;
            fila.3.push((reserva, cantidad));
        }
        if partidas.is_empty() {
            return Err(Error::Conflicto("El paquete no contiene unidades."));
        }
        let lineas = partidas
            .values()
            .map(|(producto, precio, cantidad, _)| {
                json!({"id_producto":producto,"id_bodega":p.bodega,"cantidad":unidades(*cantidad),
            "precio":format!("{}.{:04}",precio/10000,precio%10000),"descuento":"0"})
            })
            .collect::<Vec<_>>();
        let reservas = partidas.values().map(|r| r.3.clone()).collect::<Vec<_>>();
        let datos = json!({"fecha":hoy,"id_tercero":p.cliente,"id_proyecto":p.proyecto,"forma_pago":forma,"plazo_dias":plazo,"observacion":format!("Pedido {} · Paquete {}",p.numero,codigo),"lineas":lineas});
        let ambito = Ambito {
            empresa: c.empresa,
            sucursal: c.sucursal,
            periodo,
        };
        let factura = venta::guardar_wms_en_transaccion(
            db, &ambito, c.usuario, &hoy, fiscal, &datos, raiz, &reservas,
        )
        .map_err(compatibilidad_contable)?;
        if let Some(quote) = p.cotizacion {
            db.exec_drop(
                "UPDATE com_documentos SET id_documento_origen=? WHERE id_empresa=? AND id=?",
                (quote, c.empresa, factura.id),
            )?;
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_paquetes SET estado='despachado',id_documento=?,despachado_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(factura.id,c.empresa,paquete))?;
        evento(
            db,
            c,
            id,
            "despachado",
            Some(factura.id),
            &format!("Paquete {codigo} · Factura {}", factura.numero),
            Some((clave, &huella)),
        )?;
        Ok((factura.id, true))
    })
}
