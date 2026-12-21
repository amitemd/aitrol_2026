use axum::http::StatusCode;
use serde_json::{Value, json};

use super::datos::Contexto;
use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
};

pub(super) type Pendiente = (
    u64,
    u64,
    u64,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    u64,
    Option<u64>,
    bool,
);
pub(super) type Existencia = (
    u64,
    u64,
    u64,
    u64,
    String,
    String,
    String,
    String,
    Option<String>,
    u64,
    String,
);
pub(super) type Ubicacion = (u64, String, String, String, String, bool);
pub(super) type Conciliacion = (u64, u64, String, String, u64, u64, u64, u64, u64, u64);
pub(super) type Historial = (u64, String, String, i64, String, Option<u64>, String);

const PENDIENTES:&str="SELECT p.id,p.id_producto,p.id_bodega,CONCAT(i.codigo,' · ',i.nombre),b.nombre,w.modo,t.codigo,CAST(t.caducidad AS CHAR),p.saldo,p.id_operacion,
    CASE WHEN o.tipo='transferencia' AND o.id_traslado_original IS NULL AND o.recibido_at IS NULL THEN true ELSE false END
    FROM inv_wms_pendientes p JOIN inv_productos i ON i.id_empresa=p.id_empresa AND i.id=p.id_producto
    JOIN inv_bodegas b ON b.id_empresa=p.id_empresa AND b.id=p.id_bodega
    JOIN inv_wms_productos w ON w.id_empresa=p.id_empresa AND w.id_producto=p.id_producto
    LEFT JOIN inv_wms_trazas t ON t.id_empresa=p.id_empresa AND t.id=p.id_traza
    LEFT JOIN inv_operaciones o ON o.id_empresa=p.id_empresa AND o.id=p.id_operacion
    WHERE p.id_empresa=? AND b.id_sucursal=?";
const EXISTENCIAS:&str="SELECT e.id,e.id_traza,e.id_producto,e.id_bodega,CONCAT(p.codigo,' · ',p.nombre),b.nombre,CONCAT(u.codigo,' · ',u.nombre),t.codigo,CAST(t.caducidad AS CHAR),e.cantidad,
    CASE WHEN t.bloqueada THEN 'Bloqueado' WHEN t.caducidad<CURRENT_DATE THEN 'Caducado' WHEN NOT u.activa OR u.tipo NOT IN ('almacen','preparacion') THEN 'En revisión' ELSE 'Disponible' END
    FROM inv_wms_existencias e JOIN inv_productos p ON p.id_empresa=e.id_empresa AND p.id=e.id_producto
    JOIN inv_bodegas b ON b.id_empresa=e.id_empresa AND b.id=e.id_bodega
    JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
    JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza
    WHERE e.id_empresa=? AND b.id_sucursal=?";

pub(super) fn pendientes(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Pendiente>, Error> {
    let sql = format!(
        "{PENDIENTES} AND p.saldo>0 AND LOWER(CONCAT(i.codigo,' ',i.nombre,' ',b.nombre,' ',COALESCE(t.codigo,''))) LIKE ? ESCAPE '!' ORDER BY p.id DESC LIMIT 51 OFFSET ?",
    );
    let pg = sql.replace(" AS CHAR)", " AS TEXT)").replace(
        "CURRENT_DATE",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let mysql = sql.replace("CURRENT_DATE", "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)");
    Ok(db.exec(db.sql(&mysql, &pg), (c.empresa, c.sucursal, patron, salto))?)
}
pub(super) fn pendiente(db: &mut Conexion, c: Contexto, id: u64) -> Result<Pendiente, Error> {
    let sql = format!("{PENDIENTES} AND p.id=?");
    let pg = sql.replace(" AS CHAR)", " AS TEXT)").replace(
        "CURRENT_DATE",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let mysql = sql.replace("CURRENT_DATE", "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)");
    Ok(db
        .exec_first(db.sql(&mysql, &pg), (c.empresa, c.sucursal, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?)
}
pub(super) fn existencias(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Existencia>, Error> {
    let sql = format!(
        "{EXISTENCIAS} AND e.cantidad>0 AND LOWER(CONCAT(p.codigo,' ',p.nombre,' ',b.nombre,' ',u.codigo,' ',u.nombre,' ',t.codigo)) LIKE ? ESCAPE '!' ORDER BY p.nombre,b.nombre,t.caducidad,e.id LIMIT 51 OFFSET ?"
    );
    let pg = sql.replace(" AS CHAR)", " AS TEXT)").replace(
        "CURRENT_DATE",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let mysql = sql.replace("CURRENT_DATE", "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)");
    Ok(db.exec(db.sql(&mysql, &pg), (c.empresa, c.sucursal, patron, salto))?)
}
pub(super) fn existencia(db: &mut Conexion, c: Contexto, id: u64) -> Result<Existencia, Error> {
    let sql = format!("{EXISTENCIAS} AND e.id=?");
    let pg = sql.replace(" AS CHAR)", " AS TEXT)").replace(
        "CURRENT_DATE",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    let mysql = sql.replace("CURRENT_DATE", "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)");
    Ok(db
        .exec_first(db.sql(&mysql, &pg), (c.empresa, c.sucursal, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?)
}
pub(super) fn ubicaciones(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Ubicacion>, Error> {
    Ok(db.exec("SELECT u.id,b.nombre,u.codigo,u.nombre,u.tipo,u.activa FROM inv_wms_ubicaciones u JOIN inv_bodegas b ON b.id_empresa=u.id_empresa AND b.id=u.id_bodega
        WHERE u.id_empresa=? AND b.id_sucursal=? AND LOWER(CONCAT(b.nombre,' ',u.codigo,' ',u.nombre)) LIKE ? ESCAPE '!' ORDER BY b.nombre,u.codigo LIMIT 51 OFFSET ?",(c.empresa,c.sucursal,patron,salto))?)
}
pub(super) fn conciliacion(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Conciliacion>, Error> {
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    Ok(db.exec(format!("WITH claves AS (
      SELECT a.id_empresa,a.id_producto,a.id_bodega FROM inv_existencias a JOIN inv_wms_productos w ON w.id_empresa=a.id_empresa AND w.id_producto=a.id_producto WHERE a.id_empresa=?
      UNION SELECT id_empresa,id_producto,id_bodega FROM inv_wms_pendientes WHERE id_empresa=?
      UNION SELECT id_empresa,id_producto,id_bodega FROM inv_wms_existencias WHERE id_empresa=?
    ), reservas AS (
      SELECT id_empresa,id_existencia,SUM(cantidad-despachada-liberada) cantidad FROM inv_wms_reservas WHERE id_empresa=? GROUP BY id_empresa,id_existencia
    ), ubicadas AS (
      SELECT e.id_empresa,e.id_producto,e.id_bodega,SUM(e.cantidad) cantidad,SUM(COALESCE(res.cantidad,0)) reservada,
        SUM(CASE WHEN NOT t.bloqueada AND (t.caducidad IS NULL OR t.caducidad>={hoy}) AND u.activa AND u.tipo IN ('almacen','preparacion') THEN GREATEST(e.cantidad-COALESCE(res.cantidad,0),0) ELSE 0 END) disponible
      FROM inv_wms_existencias e JOIN inv_wms_trazas t ON t.id_empresa=e.id_empresa AND t.id=e.id_traza
      JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
      LEFT JOIN reservas res ON res.id_empresa=e.id_empresa AND res.id_existencia=e.id
      WHERE e.id_empresa=? GROUP BY e.id_empresa,e.id_producto,e.id_bodega
    ), pendientes AS (SELECT id_empresa,id_producto,id_bodega,SUM(saldo) cantidad FROM inv_wms_pendientes WHERE id_empresa=? GROUP BY id_empresa,id_producto,id_bodega)
    SELECT k.id_producto,k.id_bodega,CONCAT(p.codigo,' · ',p.nombre),b.nombre,COALESCE(a.cantidad,0),COALESCE(u.cantidad,0),COALESCE(r.cantidad,0),COALESCE(u.disponible,0),COALESCE(u.reservada,0),COALESCE(a.costo_promedio,0)
    FROM claves k JOIN inv_productos p ON p.id_empresa=k.id_empresa AND p.id=k.id_producto
    JOIN inv_bodegas b ON b.id_empresa=k.id_empresa AND b.id=k.id_bodega
    LEFT JOIN inv_existencias a ON a.id_empresa=k.id_empresa AND a.id_producto=k.id_producto AND a.id_bodega=k.id_bodega
    LEFT JOIN ubicadas u ON u.id_empresa=k.id_empresa AND u.id_producto=k.id_producto AND u.id_bodega=k.id_bodega
    LEFT JOIN pendientes r ON r.id_empresa=k.id_empresa AND r.id_producto=k.id_producto AND r.id_bodega=k.id_bodega
    WHERE b.id_sucursal=? AND LOWER(CONCAT(p.codigo,' ',p.nombre,' ',b.nombre)) LIKE ? ESCAPE '!' ORDER BY p.nombre,b.nombre,k.id_producto LIMIT 51 OFFSET ?"),
    (c.empresa,c.empresa,c.empresa,c.empresa,c.empresa,c.empresa,c.sucursal,patron,salto))?)
}
pub(super) fn ubicaciones_bodega(
    db: &mut Conexion,
    c: Contexto,
    bodega: u64,
) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT u.id,CONCAT(u.codigo,' · ',u.nombre,' (',u.tipo,')') FROM inv_wms_ubicaciones u JOIN inv_bodegas b ON b.id_empresa=u.id_empresa AND b.id=u.id_bodega
        WHERE u.id_empresa=? AND b.id_sucursal=? AND u.id_bodega=? AND u.activa AND b.activo ORDER BY u.codigo,u.id",(c.empresa,c.sucursal,bodega))?)
}
pub(super) fn opciones(
    db: &mut Conexion,
    c: Contexto,
    catalogo: &str,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    match catalogo{
        "productos"=>Ok(db.exec("SELECT p.id,CONCAT(p.codigo,' · ',p.nombre) FROM inv_productos p WHERE p.id_empresa=? AND p.activo AND p.tipo_producto='producto'
            AND NOT EXISTS (SELECT 1 FROM inv_wms_productos w WHERE w.id_empresa=p.id_empresa AND w.id_producto=p.id)
            AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!') ORDER BY p.nombre,p.id LIMIT 21 OFFSET ?",(c.empresa,patron,patron,salto))?),
        "bodegas"=>Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo
            AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(c.empresa,c.sucursal,patron,patron,salto))?),
        _=>Err(Error::Estado(StatusCode::NOT_FOUND)),
    }
}
pub(super) fn historial(
    db: &mut Conexion,
    c: Contexto,
    traza: u64,
) -> Result<((String, String, Option<String>, bool), Vec<Historial>), Error> {
    let fecha = db.sql("CAST(t.caducidad AS CHAR)", "CAST(t.caducidad AS TEXT)");
    let info=db.exec_first(format!("SELECT CONCAT(p.codigo,' · ',p.nombre),t.codigo,{fecha},t.bloqueada FROM inv_wms_trazas t JOIN inv_productos p ON p.id_empresa=t.id_empresa AND p.id=t.id_producto
        WHERE t.id_empresa=? AND t.id=? AND (
        EXISTS(SELECT 1 FROM inv_wms_existencias e JOIN inv_bodegas b ON b.id_empresa=e.id_empresa AND b.id=e.id_bodega WHERE e.id_empresa=t.id_empresa AND e.id_traza=t.id AND b.id_sucursal=?)
        OR EXISTS(SELECT 1 FROM inv_wms_pendientes pp JOIN inv_bodegas b ON b.id_empresa=pp.id_empresa AND b.id=pp.id_bodega WHERE pp.id_empresa=t.id_empresa AND pp.id_traza=t.id AND b.id_sucursal=?))"),
        (c.empresa,traza,c.sucursal,c.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let fecha = db.sql("CAST(v.created_at AS CHAR)", "CAST(v.created_at AS TEXT)");
    let historial=db.exec(format!("SELECT v.id,{fecha},v.tipo,v.variacion,v.motivo,v.id_operacion,CONCAT(b.nombre,' · ',COALESCE(u.codigo,'Pendiente de ubicación'))
        FROM inv_wms_movimientos v LEFT JOIN inv_wms_existencias e ON e.id_empresa=v.id_empresa AND e.id=v.id_existencia
        LEFT JOIN inv_wms_pendientes p ON p.id_empresa=v.id_empresa AND p.id=v.id_pendiente
        JOIN inv_bodegas b ON b.id_empresa=v.id_empresa AND b.id=COALESCE(e.id_bodega,p.id_bodega)
        LEFT JOIN inv_wms_ubicaciones u ON u.id_empresa=e.id_empresa AND u.id=e.id_ubicacion
        WHERE v.id_empresa=? AND b.id_sucursal=? AND COALESCE(e.id_traza,p.id_traza)=? ORDER BY v.id DESC LIMIT 250",
        ),(c.empresa,c.sucursal,traza))?;
    Ok((info, historial))
}
pub(super) fn json_pendiente(f: &Pendiente) -> Value {
    json!({"id":f.0,"id_producto":f.1,"id_bodega":f.2,"producto":f.3,"bodega":f.4,"modo":f.5,"codigo":f.6,"caducidad":f.7,"saldo":f.8,"id_operacion":f.9,"en_transito":f.10})
}
pub(super) fn json_existencia(f: &Existencia) -> Value {
    json!({"id":f.0,"id_traza":f.1,"id_producto":f.2,"id_bodega":f.3,"producto":f.4,"bodega":f.5,"ubicacion":f.6,"codigo":f.7,"caducidad":f.8,"cantidad":f.9,"estado":f.10})
}
