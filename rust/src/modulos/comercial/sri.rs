use std::{collections::BTreeMap, fmt::Write};

use axum::{
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;

use super::dominio::Detalle;
use crate::{
    modulos::panel::infraestructura::existe,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

pub(super) fn estados(
    db: &mut Conexion,
    empresa: u64,
    ids: &[u64],
) -> mysql::Result<BTreeMap<u64, (String, bool)>> {
    if ids.is_empty() || !existe(db, "com_sri_consultas", None)? {
        return Ok(BTreeMap::new());
    }
    let marcas = vec!["?"; ids.len()].join(",");
    let valores = mysql::Params::Positional(
        std::iter::once(empresa)
            .chain(ids.iter().copied())
            .map(mysql::Value::from)
            .collect(),
    );
    let filas:Vec<(u64,String,bool)>=db.exec(format!("SELECT c.id_documento,c.estado,c.xml_autorizado IS NOT NULL AND c.xml_autorizado<>''
        FROM com_sri_consultas c WHERE c.id_empresa=? AND c.id_documento IN ({marcas}) ORDER BY c.id DESC"),valores)?;
    let mut estados = BTreeMap::new();
    for (id, estado, xml) in filas {
        let valor = estados.entry(id).or_insert_with(|| (estado.clone(), false));
        valor.1 |= xml && estado == "AUTORIZADO";
    }
    Ok(estados)
}

pub(super) fn etiqueta(estado: &str) -> (&str, &str) {
    match estado {
        "PENDIENTE" => ("Pendiente de consulta", "text-bg-secondary"),
        "SIN_RESPUESTA" => ("Sin registro en el SRI", "text-bg-secondary"),
        "EN_PROCESO" => ("En proceso", "text-bg-warning"),
        "ERROR" => ("Consulta fallida", "text-bg-warning"),
        "NO_AUTORIZADO" => ("No autorizado", "text-bg-danger"),
        "AUTORIZADO" => ("Autorizado", "text-bg-success"),
        "RECEPCION_CONFIRMADA" => ("Recepción confirmada", "text-bg-info"),
        "RECEPCION_INCIERTA" => ("Recepción incierta", "text-bg-warning"),
        "DEVUELTA" => ("Devuelta", "text-bg-danger"),
        _ => (estado, "text-bg-secondary"),
    }
}

pub(super) fn log(db: &mut Conexion, empresa: u64, detalle: &Detalle) -> mysql::Result<String> {
    let d = &detalle.documento;
    let fecha = db.sql(
        "DATE_FORMAT(created_at,'%Y-%m-%d %H:%i:%s')",
        "to_char(created_at,'YYYY-MM-DD HH24:MI:SS')",
    );
    let eventos: Vec<(String, String, String)> = if existe(db, "com_sri_consultas", None)? {
        db.exec(
            format!(
                "SELECT {fecha},estado,mensajes FROM com_sri_consultas
            WHERE id_empresa=? AND id_documento=? ORDER BY id DESC LIMIT 100"
            ),
            (empresa, d.id),
        )?
    } else {
        Vec::new()
    };
    let (estado, clase) = etiqueta(detalle.estado_sri.as_deref().unwrap_or("PENDIENTE"));
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><h1 class="card-header h5">Historial SRI</h1><div class="card-body">
        <p class="fw-semibold">{} · {}</p><dl class="row"><dt class="col-sm-4">Clave de acceso</dt><dd class="col-sm-8 text-break">{}</dd>
        <dt class="col-sm-4">Ambiente</dt><dd class="col-sm-8">{}</dd><dt class="col-sm-4">Estado</dt>
        <dd class="col-sm-8"><span class="badge {clase}">{}</span></dd></dl>"#,
        escapar(&d.numero),
        escapar(&d.tercero),
        escapar(detalle.clave_acceso.as_deref().unwrap_or("—")),
        escapar(detalle.ambiente.unwrap_or("—")),
        escapar(estado)
    );
    if eventos.is_empty() {
        html.push_str(r#"<p class="text-body-secondary mb-0">Sin eventos registrados.</p>"#);
    }
    for (fecha, estado, mensajes) in eventos {
        write!(
            html,
            "<section class=\"border rounded p-2 mb-2\"><strong>{}</strong> <small>{}</small>",
            escapar(etiqueta(&estado).0),
            escapar(&fecha)
        )
        .unwrap();
        let lineas: Value = serde_json::from_str(&mensajes).unwrap_or_default();
        if let Some(lineas) = lineas.as_array() {
            for mensaje in lineas {
                let texto = mensaje
                    .as_str()
                    .or_else(|| mensaje["mensaje"].as_str())
                    .unwrap_or("");
                if !texto.is_empty() {
                    write!(html, r#"<div class="small">{}</div>"#, escapar(texto)).unwrap();
                }
            }
        }
        html.push_str("</section>");
    }
    html.push_str(r#"</div><div class="card-footer text-end"><a href="/ventas/documentos" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section></div></div>"#);
    Ok(html)
}

pub(super) fn xml(db: &mut Conexion, empresa: u64, id: u64) -> mysql::Result<Response> {
    let xml:Option<String>=db.exec_first("SELECT xml_autorizado FROM com_sri_consultas
        WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL AND xml_autorizado<>''
        ORDER BY id DESC LIMIT 1",(empresa,id))?;
    Ok(xml.map_or_else(
        || StatusCode::NOT_FOUND.into_response(),
        |xml| {
            (
                [
                    (header::CONTENT_TYPE, "application/xml"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=factura-autorizada.xml",
                    ),
                    (header::CACHE_CONTROL, "private, no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                xml,
            )
                .into_response()
        },
    ))
}
