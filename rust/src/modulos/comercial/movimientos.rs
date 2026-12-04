use serde_json::json;
use sha2::{Digest, Sha256};

use super::compra::Error;
use crate::{
    modulos::{configuracion::persistencia::marca, empresas::insertar_id},
    persistencia::{Conexion, Consulta},
};

pub(super) struct Movimiento<'a> {
    pub empresa: u64,
    pub usuario: u64,
    pub producto: u64,
    pub bodega: u64,
    pub cantidad: u64,
    pub motivo: &'a str,
    pub referencia: &'a str,
}

pub(super) fn salida(db: &mut Conexion, movimiento: Movimiento<'_>) -> Result<(u64, u64), Error> {
    let Movimiento {
        empresa,
        usuario,
        producto,
        bodega,
        cantidad,
        motivo,
        referencia,
    } = movimiento;
    let (anterior, costo): (u64,u64) = db.exec_first(
        "SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa = ? AND id_producto = ? AND id_bodega = ? FOR UPDATE",
        (empresa,producto,bodega))?.unwrap_or_default();
    let saldo = anterior.checked_sub(cantidad).ok_or(Error::Conflicto(
        "Existencia insuficiente para registrar los productos en la bodega seleccionada.",
    ))?;
    let promedio = if saldo == 0 { 0 } else { costo };
    let huella =
        format!("{:x}", Sha256::digest(json!({
        "tipo":"salida","id_producto":producto,"id_bodega":bodega,"id_bodega_destino":null,
        "cantidad":cantidad,"costo_unitario":null,"motivo":motivo,"referencia":referencia
    }).to_string().as_bytes()));
    let marca = marca(db);
    let operacion = insertar_id(db, &format!("INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at)
        VALUES (?,?,?,?,'salida',?,?,?,?,?,{marca})"), (empresa,usuario,producto,bodega,cantidad,costo,motivo,referencia,huella))?;
    db.exec_drop("UPDATE inv_existencias SET cantidad = ?, costo_promedio = ? WHERE id_empresa = ? AND id_producto = ? AND id_bodega = ?",
        (saldo,promedio,empresa,producto,bodega))?;
    db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
        VALUES (?,?,?,?,?,?,?,?,?)", (empresa,operacion,producto,bodega,-(cantidad as i64),anterior,saldo,costo,promedio))?;
    let valor = valor(cantidad, costo);
    Ok((operacion, valor))
}

pub(super) fn reponer(
    db: &mut Conexion,
    movimiento: Movimiento<'_>,
    costo: u64,
) -> Result<u64, Error> {
    let Movimiento {
        empresa,
        usuario,
        producto,
        bodega,
        cantidad,
        motivo,
        referencia,
    } = movimiento;
    let (anterior, promedio): (u64,u64) = db.exec_first(
        "SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa = ? AND id_producto = ? AND id_bodega = ? FOR UPDATE",
        (empresa,producto,bodega))?.ok_or(Error::Conflicto("Revisa la existencia del producto antes de anular."))?;
    let saldo = anterior
        .checked_add(cantidad)
        .filter(|saldo| *saldo <= 1_000_000_000)
        .ok_or(Error::Conflicto(
            "La reposición supera el máximo de existencia admitido.",
        ))?;
    let promedio = ((u128::from(anterior) * u128::from(promedio)
        + u128::from(cantidad) * u128::from(costo)
        + u128::from(saldo / 2))
        / u128::from(saldo)) as u64;
    let huella =
        format!("{:x}", Sha256::digest(json!({
        "tipo":"entrada","id_producto":producto,"id_bodega":bodega,"id_bodega_destino":null,
        "cantidad":cantidad,"costo_unitario":costo,"motivo":motivo,"referencia":referencia,
    }).to_string().as_bytes()));
    let marca = marca(db);
    let operacion = insertar_id(db,&format!("INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at)
        VALUES (?,?,?,?,'entrada',?,?,?,?,?,{marca})"),
        (empresa,usuario,producto,bodega,cantidad,costo,motivo,referencia,huella))?;
    db.exec_drop(
        "UPDATE inv_existencias SET cantidad = ?,costo_promedio = ?
        WHERE id_empresa = ? AND id_producto = ? AND id_bodega = ?",
        (saldo, promedio, empresa, producto, bodega),
    )?;
    db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
        VALUES (?,?,?,?,?,?,?,?,?)", (empresa,operacion,producto,bodega,cantidad,anterior,saldo,costo,promedio))?;
    Ok(operacion)
}

pub(super) fn valor(cantidad: u64, costo: u64) -> u64 {
    ((u128::from(cantidad) * u128::from(costo) + 50_000) / 100_000) as u64
}

pub(super) fn verificar_bodega(
    db: &mut Conexion,
    empresa: u64,
    sucursal: Option<u64>,
    producto: u64,
    bodega: u64,
) -> Result<(), Error> {
    use super::compra::campo;
    let producto: Option<u64> = db.exec_first(
        "SELECT id FROM inv_productos
        WHERE id_empresa = ? AND id = ? AND activo AND tipo_producto = 'producto' FOR UPDATE",
        (empresa, producto),
    )?;
    if producto.is_none() {
        return Err(campo(
            "id_producto",
            "El producto de la recepción debe estar activo.",
        ));
    }
    let bodega: Option<(u64, Option<u64>)> = db.exec_first(
        "SELECT id,id_sucursal FROM inv_bodegas
        WHERE id_empresa = ? AND id = ? AND activo FOR UPDATE",
        (empresa, bodega),
    )?;
    if bodega.is_none_or(|(_, id)| sucursal.is_some() && id != sucursal) {
        return Err(campo(
            "id_bodega",
            "La bodega de la recepción debe estar activa y disponible para esta operación.",
        ));
    }
    Ok(())
}
