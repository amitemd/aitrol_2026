use axum::http::StatusCode;
use serde_json::{Value, json};

use super::super::{
    datos::{self, Contexto},
    existencias,
};
use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra},
        configuracion::{administracion::Error, persistencia::marca},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const CLAVE_USADA: Error =
    Error::Conflicto("La referencia de operación ya corresponde a otra acción.");

pub(super) struct Pedido {
    pub id: u64,
    pub cliente: u64,
    pub bodega: u64,
    pub numero: String,
    pub estado: String,
    pub fecha: String,
    pub cotizacion: Option<u64>,
    pub proyecto: Option<u64>,
    pub observacion: Option<String>,
}

pub(super) fn pedido(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    bloquear: bool,
) -> Result<Pedido, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let (cliente,bodega,numero,estado,fecha,cotizacion,proyecto,observacion) = db.exec_first::<(u64,u64,String,String,String,Option<u64>,Option<u64>,Option<String>),_>(
        format!("SELECT id_cliente,id_bodega,numero,estado,{fecha},id_cotizacion,id_proyecto,observacion FROM inv_wms_pedidos
            WHERE id_empresa=? AND id_sucursal=? AND id=?{bloqueo}"), (c.empresa,c.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Pedido {
        id,
        cliente,
        bodega,
        numero,
        estado,
        fecha,
        cotizacion,
        proyecto,
        observacion,
    })
}

pub(super) fn abierto(p: &Pedido) -> Result<(), Error> {
    if p.estado != "confirmado" {
        return Err(Error::Conflicto(
            "Confirma el pedido antes de realizar su preparación.",
        ));
    }
    Ok(())
}

fn opcional_id(d: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if d[campo].is_null() || d[campo].as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    Ok(Some(datos::id(d, campo)?))
}

pub(super) fn validar_producto(
    db: &mut Conexion,
    c: Contexto,
    producto: u64,
    cantidad: u64,
) -> Result<(), Error> {
    datos::producto(db, c, producto)?;
    let modo = existencias::modo(db, c.empresa, producto)
        .map_err(compatibilidad_contable)?
        .ok_or(Error::Campo(
            "id_producto",
            "Activa primero la trazabilidad del producto en Gestión de almacenes.",
        ))?;
    if modo == "serie" && cantidad % 1000 != 0 {
        return Err(Error::Campo(
            "cantidad",
            "Los productos serializados requieren unidades enteras.",
        ));
    }
    Ok(())
}

fn precio(d: &Value) -> Result<u64, Error> {
    compra::numero(d.get("precio"), 4)
        .filter(|v| *v > 0 && *v <= 1_000_000_000_000)
        .ok_or(Error::Campo(
            "precio",
            "Ingresa un precio positivo de hasta cuatro decimales.",
        ))
}

fn guardar_partida(
    db: &mut Conexion,
    c: Contexto,
    pedido: u64,
    producto: u64,
    cantidad: u64,
    precio: u64,
    clave: Option<(&str, &str)>,
) -> Result<u64, Error> {
    validar_producto(db, c, producto, cantidad)?;
    let total: u64 = db
        .exec_first(
            "SELECT COUNT(*) FROM inv_wms_partidas WHERE id_empresa=? AND id_pedido=?",
            (c.empresa, pedido),
        )?
        .unwrap_or_default();
    if total >= 100 {
        return Err(Error::Conflicto("El pedido admite hasta cien partidas."));
    }
    let marca = marca(db);
    let uuid = db.sql("?", "CAST(? AS UUID)");
    Ok(insertar_id(db,&format!("INSERT INTO inv_wms_partidas(id_empresa,id_pedido,id_producto,cantidad,precio,clave_operacion,huella,creado_por,created_at,updated_at)
        VALUES (?,?,?,?,?,{uuid},?,?,{marca},{marca})"),(c.empresa,pedido,producto,cantidad,precio,clave.map(|v|v.0),clave.map(|v|v.1),c.usuario))?)
}

pub(super) fn crear(
    db: &mut Conexion,
    c: Contexto,
    periodo: u16,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let bodega = datos::id(d, "id_bodega")?;
    let cotizacion = opcional_id(d, "id_cotizacion")?;
    let cliente = opcional_id(d, "id_cliente")?;
    let emision = datos::texto(d, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(emision) || emision[..4].parse::<u16>() != Ok(periodo) {
        return Err(Error::Campo(
            "fecha",
            "Selecciona una fecha del período activo.",
        ));
    }
    let numero =
        crate::modulos::configuracion::administracion::opcional(&d["numero"], "numero", 60)?
            .map(str::to_uppercase);
    let observacion = crate::modulos::configuracion::administracion::opcional(
        &d["observacion"],
        "observacion",
        250,
    )?;
    let clave = datos::clave(d)?;
    let huella = datos::huella(json!([
        bodega,
        cotizacion,
        cliente,
        emision,
        numero,
        observacion
    ]));
    transaccion_empresa(db, c.empresa, |db| {
        let uuid = db.sql("?", "CAST(? AS UUID)");
        if let Some((id,sucursal,previa))=db.exec_first::<(u64,u64,String),_>(format!("SELECT id,id_sucursal,huella FROM inv_wms_pedidos WHERE id_empresa=? AND clave_operacion={uuid}"),(c.empresa,clave))?{
            return if sucursal==c.sucursal&&previa==huella{Ok((id,false))}else{Err(CLAVE_USADA)};
        }
        datos::bodega(db, c, bodega)?;
        let (cliente, proyecto) = if let Some(quote) = cotizacion {
            super::cotizacion::validar(db,c,quote,emision)?;
            let (cliente_quote,proyecto):(u64,Option<u64>)=db.exec_first("SELECT id_cliente,id_proyecto FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='cotizaciones' AND anulado_at IS NULL FOR UPDATE",(c.empresa,c.sucursal,quote))?.ok_or(Error::Campo("id_cotizacion","Selecciona una cotización vigente de la sucursal."))?;
            if cliente.is_some_and(|id| id != cliente_quote) {
                return Err(Error::Campo(
                    "id_cliente",
                    "El cliente debe coincidir con la cotización.",
                ));
            }
            if db
                .exec_first::<u64, _>(
                    "SELECT id FROM inv_wms_pedidos WHERE id_empresa=? AND id_cotizacion=?",
                    (c.empresa, quote),
                )?
                .is_some()
            {
                return Err(Error::Campo(
                    "id_cotizacion",
                    "La cotización ya tiene un pedido asociado.",
                ));
            }
            (cliente_quote, proyecto)
        } else {
            (
                cliente.ok_or(Error::Campo(
                    "id_cliente",
                    "Selecciona el cliente del pedido.",
                ))?,
                None,
            )
        };
        if db.exec_first::<u64,_>("SELECT id FROM erp_clientes WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL FOR UPDATE",(c.empresa,cliente))?.is_none(){return Err(Error::Campo("id_cliente","Selecciona un cliente activo de tu empresa."));}
        let numero = match numero.clone() {
            Some(n) => n,
            None => {
                let secuencia: u64 = db
                    .exec_first(
                        "SELECT COUNT(*)+1 FROM inv_wms_pedidos WHERE id_empresa=?",
                        (c.empresa,),
                    )?
                    .unwrap_or(1);
                format!("PV-{periodo}-{secuencia:06}")
            }
        };
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM inv_wms_pedidos WHERE id_empresa=? AND numero=?",
                (c.empresa, &numero),
            )?
            .is_some()
        {
            return Err(Error::Campo("numero", "El número de pedido ya existe."));
        }
        let marca = marca(db);
        let id=insertar_id(db,&format!("INSERT INTO inv_wms_pedidos(id_empresa,id_sucursal,id_cliente,id_bodega,id_cotizacion,id_proyecto,numero,fecha,observacion,clave_operacion,huella,creado_por,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,?,?,{uuid},?,?,{marca},{marca})"),
            mysql::Params::Positional(vec![c.empresa.into(),c.sucursal.into(),cliente.into(),bodega.into(),cotizacion.into(),proyecto.into(),numero.into(),emision.into(),observacion.into(),clave.into(),huella.into(),c.usuario.into()]))?;
        if let Some(quote) = cotizacion {
            let lineas:Vec<(Option<u64>,u64,u64)>=db.exec("SELECT id_producto,cantidad,precio FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(c.empresa,quote))?;
            if lineas.is_empty() {
                return Err(Error::Campo(
                    "id_cotizacion",
                    "La cotización no contiene productos.",
                ));
            }
            for (producto, cantidad, precio) in lineas {
                guardar_partida(db,c,id,producto.ok_or(Error::Campo("id_cotizacion","Un pedido de almacén requiere productos inventariables en cada partida de la cotización."))?,cantidad,precio,None)?;
            }
        }
        evento(db, c, id, "creado", None, "Pedido registrado", None)?;
        Ok((id, true))
    })
}

pub(super) fn agregar_partida(
    db: &mut Conexion,
    c: Contexto,
    id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let producto = datos::id(d, "id_producto")?;
    let cantidad = datos::cantidad(d)?;
    let precio = precio(d)?;
    let clave = datos::clave(d)?;
    let huella = datos::huella(json!([id, producto, cantidad, precio]));
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        let uuid = db.sql("?", "CAST(? AS UUID)");
        if let Some((previa,orden,h))=db.exec_first::<(u64,u64,String),_>(format!("SELECT id,id_pedido,huella FROM inv_wms_partidas WHERE id_empresa=? AND clave_operacion={uuid}"),(c.empresa,clave))?{
            return if orden==id&&h==huella{Ok((previa,false))}else{Err(CLAVE_USADA)};
        }
        if p.estado != "borrador" {
            return Err(Error::Conflicto(
                "Solo puedes editar partidas de un pedido en borrador.",
            ));
        }
        if p.cotizacion.is_some() {
            return Err(Error::Conflicto(
                "El pedido conserva las partidas de su cotización.",
            ));
        }
        let registro = guardar_partida(
            db,
            c,
            id,
            producto,
            cantidad,
            precio,
            Some((clave, &huella)),
        )?;
        evento(
            db,
            c,
            id,
            "partida",
            Some(registro),
            "Partida registrada",
            None,
        )?;
        Ok((registro, true))
    })
}

pub(super) fn evento(
    db: &mut Conexion,
    c: Contexto,
    pedido: u64,
    tipo: &str,
    registro: Option<u64>,
    detalle: &str,
    clave: Option<(&str, &str)>,
) -> Result<u64, Error> {
    let marca = marca(db);
    let uuid = db.sql("?", "CAST(? AS UUID)");
    Ok(insertar_id(db,&format!("INSERT INTO inv_wms_eventos(id_empresa,id_pedido,tipo,id_registro,detalle,clave_operacion,huella,creado_por,created_at,updated_at)
        VALUES (?,?,?,?,?,{uuid},?,?,{marca},{marca})"),(c.empresa,pedido,tipo,registro,detalle,clave.map(|v|v.0),clave.map(|v|v.1),c.usuario))?)
}

pub(super) fn previo(
    db: &mut Conexion,
    c: Contexto,
    pedido: u64,
    tipo: &str,
    clave: &str,
    huella: &str,
) -> Result<Option<(u64, Option<u64>)>, Error> {
    let uuid = db.sql("?", "CAST(? AS UUID)");
    let anterior:Option<(u64,u64,String,Option<u64>,String)>=db.exec_first(format!("SELECT id,id_pedido,tipo,id_registro,huella FROM inv_wms_eventos WHERE id_empresa=? AND clave_operacion={uuid}"),(c.empresa,clave))?;
    match anterior {
        Some((ev, orden, t, registro, h)) if orden == pedido && t == tipo && h == huella => {
            Ok(Some((ev, registro)))
        }
        Some(_) => Err(CLAVE_USADA),
        None => Ok(None),
    }
}

pub(super) fn confirmar(db: &mut Conexion, c: Contexto, id: u64, d: &Value) -> Result<(), Error> {
    let motivo = datos::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if p.estado == "confirmado" {
            return Ok(());
        }
        if p.estado != "borrador" {
            return Err(Error::Conflicto("El pedido no puede confirmarse."));
        }
        if let Some(quote) = p.cotizacion {
            super::cotizacion::validar(db,c,quote,&p.fecha)?;
        }
        let cantidad: u64 = db
            .exec_first(
                "SELECT COUNT(*) FROM inv_wms_partidas WHERE id_empresa=? AND id_pedido=?",
                (c.empresa, id),
            )?
            .unwrap_or_default();
        if cantidad == 0 {
            return Err(Error::Conflicto(
                "Agrega al menos un producto antes de confirmar.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_pedidos SET estado='confirmado',updated_at={marca} WHERE id_empresa=? AND id=?"),(c.empresa,id))?;
        evento(db, c, id, "confirmado", None, motivo, None)?;
        Ok(())
    })
}

pub(super) fn cancelar(db: &mut Conexion, c: Contexto, id: u64, d: &Value) -> Result<(), Error> {
    let motivo = datos::texto(d, "motivo", 250)?;
    transaccion_empresa(db, c.empresa, |db| {
        let p = pedido(db, c, id, true)?;
        if p.estado == "cancelado" {
            return Ok(());
        }
        let partidas = super::consultas::partidas(db, c, id)?;
        if !partidas.is_empty() && partidas.iter().all(|p| p.cantidad == p.entregada) {
            return Err(Error::Conflicto("El pedido está completamente entregado."));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_wms_reservas SET liberada=cantidad-despachada,recogida=despachada,empacada=despachada,updated_at={marca} WHERE id_empresa=? AND id_pedido=?"),(c.empresa,id))?;
        db.exec_drop(&format!("UPDATE inv_wms_paquetes SET estado='anulado',updated_at={marca} WHERE id_empresa=? AND id_pedido=? AND estado='empacado'"),(c.empresa,id))?;
        db.exec_drop(&format!("UPDATE inv_wms_pedidos SET estado='cancelado',updated_at={marca} WHERE id_empresa=? AND id=?"),(c.empresa,id))?;
        evento(db, c, id, "cancelado", None, motivo, None)?;
        Ok(())
    })
}
