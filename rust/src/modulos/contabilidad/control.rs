use std::fmt::Write;

use serde_json::{Value, json};

use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

type Origen = (String, u64, u64, Option<u64>);

pub(super) struct Control {
    posteriores: u64,
    ultima_fecha: Option<String>,
    inconsistentes: u64,
    origenes: Vec<Origen>,
}

pub(super) fn consultar(
    db: &mut Conexion,
    empresa: u64,
    hasta: &str,
    incluir_origenes: bool,
) -> Result<Control, Error> {
    let fecha = db.sql("CHAR", "TEXT");
    let (posteriores, ultima_fecha) = db.exec_first::<(u64, Option<String>), _>(
        format!("SELECT COUNT(*),CAST(MAX(fecha) AS {fecha}) FROM co_asientos WHERE id_empresa=? AND fecha>CAST(? AS DATE)
            AND (origen IS NULL OR origen NOT IN ('rrhh.prestamo.historial','rrhh.prestamo.reversion'))"),
        (empresa, hasta),
    )?.ok_or(Error::Base)?;
    let inconsistentes = db.exec_first::<u64, _>(
        "SELECT COUNT(*) FROM (
            SELECT a.id,a.total,COALESCE(SUM(l.debe),0) AS debe,COALESCE(SUM(l.haber),0) AS haber,COUNT(DISTINCT l.id_cuenta) AS cuentas
            FROM co_asientos a LEFT JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            WHERE a.id_empresa=? AND a.fecha<=CAST(? AS DATE) GROUP BY a.id,a.total
        ) partidas WHERE debe<>haber OR debe<>total OR cuentas<2 OR debe=0",
        (empresa, hasta),
    )?.ok_or(Error::Base)?;
    let origenes = if incluir_origenes {
        db.exec(
            include_str!("../../../../packages/modules/contabilidad/database/control-origenes.sql"),
            (empresa, hasta),
        )?
    } else {
        Vec::new()
    };
    Ok(Control {
        posteriores,
        ultima_fecha,
        inconsistentes,
        origenes,
    })
}

impl Control {
    pub(super) fn json(&self) -> Value {
        let origenes: Vec<Value> = self.origenes.iter().map(|(grupo, operaciones, sin_asiento, primer_pendiente)| {
            json!({"grupo":grupo,"operaciones":operaciones,"sin_asiento":sin_asiento,"primer_pendiente":primer_pendiente})
        }).collect();
        json!({"posteriores":self.posteriores,"ultima_fecha":self.ultima_fecha,"inconsistentes":self.inconsistentes,"origenes":origenes})
    }

    pub(super) fn aviso(&self, ruta: &str, parametros: &str) -> String {
        let mut html = String::new();
        if let Some(fecha) = &self.ultima_fecha {
            let visible = format!("{}/{}/{}", &fecha[8..10], &fecha[5..7], &fecha[..4]);
            write!(html, r#"<div class="alert alert-info m-3 mb-0" role="status">Hay {} asiento(s) con fecha posterior a este corte. El último está fechado el {visible}. <a class="alert-link" href="{ruta}?{parametros}hasta={}">Consultar hasta el último asiento</a></div>"#, self.posteriores, e(fecha)).unwrap();
        }
        if self.inconsistentes > 0 {
            write!(html, r#"<div class="alert alert-danger m-3 mb-0" role="alert">Se detectaron {} asientos con partidas incompletas o descuadradas al corte. Revisa el diario antes de emitir informes.</div>"#, self.inconsistentes).unwrap();
        }
        html
    }

    pub(super) fn detalle(&self) -> String {
        let mut html = String::from(
            r#"<details class="m-3 border rounded p-3"><summary class="fw-semibold">Control de operaciones contabilizables</summary><p class="small text-body-secondary mt-2">Operaciones con importe hasta el corte y su vínculo con el diario. Revisa los registros sin asiento, incluidas las operaciones anteriores a la activación contable y los préstamos cuya entrega todavía está pendiente de confirmar.</p><div class="table-responsive"><table class="table table-sm align-middle mb-0"><thead><tr><th>Operación</th><th class="text-end">Registros</th><th class="text-end">Sin asiento vinculado</th><th>Primer registro por revisar</th></tr></thead><tbody>"#,
        );
        for (grupo, operaciones, sin_asiento, pendiente) in &self.origenes {
            let id = pendiente.map_or_else(|| "—".to_owned(), |id| id.to_string());
            write!(html, r#"<tr><td>{}</td><td class="text-end">{operaciones}</td><td class="text-end">{sin_asiento}</td><td>{id}</td></tr>"#, e(grupo)).unwrap();
        }
        if self.origenes.is_empty() {
            html.push_str(r#"<tr><td colspan="4" class="text-body-secondary">Todavía no hay operaciones para revisar.</td></tr>"#);
        }
        html.push_str("</tbody></table></div></details>");
        html
    }
}
