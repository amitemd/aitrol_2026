use super::super::datos::Contexto;
use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
};
use axum::http::StatusCode;
use serde_json::{Value, json};

pub(super) type Linea = (
    u64,
    String,
    String,
    String,
    u64,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
);
pub(super) type Evento = (String, String, String, Option<u64>, Option<u64>, String);

pub(super) fn listado(
    db: &mut Conexion,
    c: Contexto,
    patron: &str,
    salto: u64,
) -> Result<Vec<Value>, Error> {
    let fecha = db.sql("CAST(c.fecha AS CHAR)", "CAST(c.fecha AS TEXT)");
    let filas:Vec<(u64,String,String,String,String,String,u64,u64)>=db.exec(format!("SELECT c.id,c.numero,{fecha},b.nombre,COALESCE(u.codigo,'Toda la bodega'),c.estado,
        (SELECT COUNT(*) FROM inv_wms_conteo_lineas l WHERE l.id_empresa=c.id_empresa AND l.id_conteo=c.id),
        (SELECT COUNT(*) FROM inv_wms_conteo_lineas l WHERE l.id_empresa=c.id_empresa AND l.id_conteo=c.id AND l.contada IS NOT NULL)
        FROM inv_wms_conteos c JOIN inv_bodegas b ON b.id_empresa=c.id_empresa AND b.id=c.id_bodega LEFT JOIN inv_wms_ubicaciones u ON u.id_empresa=c.id_empresa AND u.id=c.id_ubicacion
        WHERE c.id_empresa=? AND c.id_sucursal=? AND LOWER(CONCAT(c.numero,' ',b.nombre,' ',COALESCE(u.codigo,''))) LIKE ? ESCAPE '!' ORDER BY c.fecha DESC,c.id DESC LIMIT 51 OFFSET ?"),(c.empresa,c.sucursal,patron,salto))?;
    Ok(filas.into_iter().map(|(id,numero,fecha,bodega,ubicacion,estado,lineas,contadas)|json!({"id":id,"numero":numero,"fecha":fecha,"bodega":bodega,"ubicacion":ubicacion,"estado":estado,"lineas":lineas,"contadas":contadas})).collect())
}
pub(super) fn lineas(db: &mut Conexion, c: Contexto, id: u64) -> Result<Vec<Linea>, Error> {
    Ok(db.exec("SELECT l.id,CONCAT(p.codigo,' · ',p.nombre),u.codigo,t.codigo,l.esperada,l.contada,l.costo_unitario,l.id_operacion,l.id_asiento,l.id_operacion_reversa,l.id_asiento_reversa
        FROM inv_wms_conteo_lineas l JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto JOIN inv_wms_ubicaciones u ON u.id_empresa=l.id_empresa AND u.id=l.id_ubicacion JOIN inv_wms_trazas t ON t.id_empresa=l.id_empresa AND t.id=l.id_traza
        WHERE l.id_empresa=? AND l.id_conteo=? ORDER BY u.codigo,p.nombre,t.codigo,l.id",(c.empresa,id))?)
}
pub(super) fn json_linea(f: &Linea) -> Value {
    json!({"id":f.0,"producto":f.1,"ubicacion":f.2,"traza":f.3,"esperada":f.4,"contada":f.5,"costo_unitario":f.6,"id_operacion":f.7,"id_asiento":f.8,"id_operacion_reversa":f.9,"id_asiento_reversa":f.10})
}
pub(super) fn eventos(db: &mut Conexion, c: Contexto, id: u64) -> Result<Vec<Evento>, Error> {
    let fecha = db.sql("CAST(e.created_at AS CHAR)", "CAST(e.created_at AS TEXT)");
    Ok(db.exec(format!("SELECT {fecha},e.tipo,e.detalle,e.cantidad_anterior,e.cantidad_nueva,u.name FROM inv_wms_conteo_eventos e JOIN users u ON u.id=e.creado_por WHERE e.id_empresa=? AND e.id_conteo=? ORDER BY e.id DESC LIMIT 500"),(c.empresa,id))?)
}
pub(super) fn opciones(
    db: &mut Conexion,
    c: Contexto,
    catalogo: &str,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    match catalogo{
        "ubicaciones"=>Ok(db.exec("SELECT u.id,CONCAT(b.nombre,' · ',u.codigo,' · ',u.nombre) FROM inv_wms_ubicaciones u JOIN inv_bodegas b ON b.id_empresa=u.id_empresa AND b.id=u.id_bodega WHERE u.id_empresa=? AND b.id_sucursal=? AND b.activo AND LOWER(CONCAT(b.nombre,' ',u.codigo,' ',u.nombre)) LIKE ? ESCAPE '!' ORDER BY b.nombre,u.codigo LIMIT 21 OFFSET ?",(c.empresa,c.sucursal,patron,salto))?),
        _=>Err(Error::Estado(StatusCode::NOT_FOUND)),
    }
}
