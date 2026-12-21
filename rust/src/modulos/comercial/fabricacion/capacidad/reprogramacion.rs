use super::{PasoReservado, reservar_tramos};
use crate::{
    modulos::{
        comercial::dominio::Ambito,
        configuracion::{
            administracion::{Error, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(in crate::modulos::comercial::fabricacion) type Cambio =
    (u64, String, String, String, String, String);
pub(in crate::modulos::comercial::fabricacion) type TramoHistorico = (u64, u64, String, u64, u64);

pub(in crate::modulos::comercial::fabricacion) fn historial(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<(Vec<Cambio>, Vec<TramoHistorico>), Error> {
    let texto = db.sql("CHAR", "TEXT");
    let local = db.sql(
        "CAST(r.registrado_at-INTERVAL 5 HOUR AS CHAR)",
        "CAST(r.registrado_at-INTERVAL '5 hours' AS TEXT)",
    );
    let cambios=db.exec(format!("SELECT r.id,CAST(r.fecha_anterior AS {texto}),CAST(r.fecha_nueva AS {texto}),r.motivo,u.name,{local} FROM inv_fabricacion_reprogramaciones r JOIN users u ON u.id=r.id_usuario WHERE r.id_empresa=? AND r.id_orden=? ORDER BY r.id DESC"),(a.empresa,orden))?;
    let tramos=db.exec(format!("SELECT id_reprogramacion,id_operacion,CAST(fecha AS {texto}),inicio,fin FROM inv_fabricacion_reservas WHERE id_empresa=? AND id_orden=? AND id_reprogramacion IS NOT NULL AND NOT vigente ORDER BY fecha,inicio,id"),(a.empresa,orden))?;
    Ok((cambios, tramos))
}

pub(in crate::modulos::comercial::fabricacion) fn reprogramar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    orden: u64,
    d: &Value,
) -> Result<(), Error> {
    let prevista = opcional(&d["fecha_prevista"], "fecha_prevista", 10)?
        .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
        .ok_or(Error::Campo(
            "fecha_prevista",
            "Indica una fecha prevista válida.",
        ))?;
    let motivo = opcional(&d["motivo"], "motivo", 250)?.ok_or(Error::Campo(
        "motivo",
        "Indica el motivo de la reprogramación.",
    ))?;
    let clave = opcional(&d["clave_operacion"], "clave_operacion", 36)?
        .filter(|c| uuid_valido(c))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario para registrar la operación.",
        ))?;
    let huella = format!(
        "{:x}",
        Sha256::digest(json!([orden, prevista, motivo]).to_string().as_bytes())
    );
    transaccion_empresa(db, a.empresa, |db| {
        let o = super::super::datos::orden(db, a, orden, true)?;
        if let Some((id,h))=db.exec_first::<(u64,String),_>("SELECT id_orden,huella FROM inv_fabricacion_reprogramaciones WHERE id_empresa=? AND clave_operacion=?",(a.empresa,clave))?{
            return if id==orden&&h==huella{Ok(())}else{Err(Error::Conflicto("La referencia ya corresponde a otra reprogramación."))};
        }
        if o.estado != "planificada" {
            return Err(Error::Conflicto(
                "Solo se pueden reprogramar órdenes planificadas.",
            ));
        }
        let (hoy, _) = fecha(db)?;
        if prevista < hoy.as_str() {
            return Err(Error::Campo(
                "fecha_prevista",
                "Selecciona una fecha igual o posterior a hoy.",
            ));
        }
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND estado<>'pendiente' LIMIT 1",(a.empresa,orden))?.is_some(){
            return Err(Error::Conflicto("La orden ya inició operaciones. Conserva el programa ejecutado."));
        }
        let pasos:Vec<PasoReservado>=db.exec("SELECT p.id,p.id_centro,CONCAT(c.codigo,' · ',c.nombre),p.nombre,p.minutos
            FROM inv_fabricacion_ruta_orden p JOIN inv_fabricacion_centros c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro
            WHERE p.id_empresa=? AND p.id_orden=? ORDER BY p.secuencia",(a.empresa,orden))?;
        let ahora = marca(db);
        let cambio = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_fabricacion_reprogramaciones(id_empresa,id_orden,fecha_anterior,fecha_nueva,motivo,clave_operacion,huella,id_usuario,registrado_at) VALUES (?,?,?,?,?,?,?,?,{ahora})"
            ),
            (
                a.empresa,
                orden,
                &o.prevista,
                prevista,
                motivo,
                clave,
                &huella,
                usuario,
            ),
        )?;
        db.exec_drop("UPDATE inv_fabricacion_reservas SET vigente=FALSE,id_reprogramacion=? WHERE id_empresa=? AND id_sucursal=? AND id_orden=? AND vigente",(cambio,a.empresa,a.sucursal,orden))?;
        reservar_tramos(db, a, orden, &pasos, &hoy, prevista)?;
        db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET fecha_prevista=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(prevista,a.empresa,a.sucursal,orden))?;
        Ok(())
    })
}
