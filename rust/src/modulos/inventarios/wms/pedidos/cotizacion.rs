//! Criterios compartidos por el selector, el formulario y la conversión transaccional.
use super::super::datos::Contexto;
use crate::{
    modulos::{configuracion::administracion::Error, panel::infraestructura::fecha},
    persistencia::{Conexion, Consulta},
};

pub(super) const PERMISO: &str = "ventas.cotizaciones.index";
pub(super) struct Origen {
    pub id: u64,
    pub numero: String,
    pub cliente: String,
    pub total: u64,
    pub lineas: Vec<(String, u64, u64)>,
}

// d es el documento de venta. Ningún pedido puede consumir una revisión sustituida,
// incluso si el usuario aún tiene la versión anterior abierta en otra pestaña.
pub(super) const ELEGIBLE: &str = "
 d.modulo='ventas' AND d.tipo='cotizaciones' AND d.anulado_at IS NULL
 AND d.fecha<=CAST(? AS DATE)
 AND NOT EXISTS (
    SELECT 1 FROM crm_cotizaciones c
    JOIN crm_oportunidades o ON o.id_empresa=c.id_empresa AND o.id_sucursal=c.id_sucursal AND o.id=c.id_oportunidad
    WHERE c.id_empresa=d.id_empresa AND c.id_sucursal=d.id_sucursal AND c.id_documento=d.id
    AND (o.etapa='perdida' OR c.valida_hasta<CAST(? AS DATE)
        OR EXISTS (SELECT 1 FROM crm_cotizaciones n WHERE n.id_empresa=c.id_empresa
            AND n.id_sucursal=c.id_sucursal AND n.id_oportunidad=c.id_oportunidad AND n.revision>c.revision))
 )";
pub(in crate::modulos) const DISPONIBLE: &str = "
 NOT EXISTS (SELECT 1 FROM inv_wms_pedidos p WHERE p.id_empresa=d.id_empresa AND p.id_cotizacion=d.id)
 AND EXISTS (SELECT 1 FROM erp_clientes cli WHERE cli.id_empresa=d.id_empresa AND cli.id=d.id_cliente
             AND cli.activo AND cli.deleted_at IS NULL)
 AND EXISTS (SELECT 1 FROM com_lineas l WHERE l.id_empresa=d.id_empresa AND l.id_documento=d.id)
 AND NOT EXISTS (SELECT 1 FROM com_lineas l
     LEFT JOIN inv_productos i ON i.id_empresa=l.id_empresa AND i.id=l.id_producto AND i.activo AND i.tipo_producto='producto'
     LEFT JOIN inv_wms_productos w ON w.id_empresa=i.id_empresa AND w.id_producto=i.id
     WHERE l.id_empresa=d.id_empresa AND l.id_documento=d.id AND w.id_producto IS NULL)";

pub(super) fn previa(db: &mut Conexion, c: Contexto, id: u64, hoy: &str) -> Result<Origen, Error> {
    let (numero,cliente,total)=db.exec_first::<(String,String,u64),_>(
        format!("SELECT d.numero,d.tercero,d.total FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND {ELEGIBLE} AND {DISPONIBLE}"),
        (c.empresa,c.sucursal,id,hoy,hoy))?
        .ok_or(Error::Campo("id_cotizacion","Selecciona una cotización vigente, sin pedido y con todos sus productos activos en el almacén."))?;
    let lineas=db.exec("SELECT descripcion,cantidad,precio FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(c.empresa,id))?;
    Ok(Origen {
        id,
        numero,
        cliente,
        total,
        lineas,
    })
}

pub(super) fn validar(db: &mut Conexion, c: Contexto, id: u64, emision: &str) -> Result<(), Error> {
    let hoy = fecha(db)?.0;
    let inicio = emision.min(hoy.as_str());
    let fin = emision.max(hoy.as_str());
    if db.exec_first::<u64,_>(format!("SELECT d.id FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND {ELEGIBLE}"),(c.empresa,c.sucursal,id,inicio,fin))?.is_none(){
        return Err(Error::Campo("id_cotizacion","Revisa la fecha del pedido y usa la última revisión vigente de una oportunidad no perdida."));
    }
    Ok(())
}
