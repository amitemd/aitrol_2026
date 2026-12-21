use super::datos::{self, NO_ENCONTRADO};
use crate::{
    modulos::{
        comercial::{
            compatibilidad_contable as compatibilidad, compra,
            dominio::Ambito,
            fabricacion::cuenta_inventario,
            movimientos::{self, Movimiento},
            revertir_asiento_vinculado,
        },
        configuracion::{administracion::Error, persistencia::marca},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};

const ORIGEN: &str = "proyectos.material";
const REVERSA: &str = "proyectos.material.reversion";
pub(super) type Material = (
    u64,
    String,
    String,
    String,
    u64,
    u64,
    u64,
    u64,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    String,
);

pub(super) fn historial(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Material>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT m.id,CAST(m.fecha AS {t}),CONCAT(p.codigo,' · ',p.nombre),b.nombre,m.cantidad,m.importe,m.id_operacion,m.id_asiento,m.id_operacion_reversa,m.id_asiento_reversa,m.id_tarea,m.motivo FROM pr_materiales m JOIN inv_productos p ON p.id_empresa=m.id_empresa AND p.id=m.id_producto JOIN inv_bodegas b ON b.id_empresa=m.id_empresa AND b.id=m.id_bodega WHERE m.id_empresa=? AND m.id_proyecto=? ORDER BY m.id DESC LIMIT 200"),(a.empresa,id))?)
}

pub(super) fn productos(
    db: &mut Conexion,
    a: &Ambito,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND activo AND tipo_producto='producto' AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(a.empresa,patron,patron,salto))?)
}
pub(super) fn bodegas(db: &mut Conexion, a: &Ambito) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY nombre,id",(a.empresa,a.sucursal))?)
}

pub(super) fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let producto = datos::id(d, "id_producto")?;
    let bodega = datos::id(d, "id_bodega")?;
    let gasto = datos::id(d, "id_cuenta_gasto")?;
    let tarea = datos::identificador(d, "id_tarea")?;
    let cantidad = compra::numero(Some(&d["cantidad"]), 3)
        .filter(|n| *n > 0 && *n <= 1_000_000_000)
        .ok_or(Error::Campo(
            "cantidad",
            "Indica una cantidad positiva con hasta tres decimales.",
        ))?;
    let motivo = datos::requerido(d, "motivo", 250)?;
    let clave = datos::clave(d)?;
    let huella = datos::huella(json!([
        proyecto_id,
        producto,
        bodega,
        gasto,
        tarea,
        cantidad,
        motivo
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = datos::proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = datos::previo(db, a.empresa, "pr_materiales", clave, &huella)? {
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
        if let Some(tarea) = tarea {
            if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=? AND estado<>'cancelada'",(a.empresa,proyecto_id,tarea))?.is_none(){return Err(Error::Campo("id_tarea","Selecciona una tarea vigente del proyecto."));}
        }
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), producto, bodega)
            .map_err(compatibilidad)?;
        let reglas = compra::reglas_contables(db, a.empresa, &hoy).map_err(compatibilidad)?;
        let inventario = cuenta_inventario(db, a.empresa, producto, &reglas)?;
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase='gasto' AND activo AND auxiliar AND NOT efectivo",(a.empresa,gasto))?.is_none(){return Err(Error::Campo("id_cuenta_gasto","Selecciona una cuenta auxiliar de gastos activa."));}
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_materiales(id_empresa,id_proyecto,id_tarea,id_producto,id_bodega,id_cuenta_inventario,id_cuenta_gasto,fecha,cantidad,motivo,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                proyecto_id.into(),
                tarea.into(),
                producto.into(),
                bodega.into(),
                inventario.into(),
                gasto.into(),
                (&hoy).into(),
                cantidad.into(),
                motivo.into(),
                clave.into(),
                huella.into(),
                usuario.into(),
            ]),
        )?;
        let concepto = format!("Consumo de material del proyecto {}", p.codigo);
        let referencia = format!("{ORIGEN}/{id}");
        let (operacion, importe) = movimientos::salida(
            db,
            Movimiento {
                empresa: a.empresa,
                usuario,
                producto,
                bodega,
                cantidad,
                motivo: &concepto,
                referencia: &referencia,
            },
        )
        .map_err(compatibilidad)?;
        if importe == 0 {
            return Err(Error::Campo(
                "cantidad",
                "El consumo no tiene valoración contable. Revisa el costo de la existencia.",
            ));
        }
        let costo: u64 = db
            .exec_first(
                "SELECT costo_unitario FROM inv_operaciones WHERE id_empresa=? AND id=?",
                (a.empresa, operacion),
            )?
            .ok_or(Error::Base)?;
        let asiento = compra::asiento_operativo(
            db,
            a.empresa,
            usuario,
            id,
            &hoy,
            &concepto,
            vec![(gasto, importe, 0), (inventario, 0, importe)],
            ORIGEN,
            &[],
            None,
            false,
        )
        .map_err(compatibilidad)?;
        db.exec_drop(
            "UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=?",
            (p.centro, a.empresa, asiento),
        )?;
        db.exec_drop("UPDATE pr_materiales SET id_operacion=?,id_asiento=?,importe=?,costo_unitario=? WHERE id_empresa=? AND id=?",(operacion,asiento,importe,costo,a.empresa,id))?;
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "material",
            id,
            "consumir",
            Some(motivo),
            json!({"movimiento":operacion,"asiento":asiento,"importe":importe,"cantidad":cantidad}),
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
        let (producto,bodega,cantidad,costo,importe,original,revertido):(u64,u64,u64,u64,u64,u64,bool)=db.exec_first("SELECT id_producto,id_bodega,cantidad,costo_unitario,importe,id_operacion,revertido_at IS NOT NULL FROM pr_materiales WHERE id_empresa=? AND id_proyecto=? AND id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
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
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), producto, bodega)
            .map_err(compatibilidad)?;
        if movimientos::valor(cantidad, costo) != importe {
            return Err(Error::Conflicto(
                "La valoración original del consumo es inconsistente.",
            ));
        }
        let concepto = format!("Devolución de material del proyecto {}", p.codigo);
        let referencia = format!("{REVERSA}/{id}");
        let entrada = movimientos::reponer_original(
            db,
            Movimiento {
                empresa: a.empresa,
                usuario,
                producto,
                bodega,
                cantidad,
                motivo: &concepto,
                referencia: &referencia,
            },
            costo,
            Some(original),
        )
        .map_err(compatibilidad)?;
        if !revertir_asiento_vinculado(
            db,
            a.empresa,
            usuario,
            &hoy,
            id,
            &concepto,
            (ORIGEN, REVERSA),
            id,
        )
        .map_err(compatibilidad)?
        {
            return Err(Error::Conflicto("No se encontró el asiento del consumo."));
        }
        let reversa = db
            .exec_first::<u64, _>(
                "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
                (a.empresa, REVERSA, id),
            )?
            .ok_or(Error::Base)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_materiales SET id_operacion_reversa=?,id_asiento_reversa=?,revertido_por=?,motivo_reversion=?,revertido_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(entrada,reversa,usuario,motivo,a.empresa,id))?;
        datos::evento(
            db,
            a,
            usuario,
            proyecto_id,
            "material",
            id,
            "devolver",
            Some(motivo),
            json!({"movimiento":entrada,"asiento":reversa}),
        )
    })
}
