use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::{super::datos::Contexto, datos::NO_ENCONTRADO};
use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
};

pub(super) struct Partida {
    pub id: u64,
    pub id_producto: u64,
    pub producto: String,
    pub cantidad: u64,
    pub precio: u64,
    pub reservada: u64,
    pub entregada: u64,
}

impl Partida {
    pub(super) fn json(&self) -> Value {
        json!({"id":self.id,"id_producto":self.id_producto,"producto":self.producto,"cantidad":self.cantidad,"precio":self.precio,"reservada":self.reservada,"entregada":self.entregada})
    }
}
pub(super) fn partidas(db: &mut Conexion, c: Contexto, id: u64) -> Result<Vec<Partida>, Error> {
    let filas:Vec<(u64,u64,String,u64,u64,u64,u64)>=db.exec("SELECT p.id,p.id_producto,CONCAT(i.codigo,' · ',i.nombre),p.cantidad,p.precio,
        COALESCE((SELECT SUM(r.cantidad-r.despachada-r.liberada) FROM inv_wms_reservas r WHERE r.id_empresa=p.id_empresa AND r.id_partida=p.id),0),
        COALESCE((SELECT SUM(l.cantidad) FROM inv_wms_paquete_lineas l JOIN inv_wms_reservas r ON r.id_empresa=l.id_empresa AND r.id=l.id_reserva
            JOIN inv_wms_paquetes pk ON pk.id_empresa=l.id_empresa AND pk.id=l.id_paquete JOIN com_documentos d ON d.id_empresa=pk.id_empresa AND d.id=pk.id_documento
            WHERE r.id_empresa=p.id_empresa AND r.id_partida=p.id AND pk.estado='despachado' AND d.anulado_at IS NULL),0)
        FROM inv_wms_partidas p JOIN inv_productos i ON i.id_empresa=p.id_empresa AND i.id=p.id_producto WHERE p.id_empresa=? AND p.id_pedido=? ORDER BY p.id",(c.empresa,id))?;
    Ok(filas
        .into_iter()
        .map(
            |(id, id_producto, producto, cantidad, precio, reservada, entregada)| Partida {
                id,
                id_producto,
                producto,
                cantidad,
                precio,
                reservada,
                entregada,
            },
        )
        .collect())
}

pub(super) struct Reserva {
    pub id: u64,
    pub partida: u64,
    pub existencia: u64,
    pub producto: String,
    pub codigo_producto: String,
    pub barras: Option<String>,
    pub traza: String,
    pub ubicacion: String,
    pub cantidad: u64,
    pub recogida: u64,
    pub empacada: u64,
    pub despachada: u64,
    pub liberada: u64,
    pub disponible: bool,
    pub modo: String,
}

impl Reserva {
    pub(super) fn json(&self) -> Value {
        json!({"id":self.id,"partida":self.partida,"existencia":self.existencia,"producto":self.producto,"codigo_producto":self.codigo_producto,"barras":self.barras,"traza":self.traza,"ubicacion":self.ubicacion,"cantidad":self.cantidad,"recogida":self.recogida,"empacada":self.empacada,"despachada":self.despachada,"liberada":self.liberada,"disponible":self.disponible,"modo":self.modo})
    }
}
pub(super) fn reservas(db: &mut Conexion, c: Contexto, pedido: u64) -> Result<Vec<Reserva>, Error> {
    let filas:Vec<(u64,u64,u64,String,String,Option<String>,String,String)>=db.exec("SELECT r.id,r.id_partida,r.id_existencia,i.nombre,i.codigo,i.codigo_barras,t.codigo,u.codigo
        FROM inv_wms_reservas r JOIN inv_wms_existencias e ON e.id_empresa=r.id_empresa AND e.id=r.id_existencia
        JOIN inv_productos i ON i.id_empresa=e.id_empresa AND i.id=e.id_producto
        JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
        WHERE r.id_empresa=? AND r.id_pedido=? ORDER BY r.id",(c.empresa,pedido))?;
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let saldos:Vec<(u64,u64,u64,u64,u64,u64,bool,String)>=db.exec(format!("SELECT r.id,r.cantidad,r.recogida,r.empacada,r.despachada,r.liberada,
        NOT t.bloqueada AND (t.caducidad IS NULL OR t.caducidad>={hoy}) AND u.activa AND u.tipo IN ('almacen','preparacion'),w.modo
        FROM inv_wms_reservas r JOIN inv_wms_existencias e ON e.id_empresa=r.id_empresa AND e.id=r.id_existencia
        JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
        JOIN inv_wms_productos w ON w.id_empresa=e.id_empresa AND w.id_producto=e.id_producto
        WHERE r.id_empresa=? AND r.id_pedido=?"),(c.empresa,pedido))?;
    let mut saldos: BTreeMap<_, _> = saldos
        .into_iter()
        .map(|(id, a, b, c, d, e, f, g)| (id, (a, b, c, d, e, f, g)))
        .collect();
    filas
        .into_iter()
        .map(
            |(id, partida, existencia, producto, codigo_producto, barras, traza, ubicacion)| {
                let (cantidad, recogida, empacada, despachada, liberada, disponible, modo) =
                    saldos.remove(&id).ok_or(Error::Base)?;
                Ok(Reserva {
                    id,
                    partida,
                    existencia,
                    producto,
                    codigo_producto,
                    barras,
                    traza,
                    ubicacion,
                    cantidad,
                    recogida,
                    empacada,
                    despachada,
                    liberada,
                    disponible,
                    modo,
                })
            },
        )
        .collect()
}

pub(super) fn listado(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Value>, Error> {
    let fecha = db.sql("CAST(p.fecha AS CHAR)", "CAST(p.fecha AS TEXT)");
    let filas:Vec<(u64,String,String,String,String,String)>=db.exec(format!("SELECT p.id,p.numero,{fecha},n.nombre,b.nombre,p.estado FROM inv_wms_pedidos p JOIN erp_clientes c ON c.id_empresa=p.id_empresa AND c.id=p.id_cliente
        JOIN personas n ON n.id=c.id_persona JOIN inv_bodegas b ON b.id_empresa=p.id_empresa AND b.id=p.id_bodega
        WHERE p.id_empresa=? AND p.id_sucursal=? AND LOWER(CONCAT(p.numero,' ',n.nombre,' ',b.nombre)) LIKE ? ESCAPE '!' ORDER BY p.fecha DESC,p.id DESC LIMIT 51 OFFSET ?"),(c.empresa,c.sucursal,patron,salto))?;
    let mut resultado = vec![];
    for (id, numero, fecha, cliente, bodega, estado) in filas {
        let partidas = partidas(db, c, id)?;
        let (cantidad, reservada, entregada) = partidas.iter().fold((0, 0, 0), |(a, b, c), r| {
            (a + r.cantidad, b + r.reservada, c + r.entregada)
        });
        let estado = if estado == "confirmado" && cantidad > 0 && cantidad == entregada {
            "entregado"
        } else if estado == "confirmado" && entregada > 0 {
            "parcial"
        } else {
            &estado
        };
        resultado.push(json!({"id":id,"numero":numero,"fecha":fecha,"cliente":cliente,"bodega":bodega,"estado":estado,"cantidad":cantidad,"reservada":reservada,"entregada":entregada}));
    }
    Ok(resultado)
}

pub(super) type Paquete = (u64, String, String, Option<u64>, Option<String>, u64);
pub(super) fn paquetes(db: &mut Conexion, c: Contexto, id: u64) -> Result<Vec<Paquete>, Error> {
    Ok(db.exec("SELECT p.id,p.codigo,CASE WHEN d.anulado_at IS NOT NULL THEN 'factura_anulada' ELSE p.estado END,p.id_documento,d.numero,
        COALESCE((SELECT SUM(cantidad) FROM inv_wms_paquete_lineas l WHERE l.id_empresa=p.id_empresa AND l.id_paquete=p.id),0)
        FROM inv_wms_paquetes p LEFT JOIN com_documentos d ON d.id_empresa=p.id_empresa AND d.id=p.id_documento WHERE p.id_empresa=? AND p.id_pedido=? ORDER BY p.id DESC",(c.empresa,id))?)
}

pub(super) type Evento = (String, String, String, String);
pub(super) fn eventos(db: &mut Conexion, c: Contexto, id: u64) -> Result<Vec<Evento>, Error> {
    let fecha = db.sql("CAST(e.created_at AS CHAR)", "CAST(e.created_at AS TEXT)");
    Ok(db.exec(format!("SELECT {fecha},e.tipo,e.detalle,u.name FROM inv_wms_eventos e JOIN users u ON u.id=e.creado_por WHERE e.id_empresa=? AND e.id_pedido=? ORDER BY e.id DESC LIMIT 250"),(c.empresa,id))?)
}

pub(super) fn opciones(
    db: &mut Conexion,
    c: Contexto,
    catalogo: &str,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    match catalogo{
        "clientes"=>Ok(db.exec("SELECT c.id,CONCAT(n.identificacion,' · ',n.nombre) FROM erp_clientes c JOIN personas n ON n.id=c.id_persona WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL AND (LOWER(n.identificacion) LIKE ? ESCAPE '!' OR LOWER(n.nombre) LIKE ? ESCAPE '!') ORDER BY n.nombre,c.id LIMIT 21 OFFSET ?",(c.empresa,patron,patron,salto))?),
        "cotizaciones"=>{
            use super::cotizacion::{ELEGIBLE,DISPONIBLE};
            let hoy=crate::modulos::panel::infraestructura::fecha(db)?.0;
            Ok(db.exec(format!("SELECT d.id,CONCAT(d.numero,' · ',d.tercero) FROM com_documentos d
                WHERE d.id_empresa=? AND d.id_sucursal=? AND {ELEGIBLE} AND {DISPONIBLE}
                AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!')
                ORDER BY d.fecha DESC,d.id DESC LIMIT 21 OFFSET ?"),(c.empresa,c.sucursal,&hoy,&hoy,patron,patron,salto))?)
        },
        "productos"=>Ok(db.exec("SELECT p.id,CONCAT(p.codigo,' · ',p.nombre) FROM inv_productos p JOIN inv_wms_productos w ON w.id_empresa=p.id_empresa AND w.id_producto=p.id WHERE p.id_empresa=? AND p.activo AND p.tipo_producto='producto' AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!') ORDER BY p.nombre,p.id LIMIT 21 OFFSET ?",(c.empresa,patron,patron,salto))?),
        _=>Err(NO_ENCONTRADO),
    }
}
