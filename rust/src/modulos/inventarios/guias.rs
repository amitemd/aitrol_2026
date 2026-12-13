use std::{collections::HashMap, fmt::Write};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
};

use crate::{persistencia::Consulta, vista_acceso::escapar as e};

use super::{Acceso, Error, Estado, MENU, MOVIMIENTOS, PERMISO, administracion, contexto, id};

pub(super) const GUIA: &str = "FROM inv_guias_remision g
    JOIN inv_operaciones o ON o.id_empresa=g.id_empresa AND o.id=g.id_operacion
    JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
    JOIN inv_bodegas d ON d.id_empresa=o.id_empresa AND d.id=o.id_bodega_destino
    JOIN erp_empresas e ON e.id=o.id_empresa
    JOIN inv_productos p ON p.id_empresa=o.id_empresa AND p.id=o.id_producto
    WHERE g.id_empresa=? AND g.id_operacion=? AND o.tipo='transferencia'
        AND (b.id_sucursal=? OR d.id_sucursal=?)";

pub(super) fn estado_sri(estado: &str) -> &str {
    match estado {
        "" => "Borrador · Pendiente de emisión",
        "PENDIENTE_FIRMA" => "Pendiente de firma",
        "ANULADA_INTERNA" => "Anulada antes de emitir",
        "FIRMADA" | "FIRMADO" => "XML firmado · pendiente de envío",
        "RECIBIDA" => "Recibida · pendiente de autorización",
        "RECEPCION_CONFIRMADA" => "Recepción confirmada",
        "RECEPCION_RECHAZADA" => "Rechazada en recepción",
        "RECEPCION_INCIERTA" => "Recepción por confirmar",
        "AUTORIZADO" => "Autorizado",
        "NO_AUTORIZADO" => "No autorizado",
        "PENDIENTE" => "Pendiente de consulta",
        "SIN_RESPUESTA" => "Sin registro en el SRI",
        "EN_PROCESO" => "En proceso",
        "ERROR" => "Consulta fallida",
        otro => otro,
    }
}

pub(super) async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    Query(consulta): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"leer"), false, move |db,sesion| {
        let id = id(&registro)?;
        let contexto = contexto(&sesion)?;
        type Cabecera = (Option<String>, Option<String>, Option<String>, Option<String>, bool, bool, bool);
        let cabecera: Option<Cabecera> =
            db.exec_first(format!("SELECT g.numero_sri,g.clave_acceso,g.estado_sri,g.mensajes_sri,
                g.xml_generado IS NOT NULL,g.xml_firmado IS NOT NULL,g.xml_autorizado IS NOT NULL {GUIA}"),
            (contexto.empresa,id,contexto.sucursal,contexto.sucursal))?;
        let imprimir = bandera(&consulta,"imprimir");
        let editar = !imprimir && (cabecera.is_none() || bandera(&consulta,"editar"));
        if editar && !sesion.cuenta.permiso(PERMISO,"escribir") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let Some((numero, clave, sri, mensajes, xml, firmado, autorizado)) = cabecera else {
            if imprimir {
                return Err(Error::Estado(StatusCode::NOT_FOUND));
            }
            let html=super::guia_emision::formulario(db,contexto,id,None)?;
            return sesion.pagina(db,"Generar guía de remisión",MENU,&html);
        };
        let transporte: (String,String,String,String,String,String,String,String) =
            db.exec_first(format!("SELECT g.direccion_origen,g.direccion_destino,g.transportista,g.identificacion_transportista,
                g.placa,g.fecha_inicio,g.fecha_fin,g.ruta {GUIA}"),
            (contexto.empresa,id,contexto.sucursal,contexto.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if editar {
            if numero.is_some() || sri.as_deref()==Some("ANULADA_INTERNA") {
                return Err(Error::Conflicto("La guía fue generada o anulada."));
            }
            let html=super::guia_emision::formulario(db,contexto,id,Some(transporte))?;
            return sesion.pagina(db,"Generar guía de remisión",MENU,&html);
        }
        let (origen,destino,transportista,identificacion,placa,inicio,fin,ruta)=transporte;
        let (remitente, bodega, bodega_destino, producto, cantidad, motivo, referencia): (String,String,String,String,u64,String,Option<String>) =
            db.exec_first(format!("SELECT CONCAT(e.razon_social,' · ',e.ruc),CONCAT(b.codigo,' · ',b.nombre),
                CONCAT(d.codigo,' · ',d.nombre),CONCAT(p.codigo,' · ',p.nombre),o.cantidad,o.motivo,o.referencia {GUIA}"),
            (contexto.empresa,id,contexto.sucursal,contexto.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let cantidad = format!("{}.{:03}", cantidad/1000, cantidad%1000);
        let estado = estado_sri(sri.as_deref().unwrap_or_default());
        let mut datos = format!(r#"<p><strong>{}</strong></p><p>Transferencia N.º {id}</p><dl class="guia-datos">"#,e(estado));
        for (nombre, valor) in [
            ("Número",numero.as_deref().unwrap_or("Sin número")), ("Remitente",&remitente),
            ("Clave de acceso",clave.as_deref().unwrap_or_default()), ("Bodega de origen",&bodega), ("Dirección de partida",&origen),
            ("Bodega de destino",&bodega_destino), ("Dirección de destino",&destino), ("Producto",&producto), ("Cantidad",&cantidad),
            ("Transportista",&transportista), ("Identificación",&identificacion), ("Placa",&placa), ("Inicio de transporte",&inicio),
            ("Fin de transporte",&fin), ("Ruta del traslado",&ruta), ("Motivo",&motivo), ("Referencia",referencia.as_deref().unwrap_or_default()),
        ] {
            let valor = valor.trim_end();
            if !valor.is_empty() {
                write!(datos,"<dt>{nombre}</dt><dd>{}</dd>",e(valor)).unwrap();
            }
        }
        datos.push_str("</dl>");
        let estilo = r#"<style>
            .guia-datos {display:grid; grid-template-columns:minmax(8rem,1fr) 2fr; gap:.5rem 1.25rem;}
            .guia-datos dt {font-weight:600} .guia-datos dd {margin:0;overflow-wrap:anywhere}
        </style>"#;
        if imprimir {
            return Ok(([(header::CACHE_CONTROL,"private, no-store")], Html(format!(r#"<!doctype html><html lang="es">
                <head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
                <title>Guía de remisión</title>{estilo}<style>
                body {{font:15px/1.45 system-ui,sans-serif;color:#222;margin:2rem auto;padding:0 1.25rem;max-width:46rem}}
                h1 {{font-size:1.55rem}} @media print {{#imprimir-guia {{display:none}}}}
                </style></head><body><main><button id="imprimir-guia" type="button">Imprimir</button>
                <h1>Guía de remisión</h1>{datos}</main><script>document.getElementById('imprimir-guia')
                .addEventListener('click', () => window.print());</script></body></html>"#)) ).into_response());
        }
        let mut html = format!(r#"{estilo}<div class="container-fluid py-3"><a href="{MOVIMIENTOS}/{id}">Volver al traslado #{id}</a>
            <h1 class="h3 mt-3">Guía de remisión</h1><div class="card"><div class="card-body">{datos}"#);
        write!(html,r#"<a class="btn btn-outline-primary me-2 mb-2" href="{MOVIMIENTOS}/{id}/guia-remision/estado">Ver estado e historial</a>"#).unwrap();
        if numero.is_none() && sri.as_deref()!=Some("ANULADA_INTERNA") && sesion.cuenta.permiso(PERMISO,"escribir") {
            write!(html,r#"<a class="btn btn-primary" href="{MOVIMIENTOS}/{id}/guia-remision?editar=1">Completar guía</a>"#).unwrap();
        }
        if let Some(mensajes) = mensajes.and_then(|texto| serde_json::from_str::<Vec<String>>(&texto).ok()).filter(|m| !m.is_empty()) {
            html.push_str(r#"<ul class="alert alert-info ps-4">"#);
            for mensaje in mensajes {
                write!(html,"<li>{}</li>",e(&mensaje)).unwrap();
            }
            html.push_str("</ul>");
        }
        if xml {
            write!(html,r#"<a class="btn btn-outline-primary me-2 mb-2" target="_blank" rel="noopener" href="{MOVIMIENTOS}/{id}/guia-remision/archivo/pdf">Ver PDF</a>
                <a class="btn btn-outline-primary me-2 mb-2" href="{MOVIMIENTOS}/{id}/guia-remision/archivo/pdf?descargar=1">Descargar PDF</a>"#).unwrap();
        } else {
            write!(html,r#"<a class="btn btn-outline-primary me-2 mb-2" target="_blank" rel="noopener" href="{MOVIMIENTOS}/{id}/guia-remision?imprimir=1">Imprimir borrador</a>"#).unwrap();
        }
        for (disponible, archivo, etiqueta) in [(xml,"xml","XML generado"),(firmado,"firmado","XML firmado"),(autorizado,"autorizado","XML autorizado")] {
            if disponible {
                write!(html,r#"<a class="btn btn-outline-primary me-2 mb-2" href="{MOVIMIENTOS}/{id}/guia-remision/archivo/{archivo}">{etiqueta}</a>"#).unwrap();
            }
        }
        html.push_str("</div></div></div>");
        sesion.pagina(db,"Guía de remisión",MENU,&html)
    }).await
}

fn bandera(consulta: &HashMap<String, String>, campo: &str) -> bool {
    consulta
        .get(campo)
        .is_some_and(|v| matches!(v.as_str(), "1" | "true"))
}

pub(super) async fn archivo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((registro, archivo)): Path<(String, String)>,
    Query(consulta): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, sesion| {
            let id = id(&registro)?;
            let contexto = contexto(&sesion)?;
            let columna = match archivo.as_str() {
                "xml" | "pdf" => "xml_generado",
                "firmado" => "xml_firmado",
                "autorizado" => "xml_autorizado",
                _ => return Err(Error::Estado(StatusCode::NOT_FOUND)),
            };
            let (numero, contenido, autorizado, estado): (Option<String>, Option<String>, Option<String>, Option<String>) = db
                .exec_first(
                    format!("SELECT g.numero_sri,g.{columna},CASE WHEN ? THEN g.xml_autorizado END,g.estado_sri {GUIA}"),
                    (archivo == "pdf", contexto.empresa, id, contexto.sucursal, contexto.sucursal),
                )?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let contenido = contenido
                .filter(|texto| !texto.trim().is_empty())
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let numero = numero
                .filter(|numero| {
                    !numero.is_empty() && numero.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                })
                .unwrap_or_else(|| id.to_string());
            let (tipo, disposicion, extension, contenido) = if archivo == "pdf" {
                let pdf = super::guia_pdf::generar(&contenido, autorizado.as_deref(), estado.as_deref().unwrap_or_default())
                    .ok_or(Error::Campo("guia","El XML de la guía de remisión no se pudo leer."))?;
                let disposicion = if bandera(&consulta,"descargar") { "attachment" } else { "inline" };
                ("application/pdf", disposicion, "pdf", pdf)
            } else if bandera(&consulta, "vista") {
                ("text/plain; charset=UTF-8", "inline", "xml", contenido.into_bytes())
            } else {
                ("application/xml; charset=UTF-8", "attachment", "xml", contenido.into_bytes())
            };
            let nombre = HeaderValue::from_str(&format!(
                r#"{disposicion}; filename="guia-{numero}-{archivo}.{extension}""#
            ))
            .map_err(|_| Error::Base)?;
            Ok((
                [
                    (header::CONTENT_TYPE, HeaderValue::from_static(tipo)),
                    (header::CONTENT_DISPOSITION, nombre),
                    (
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("private, no-store"),
                    ),
                    (
                        header::X_CONTENT_TYPE_OPTIONS,
                        HeaderValue::from_static("nosniff"),
                    ),
                ],
                contenido,
            )
                .into_response())
        },
    )
    .await
}
