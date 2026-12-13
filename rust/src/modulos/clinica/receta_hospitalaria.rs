use std::fmt::Write;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;

use crate::{
    modulos::{
        configuracion::administracion::{self, Error},
        inventarios::guia_pdf,
    },
    nativo::Estado,
    persistencia::Consulta,
};

use super::super::{
    hospital::{exigir, id_ruta},
    listado,
};
use super::{HOSPITAL, permiso};

fn disponible(estado: &str, datos: &Value) -> bool {
    estado != "cancelada" && datos["prescripcion_emergencia"] == true
}

pub(super) fn enlace(html: &mut String, id: u64, estado: &str, datos: &Value) {
    if disponible(estado, datos) {
        write!(html,r#"<p><a class="amb-inline-action" href="/hospital/servicios/farmacia/solicitudes/{id}/receta" target="_blank" rel="noopener">Abrir receta PDF</a></p>"#).unwrap();
    }
}

pub(super) async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(solicitud): Path<String>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, HOSPITAL, false, move |db, sesion| {
        exigir(&sesion, &permiso("farmacia"), "leer")?;
        let id = id_ruta(&solicitud)?;
        let local = db.sql("CONCAT_WS('',o.created_at - INTERVAL 5 HOUR)", "CAST(o.created_at - INTERVAL '5 hours' AS TEXT)");
        type Fila = (String,String,String,String,String,String,String);
        let (estado, contenido, empresa, paciente, identificacion, autor, fecha): Fila = db.exec_first(format!(
            "SELECT o.estado,o.contenido,COALESCE(NULLIF(e.nombre_comercial,''),e.razon_social),
                    TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),COALESCE(p.identificacion,''),u.name,{local}
             FROM hosp_solicitudes o JOIN hosp_estancias h ON h.id=o.id_estancia
             JOIN erp_empresas e ON e.id=h.id_empresa JOIN personas p ON p.id=h.id_persona
             JOIN users u ON u.id=o.id_usuario WHERE h.id_empresa=? AND o.id=? AND o.area='farmacia'"),
            (sesion.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("La prescripción cifrada no está disponible."))?;
        let datos: Value = cifrado.abrir(&contenido).map_err(|_|Error::Base)?;
        if !disponible(&estado, &datos) {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        let texto = |valor: &Value| valor.as_str().unwrap_or_default().to_owned();
        let mut lineas = vec![
            (empresa,true),
            (format!("Paciente: {paciente}"),false),
            (format!("Identificación: {identificacion}"),false),
            (format!("Prescripción N.º {id} · {}", listado::fecha_visible(&fecha)),false),
            (format!("Profesional: {autor}"),false),
            ("Rp. Medicamento".into(),true),
            (texto(&datos["titulo"]),false),
            ("Dosis, vía y frecuencia".into(),true),
            (texto(&datos["campos"]["pauta"]),false),
            ("Cantidad a dispensar".into(),true),
            (texto(&datos["campos"]["cantidad"]),false),
        ];
        if let Some(indicaciones) = datos["detalle"].as_str().filter(|texto| !texto.trim().is_empty()) {
            lineas.extend([("Indicaciones adicionales".into(),true), (indicaciones.into(),false)]);
        }
        lineas.extend([(String::new(),false), ("Firma y sello del prescriptor ____________________________".into(),false)]);
        let pdf = guia_pdf::documento_clinico("Prescripción hospitalaria · Emergencia", &lineas);
        Ok(([(header::CONTENT_TYPE,"application/pdf"),(header::CONTENT_DISPOSITION,"inline; filename=receta-emergencia.pdf"),
             (header::CACHE_CONTROL,"private, no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],pdf).into_response())
    }).await
}
