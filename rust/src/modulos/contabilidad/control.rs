use std::fmt::Write;

use mysql::Params;
use serde_json::{Value, json};

use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

type Origen = (String, u64, u64, Option<u64>);

pub(super) enum AlcanceAsientos<'a> {
    Corte(&'a str),
    Periodo(u64),
    Asiento(u64),
}

pub(super) struct AsientosInconsistentes {
    pub(super) cantidad: u64,
    primero: Option<(u64, u64)>,
}

pub(super) fn revisar_asientos(
    db: &mut Conexion, empresa: u64, alcance: AlcanceAsientos<'_>,
) -> mysql::Result<AsientosInconsistentes> {
    let (filtro, limite) = match alcance {
        AlcanceAsientos::Corte(hasta) => ("a.fecha<=CAST(? AS DATE)", hasta.into()),
        AlcanceAsientos::Periodo(id) => ("a.id_periodo=?", id.into()),
        AlcanceAsientos::Asiento(id) => ("a.id=?", id.into()),
    };
    let (cantidad, id, numero) = db.exec_first::<(u64, Option<u64>, Option<u64>), _>(
        format!("WITH inconsistencias AS (
            SELECT a.id,a.numero FROM co_asientos a
            LEFT JOIN co_periodos p ON p.id_empresa=a.id_empresa AND p.id=a.id_periodo
              AND a.fecha BETWEEN p.desde AND p.hasta
            LEFT JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            LEFT JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
            WHERE a.id_empresa=? AND {filtro}
            GROUP BY a.id,a.numero,a.total,p.id
            HAVING p.id IS NULL OR COALESCE(SUM(l.debe),0)<>COALESCE(SUM(l.haber),0)
               OR COALESCE(SUM(l.debe),0)<>a.total OR COALESCE(SUM(l.debe),0)=0
               OR MIN(CASE WHEN l.debe>0 OR l.haber>0 THEN c.id END)
                  = MAX(CASE WHEN l.debe>0 OR l.haber>0 THEN c.id END)
               OR COUNT(CASE WHEN l.debe<0 OR l.haber<0 OR (l.debe>0 AND l.haber>0)
                             OR (l.id IS NOT NULL AND c.id IS NULL) THEN 1 END)>0
        ) SELECT COUNT(*),(SELECT id FROM inconsistencias ORDER BY numero LIMIT 1),MIN(numero)
          FROM inconsistencias"),
        Params::Positional(vec![empresa.into(), limite]),
    )?.ok_or_else(|| mysql::Error::IoError(std::io::Error::other("No se pudo leer el control de asientos")))?;
    Ok(AsientosInconsistentes { cantidad, primero: id.zip(numero) })
}

pub(in crate::modulos) const ASIENTO_NO_REVERSIBLE: &str =
    "El asiento original tiene inconsistencias. Pide a contabilidad que lo revise antes de registrar la reversión.";

pub(in crate::modulos) fn asiento_consistente(
    db: &mut Conexion, empresa: u64, id: u64,
) -> mysql::Result<bool> {
    Ok(revisar_asientos(db, empresa, AlcanceAsientos::Asiento(id))?.cantidad == 0)
}

pub(in crate::modulos) struct Diagnostico {
    pub inconsistentes: u64,
    pub primer_numero: Option<u64>,
    pub sin_asiento: u64,
    pub grupos_pendientes: Vec<String>,
}

pub(in crate::modulos) fn diagnostico(
    db: &mut Conexion, empresa: u64, hasta: &str,
) -> Result<Diagnostico, Error> {
    let control = consultar(db, empresa, hasta)?;
    let sin_asiento = control.sin_asiento();
    let grupos_pendientes = control.origenes.into_iter()
        .filter(|(_, _, pendientes, _)| *pendientes > 0)
        .map(|(grupo, _, pendientes, _)| format!("{grupo} ({pendientes})"))
        .collect();
    Ok(Diagnostico {
        inconsistentes: control.inconsistentes.cantidad,
        primer_numero: control.inconsistentes.primero.map(|(_, numero)| numero),
        sin_asiento,
        grupos_pendientes,
    })
}

pub(super) struct Control {
    posteriores: u64,
    ultima_fecha: Option<String>,
    inconsistentes: AsientosInconsistentes,
    origenes: Vec<Origen>,
}

pub(super) fn consultar(db: &mut Conexion, empresa: u64, hasta: &str) -> Result<Control, Error> {
    let fecha = db.sql("CHAR", "TEXT");
    let (posteriores, ultima_fecha) = db.exec_first::<(u64, Option<String>), _>(
        format!("SELECT COUNT(*),CAST(MAX(fecha) AS {fecha}) FROM co_asientos WHERE id_empresa=? AND fecha>CAST(? AS DATE)
            AND (origen IS NULL OR origen NOT IN ('rrhh.prestamo.historial','rrhh.prestamo.reversion'))"),
        (empresa, hasta),
    )?.ok_or(Error::Base)?;
    let inconsistentes = revisar_asientos(db, empresa, AlcanceAsientos::Corte(hasta))?;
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
        let primer_asiento = self.inconsistentes.primero.map(|(id, numero)| json!({"id":id,"numero":numero}));
        json!({"posteriores":self.posteriores,"ultima_fecha":self.ultima_fecha,"inconsistentes":self.inconsistentes.cantidad,
               "primer_asiento_inconsistente":primer_asiento,"origenes":origenes,"sin_asiento":self.sin_asiento()})
    }

    pub(super) fn aviso(&self, ruta: &str, parametros: &str, puede_ver_asientos: bool) -> String {
        let mut html = String::new();
        if let Some(fecha) = &self.ultima_fecha {
            let visible = format!("{}/{}/{}", &fecha[8..10], &fecha[5..7], &fecha[..4]);
            write!(html, r#"<div class="alert alert-info m-3 mb-0" role="status">Hay {} asiento(s) con fecha posterior a este corte. El último está fechado el {visible}. <a class="alert-link" href="{ruta}?{parametros}hasta={}">Consultar hasta el último asiento</a></div>"#, self.posteriores, e(fecha)).unwrap();
        }
        if let Some((id, numero)) = self.inconsistentes.primero {
            write!(html, r#"<div class="alert alert-danger m-3 mb-0" role="alert">Asientos con partidas inválidas, diferencias o fechas fuera de su período al corte ({})"#, self.inconsistentes.cantidad).unwrap();
            if puede_ver_asientos {
                write!(html, r#". <a class="alert-link" href="{}/{id}">Revisar asiento N.º {numero}</a></div>"#, super::asientos::RUTA_ASIENTOS).unwrap();
            } else {
                html.push_str(". Revisa el diario antes de emitir informes.</div>");
            }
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
