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

pub(super) fn consultar(db: &mut Conexion, empresa: u64, hasta: &str) -> Result<Control, Error> {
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
    let fecha_local = |campo: &str| {
        db.sql("DATE(DATE_SUB(", "DATE(").to_owned()
            + campo
            + db.sql(", INTERVAL 5 HOUR))", " - INTERVAL '5 hours')")
    };
    let fin_mes = |campo: &str| {
        db.sql("LAST_DAY(", "DATE(").to_owned()
            + campo
            + db.sql(")", " + INTERVAL '1 month' - INTERVAL '1 day')")
    };
    let consulta = include_str!("../../../../packages/modules/contabilidad/database/control-origenes.sql")
        .replace("{{credito_aplicado}}", &crate::modulos::comercial::nota_credito::aplicada_sql(db, "d"))
        .replace("{{debito_aplicado}}", &crate::modulos::comercial::nota_debito::aplicada_sql(db, "d"))
        .replace("{{anulacion_local}}", &fecha_local("d.anulado_at"))
        .replace("{{autorizacion_local}}", &fecha_local("s.created_at"))
        .replace("{{inventario_local}}", &fecha_local("o.created_at"))
        .replace("{{fabricacion_reversion_local}}", &fecha_local("l.revertido_at"))
        .replace("{{proyecto_costo_reversion_local}}", &fecha_local("p.revertido_at"))
        .replace("{{proyecto_material_reversion_local}}", &fecha_local("p.revertido_at"))
        .replace("{{depreciacion_local}}", &fecha_local("a.created_at"))
        .replace("{{pago_local}}", &fecha_local("n.pagada_at"))
        .replace("{{fin_mes_depreciacion}}", &fin_mes("a.periodo"))
        .replace("{{fin_mes_nomina}}", &fin_mes("n.periodo"))
        .replace("{{liquidacion_bruto}}",db.sql("CASE WHEN p.seccion='liquidaciones' AND JSON_VALID(p.detalle) THEN JSON_UNQUOTE(JSON_EXTRACT(p.detalle,'$.bruto')) END","CASE WHEN p.seccion='liquidaciones' THEN CAST(p.detalle AS JSONB)->>'bruto' END"))
        .replace("{{liquidacion_pago}}",db.sql("CASE WHEN p.seccion='liquidaciones' AND JSON_VALID(p.detalle) THEN JSON_UNQUOTE(JSON_EXTRACT(p.detalle,'$.fecha_pago')) END","CASE WHEN p.seccion='liquidaciones' THEN CAST(p.detalle AS JSONB)->>'fecha_pago' END"));
    let origenes = db.exec(consulta, (empresa, hasta))?;
    Ok(Control {
        posteriores,
        ultima_fecha,
        inconsistentes,
        origenes,
    })
}

impl Control {
    fn sin_asiento(&self) -> u64 {
        self.origenes
            .iter()
            .map(|(_, _, pendientes, _)| pendientes)
            .sum()
    }

    pub(super) fn json(&self) -> Value {
        let origenes: Vec<Value> = self.origenes.iter().map(|(grupo, operaciones, sin_asiento, primer_pendiente)| {
            json!({"grupo":grupo,"operaciones":operaciones,"sin_asiento":sin_asiento,"primer_pendiente":primer_pendiente})
        }).collect();
        json!({"posteriores":self.posteriores,"ultima_fecha":self.ultima_fecha,"inconsistentes":self.inconsistentes,"origenes":origenes,"sin_asiento":self.sin_asiento()})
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
        let pendientes = self.sin_asiento();
        if pendientes > 0 {
            write!(html, r#"<div class="alert alert-warning m-3 mb-0" role="alert">Hay {pendientes} operación(es) por revisar sin asiento vinculado al corte. Consulta el control de operaciones contabilizables.</div>"#).unwrap();
        }
        html
    }

    pub(super) fn detalle(&self) -> String {
        let mut html = String::from(
            r#"<details class="m-3 border rounded p-3"><summary class="fw-semibold">Control de operaciones contabilizables</summary><p class="small text-body-secondary mt-2">Operaciones con importe hasta el corte y su vínculo con el diario. Revisa los registros sin asiento, incluidas las operaciones anteriores a la activación contable y los préstamos cuya entrega todavía está pendiente de confirmar.</p><div class="table-responsive"><table class="table table-sm align-middle mb-0"><thead><tr><th>Operación</th><th class="text-end">Registros</th><th class="text-end">Sin asiento al corte</th><th>Primer registro por revisar</th></tr></thead><tbody>"#,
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
