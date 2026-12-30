use serde_json::Value;

use super::{
    compra::{Error, campo, requerido},
    dominio::Ambito,
};
use crate::{
    modulos::{
        configuracion::persistencia::marca,
        contabilidad::control::{ASIENTO_NO_REVERSIBLE, asiento_consistente},
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

pub fn anular_venta(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("motivo", "Indica el motivo de anulación."))?;
    let motivo = requerido(datos, "motivo", 250)?;
    db.escritura(|db| anular(db, ambito, usuario, hoy, id, motivo, false))
}

fn anular(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    motivo: &str,
    confirmada: bool,
) -> Result<Option<bool>, Error> {
    let empresa = ambito.empresa;
    let habilitada: Option<bool> = db.exec_first(
        "SELECT activo AND NOT configuracion_inicial_pendiente
        FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
        (empresa,),
    )?;
    if habilitada != Some(true) {
        return Err(Error::Conflicto("Completa la configuración de la empresa."));
    }
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let documento: Option<(String, bool)> = db.exec_first(format!("SELECT {fecha},anulado_at IS NOT NULL FROM com_documentos
        WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = 'ventas' AND tipo = 'documentos'
        AND fecha >= ? AND fecha <= ? FOR UPDATE"),
        (empresa,ambito.sucursal,id,format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
    let Some((fecha, anulado)) = documento else {
        return Ok(None);
    };
    if confirmada { confirmar_anulacion(db,empresa,id)?; }
    if anulado {
        if confirmada { return Ok(Some(false)); }
        return Err(Error::Conflicto("La factura ya está anulada."));
    }
    if fecha.as_str() > hoy {
        return Err(campo(
            "fecha",
            "La anulación debe ser posterior o igual a la fecha del documento.",
        ));
    }
    let cobro: Option<u64> = db.exec_first("SELECT c.id FROM cb_operaciones c
        WHERE c.id_empresa = ? AND c.id_factura_venta = ? AND c.tipo = 'ingreso'
        AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa = c.id_empresa AND r.id_reversa_de = c.id)
        LIMIT 1 FOR UPDATE", (empresa,id))?;
    if cobro.is_some() {
        return Err(Error::Conflicto(
            "Revierte los cobros registrados antes de anular la factura.",
        ));
    }
    let asociado: Option<u64> = db.exec_first(
        "SELECT id FROM com_documentos WHERE id_empresa = ? AND id_documento_origen = ?
        AND modulo = 'ventas' AND anulado_at IS NULL LIMIT 1 FOR UPDATE",
        (empresa, id),
    )?;
    if asociado.is_some() {
        return Err(Error::Conflicto(
            "Anula primero las notas o retenciones vigentes vinculadas a la factura.",
        ));
    }
    let fiscal: Option<u64> = db.exec_first("SELECT id FROM com_firmas_facturas WHERE id_empresa = ? AND id_documento = ?
        UNION ALL SELECT id FROM com_sri_consultas WHERE id_empresa = ? AND id_documento = ?
        AND (xml_autorizado IS NOT NULL OR estado IN ('AUTORIZADO','ANULADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO','RECIBIDA','EN_PROCESO','XML_INVALIDO','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA')) LIMIT 1",
        (empresa,id,empresa,id))?;
    if !confirmada && fiscal.is_some() {
        return Err(Error::Conflicto(
            "Gestiona la anulación de la factura firmada o enviada desde el flujo tributario.",
        ));
    }
    let reversa = revertir_asiento(db, empresa, usuario, hoy, id, motivo)?;
    if confirmada && !reversa { return Err(Error::Conflicto("La factura carece de asiento contable. Revisa su contabilización.")); }
    let movimientos: Vec<(u64,u64,u64,u64,u64,u64)> = db.exec("SELECT l.id,m.id_producto,m.id_bodega,m.cantidad,m.costo_unitario,m.id
        FROM com_lineas l JOIN inv_operaciones m ON m.id_empresa = l.id_empresa AND m.id = l.id_operacion
        WHERE l.id_empresa = ? AND l.id_documento = ? AND m.tipo = 'salida'
        ORDER BY m.id_producto,m.id_bodega,l.id FOR UPDATE", (empresa,id))?;
    let esperados: u64 = db
        .exec_first(
            "SELECT COUNT(*) FROM com_lineas
        WHERE id_empresa = ? AND id_documento = ? AND id_operacion IS NOT NULL",
            (empresa, id),
        )?
        .unwrap_or_default();
    if esperados != movimientos.len() as u64 {
        return Err(Error::Conflicto(
            "Revisa los movimientos de inventario asociados a la factura.",
        ));
    }
    for (linea, producto, bodega, cantidad, costo, original) in movimientos {
        let operacion = super::movimientos::reponer_original(
            db,
            super::movimientos::Movimiento {
                empresa,
                usuario,
                producto,
                bodega,
                cantidad,
                motivo: "Anulación de venta",
                referencia: &format!("ventas/{id}"),
            },
            costo,
            Some(original),
        )?;
        db.exec_drop(
            "UPDATE com_lineas SET id_operacion_reversa = ? WHERE id_empresa = ? AND id = ?",
            (operacion, empresa, linea),
        )?;
    }
    let marca = marca(db);
    db.exec_drop(
        &format!(
            "UPDATE com_documentos SET anulado_at = {marca},updated_at = {marca},
        motivo_anulacion = ?,id_usuario_anulacion = ? WHERE id_empresa = ? AND id = ?"
        ),
        (motivo, usuario, empresa, id),
    )?;
    Ok(Some(reversa))
}

pub fn anular_retencion_compra(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    anular_retencion(db, ambito, usuario, hoy, id, datos, "compras", false)
}

pub(super) fn anular_retencion_recibida(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    anular_retencion(db, ambito, usuario, hoy, id, datos, "ventas", false)
}

fn anular_retencion(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
    modulo: &str,
    confirmada: bool,
) -> Result<Option<bool>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("motivo", "Ingresa el motivo de la anulación."))?;
    let motivo = requerido(datos, "motivo", 250)?;
    db.escritura(|db| {
        let empresa = ambito.empresa;
        let habilitada: Option<bool> = db.exec_first("SELECT activo AND NOT configuracion_inicial_pendiente
            FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE", (empresa,))?;
        if habilitada != Some(true) {
            return Err(Error::Conflicto("Completa la configuración de la empresa."));
        }
        let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
        let documento: Option<(String,bool,Option<String>)> = db.exec_first(format!("SELECT {fecha},anulado_at IS NOT NULL,datos_factura
            FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = ? AND tipo = 'retenciones'
            AND fecha >= ? AND fecha <= ? FOR UPDATE"),
            (empresa, ambito.sucursal, id, modulo, format!("{}-01-01", ambito.periodo), format!("{}-12-31", ambito.periodo)))?;
        let Some((fecha, anulado, fiscal)) = documento else { return Ok(None); };
        if confirmada { confirmar_anulacion(db,empresa,id)?; }
        if anulado {
            if confirmada { return Ok(Some(false)); }
            return Err(Error::Conflicto("La retención ya está anulada."));
        }
        if fecha.as_str() > hoy {
            return Err(campo("fecha", "La anulación debe tener fecha igual o posterior a la retención."));
        }
        let fiscal: Value = serde_json::from_str(fiscal.as_deref().unwrap_or("{}"))
            .map_err(|_| campo("retencion", "Revisa los datos fiscales de la retención."))?;
        let autorizado: Option<u64> = db.exec_first("SELECT id FROM com_sri_consultas
            WHERE id_empresa = ? AND id_documento = ? AND (xml_autorizado IS NOT NULL OR estado IN ('AUTORIZADO','ANULADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO','RECIBIDA','EN_PROCESO','XML_INVALIDO','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA'))
            LIMIT 1", (empresa,id))?;
        if !confirmada && (autorizado.is_some() || !fiscal["xml_firmado"].is_null() || fiscal["xml_retencion"].is_string() && modulo=="ventas") {
            return Err(Error::Conflicto("Gestiona la anulación de la retención firmada o enviada desde el flujo tributario."));
        }
        let reversa = revertir_asiento(db, empresa, usuario, hoy, id, motivo)?;
        if confirmada && !reversa { return Err(Error::Conflicto("La retención carece de asiento contable. Revisa su contabilización.")); }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET anulado_at = {marca},updated_at = {marca},
            motivo_anulacion = ?,id_usuario_anulacion = ? WHERE id_empresa = ? AND id = ?"), (motivo,usuario,empresa,id))?;
        Ok(Some(reversa))
    })
}

pub(super) fn revertir_asiento(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    hoy: &str,
    documento: u64,
    motivo: &str,
) -> Result<bool, Error> {
    revertir_asiento_con_origen(db, empresa, usuario, hoy, documento, motivo, ("comercial.documento", "comercial.anulacion"))
}

pub(super) fn revertir_asiento_con_origen(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    hoy: &str,
    documento: u64,
    motivo: &str,
    origenes: (&str, &str),
) -> Result<bool, Error> {
    revertir_asiento_vinculado(db, empresa, usuario, hoy, documento, motivo, origenes, documento)
}

pub(in crate::modulos) fn revertir_asiento_vinculado(
    db: &mut Conexion, empresa: u64, usuario: u64, hoy: &str, documento: u64,
    motivo: &str, origenes: (&str, &str), id_reversion: u64,
) -> Result<bool, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let original: Option<(u64, u64, u64, Option<String>, String, Option<u64>)> = db.exec_first(
        format!(
        "SELECT id,numero,total,flujo,{fecha},id_reversa_de FROM co_asientos WHERE id_empresa = ?
        AND origen = ? AND id_origen = ? FOR UPDATE"),
        (empresa, origenes.0, documento),
    )?;
    let Some((original, numero_original, total, flujo, fecha, reversa_de)) = original else {
        return Ok(false);
    };
    if super::fabricacion::parcial::fuente_asignada(db,empresa,original)? {
        return Err(Error::Conflicto("El asiento tiene costos asignados a fabricación. Revierte primero esas asignaciones."));
    }
    if crate::modulos::proyectos::costos::fuente_asignada(db,empresa,original)? {
        return Err(Error::Conflicto("El asiento tiene costos asignados a proyectos. Revierte primero esas asignaciones."));
    }
    let reversa: Option<u64> = db.exec_first(
        "SELECT id FROM co_asientos WHERE id_empresa = ? AND id_reversa_de = ?",
        (empresa, original),
    )?;
    if reversa_de.is_some() || reversa.is_some() {
        return Err(Error::Conflicto(
            "El asiento de la factura ya fue revertido.",
        ));
    }
    if hoy < fecha.as_str() {
        return Err(campo(
            "fecha",
            "La reversión debe tener fecha igual o posterior al asiento de origen.",
        ));
    }
    if !asiento_consistente(db, empresa, original)? {
        return Err(Error::Conflicto(ASIENTO_NO_REVERSIBLE));
    }
    let periodo: u64 = db
        .exec_first(
            "SELECT id FROM co_periodos WHERE id_empresa = ? AND cerrado_at IS NULL
        AND desde <= ? AND hasta >= ? ORDER BY id LIMIT 1 FOR UPDATE",
            (empresa, hoy, hoy),
        )?
        .ok_or(Error::Conflicto(
            "Abre un período contable para registrar la reversión.",
        ))?;
    let numero: u64 = db
        .exec_first(
            "SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa = ?",
            (empresa,),
        )?
        .unwrap_or(1);
    let marca = marca(db);
    let id = insertar_id(db, &format!("INSERT INTO co_asientos
        (id_empresa,id_periodo,numero,fecha,concepto,referencia,total,flujo,origen,id_origen,id_reversa_de,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
        (empresa,periodo,numero,hoy,motivo,format!("Reversión del asiento {numero_original}"),total,flujo,origenes.1,id_reversion,original,usuario))?;
    db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber,detalle,id_centro_costo,movimiento_patrimonio)
        SELECT id_empresa,?,id_cuenta,haber,debe,detalle,id_centro_costo,movimiento_patrimonio FROM co_lineas
        WHERE id_empresa = ? AND id_asiento = ? ORDER BY id", (id,empresa,original))?;
    Ok(true)
}
pub(super) fn anular_compra(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    anular_compra_tipo(db,ambito,usuario,hoy,id,datos,"documentos",false)
}

pub(super) fn anular_liquidacion(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    anular_compra_tipo(db,ambito,usuario,hoy,id,datos,"liquidaciones",false)
}

fn anular_compra_tipo(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
    tipo: &str,
    confirmada: bool,
) -> Result<Option<bool>, Error> {
    let motivo = motivo_compra(datos)?;
    db.escritura(|db| {
        super::compra::bloquear_contexto(db, ambito)?;
        let empresa = ambito.empresa;
        let texto = db.sql("CHAR", "TEXT");
        let factura: Option<(String,bool,bool)> = db.exec_first(format!("SELECT CAST(f.fecha AS {texto}), f.anulado_at IS NOT NULL,
            EXISTS (SELECT 1 FROM com_facturas_recepciones v WHERE v.id_empresa=f.id_empresa AND v.id_factura=f.id)
            FROM com_documentos f WHERE f.id_empresa=? AND f.id_sucursal=? AND f.id=? AND f.modulo='compras' AND f.tipo=?
            AND f.fecha BETWEEN ? AND ? FOR UPDATE"), (empresa,ambito.sucursal,id,tipo,format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some((fecha,anulada,cotejada)) = factura else { return Ok(None); };
        if confirmada {
            confirmar_anulacion(db,empresa,id)?;
            if anulada { return Ok(Some(false)); }
        }
        validar_fecha_anulacion(&fecha,anulada,hoy)?;
        if !confirmada && tipo=="liquidaciones" && db.exec_first::<u64,_>("SELECT id FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?
            UNION ALL SELECT id FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND
            (xml_autorizado IS NOT NULL OR estado IN ('FIRMADO','AUTORIZADO','ANULADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO','RECIBIDA','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA','EN_PROCESO','XML_INVALIDO','RECEPCION_RECHAZADA','NO_AUTORIZADO')) LIMIT 1",
            (empresa,id,empresa,id))?.is_some() {
            return Err(Error::Conflicto("Gestiona la anulación fiscal del comprobante firmado o enviado en el SRI."));
        }
        if !confirmada && tipo=="documentos" {
            let (numero,fiscal): (String,Option<String>) = db.exec_first("SELECT numero,datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,id))?.ok_or(Error::Conflicto("No se encontró la compra."))?;
            if aitrol::fiscal::clave_de_acceso(&numero).is_some() || fiscal.as_deref().and_then(|v|serde_json::from_str::<Value>(v).ok()).is_some_and(|v| v["xml_recibido"].is_string() || v["clave_acceso"].as_str().and_then(aitrol::fiscal::clave_de_acceso).is_some()) {
                return Err(Error::Conflicto("Confirma la anulación fiscal de la factura recibida en el SRI."));
            }
        }
        if super::importaciones_compra_datos::documento_vinculado(db,empresa,id)? {
            return Err(Error::Conflicto("Retira el gasto del expediente de importación antes de anular la compra."));
        }
        let pago: Option<u64> = db.exec_first("SELECT p.id FROM cb_operaciones p
            WHERE p.id_empresa = ? AND p.id_factura_compra = ? AND p.tipo = 'egreso'
              AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa = p.id_empresa AND r.id_reversa_de = p.id)
            LIMIT 1 FOR UPDATE",(empresa,id))?;
        if pago.is_some() {
            return Err(Error::Conflicto("Revierte los pagos vigentes antes de anular la factura de compra."));
        }
        verificar_vinculos_compra(db,empresa,id)?;
        let capitalizada: Option<u64> = db.exec_first("SELECT a.id FROM af_activos a
            JOIN co_asientos c ON c.id_empresa = a.id_empresa AND c.origen = 'activos.alta' AND c.id_origen = a.id
            WHERE a.id_empresa = ? AND a.id_compra = ? LIMIT 1",(empresa,id))?;
        if capitalizada.is_some() {
            return Err(Error::Conflicto("La compra tiene activos capitalizados. Resuelve su reclasificación antes de anularla."));
        }
        let esperados: u64 = db.exec_first("SELECT COUNT(*) FROM com_lineas
            WHERE id_empresa = ? AND id_documento = ? AND id_operacion IS NOT NULL",(empresa,id))?.unwrap_or_default();
        if cotejada && esperados != 0 {
            return Err(Error::Conflicto("La factura cotejada tiene movimientos propios. Revisa la trazabilidad antes de anularla."));
        }
        let reversa = revertir_asiento(db,empresa,usuario,hoy,id,motivo)?;
        if !reversa {
            return Err(Error::Conflicto("No se encontró el asiento de la compra. Contabilízala antes de anular."));
        }
        if esperados != 0 {
            revertir_entradas_compra(db,empresa,usuario,hoy,id,esperados)?;
        }
        marcar_anulacion(db,empresa,usuario,id,motivo)?;
        Ok(Some(true))
    })
}

fn revertir_entradas_compra(db: &mut Conexion, empresa: u64, usuario: u64, hoy: &str, id: u64, esperados: u64) -> Result<(), Error> {
    let entradas: Vec<(u64,u64,u64,u64,u64,u64)> = db.exec("SELECT l.id,m.id_producto,m.id_bodega,m.cantidad,l.subtotal,m.id
        FROM com_lineas l JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND m.id=l.id_operacion
        WHERE l.id_empresa=? AND l.id_documento=? AND l.id_operacion_reversa IS NULL AND m.tipo='entrada'
        AND m.id_producto=l.id_producto AND m.cantidad=l.cantidad AND m.cantidad>0 ORDER BY m.id_producto,m.id_bodega,l.id FOR UPDATE",(empresa,id))?;
    if entradas.len() as u64 != esperados {
        return Err(Error::Conflicto("Revisa las entradas de inventario vinculadas a la compra."));
    }
    let base: u64 = entradas.iter().map(|entrada| entrada.4).sum();
    let referencia = format!("compras/{id}");
    let mut retirado = 0;
    for (linea,producto,bodega,cantidad,_,original) in entradas {
        let (operacion,valor) = super::movimientos::salida_original(db,super::movimientos::Movimiento {
            empresa,usuario,producto,bodega,cantidad,motivo:"Anulación de compra",referencia:&referencia,
        },original)?;
        retirado += valor;
        db.exec_drop("UPDATE com_lineas SET id_operacion_reversa=? WHERE id_empresa=? AND id=?",(operacion,empresa,linea))?;
    }
    if retirado != base {
        let reglas = super::compra::reglas_contables(db,empresa,hoy)?;
        let inventario = super::compra::id_regla(&reglas["inventario"]).ok_or_else(||campo("contabilidad","Configura la cuenta de inventario."))?;
        let ajuste = super::compra::id_regla(&reglas["ajustes_inventario"]).ok_or_else(||campo("contabilidad","Configura la cuenta de ajustes de inventario."))?;
        let original: Option<u64> = db.exec_first("SELECT l.id_cuenta FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND l.id_cuenta=? AND l.debe=? LIMIT 1",(empresa,id,inventario,base))?;
        if base != 0 && original.is_none() { return Err(Error::Conflicto("La cuenta de inventario cambió desde la compra. Revisa la diferencia de costo antes de anular.")); }
        let importe = retirado.abs_diff(base);
        let (debe,haber) = if retirado > base { (ajuste,inventario) } else { (inventario,ajuste) };
        super::compra::publicar_asiento_con_origen(db,empresa,usuario,id,hoy,"Diferencia de costo en anulación de compra",vec![(debe,importe,0),(haber,0,importe)],"comercial.ajuste-anulacion")?;
    }
    Ok(())
}

pub(super) fn anular_devolucion_compra(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    anular_devolucion_compra_modo(db,ambito,usuario,hoy,id,datos,false)
}

fn anular_devolucion_compra_modo(
    db: &mut Conexion, ambito: &Ambito, usuario: u64, hoy: &str, id: u64, datos: &Value, confirmada: bool,
) -> Result<Option<bool>, Error> {
    let motivo = motivo_compra(datos)?;
    db.escritura(|db| {
        super::compra::bloquear_contexto(db,ambito)?;
        let empresa = ambito.empresa;
        let fecha = db.sql("CAST(n.fecha AS CHAR)", "CAST(n.fecha AS TEXT)");
        let nota: Option<(String,bool,u64)> = db.exec_first(format!("SELECT {fecha},n.anulado_at IS NOT NULL,n.id_documento_origen
            FROM com_documentos n WHERE n.id_empresa = ? AND n.id_sucursal = ? AND n.id = ? AND n.modulo = 'compras' AND n.tipo = 'notas-credito'
              AND n.fecha >= ? AND n.fecha <= ? AND n.id_documento_origen IS NOT NULL AND EXISTS (
                SELECT 1 FROM com_lineas l WHERE l.id_empresa = n.id_empresa AND l.id_documento = n.id AND l.id_linea_recepcion IS NOT NULL)
            FOR UPDATE"),(empresa,ambito.sucursal,id,format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some((fecha,anulada,origen)) = nota else { return Ok(None); };
        if confirmada {
            confirmar_anulacion(db,empresa,id)?;
            if anulada { return Ok(Some(false)); }
        }
        validar_fecha_anulacion(&fecha,anulada,hoy)?;
        let datos:Option<String>=db.exec_first("SELECT COALESCE(datos_factura,'{}') FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,id))?;
        if !confirmada && datos.as_deref().and_then(|v|serde_json::from_str::<Value>(v).ok()).is_some_and(|v|v["xml_recibido"].is_string()){
            return Err(Error::Conflicto("Gestiona primero la anulación fiscal de la nota de crédito recibida."));
        }
        let Some(factura) = super::devolucion::factura(db,ambito,origen)? else { return Ok(None); };
        if factura.anulada {
            return Err(Error::Conflicto("Revisa el estado de la factura de origen antes de anular la devolución."));
        }
        verificar_vinculos_compra(db,empresa,id)?;
        let salidas: Vec<(u64,u64,u64,u64,u64,u64)> = db.exec("SELECT l.id,m.id_producto,m.id_bodega,m.cantidad,m.costo_unitario,m.id
            FROM com_lineas l JOIN inv_operaciones m ON m.id_empresa = l.id_empresa AND m.id = l.id_operacion
            WHERE l.id_empresa = ? AND l.id_documento = ? AND l.id_linea_recepcion IS NOT NULL AND l.id_operacion_reversa IS NULL
              AND m.tipo = 'salida' AND m.id_producto = l.id_producto AND m.id_bodega = l.id_bodega AND m.cantidad = l.cantidad AND m.cantidad > 0
            ORDER BY m.id_producto,m.id_bodega,l.id FOR UPDATE",(empresa,id))?;
        let esperadas: u64 = db.exec_first("SELECT COUNT(*) FROM com_lineas WHERE id_empresa = ? AND id_documento = ?",(empresa,id))?.unwrap_or_default();
        if esperadas == 0 || esperadas != salidas.len() as u64 {
            return Err(Error::Conflicto("Revisa las salidas de inventario vinculadas a la devolución."));
        }
        let reversa = revertir_asiento(db,empresa,usuario,hoy,id,motivo)?;
        if !reversa {
            return Err(Error::Conflicto("No se encontró el asiento de la devolución."));
        }
        let referencia = format!("compras/{id}");
        for (linea,producto,bodega,cantidad,costo,original) in salidas {
            super::movimientos::verificar_bodega(db,empresa,None,producto,bodega)?;
            let operacion = super::movimientos::reponer_original(db,super::movimientos::Movimiento {
                empresa,usuario,producto,bodega,cantidad,motivo:"Anulación de compra",referencia:&referencia,
            },costo,Some(original))?;
            db.exec_drop("UPDATE com_lineas SET id_operacion_reversa = ? WHERE id_empresa = ? AND id = ?",(operacion,empresa,linea))?;
        }
        marcar_anulacion(db,empresa,usuario,id,motivo)?;
        Ok(Some(true))
    })
}

fn motivo_compra(datos: &Value) -> Result<&str, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("motivo", "Indica el motivo de anulación."))?;
    requerido(datos, "motivo", 250)
}

pub(super) fn anular_nota(
    db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,id:u64,datos:&Value,modulo:&str,tipo:&str,
)->Result<Option<bool>,Error> {
    anular_nota_modo(db,ambito,usuario,hoy,id,datos,modulo,tipo,false)
}

fn anular_nota_modo(
    db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,id:u64,datos:&Value,modulo:&str,tipo:&str,confirmada:bool,
)->Result<Option<bool>,Error> {
    let motivo=motivo_compra(datos)?;
    db.escritura(|db|{
        super::compra::bloquear_contexto(db,ambito)?;
        let empresa=ambito.empresa;
        let texto=db.sql("CHAR","TEXT");
        let nota:Option<(String,bool,Option<String>,Option<u64>)>=db.exec_first(format!(
            "SELECT CAST(fecha AS {texto}),anulado_at IS NOT NULL,datos_factura,id_documento_origen
             FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo=? AND tipo=?
             AND fecha BETWEEN ? AND ? FOR UPDATE"),(empresa,ambito.sucursal,id,modulo,tipo,
             format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some((fecha,anulada,fiscal,origen))=nota else{return Ok(None)};
        if confirmada {
            confirmar_anulacion(db,empresa,id)?;
            if anulada { return Ok(Some(false)); }
        }
        validar_fecha_anulacion(&fecha,anulada,hoy)?;
        let fiscal:Value=serde_json::from_str(fiscal.as_deref().unwrap_or("{}"))
            .map_err(|_|campo("nota","Revisa los datos fiscales de la nota."))?;
        let enviada=db.exec_first::<u64,_>("SELECT id FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?
            UNION ALL SELECT id FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND
            (xml_autorizado IS NOT NULL OR estado IN ('FIRMADO','AUTORIZADO','ANULADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO','RECIBIDA','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA','EN_PROCESO','XML_INVALIDO','RECEPCION_RECHAZADA','NO_AUTORIZADO')) LIMIT 1",
            (empresa,id,empresa,id))?.is_some();
        if !confirmada && (enviada || !fiscal["xml_firmado"].is_null() || fiscal["xml_recibido"].is_string()) {
            return Err(Error::Conflicto("Gestiona la anulación fiscal de la nota firmada, recibida o enviada en el SRI."));
        }
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND anulado_at IS NULL LIMIT 1 FOR UPDATE",(empresa,id))?.is_some() {
            return Err(Error::Conflicto("Anula primero los documentos vigentes vinculados a la nota."));
        }
        let reposiciones:u64=db.exec_first("SELECT COUNT(*) FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL",(empresa,id))?.unwrap_or_default();
        if reposiciones>0 && !(confirmada && modulo=="ventas" && tipo=="notas-credito") {
            return Err(Error::Conflicto("Revisa los movimientos de inventario vinculados a la nota antes de anularla."));
        }
        let asiento=db.exec_first::<u64,_>("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",(empresa,id))?;
        if asiento.is_some() {
            let origen=origen.unwrap_or(id);
            if db.exec_first::<u64,_>("SELECT p.id FROM cb_operaciones p WHERE p.id_empresa=?
                AND (p.id_factura_compra IN (?,?) OR p.id_factura_venta IN (?,?))
                AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_reversa_de=p.id) LIMIT 1 FOR UPDATE",
                (empresa,id,origen,id,origen))?.is_some(){
                return Err(Error::Conflicto("Revierte los cobros o pagos vigentes relacionados antes de anular la nota contabilizada."));
            }
        }
        let reversa=revertir_asiento(db,empresa,usuario,hoy,id,motivo)?;
        if confirmada && !reversa && (modulo=="compras" || fiscal["nota_credito_aplicada"]=="1" || fiscal["nota_debito_aplicada"]=="1") {
            return Err(Error::Conflicto("No se encontró el asiento de la nota contabilizada."));
        }
        if reposiciones>0 {
            if !reversa { return Err(Error::Conflicto("No se encontró el asiento de la nota de crédito.")); }
            revertir_reposiciones_nota(db,empresa,usuario,id,reposiciones)?;
        }
        marcar_anulacion(db,empresa,usuario,id,motivo)?;
        if confirmada && modulo=="ventas" && tipo=="notas-credito" {
            if let Some(origen)=origen {
                let original:Option<(u64,Option<String>)>=db.exec_first("SELECT total,datos_factura FROM com_documentos WHERE id_empresa=? AND id=? FOR UPDATE",(empresa,origen))?;
                if let Some((total,Some(datos)))=original {
                    let mut datos:Value=serde_json::from_str(&datos).map_err(|_|campo("nota","Revisa los datos de la factura original."))?;
                    if datos["credito_total"]=="1" {
                        let aplicada=db.sql("JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.nota_credito_aplicada'))","datos_factura->>'nota_credito_aplicada'");
                        let acreditado:u64=db.exec_first(format!("SELECT COALESCE(SUM(total),0) FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND modulo='ventas' AND tipo='notas-credito' AND anulado_at IS NULL AND {aplicada}='1'"),(empresa,origen))?.unwrap_or_default();
                        if acreditado<total {
                            datos["credito_total"]=serde_json::json!("0");
                            let marca=marca(db);
                            db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(datos.to_string(),empresa,origen))?;
                        }
                    }
                }
            }
        }
        Ok(Some(reversa))
    })
}

// Solo se invoca desde la conciliación fiscal. Se comprueba el estado dentro
// de la misma transacción y después de bloquear el documento y la empresa.
fn confirmar_anulacion(db:&mut Conexion,empresa:u64,id:u64)->Result<(),Error> {
    let prioridad=super::sri::PRIORIDAD_ESTADO;
    let estado:Option<String>=db.exec_first(format!("SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=? AND c.id_documento=? ORDER BY {prioridad} LIMIT 1"),(empresa,id))?;
    if estado.as_deref()!=Some("ANULADO") {
        return Err(Error::Conflicto("El SRI todavía no ha confirmado la anulación."));
    }
    Ok(())
}

pub(super) fn anular_fiscal_confirmada(
    db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,id:u64,datos:&Value,modulo:&str,tipo:&str,
)->Result<Option<bool>,Error> {
    match (modulo,tipo) {
        ("ventas","documentos") => {
            let motivo=motivo_compra(datos)?;
            db.escritura(|db|anular(db,ambito,usuario,hoy,id,motivo,true))
        }
        ("compras"|"ventas","retenciones") => anular_retencion(db,ambito,usuario,hoy,id,datos,modulo,true),
        ("compras","documentos"|"liquidaciones") => anular_compra_tipo(db,ambito,usuario,hoy,id,datos,tipo,true),
        ("compras","notas-credito") => {
            let fisica=db.exec_first::<u64,_>("SELECT l.id FROM com_lineas l JOIN com_documentos d ON d.id_empresa=l.id_empresa AND d.id=l.id_documento WHERE l.id_empresa=? AND d.id_sucursal=? AND l.id_documento=? AND l.id_linea_recepcion IS NOT NULL LIMIT 1",(ambito.empresa,ambito.sucursal,id))?.is_some();
            if fisica { anular_devolucion_compra_modo(db,ambito,usuario,hoy,id,datos,true) }
            else { anular_nota_modo(db,ambito,usuario,hoy,id,datos,modulo,tipo,true) }
        }
        ("ventas","notas-credito"|"notas-debito") | ("compras","notas-debito") => anular_nota_modo(db,ambito,usuario,hoy,id,datos,modulo,tipo,true),
        _ => Ok(None),
    }
}

fn revertir_reposiciones_nota(db:&mut Conexion,empresa:u64,usuario:u64,id:u64,esperadas:u64)->Result<(),Error> {
    let entradas:Vec<(u64,u64,u64,u64,u64,u64)>=db.exec("SELECT l.id,m.id_producto,m.id_bodega,m.cantidad,m.costo_unitario,m.id
        FROM com_lineas l JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND m.id=l.id_operacion
        WHERE l.id_empresa=? AND l.id_documento=? AND l.id_operacion_reversa IS NULL AND m.tipo='entrada' AND m.cantidad>0
        ORDER BY m.id_producto,m.id_bodega,l.id FOR UPDATE",(empresa,id))?;
    if entradas.len() as u64!=esperadas { return Err(Error::Conflicto("Revisa las reposiciones de inventario de la nota.")); }
    for (linea,producto,bodega,cantidad,costo,original) in entradas {
        let (operacion,valor)=super::movimientos::salida_original(db,super::movimientos::Movimiento{empresa,usuario,producto,bodega,cantidad,
            motivo:"Anulación fiscal de nota de crédito",referencia:&format!("notas-credito/{id}")},original)?;
        if valor!=super::movimientos::valor(cantidad,costo) {
            return Err(Error::Conflicto("El costo del inventario cambió desde la devolución. Revisa su valoración antes de conciliar."));
        }
        db.exec_drop("UPDATE com_lineas SET id_operacion_reversa=? WHERE id_empresa=? AND id=?",(operacion,empresa,linea))?;
    }
    Ok(())
}

fn validar_fecha_anulacion(fecha: &str, anulado: bool, hoy: &str) -> Result<(), Error> {
    if anulado {
        return Err(Error::Conflicto("El documento ya está anulado."));
    }
    if fecha > hoy {
        return Err(campo(
            "fecha",
            "La anulación debe tener fecha igual o posterior al documento.",
        ));
    }
    Ok(())
}

fn verificar_vinculos_compra(db: &mut Conexion, empresa: u64, id: u64) -> Result<(), Error> {
    let activo: Option<u64> = db.exec_first(
        "SELECT id FROM com_documentos WHERE id_empresa = ? AND id_documento_origen = ?
        AND modulo = 'compras' AND anulado_at IS NULL LIMIT 1 FOR UPDATE",
        (empresa, id),
    )?;
    if activo.is_some() {
        return Err(Error::Conflicto(
            "Anula primero las notas o retenciones vigentes vinculadas al documento.",
        ));
    }
    Ok(())
}

fn marcar_anulacion(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: u64,
    motivo: &str,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(
        &format!(
            "UPDATE com_documentos SET anulado_at = {marca},updated_at = {marca},
        motivo_anulacion = ?,id_usuario_anulacion = ? WHERE id_empresa = ? AND id = ?"
        ),
        (motivo, usuario, empresa, id),
    )?;
    Ok(())
}
