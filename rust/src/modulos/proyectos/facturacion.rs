use super::datos::{self, NO_ENCONTRADO};
use crate::{
    modulos::{
        comercial::{
            compatibilidad_contable as compatibilidad, dominio::Ambito, nota_credito, venta,
        },
        configuracion::{
            administracion::{Error, bandera, entero},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

fn seleccion(d: &Value) -> Result<BTreeSet<u64>, Error> {
    let invalida = || Error::Campo("tiempos", "Selecciona horas facturables aprobadas.");
    let mut tiempos = BTreeSet::new();
    if let Some(ids) = d["tiempos"].as_array() {
        for valor in ids {
            let id = entero(valor).filter(|id| *id > 0).ok_or_else(invalida)?;
            if !tiempos.insert(id) {
                return Err(invalida());
            }
        }
    } else if let Some(ids) = d["tiempos"].as_object() {
        for (id, marcado) in ids {
            if bandera(marcado) == Some(true) {
                tiempos.insert(
                    id.parse::<u64>()
                        .ok()
                        .filter(|id| *id > 0)
                        .ok_or_else(invalida)?,
                );
            }
        }
    } else {
        return Err(invalida());
    }
    if tiempos.is_empty() || tiempos.len() > 100 {
        return Err(Error::Campo(
            "tiempos",
            "Selecciona de una a cien horas registradas por factura.",
        ));
    }
    Ok(tiempos)
}

pub(super) type Pendiente = (u64, String, String, String, u64, u64);
pub(super) type Facturacion = (u64, u64, String, String, u64, bool, bool, u64);

pub(super) fn vinculado(db: &mut Conexion, empresa: u64, tiempo: u64) -> Result<bool, Error> {
    Ok(db.exec_first::<u64,_>("SELECT t.id FROM pr_facturacion_tiempos t JOIN pr_facturaciones f ON f.id_empresa=t.id_empresa AND f.id_proyecto=t.id_proyecto AND f.id=t.id_facturacion JOIN com_documentos d ON d.id_empresa=f.id_empresa AND d.id=f.id_factura WHERE t.id_empresa=? AND t.id_tiempo=? AND f.liberado_at IS NULL AND d.anulado_at IS NULL LIMIT 1",(empresa,tiempo))?.is_some())
}

pub(super) fn pendientes(
    db: &mut Conexion,
    a: &Ambito,
    proyecto: u64,
) -> Result<Vec<Pendiente>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT h.id,t.nombre,e.nombre,CAST(h.fecha AS {t}),h.minutos,h.importe_facturable FROM pr_tiempos h JOIN pr_tareas t ON t.id_empresa=h.id_empresa AND t.id_proyecto=h.id_proyecto AND t.id=h.id_tarea JOIN pr_recursos r ON r.id_empresa=h.id_empresa AND r.id=h.id_recurso JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id=r.id_empleado WHERE h.id_empresa=? AND h.id_proyecto=? AND h.estado='aprobado' AND h.facturable AND h.importe_facturable>0 AND NOT EXISTS(SELECT 1 FROM pr_facturacion_tiempos l JOIN pr_facturaciones f ON f.id_empresa=l.id_empresa AND f.id=l.id_facturacion JOIN com_documentos d ON d.id_empresa=f.id_empresa AND d.id=f.id_factura WHERE l.id_empresa=h.id_empresa AND l.id_tiempo=h.id AND f.liberado_at IS NULL AND d.anulado_at IS NULL) ORDER BY h.fecha,h.id LIMIT 200"),(a.empresa,proyecto))?)
}

pub(super) fn historial(
    db: &mut Conexion,
    a: &Ambito,
    proyecto: u64,
) -> Result<Vec<Facturacion>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT f.id,d.id,d.numero,CAST(d.fecha AS {texto}),f.importe,f.liberado_at IS NOT NULL,d.anulado_at IS NOT NULL,(SELECT COUNT(*) FROM pr_facturacion_tiempos t WHERE t.id_empresa=f.id_empresa AND t.id_facturacion=f.id) FROM pr_facturaciones f JOIN com_documentos d ON d.id_empresa=f.id_empresa AND d.id=f.id_factura WHERE f.id_empresa=? AND f.id_proyecto=? ORDER BY f.id DESC LIMIT 100"),(a.empresa,proyecto))?)
}

pub(super) fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
    fiscal: venta::Fiscal,
    raiz: &Path,
) -> Result<(u64, u64, bool), Error> {
    let tiempos = seleccion(d)?;
    let clave = datos::clave(d)?;
    let dia = datos::requerido(d, "fecha", 10)?;
    let pago = datos::requerido(d, "forma_pago", 2)?;
    let plazo = entero(&d["plazo_dias"]).unwrap_or(0);
    let iva = entero(&d["iva_codigo"])
        .filter(|n| *n <= 100)
        .ok_or(Error::Campo(
            "iva_codigo",
            "Selecciona un tratamiento de IVA.",
        ))?;
    let observacion = crate::modulos::configuracion::administracion::opcional(
        &d["observacion"],
        "observacion",
        500,
    )?;
    let huella = datos::huella(json!([
        proyecto_id,
        tiempos,
        dia,
        pago,
        plazo,
        iva,
        observacion
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = datos::proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = datos::previo(db, a.empresa, "pr_facturaciones", clave, &huella)? {
            let factura=db.exec_first("SELECT id_factura FROM pr_facturaciones WHERE id_empresa=? AND id_proyecto=? AND id=?",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
            return Ok((id, factura, false));
        }
        datos::activo(&p)?;
        let cliente = p.cliente.ok_or(Error::Campo(
            "id_cliente",
            "Vincula un cliente al proyecto antes de facturar sus horas.",
        ))?;
        let (hoy, _) = fecha(db)?;
        let mut lineas = Vec::with_capacity(tiempos.len());
        let mut importes = Vec::with_capacity(tiempos.len());
        let mut esperado = 0u64;
        for tiempo in tiempos {
            let (tarea,empleado,minutos,importe):(String,String,u64,u64)=db.exec_first("SELECT t.nombre,e.nombre,h.minutos,h.importe_facturable FROM pr_tiempos h JOIN pr_tareas t ON t.id_empresa=h.id_empresa AND t.id_proyecto=h.id_proyecto AND t.id=h.id_tarea JOIN pr_recursos r ON r.id_empresa=h.id_empresa AND r.id=h.id_recurso JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id=r.id_empleado WHERE h.id_empresa=? AND h.id_proyecto=? AND h.id=? AND h.estado='aprobado' AND h.facturable AND h.importe_facturable>0 AND h.fecha<=? FOR UPDATE",(a.empresa,proyecto_id,tiempo,dia))?.ok_or(Error::Campo("tiempos","Una hora seleccionada no está aprobada o disponible a esta fecha."))?;
            if vinculado(db, a.empresa, tiempo)? {
                return Err(Error::Conflicto(
                    "Una hora seleccionada ya tiene una factura vigente.",
                ));
            }
            let concepto = format!("{tarea} · {empleado} · {minutos} min")
                .chars()
                .take(255)
                .collect::<String>();
            let precio = format!("{}.{:02}", importe / 100, importe % 100);
            lineas.push(json!({"descripcion":concepto,"cantidad":"1","precio":precio,"iva_codigo":iva,"descuento":"0"}));
            esperado = esperado.checked_add(importe).ok_or(Error::Base)?;
            importes.push((tiempo, importe));
        }
        let solicitud = json!({"fecha":dia,"id_tercero":cliente,"id_proyecto":proyecto_id,"forma_pago":pago,"plazo_dias":plazo,"observacion":observacion,"lineas":lineas});
        let factura = venta::guardar_en_transaccion(db, a, usuario, &hoy, fiscal, &solicitud, raiz)
            .map_err(compatibilidad)?;
        if factura.subtotal != esperado {
            return Err(Error::Conflicto(
                "La base de la factura difiere de las horas aprobadas.",
            ));
        }
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_facturaciones(id_empresa,id_proyecto,id_factura,clave_operacion,huella,importe,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                proyecto_id,
                factura.id,
                clave,
                &huella,
                esperado,
                usuario,
            ),
        )?;
        for (tiempo, importe) in importes {
            db.exec_drop("INSERT INTO pr_facturacion_tiempos(id_empresa,id_proyecto,id_facturacion,id_tiempo,importe) VALUES (?,?,?,?,?)",(a.empresa,proyecto_id,id,tiempo,importe))?;
        }
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "facturacion",
            id,
            "facturar",
            None,
            json!({"documento":factura.id,"importe":esperado}),
        )?;
        Ok((id, factura.id, true))
    })
}

pub(super) fn liberar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = datos::requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        datos::proyecto(db, a, proyecto_id, true)?;
        let (factura,total,anulada,liberada):(u64,u64,bool,bool)=db.exec_first("SELECT d.id,d.total,d.anulado_at IS NOT NULL,f.liberado_at IS NOT NULL FROM pr_facturaciones f JOIN com_documentos d ON d.id_empresa=f.id_empresa AND d.id=f.id_factura WHERE f.id_empresa=? AND f.id_proyecto=? AND f.id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
        if liberada {
            return Ok(());
        }
        let aplicada = nota_credito::aplicada_sql(db, "n");
        let creditos:u64=db.exec_first(format!("SELECT COALESCE(SUM(n.total),0) FROM com_documentos n WHERE n.id_empresa=? AND n.modulo='ventas' AND n.tipo='notas-credito' AND n.id_documento_origen=? AND n.anulado_at IS NULL AND {aplicada}"),(a.empresa,factura))?.unwrap_or(0);
        if !anulada && creditos < total {
            return Err(Error::Conflicto(
                "La factura debe estar anulada o totalmente acreditada para liberar las horas.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_facturaciones SET liberado_at={marca},liberado_por=?,motivo_liberacion=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(usuario,motivo,a.empresa,id))?;
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "facturacion",
            id,
            "liberar",
            Some(motivo),
            json!({"documento":factura}),
        )
    })
}
