use std::{
    collections::BTreeMap,
    fmt::Write,
    io::{Read, Write as _},
    process::{Command, Stdio},
};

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

pub(super) fn consultar_compra(clave: &str) -> Result<String, &'static str> {
    if aitrol::fiscal::numero_de_compra(clave).is_none() {
        return Err("Ingresa una clave de 49 dígitos de una factura y con ambiente SRI válido.");
    }
    let servidor = if clave.as_bytes()[23] == b'1' { "celcer.sri.gob.ec" } else { "cel.sri.gob.ec" };
    let url = format!("https://{servidor}/comprobantes-electronicos-ws/AutorizacionComprobantesOffline");
    let consulta = format!(
        r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.autorizacion"><soap:Body><sri:autorizacionComprobante><claveAccesoComprobante>{clave}</claveAccesoComprobante></sri:autorizacionComprobante></soap:Body></soap:Envelope>"#
    );
    let error = "No se pudo conectar con el servicio de autorización del SRI.";
    #[cfg(windows)]
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(error)?)
        .join("System32").join("curl.exe");
    #[cfg(not(windows))]
    let curl = "/usr/bin/curl";
    let mut proceso = Command::new(curl)
        .args(["--disable", "--silent", "--fail", "--proto", "=https", "--connect-timeout", "4",
            "--max-time", "12", "--max-filesize", "1048576", "--header", "Content-Type: text/xml; charset=UTF-8",
            "--header", "SOAPAction: \"\"", "--data-binary", "@-", "--url", &url])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| error)?;
    let mut cuerpo = Vec::new();
    let escritura = proceso.stdin.take().unwrap().write_all(consulta.as_bytes());
    let lectura = proceso.stdout.take().unwrap().take(1_048_577).read_to_end(&mut cuerpo);
    if escritura.is_err() || lectura.is_err() || cuerpo.len() > 1_048_576 {
        let _ = proceso.kill();
        let _ = proceso.wait();
        return Err(error);
    }
    if !proceso.wait().map_err(|_| error)?.success() {
        return Err(error);
    }
    interpretar_compra(std::str::from_utf8(&cuerpo).map_err(|_| error)?, clave)
}

fn interpretar_compra(cuerpo: &str, clave: &str) -> Result<String, &'static str> {
    let invalida = "Aitrol no pudo interpretar la respuesta de autorización del SRI. Puedes reintentar la consulta o cargar el XML autorizado.";
    let raiz = super::xml::leer(cuerpo).map_err(|_| invalida)?;
    let respuesta = raiz.hijo("Body")
        .and_then(|nodo| nodo.hijo("autorizacionComprobanteResponse"))
        .and_then(|nodo| nodo.hijo("RespuestaAutorizacionComprobante"))
        .filter(|nodo| nodo.valor("claveAccesoConsultada") == clave)
        .ok_or(invalida)?;
    let mut hubo_autorizado = false;
    let mut hubo_rechazo = false;
    let en_proceso = |nodo: &super::xml::Nodo<'_>| nodo.hijo("mensajes").is_some_and(|mensajes| {
        mensajes.hijos.iter().any(|mensaje| mensaje.nombre() == "mensaje" && mensaje.valor("identificador") == "70")
    });
    let mut hubo_proceso = en_proceso(respuesta);
    for autorizacion in respuesta.hijo("autorizaciones").into_iter().flat_map(|nodo| &nodo.hijos) {
        if autorizacion.nombre() != "autorizacion" {
            continue;
        }
        hubo_proceso |= en_proceso(autorizacion);
        match autorizacion.valor("estado") {
            "AUTORIZADO" => hubo_autorizado = true,
            "EN PROCESO" | "EN_PROCESO" | "PPR" => hubo_proceso = true,
            "NO AUTORIZADO" | "NO_AUTORIZADO" | "RECHAZADO" | "NAT" => hubo_rechazo = true,
            _ => {}
        }
        let fecha = autorizacion.valor("fechaAutorizacion");
        if autorizacion.valor("estado") != "AUTORIZADO"
            || autorizacion.valor("numeroAutorizacion") != clave || fecha.is_empty() {
            continue;
        }
        let comprobante = autorizacion.valor("comprobante");
        let Ok(factura) = super::xml::leer(comprobante) else { continue };
        if factura.nombre() != "factura" || !factura.hijo("infoTributaria").is_some_and(|info| {
            info.valor("claveAcceso") == clave && clave.get(23..24) == Some(info.valor("ambiente"))
        }) {
            continue;
        }
        let comprobante = comprobante.replace("]]>", "]]]]><![CDATA[>");
        let fecha = escapar(fecha);
        let ambiente = escapar(autorizacion.valor("ambiente"));
        return Ok(format!("<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>{fecha}</fechaAutorizacion><ambiente>{ambiente}</ambiente><comprobante><![CDATA[{comprobante}]]></comprobante></autorizacion>"));
    }
    Err(if hubo_autorizado {
        "El SRI informa que la factura está autorizada. Aitrol no pudo verificar el XML recibido para esta clave. Carga el XML autorizado si ya lo descargaste del SRI."
    } else if hubo_proceso {
        "El SRI indica que la clave está en procesamiento. Vuelve a consultar con la misma clave."
    } else if hubo_rechazo {
        "El SRI reportó la factura como no autorizada. Verifica su estado en el portal del SRI."
    } else if respuesta.valor("numeroComprobantes") == "0" {
        "El servicio de autorización del SRI devolvió cero comprobantes para esta clave. Si el portal muestra la factura autorizada, descarga el XML y cárgalo en Aitrol."
    } else {
        invalida
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn interpreta_factura_autorizada_solo_si_coincide_con_la_clave_consultada() {
        let clave = "1501202601179204950400110010020000000771234567817";
        let factura = super::super::xml_compra::pruebas::comprobante();
        let respuesta = format!(
            "<Envelope><Body><autorizacionComprobanteResponse><RespuestaAutorizacionComprobante>
            <claveAccesoConsultada>{clave}</claveAccesoConsultada><autorizaciones><autorizacion>
            <estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>2026-01-15T10:00:00</fechaAutorizacion>
            <comprobante><![CDATA[{factura}]]></comprobante></autorizacion></autorizaciones>
            </RespuestaAutorizacionComprobante></autorizacionComprobanteResponse></Body></Envelope>"
        );
        let xml = interpretar_compra(&respuesta, clave).unwrap();
        let leida = super::super::xml_compra::leer(&xml, "1000000000001").unwrap();
        assert_eq!((leida.subtotal, leida.impuesto), (2400, 288));
        assert!(interpretar_compra(&respuesta, "123").is_err());
        let rechazo = interpretar_compra(&respuesta.replace(">AUTORIZADO<", ">NO AUTORIZADO<"), clave).unwrap_err();
        assert!(rechazo.contains("reportó la factura como no autorizada"));
        let discrepancia = interpretar_compra(&respuesta.replace("<ambiente>1", "<ambiente>2"), clave).unwrap_err();
        assert!(discrepancia.contains("informa que la factura está autorizada"));
    }

    #[test]
    fn distingue_respuesta_vacia_procesamiento_y_error_del_servicio() {
        let clave = "1501202601179204950400110010020000000771234567817";
        let respuesta = |xml: &str| format!(
            "<Envelope><Body><autorizacionComprobanteResponse><RespuestaAutorizacionComprobante>
            <claveAccesoConsultada>{clave}</claveAccesoConsultada>{xml}
            </RespuestaAutorizacionComprobante></autorizacionComprobanteResponse></Body></Envelope>"
        );
        let vacia = respuesta("<numeroComprobantes>0</numeroComprobantes><autorizaciones/>");
        assert!(interpretar_compra(&vacia, clave).unwrap_err().contains("cero comprobantes"));
        let proceso = respuesta("<numeroComprobantes>0</numeroComprobantes><mensajes><mensaje><identificador>70</identificador></mensaje></mensajes>");
        assert!(interpretar_compra(&proceso, clave).unwrap_err().contains("está en procesamiento"));
        assert!(interpretar_compra("<Envelope><Body><Fault/></Body></Envelope>", clave).unwrap_err().contains("no pudo interpretar"));
    }
}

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
