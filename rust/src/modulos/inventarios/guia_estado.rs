use std::fmt::Write;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    modulos::configuracion::{importaciones::identificador, persistencia::marca},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    Acceso, Error, Estado, MENU, MOVIMIENTOS, PERMISO, administracion, contexto,
    guias::{GUIA, estado_sri},
    id,
    traslados::Contexto,
};

const RUTA_AUDITORIA: &str = "inventarios.movimientos.guia.estado";
pub(super) const PREPARADO: &str = "XML preparado y guardado";
pub(super) const ANULADO: &str = "Guía anulada por reversión total";

fn ruta(id: u64) -> String {
    format!("{MOVIMIENTOS}/{id}/guia-remision/estado")
}

pub(super) fn registrar(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    evento: &'static str,
) -> Result<(), Error> {
    let solicitud = identificador().ok_or(Error::Base)?;
    let marca = marca(db);
    let uuid = db.sql("?", "CAST(? AS UUID)");
    db.exec_drop(&format!("INSERT INTO auditoria_eventos (id_empresa,id_usuario,nivel,origen,evento,solicitud,ruta,
        metodo,estado_http,modulo,usuario_nombre,canal,destino,created_at)
        VALUES (?,?,'info','aplicacion',?,{uuid},?,'POST',200,'inventarios',
        (SELECT name FROM users WHERE id_empresa=? AND id=?),'Web',?,{marca})"),
        (contexto.empresa,contexto.actor,evento,solicitud,RUTA_AUDITORIA,contexto.empresa,contexto.actor,ruta(id)))?;
    Ok(())
}

pub(super) async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"leer"), false, move |db,sesion| {
        let id = id(&registro)?;
        let contexto = contexto(&sesion)?;
        let fecha_guia = db.sql(
            "DATE_FORMAT(DATE_SUB(COALESCE(g.updated_at,g.created_at), INTERVAL 5 HOUR), '%d/%m/%Y %H:%i:%s')",
            "to_char(COALESCE(g.updated_at,g.created_at) - INTERVAL '5 hours', 'DD/MM/YYYY HH24:MI:SS')",
        );
        type Guia = (Option<String>,Option<String>,Option<String>,bool,bool,bool,Option<String>);
        let (numero,clave,estado,xml,firmado,autorizado,actualizada): Guia = db
            .exec_first(format!("SELECT g.numero_sri,g.clave_acceso,g.estado_sri,g.xml_generado IS NOT NULL,
                g.xml_firmado IS NOT NULL,g.xml_autorizado IS NOT NULL,{fecha_guia} {GUIA}"),
                (contexto.empresa,id,contexto.sucursal,contexto.sucursal))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let fecha = db.sql(
            "DATE_FORMAT(DATE_SUB(created_at, INTERVAL 5 HOUR), '%d/%m/%Y %H:%i:%s')",
            "to_char(created_at - INTERVAL '5 hours', 'DD/MM/YYYY HH24:MI:SS')",
        );
        let historial: Vec<(String, String, Option<String>)> = db.exec(
            format!("SELECT {fecha},evento,usuario_nombre FROM auditoria_eventos
                WHERE id_empresa=? AND modulo='inventarios' AND origen='aplicacion' AND ruta=? AND destino=?
                ORDER BY id DESC LIMIT 50"),(contexto.empresa,RUTA_AUDITORIA,ruta(id)))?;
        let codigo = estado.as_deref().unwrap_or("BORRADOR");
        let etiqueta = estado_sri(estado.as_deref().unwrap_or_default());
        if sesion.json {
            let historial: Vec<_> = historial.into_iter().map(|(fecha,evento,usuario)|
                json!({"fecha":fecha,"evento":evento,"usuario":usuario})).collect();
            return Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({
                "estado":codigo,"etiqueta":etiqueta,"numero":numero,"clave_acceso":clave,
                "actualizada":actualizada,"xml_preparado":xml,"xml_firmado":firmado,
                "xml_autorizado":autorizado,"historial":historial
            }))).into_response());
        }
        let guia = format!("{MOVIMIENTOS}/{id}/guia-remision");
        let clase = match codigo {
            "AUTORIZADO" => "text-bg-success",
            "ANULADA_INTERNA" | "RECEPCION_RECHAZADA" | "NO_AUTORIZADO" => "text-bg-danger",
            "PENDIENTE_FIRMA" | "RECEPCION_INCIERTA" => "text-bg-warning",
            _ => "text-bg-secondary",
        };
        let mut html = format!(r#"<div class="container-fluid py-3"><a href="{guia}">Volver a la guía</a>
            <div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mt-3 mb-2">
            <h1 class="h3 mb-0">Estado de la guía de remisión</h1><span class="badge {clase}">{}</span></div>
            <div class="card"><div class="card-body"><dl class="row mb-2">"#,e(etiqueta));
        for (campo,valor) in [("Traslado",format!("#{id}")),("Número",numero.unwrap_or_else(|| "Por generar".into())),
            ("Clave de acceso",clave.unwrap_or_else(|| "Por generar".into())),
            ("Último cambio",actualizada.unwrap_or_else(|| "Sin fecha registrada".into())),
            ("XML",if xml { "Preparado" } else { "Pendiente de generar" }.into()),
            ("Firma electrónica",if firmado { "XML firmado disponible" } else { "Pendiente de firma" }.into()),
            ("Autorización",if autorizado { "XML autorizado disponible" } else { "Sin autorización registrada" }.into()),
        ] {
            write!(html,"<dt class=\"col-sm-4\">{campo}</dt><dd class=\"col-sm-8 text-break\">{}</dd>",e(&valor)).unwrap();
        }
        html.push_str("</dl>");
        if xml {
            write!(html,r#"<a class="btn btn-outline-primary" href="{guia}/archivo/xml">Descargar XML</a>"#).unwrap();
        }
        html.push_str(r#"</div></div><section class="card"><h2 class="card-header h5">Historial de la guía</h2>"#);
        if historial.is_empty() {
            html.push_str(r#"<p class="card-body mb-0 text-body-secondary">Sin eventos registrados para esta guía.</p>"#);
        } else {
            html.push_str(r#"<div class="table-responsive"><table class="table mb-0">
                <thead><tr><th scope="col">Fecha</th><th scope="col">Evento</th><th scope="col">Usuario</th></tr></thead><tbody>"#);
            for (fecha,evento,usuario) in historial {
                write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td></tr>",e(&fecha),e(&evento),e(usuario.as_deref().unwrap_or("—"))).unwrap();
            }
            html.push_str("</tbody></table></div>");
        }
        html.push_str("</section></div>");
        let mut respuesta = sesion.pagina(db,"Estado de la guía de remisión",MENU,&html)?;
        respuesta.headers_mut().insert(header::CACHE_CONTROL,header::HeaderValue::from_static("private, no-store"));
        Ok(respuesta)
    }).await
}
