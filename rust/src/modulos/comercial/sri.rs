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
use base64::{Engine, engine::general_purpose::STANDARD};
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
    interpretar_compra(&solicitar_autorizacion(clave)?, clave)
}

fn solicitar_autorizacion(clave: &str) -> Result<String, &'static str> {
    let consulta = format!(
        r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.autorizacion"><soap:Body><sri:autorizacionComprobante><claveAccesoComprobante>{clave}</claveAccesoComprobante></sri:autorizacionComprobante></soap:Body></soap:Envelope>"#
    );
    solicitar(clave, "AutorizacionComprobantesOffline", &consulta)
}

fn solicitar(clave: &str, servicio: &str, consulta: &str) -> Result<String, &'static str> {
    let servidor = match clave.as_bytes().get(23) {
        Some(b'1') => "celcer.sri.gob.ec",
        Some(b'2') => "cel.sri.gob.ec",
        _ => return Err("El comprobante tiene un ambiente SRI inválido."),
    };
    let url = format!("https://{servidor}/comprobantes-electronicos-ws/{servicio}");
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
    String::from_utf8(cuerpo).map_err(|_| error)
}

fn interpretar_compra(cuerpo: &str, clave: &str) -> Result<String, &'static str> {
    let resultado = interpretar_autorizacion(cuerpo, clave, "factura");
    resultado.xml.ok_or_else(|| {
        match resultado.estado {
            "XML_INVALIDO" => "El SRI informa que la factura está autorizada. Aitrol no pudo verificar el XML recibido para esta clave. Carga el XML autorizado si ya lo descargaste del SRI.",
            "EN_PROCESO" => "El SRI indica que la clave está en procesamiento. Vuelve a consultar con la misma clave.",
            "NO_AUTORIZADO" => "El SRI reportó la factura como no autorizada. Verifica su estado en el portal del SRI.",
            "SIN_RESPUESTA" => "El servicio de autorización del SRI devolvió cero comprobantes para esta clave. Si el portal muestra la factura autorizada, descarga el XML y cárgalo en Aitrol.",
            _ => "Aitrol no pudo interpretar la respuesta de autorización del SRI. Puedes reintentar la consulta o cargar el XML autorizado.",
        }
    })
}

pub(super) struct Resultado {
    pub estado: &'static str,
    pub mensajes: Vec<String>,
    pub xml: Option<String>,
}

impl Resultado {
    pub(super) fn nuevo(estado: &'static str, mensaje: &str) -> Self {
        Self { estado, mensajes: vec![mensaje.to_owned()], xml: None }
    }
}

pub(super) fn consultar(clave: &str, tipo: &str) -> Resultado {
    match solicitar_autorizacion(clave) {
        Ok(cuerpo) => interpretar_autorizacion(&cuerpo, clave, tipo),
        Err(error) => Resultado::nuevo("ERROR", error),
    }
}

pub(super) struct Vigencia {
    pub estado: &'static str,
    pub fecha: String,
}

pub(super) fn consultar_vigencia(clave: &str) -> Option<Vigencia> {
    let consulta = format!(
        r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.consultas"><soap:Body><sri:consultarEstadoAutorizacionComprobante><claveAcceso>{clave}</claveAcceso></sri:consultarEstadoAutorizacionComprobante></soap:Body></soap:Envelope>"#
    );
    let cuerpo = solicitar(clave, "ConsultaComprobante", &consulta).ok()?;
    interpretar_vigencia(&cuerpo, clave)
}

fn interpretar_vigencia(cuerpo: &str, clave: &str) -> Option<Vigencia> {
    let raiz = super::xml::leer(cuerpo).ok()?;
    let respuesta = raiz.hijo("Body")?
        .hijo("consultarEstadoAutorizacionComprobanteResponse")?
        .hijo("EstadoAutorizacionComprobante")?;
    if respuesta.valor("claveAcceso") != clave {
        return None;
    }
    let estado = match respuesta.valor("estadoAutorizacion") {
        "AUTORIZADO" => "AUTORIZADO",
        "NO AUTORIZADO" | "NO_AUTORIZADO" => "NO_AUTORIZADO",
        "PENDIENTE DE ANULAR" => "PENDIENTE_ANULAR",
        "ANULADO" => "ANULADO",
        _ => return None,
    };
    Some(Vigencia { estado, fecha: respuesta.valor("fechaAutorizacion").to_owned() })
}

fn mensajes(respuesta: &super::xml::Nodo<'_>) -> Vec<String> {
    respuesta.hijo("mensajes").into_iter().flat_map(|grupo| &grupo.hijos)
        .filter(|nodo| nodo.nombre() == "mensaje")
        .take(30)
        .map(|nodo| format!("{} {} {}", nodo.valor("identificador"), nodo.valor("mensaje"), nodo.valor("informacionAdicional"))
            .trim().chars().take(600).collect())
        .collect()
}

pub(super) fn transmitir(clave: &str, xml: &str) -> Resultado {
    let contenido = STANDARD.encode(xml);
    let cuerpo = format!(r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.recepcion"><soap:Body><sri:validarComprobante><xml>{contenido}</xml></sri:validarComprobante></soap:Body></soap:Envelope>"#);
    match solicitar(clave, "RecepcionComprobantesOffline", &cuerpo) {
        Ok(cuerpo) => interpretar_recepcion(&cuerpo, clave),
        Err(error) => Resultado::nuevo("RECEPCION_INCIERTA", error),
    }
}

fn interpretar_recepcion(cuerpo: &str, clave: &str) -> Resultado {
    let invalida = || Resultado::nuevo("RECEPCION_INCIERTA", "El SRI no confirmó la recepción del comprobante.");
    let Ok(raiz) = super::xml::leer(cuerpo) else { return invalida(); };
    let Some(respuesta) = raiz.hijo("Body").and_then(|nodo| nodo.hijo("validarComprobanteResponse"))
        .and_then(|nodo| nodo.hijo("RespuestaRecepcionComprobante")) else { return invalida(); };
    match respuesta.valor("estado") {
        "RECIBIDA" => Resultado::nuevo("RECEPCION_CONFIRMADA", "El SRI recibió el XML firmado."),
        "DEVUELTA" => {
            let Some(documento) = respuesta.hijo("comprobantes").and_then(|nodo| nodo.hijo("comprobante"))
                .filter(|documento| documento.valor("claveAcceso") == clave) else { return invalida(); };
            let mensajes = mensajes(documento);
            let estado = if mensajes.iter().any(|mensaje| mensaje.starts_with("70 ") || mensaje.starts_with("43 ")) {
                "EN_PROCESO"
            } else { "RECEPCION_RECHAZADA" };
            Resultado { estado, mensajes, xml: None }
        }
        _ => invalida(),
    }
}

fn interpretar_autorizacion(cuerpo: &str, clave: &str, tipo: &str) -> Resultado {
    let invalida = "Aitrol no pudo interpretar la respuesta de autorización del SRI. Puedes reintentar la consulta o cargar el XML autorizado.";
    let Ok(raiz) = super::xml::leer(cuerpo) else { return Resultado::nuevo("ERROR", invalida); };
    let Some(respuesta) = raiz.hijo("Body")
        .and_then(|nodo| nodo.hijo("autorizacionComprobanteResponse"))
        .and_then(|nodo| nodo.hijo("RespuestaAutorizacionComprobante"))
        .filter(|nodo| nodo.valor("claveAccesoConsultada") == clave) else { return Resultado::nuevo("ERROR", invalida); };
    let mut hubo_autorizado = false;
    let mut hubo_rechazo = false;
    let en_proceso = |nodo: &super::xml::Nodo<'_>| nodo.hijo("mensajes").is_some_and(|mensajes| {
        mensajes.hijos.iter().any(|mensaje| mensaje.nombre() == "mensaje" && mensaje.valor("identificador") == "70")
    });
    let mut hubo_proceso = en_proceso(respuesta);
    let mut avisos = mensajes(respuesta);
    for autorizacion in respuesta.hijo("autorizaciones").into_iter().flat_map(|nodo| &nodo.hijos) {
        if autorizacion.nombre() != "autorizacion" {
            continue;
        }
        hubo_proceso |= en_proceso(autorizacion);
        avisos.extend(mensajes(autorizacion));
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
        if factura.nombre() != tipo || !factura.hijo("infoTributaria").is_some_and(|info| {
            info.valor("claveAcceso") == clave && clave.get(23..24) == Some(info.valor("ambiente"))
        }) {
            continue;
        }
        let comprobante = comprobante.replace("]]>", "]]]]><![CDATA[>");
        let fecha = escapar(fecha);
        let ambiente = escapar(autorizacion.valor("ambiente"));
        let xml = format!("<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>{fecha}</fechaAutorizacion><ambiente>{ambiente}</ambiente><comprobante><![CDATA[{comprobante}]]></comprobante></autorizacion>");
        return Resultado { estado: "AUTORIZADO", mensajes: avisos, xml: Some(xml) };
    }
    let (estado, mensaje) = if hubo_autorizado {
        ("XML_INVALIDO", "El SRI informa autorización, pero el comprobante recibido no coincide con el documento consultado.")
    } else if hubo_proceso {
        ("EN_PROCESO", "La clave sigue en procesamiento en el SRI.")
    } else if hubo_rechazo {
        ("NO_AUTORIZADO", "El SRI reportó el comprobante como no autorizado.")
    } else if respuesta.valor("numeroComprobantes") == "0" {
        ("SIN_RESPUESTA", "El SRI todavía no registra un resultado para esta clave.")
    } else {
        ("ERROR", invalida)
    };
    if avisos.is_empty() { avisos.push(mensaje.to_owned()); }
    Resultado { estado, mensajes: avisos, xml: None }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn consulta_de_vigencia_respeta_la_clave_y_distingue_anulacion_de_errores() {
        let respuesta = |estado| format!(
            "<Envelope><Body><consultarEstadoAutorizacionComprobanteResponse>
               <EstadoAutorizacionComprobante><claveAcceso>clave</claveAcceso>
                 <estadoAutorizacion>{estado}</estadoAutorizacion>
               </EstadoAutorizacionComprobante>
             </consultarEstadoAutorizacionComprobanteResponse></Body></Envelope>"
        );
        assert_eq!(interpretar_vigencia(&respuesta("ANULADO"), "clave").unwrap().estado, "ANULADO");
        assert!(interpretar_vigencia(&respuesta("AUTORIZADO"), "otra").is_none());
        assert!(interpretar_vigencia(&respuesta("RECHAZADA"), "clave").is_none());
    }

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
        "PENDIENTE_FIRMA" => ("Pendiente de firma", "text-bg-secondary"),
        "FIRMADO" => ("XML firmado", "text-bg-info"),
        "SIN_RESPUESTA" => ("Sin registro en el SRI", "text-bg-secondary"),
        "EN_PROCESO" => ("En proceso", "text-bg-warning"),
        "ERROR" => ("Consulta fallida", "text-bg-warning"),
        "NO_AUTORIZADO" => ("No autorizado", "text-bg-danger"),
        "AUTORIZADO" => ("Autorizado", "text-bg-success"),
        "ANULADO" => ("Anulado por el SRI", "text-bg-danger"),
        "PENDIENTE_ANULAR" => ("Pendiente de anulación", "text-bg-warning"),
        "RECEPCION_CONFIRMADA" => ("Recepción confirmada", "text-bg-info"),
        "RECEPCION_INCIERTA" => ("Recepción incierta", "text-bg-warning"),
        "RECEPCION_RECHAZADA" => ("Devuelto por el SRI", "text-bg-danger"),
        "XML_INVALIDO" => ("Autorización por verificar", "text-bg-warning"),
        "DEVUELTA" => ("Devuelta", "text-bg-danger"),
        _ => (estado, "text-bg-secondary"),
    }
}

pub(super) fn fecha_evento(db: &Conexion, marca_utc: &str) -> String {
    if matches!(db, Conexion::Maria(_)) {
        format!("DATE_FORMAT(DATE_SUB({marca_utc}, INTERVAL 5 HOUR), '%d/%m/%Y %H:%i:%s')")
    } else {
        format!("to_char(({marca_utc}) AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'DD/MM/YYYY HH24:MI:SS')")
    }
}

pub(super) fn log(db: &mut Conexion, empresa: u64, detalle: &Detalle, puede_revisar: bool) -> mysql::Result<String> {
    let d = &detalle.documento;
    let fecha = fecha_evento(db, "created_at");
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
        <section class="card" data-ajax-form><header class="card-header d-flex flex-wrap justify-content-between gap-2">
        <h1 class="h5 mb-0">Historial SRI</h1><small class="text-body-secondary">Hora de Guayaquil</small></header><div class="card-body">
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
    let revisar = if puede_revisar {
        format!(r#"<a class="btn btn-outline-primary" href="{}/facturas/{}" data-workspace-link="tributario.comprobante.factura.{}" data-workspace-label="Estado SRI" data-workspace-forward>Procesar comprobante</a>"#,
            super::electronicos::RUTA,d.id,d.id)
    } else { String::new() };
    write!(html,r#"</div><div class="card-footer d-flex justify-content-end gap-2">{revisar}<a href="/ventas/documentos" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section></div></div>"#).unwrap();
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
