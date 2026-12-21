use crate::{
    modulos::{
        comercial::{compra::Error, dominio::Ambito},
        configuracion::administracion::entero,
        panel::infraestructura::existe,
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::Value;

pub(in crate::modulos) fn seleccion(valor: Option<&Value>) -> Result<Option<u64>, Error> {
    let Some(valor) = valor else {
        return Ok(None);
    };
    if valor.is_null() || valor.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    entero(valor)
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .map(Some)
        .ok_or_else(|| {
            Error::Campo(
                "id_proyecto".into(),
                "Selecciona un proyecto válido.".into(),
            )
        })
}

// La asociación se registra junto con el documento, antes de publicar el diario.
pub(in crate::modulos) fn asignar(
    db: &mut Conexion,
    a: &Ambito,
    documento: u64,
    proyecto: Option<u64>,
) -> Result<(), Error> {
    let Some(id) = proyecto else {
        return Ok(());
    };
    let encontrado=db.exec_first::<u64,_>("SELECT p.id FROM pr_proyectos p JOIN com_documentos d ON d.id_empresa=p.id_empresa AND d.id_sucursal=p.id_sucursal JOIN co_centros_costos c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro_costo AND c.activo WHERE p.id_empresa=? AND p.id_sucursal=? AND p.id=? AND d.id=? AND p.estado='activo' AND d.fecha>=p.inicio AND (d.modulo<>'ventas' OR p.id_cliente IS NULL OR p.id_cliente=d.id_cliente) FOR UPDATE",(a.empresa,a.sucursal,id,documento))?;
    if encontrado.is_none() {
        return Err(Error::Campo("id_proyecto".into(),"Elige un proyecto activo de la sucursal, con fecha y cliente compatibles con el documento.".into()));
    }
    db.exec_drop(
        "UPDATE com_documentos SET id_proyecto=? WHERE id_empresa=? AND id_sucursal=? AND id=?",
        (id, a.empresa, a.sucursal, documento),
    )?;
    Ok(())
}

pub(in crate::modulos) fn heredar(
    db: &mut Conexion,
    empresa: u64,
    documento: u64,
) -> Result<Option<u64>, Error> {
    if !existe(db, "com_documentos", Some("id_proyecto"))? {
        return Ok(None);
    }
    let actual:Option<(Option<u64>,Option<u64>)>=db.exec_first("SELECT d.id_proyecto,o.id_proyecto FROM com_documentos d LEFT JOIN com_documentos o ON o.id_empresa=d.id_empresa AND o.id_sucursal=d.id_sucursal AND o.id=d.id_documento_origen WHERE d.id_empresa=? AND d.id=?",(empresa,documento))?;
    let Some((proyecto, origen)) = actual else {
        return Ok(None);
    };
    if proyecto.is_some() && origen.is_some() && proyecto != origen {
        return Err(Error::Conflicto(
            "El documento y su origen pertenecen a proyectos diferentes.",
        ));
    }
    if proyecto.is_none() {
        if let Some(origen) = origen {
            db.exec_drop("UPDATE com_documentos SET id_proyecto=? WHERE id_empresa=? AND id=? AND id_proyecto IS NULL",(origen,empresa,documento))?;
        }
    }
    Ok(proyecto.or(origen))
}

pub(in crate::modulos) fn imputar(
    db: &mut Conexion,
    empresa: u64,
    documento: u64,
    asiento: u64,
    origen: &str,
) -> Result<(), Error> {
    let proyecto = if origen == "tesoreria.operacion" {
        if !existe(db, "com_documentos", Some("id_proyecto"))? {
            return Ok(());
        }
        db.exec_first::<u64,_>("SELECT d.id_proyecto FROM cb_operaciones o JOIN com_documentos d ON d.id_empresa=o.id_empresa AND d.id=COALESCE(o.id_factura_venta,o.id_factura_compra) WHERE o.id_empresa=? AND o.id=? AND d.id_proyecto IS NOT NULL",(empresa,documento))?
    } else if matches!(
        origen,
        "comercial.documento"
            | "comercial.recepcion"
            | "comercial.ajuste-anulacion"
            | "comercial.ajuste-recepcion"
    ) {
        heredar(db, empresa, documento)?
    } else {
        return Ok(());
    };
    if let Some(id) = proyecto {
        let centro: u64 = db
            .exec_first(
                "SELECT id_centro_costo FROM pr_proyectos WHERE id_empresa=? AND id=?",
                (empresa, id),
            )?
            .ok_or(Error::Conflicto(
                "No se encontró el centro de costo del proyecto.",
            ))?;
        db.exec_drop(
            "UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=?",
            (centro, empresa, asiento),
        )?;
    }
    Ok(())
}

pub(in crate::modulos) fn selector(visible: bool) -> &'static str {
    if visible {
        r#"<div class="col-12"><label class="w-100"><span class="form-label d-block">Proyecto (opcional)</span><select class="form-select" name="id_proyecto" data-select2-url="/proyectos/opciones/asignables" data-select2-min="0" data-select2-placeholder="Buscar proyecto activo"><option value=""></option></select></label><div class="form-text">Relaciona este documento con el centro de costo del proyecto.</div></div>"#
    } else {
        ""
    }
}
