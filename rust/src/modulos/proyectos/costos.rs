use super::datos::{self, NO_ENCONTRADO, Proyecto};
use crate::{
    modulos::{
        comercial::{
            compatibilidad_contable as compatibilidad, compra, dominio::Ambito,
            revertir_asiento_vinculado,
        },
        configuracion::{administracion::Error, persistencia::marca},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::{existe, fecha},
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};

const ORIGEN: &str = "proyectos.costo";
const REVERSA: &str = "proyectos.costo.reversion";

pub(in crate::modulos) fn asignado(
    db: &mut Conexion,
    empresa: u64,
    linea: u64,
) -> mysql::Result<u64> {
    if !existe(db, "pr_costos", None)? {
        return Ok(0);
    }
    Ok(db.exec_first("SELECT COALESCE(SUM(importe),0) FROM pr_costos WHERE id_empresa=? AND id_fuente_linea=? AND revertido_at IS NULL",(empresa,linea))?.unwrap_or(0))
}

pub(in crate::modulos) fn fuente_asignada(
    db: &mut Conexion,
    empresa: u64,
    asiento: u64,
) -> mysql::Result<bool> {
    if !existe(db, "pr_costos", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<u64,_>("SELECT id FROM pr_costos WHERE id_empresa=? AND id_fuente_asiento=? AND revertido_at IS NULL LIMIT 1",(empresa,asiento))?.is_some())
}

pub(super) fn tiempo_asignado(db: &mut Conexion, empresa: u64, tiempo: u64) -> Result<bool, Error> {
    Ok(db.exec_first::<u64,_>("SELECT id FROM pr_costos WHERE id_empresa=? AND id_tiempo=? AND revertido_at IS NULL LIMIT 1",(empresa,tiempo))?.is_some())
}

pub(super) type Costo = (
    u64,
    String,
    String,
    u64,
    u64,
    u64,
    u64,
    Option<u64>,
    Option<u64>,
    String,
    String,
);
pub(super) fn historial(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Costo>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT r.id,r.tipo,CAST(r.fecha AS {t}),r.importe,r.id_fuente_asiento,r.id_fuente_linea,r.id_asiento,r.id_asiento_reversa,r.id_tiempo,CONCAT(c.codigo,' · ',c.nombre),r.motivo FROM pr_costos r JOIN co_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta_proyecto WHERE r.id_empresa=? AND r.id_proyecto=? ORDER BY r.id DESC LIMIT 200"),(a.empresa,id))?)
}

pub(super) fn fuentes(
    db: &mut Conexion,
    a: &Ambito,
    p: &Proyecto,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    let (hoy, _) = fecha(db)?;
    let t = db.sql("CHAR", "TEXT");
    let filas:Vec<(u64,u64,String,String,String,u64)>=db.exec(format!("WITH asignaciones AS (
        SELECT id_fuente_linea,importe FROM pr_costos WHERE id_empresa=? AND revertido_at IS NULL
        UNION ALL SELECT id_fuente_linea,importe FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_fuente_linea IS NOT NULL AND revertido_at IS NULL
     ), saldos AS (SELECT id_fuente_linea,SUM(importe) AS aplicado FROM asignaciones GROUP BY id_fuente_linea)
     SELECT l.id,s.numero,CAST(s.fecha AS {t}),CONCAT(c.codigo,' · ',c.nombre),s.concepto,l.debe-l.haber-COALESCE(x.aplicado,0)
     FROM co_lineas l JOIN co_asientos s ON s.id_empresa=l.id_empresa AND s.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta LEFT JOIN saldos x ON x.id_fuente_linea=l.id
     WHERE l.id_empresa=? AND s.fecha>=? AND s.fecha<=? AND s.id_reversa_de IS NULL AND (l.id_centro_costo IS NULL OR l.id_centro_costo<>?) AND c.activo AND c.auxiliar AND NOT c.efectivo AND c.clase='gasto'
       AND (s.origen IS NULL OR (s.origen NOT LIKE 'proyectos.costo%' AND s.origen NOT LIKE 'fabricacion.%')) AND l.debe>l.haber+COALESCE(x.aplicado,0)
       AND NOT EXISTS(SELECT 1 FROM co_asientos z WHERE z.id_empresa=s.id_empresa AND z.id_reversa_de=s.id)
       AND (LOWER(s.concepto) LIKE ? ESCAPE '!' OR LOWER(c.codigo) LIKE ? ESCAPE '!' OR LOWER(c.nombre) LIKE ? ESCAPE '!' OR CAST(s.numero AS {t}) LIKE ? ESCAPE '!') ORDER BY s.fecha DESC,s.numero DESC,l.id LIMIT 21 OFFSET ?"),(a.empresa,a.empresa,a.empresa,&p.inicio,&hoy,p.centro,patron,patron,patron,patron,salto))?;
    Ok(filas
        .into_iter()
        .map(|(id, numero, fecha, cuenta, concepto, importe)| {
            (
                id,
                format!(
                    "Asiento {numero} · {fecha} · {cuenta} · {concepto} · USD {}.{:02} disponible",
                    importe / 100,
                    importe % 100
                ),
            )
        })
        .collect())
}

pub(super) fn cuentas(
    db: &mut Conexion,
    a: &Ambito,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase='gasto' AND activo AND auxiliar AND NOT efectivo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",(a.empresa,patron,patron,salto))?)
}

pub(super) fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let fuente = datos::id(d, "id_fuente_linea")?;
    let cuenta = datos::id(d, "id_cuenta_proyecto")?;
    let tiempo = datos::identificador(d, "id_tiempo")?;
    let importe = datos::importe(d, "importe")?;
    if importe == 0 {
        return Err(Error::Campo("importe", "Indica un costo positivo."));
    }
    let tipo = datos::requerido(d, "tipo", 20)?;
    if !matches!(tipo, "mano_obra" | "materiales" | "servicios" | "otros") {
        return Err(Error::Campo("tipo", "Selecciona una categoría de costo."));
    }
    if tiempo.is_some() && tipo != "mano_obra" {
        return Err(Error::Campo(
            "id_tiempo",
            "Una hoja de horas corresponde a mano de obra.",
        ));
    }
    let motivo = datos::requerido(d, "motivo", 250)?;
    let clave = datos::clave(d)?;
    let huella = datos::huella(json!([
        proyecto_id,
        fuente,
        cuenta,
        tiempo,
        importe,
        tipo,
        motivo
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = datos::proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = datos::previo(db, a.empresa, "pr_costos", clave, &huella)? {
            return Ok((id, false));
        }
        datos::activo(&p)?;
        let (hoy, anio) = fecha(db)?;
        if a.periodo != anio {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período contable actual.",
            ));
        }
        if let Some(hora) = tiempo {
            if db.exec_first::<u64,_>("SELECT id FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND id=? AND estado='aprobado'",(a.empresa,proyecto_id,hora))?.is_none(){return Err(Error::Campo("id_tiempo","Selecciona un registro de tiempo aprobado del proyecto."));}
        }
        let (asiento_origen,cuenta_origen,debe,haber,centro_origen):(u64,u64,u64,u64,Option<u64>)=db.exec_first("SELECT l.id_asiento,l.id_cuenta,l.debe,l.haber,l.id_centro_costo FROM co_lineas l JOIN co_asientos s ON s.id_empresa=l.id_empresa AND s.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE l.id_empresa=? AND l.id=? AND s.fecha>=? AND s.fecha<=? AND s.id_reversa_de IS NULL AND c.activo AND c.auxiliar AND NOT c.efectivo AND c.clase='gasto' AND l.debe>l.haber AND (l.id_centro_costo IS NULL OR l.id_centro_costo<>?) AND (s.origen IS NULL OR (s.origen NOT LIKE 'proyectos.costo%' AND s.origen NOT LIKE 'fabricacion.%')) AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=s.id_empresa AND r.id_reversa_de=s.id) FOR UPDATE",(a.empresa,fuente,&p.inicio,&hoy,p.centro))?.ok_or(Error::Campo("id_fuente_linea","Selecciona una partida de gasto vigente disponible para este proyecto."))?;
        if cuenta==cuenta_origen||db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase='gasto' AND activo AND auxiliar AND NOT efectivo",(a.empresa,cuenta))?.is_none(){return Err(Error::Campo("id_cuenta_proyecto","Selecciona una cuenta de gasto auxiliar distinta de la cuenta de origen."));}
        let asignado_mrp:u64=db.exec_first("SELECT COALESCE(SUM(importe),0) FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_fuente_linea=? AND revertido_at IS NULL",(a.empresa,fuente))?.unwrap_or(0);
        let ocupado = asignado(db, a.empresa, fuente)?
            .checked_add(asignado_mrp)
            .ok_or(Error::Base)?;
        if importe > debe.saturating_sub(haber).saturating_sub(ocupado) {
            return Err(Error::Campo(
                "importe",
                "El importe supera el saldo disponible de la partida.",
            ));
        }
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_costos(id_empresa,id_proyecto,id_tiempo,id_fuente_asiento,id_fuente_linea,id_cuenta_proyecto,fecha,tipo,importe,motivo,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                proyecto_id.into(),
                tiempo.into(),
                asiento_origen.into(),
                fuente.into(),
                cuenta.into(),
                (&hoy).into(),
                tipo.into(),
                importe.into(),
                motivo.into(),
                clave.into(),
                huella.into(),
                usuario.into(),
            ]),
        )?;
        let concepto = format!("Asignación de costo del proyecto {}", p.codigo);
        let asiento = compra::asiento_operativo(
            db,
            a.empresa,
            usuario,
            id,
            &hoy,
            &concepto,
            vec![(cuenta, importe, 0), (cuenta_origen, 0, importe)],
            ORIGEN,
            &[],
            None,
            false,
        )
        .map_err(compatibilidad)?;
        db.exec_drop("UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=? AND id_cuenta=? AND debe>0",(p.centro,a.empresa,asiento,cuenta))?;
        db.exec_drop("UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=? AND id_cuenta=? AND haber>0",(centro_origen,a.empresa,asiento,cuenta_origen))?;
        db.exec_drop(
            "UPDATE pr_costos SET id_asiento=? WHERE id_empresa=? AND id=?",
            (asiento, a.empresa, id),
        )?;
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "costo",
            id,
            "asignar",
            Some(motivo),
            json!({"fuente":asiento_origen,"partida":fuente,"importe":importe,"asiento":asiento}),
        )?;
        Ok((id, true))
    })
}

pub(super) fn revertir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = datos::requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = datos::proyecto(db, a, proyecto_id, true)?;
        let revertido:bool=db.exec_first("SELECT revertido_at IS NOT NULL FROM pr_costos WHERE id_empresa=? AND id_proyecto=? AND id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
        if revertido {
            return Ok(());
        }
        if p.estado == "cancelado" {
            return Err(Error::Conflicto("El proyecto está cancelado."));
        }
        let (hoy, anio) = fecha(db)?;
        if a.periodo != anio {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período contable actual.",
            ));
        }
        if !revertir_asiento_vinculado(
            db,
            a.empresa,
            usuario,
            &hoy,
            id,
            &format!("Reversión de costo del proyecto {}", p.codigo),
            (ORIGEN, REVERSA),
            id,
        )
        .map_err(compatibilidad)?
        {
            return Err(Error::Conflicto(
                "No se encontró el asiento de la asignación.",
            ));
        }
        let reversa: u64 = db
            .exec_first(
                "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
                (a.empresa, REVERSA, id),
            )?
            .ok_or(Error::Base)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_costos SET id_asiento_reversa=?,revertido_por=?,motivo_reversion=?,revertido_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(reversa,usuario,motivo,a.empresa,id))?;
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "costo",
            id,
            "revertir",
            Some(motivo),
            json!({"asiento_reversa":reversa}),
        )
    })
}
