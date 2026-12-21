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
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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
    let respuesta = solicitar_autorizacion(clave, #[cfg(test)] None);
    interpretar_compra(respuesta.cuerpo_exitoso().ok_or("No se pudo consultar la autorización en el SRI.")?, clave)
}

fn solicitar_autorizacion(
    clave: &str,
    #[cfg(test)] simulador: Option<&crate::nativo::SimuladorSri>,
) -> Intercambio {
    let consulta = format!(
        r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.autorizacion"><soap:Body><sri:autorizacionComprobante><claveAccesoComprobante>{clave}</claveAccesoComprobante></sri:autorizacionComprobante></soap:Body></soap:Envelope>"#
    );
    solicitar(clave, "AutorizacionComprobantesOffline", &consulta, #[cfg(test)] simulador)
}

const LIMITE_RESPUESTA: usize = 1_048_576;
pub(super) const LIMITE_XML_RECEPCION: usize = 320 * 1024;

struct XmlRecepcion {
    bytes: usize,
    caracteres_base64: usize,
    sha256: String,
}

pub(super) struct Intercambio {
    servicio: String,
    ambiente: String,
    url: String,
    http: Option<u16>,
    cuerpo: String,
    error: Option<String>,
    xml_recepcion: Option<XmlRecepcion>,
}

impl Intercambio {
    pub(super) fn codigo_redireccion(&self) -> Option<u16> {
        self.http.filter(|codigo| matches!(codigo, 301 | 302 | 303 | 307 | 308))
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "servicio": self.servicio, "ambiente": self.ambiente, "url": self.url,
            "http": self.http, "cuerpo": self.cuerpo, "error": self.error,
            "xml_recepcion": self.xml_recepcion.as_ref().map(|xml| json!({
                "bytes": xml.bytes, "caracteres_base64": xml.caracteres_base64, "sha256": xml.sha256,
            })),
        })
    }

    pub(super) fn desde_json(registro: &Value) -> Option<Self> {
        Some(Self {
            servicio: registro["servicio"].as_str()?.to_owned(),
            ambiente: registro["ambiente"].as_str()?.to_owned(),
            url: registro["url"].as_str()?.to_owned(),
            http: registro["http"].as_u64().and_then(|codigo| u16::try_from(codigo).ok()),
            cuerpo: registro["cuerpo"].as_str()?.to_owned(),
            error: registro["error"].as_str().map(str::to_owned),
            xml_recepcion: registro["xml_recepcion"].as_object().and_then(|xml| Some(XmlRecepcion {
                bytes: usize::try_from(xml.get("bytes")?.as_u64()?).ok()?,
                caracteres_base64: usize::try_from(xml.get("caracteres_base64")?.as_u64()?).ok()?,
                sha256: xml.get("sha256")?.as_str()?.to_owned(),
            })),
        })
    }

    fn cuerpo_exitoso(&self) -> Option<&str> {
        (self.http.is_some_and(|codigo| (200..300).contains(&codigo)) && self.error.is_none())
            .then_some(self.cuerpo.as_str())
    }
}

fn destino(clave: &str) -> Option<(&'static str, &'static str)> {
    match clave.as_bytes().get(23) {
        Some(b'1') => Some(("Pruebas", "celcer.sri.gob.ec")),
        Some(b'2') => Some(("Producción", "cel.sri.gob.ec")),
        _ => None,
    }
}

fn solicitar(
    clave: &str,
    servicio: &str,
    consulta: &str,
    #[cfg(test)] simulador: Option<&crate::nativo::SimuladorSri>,
) -> Intercambio {
    let mut intercambio = Intercambio {
        servicio: servicio.into(), ambiente: String::new(), url: String::new(),
        http: None, cuerpo: String::new(), error: None, xml_recepcion: None,
    };
    let Some((ambiente, servidor)) = destino(clave) else {
        intercambio.error = Some("El comprobante tiene un ambiente SRI inválido.".into());
        return intercambio;
    };
    intercambio.ambiente = ambiente.into();
    intercambio.url = format!("https://{servidor}/comprobantes-electronicos-ws/{servicio}");
    #[cfg(test)]
    if let Some(simulador) = simulador {
        let (http, cuerpo) = simulador(&intercambio.url, consulta);
        intercambio.http = Some(http);
        intercambio.cuerpo = cuerpo;
        return intercambio;
    }
    if let Err(error) = ejecutar_consulta(&mut intercambio, consulta) {
        intercambio.error = Some(error);
    }
    intercambio
}

fn ejecutar_consulta(intercambio: &mut Intercambio, consulta: &str) -> Result<(), String> {
    let limite = LIMITE_RESPUESTA.to_string();
    #[cfg(windows)]
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("No se pudo localizar curl en Windows.")?)
        .join("System32").join("curl.exe");
    #[cfg(not(windows))]
    let curl = "/usr/bin/curl";
    let mut proceso = Command::new(curl)
        .args(["--disable", "--silent", "--show-error", "--proto", "=https", "--connect-timeout", "4",
            "--max-time", "12", "--max-filesize", &limite, "--header", "Content-Type: text/xml; charset=UTF-8",
            "--header", "SOAPAction: \"\"", "--data-binary", "@-", "--write-out", "\n%{http_code}", "--url", &intercambio.url])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|error| format!("No se pudo iniciar curl: {error}"))?;
    let mut salida = Vec::new();
    let escritura = proceso.stdin.take().unwrap().write_all(consulta.as_bytes());
    let lectura = proceso.stdout.take().unwrap().take((LIMITE_RESPUESTA + 5) as u64).read_to_end(&mut salida);
    if lectura.is_err() || salida.len() > LIMITE_RESPUESTA + 4 {
        let _ = proceso.kill();
        let _ = proceso.wait();
        salida.truncate(LIMITE_RESPUESTA);
        intercambio.cuerpo = String::from_utf8_lossy(&salida).into_owned();
        return Err("No se pudo completar la lectura de la respuesta del SRI o superó 1 MB.".into());
    }
    let proceso = proceso.wait_with_output().map_err(|error| format!("No se pudo cerrar la consulta: {error}"))?;
    let (cuerpo, http) = separar_http(&salida);
    intercambio.http = http;
    intercambio.cuerpo = String::from_utf8_lossy(cuerpo).into_owned();
    if !proceso.status.success() {
        let detalle = String::from_utf8_lossy(&proceso.stderr);
        return Err(format!("curl ({}) {}", proceso.status.code().unwrap_or_default(), detalle.trim()));
    }
    escritura.map_err(|error| format!("No se pudo completar la solicitud: {error}"))?;
    Ok(())
}

fn separar_http(salida: &[u8]) -> (&[u8], Option<u16>) {
    if let Some(fin) = salida.iter().rposition(|byte| *byte == b'\n') {
        let codigo = &salida[fin + 1..];
        if codigo.len() == 3 && codigo.iter().all(u8::is_ascii_digit)
            && let Ok(codigo) = std::str::from_utf8(codigo).unwrap_or_default().parse::<u16>()
        {
            return (&salida[..fin], (codigo != 0).then_some(codigo));
        }
    }
    (salida, None)
}

pub(super) fn texto_original<'a>(intercambios: impl IntoIterator<Item = &'a Intercambio>) -> String {
    let mut texto = String::new();
    for intercambio in intercambios {
        let estado_http = intercambio.http.map_or_else(|| "Sin respuesta HTTP".to_owned(), |codigo| format!("HTTP {codigo}"));
        writeln!(texto, "{} · {} · {estado_http}", intercambio.servicio, intercambio.ambiente).unwrap();
        writeln!(texto, "{}", intercambio.url).unwrap();
        if let Some(xml) = &intercambio.xml_recepcion {
            writeln!(texto, "XML preparado para recepción · {} bytes · Base64 {} caracteres · SHA-256 {}",
                xml.bytes, xml.caracteres_base64, xml.sha256).unwrap();
        }
        if let Some(error) = &intercambio.error {
            writeln!(texto, "Transporte: {error}").unwrap();
        }
        if !intercambio.cuerpo.is_empty() {
            writeln!(texto, "\n{}", intercambio.cuerpo).unwrap();
        }
        texto.push('\n');
    }
    texto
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
    pub intercambios: Vec<Intercambio>,
}

impl Resultado {
    pub(super) fn nuevo(estado: &'static str, mensaje: &str) -> Self {
        Self { estado, mensajes: vec![mensaje.to_owned()], xml: None, intercambios: Vec::new() }
    }
}

pub(super) fn consultar(
    clave: &str,
    tipo: &str,
    #[cfg(test)] simulador: Option<&crate::nativo::SimuladorSri>,
) -> Resultado {
    let respuesta = solicitar_autorizacion(clave, #[cfg(test)] simulador);
    let mut resultado = match respuesta.cuerpo_exitoso() {
        Some(cuerpo) => interpretar_autorizacion(cuerpo, clave, tipo),
        None => Resultado::nuevo("ERROR", "La consulta de autorización al SRI falló. Revisa la respuesta original."),
    };
    resultado.intercambios.push(respuesta);
    resultado
}

pub(super) struct Vigencia {
    pub estado: &'static str,
    pub fecha: String,
}

pub(super) fn consultar_vigencia(clave: &str, #[cfg(test)] simulador: Option<&crate::nativo::SimuladorSri>) -> (Option<Vigencia>, Intercambio) {
    let consulta = format!(
        r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.consultas"><soap:Body><sri:consultarEstadoAutorizacionComprobante><claveAcceso>{clave}</claveAcceso></sri:consultarEstadoAutorizacionComprobante></soap:Body></soap:Envelope>"#
    );
    let respuesta = solicitar(clave, "ConsultaComprobante", &consulta, #[cfg(test)] simulador);
    let vigencia = respuesta.cuerpo_exitoso().and_then(|cuerpo| interpretar_vigencia(cuerpo, clave));
    (vigencia, respuesta)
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

pub(super) fn transmitir(
    clave: &str,
    xml: &str,
    #[cfg(test)] simulador: Option<&crate::nativo::SimuladorSri>,
) -> Resultado {
    let contenido = STANDARD.encode(xml);
    let cuerpo = format!(r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:sri="http://ec.gob.sri.ws.recepcion"><soap:Body><sri:validarComprobante><xml>{contenido}</xml></sri:validarComprobante></soap:Body></soap:Envelope>"#);
    let mut respuesta = solicitar(clave, "RecepcionComprobantesOffline", &cuerpo, #[cfg(test)] simulador);
    respuesta.xml_recepcion = Some(XmlRecepcion {
        bytes: xml.len(),
        caracteres_base64: contenido.len(),
        sha256: format!("{:x}", Sha256::digest(xml.as_bytes())),
    });
    let mut resultado = match respuesta.cuerpo_exitoso() {
        Some(cuerpo) => interpretar_recepcion(cuerpo, clave),
        None => {
            let mensaje = respuesta.http.map_or_else(
                || "No se obtuvo una respuesta HTTP del servicio de recepción del SRI.".to_owned(),
                |codigo| format!("El servicio de recepción del SRI devolvió HTTP {codigo}."),
            );
            Resultado::nuevo("RECEPCION_INCIERTA", &format!("{mensaje} Revisa la respuesta original."))
        }
    };
    resultado.intercambios.push(respuesta);
    resultado
}

fn interpretar_recepcion(cuerpo: &str, clave: &str) -> Resultado {
    let invalida = || Resultado::nuevo("RECEPCION_INCIERTA", "El SRI no confirmó la recepción del comprobante.");
    let Ok(raiz) = super::xml::leer(cuerpo) else { return invalida(); };
    let Some(respuesta) = raiz.hijo("Body").and_then(|nodo| nodo.hijo("validarComprobanteResponse"))
        .and_then(|nodo| nodo.hijo("RespuestaRecepcionComprobante")) else { return invalida(); };
    match respuesta.valor("estado") {
        "RECIBIDA" => Resultado::nuevo("RECEPCION_CONFIRMADA", "El SRI recibió el XML firmado. Consulta la autorización cuando el SRI haya procesado el comprobante."),
        "DEVUELTA" => {
            let mut documentos = respuesta.hijo("comprobantes").into_iter().flat_map(|nodo| &nodo.hijos)
                .filter(|nodo| nodo.nombre() == "comprobante");
            let mut avisos = mensajes(respuesta);
            if let Some(documento) = documentos.next() {
                let clave_recibida = documento.valor("claveAcceso");
                if documentos.next().is_some() || (!clave_recibida.is_empty() && clave_recibida != clave) {
                    return invalida();
                }
                avisos.extend(mensajes(documento));
            }
            if avisos.is_empty() {
                avisos.push("El SRI devolvió el XML sin un motivo detallado.".into());
            }
            let estado = if avisos.iter().any(|mensaje| matches!(mensaje.split_whitespace().next(), Some("70" | "43"))) {
                "EN_PROCESO"
            } else { "RECEPCION_RECHAZADA" };
            Resultado { estado, mensajes: avisos, xml: None, intercambios: Vec::new() }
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
        return Resultado { estado: "AUTORIZADO", mensajes: avisos, xml: Some(xml), intercambios: Vec::new() };
    }
    let (estado, mensaje) = if hubo_autorizado {
        ("XML_INVALIDO", "El SRI informa autorización, pero el comprobante recibido no coincide con el documento consultado.")
    } else if hubo_proceso {
        ("EN_PROCESO", "La clave sigue en procesamiento en el SRI.")
    } else if hubo_rechazo {
        ("NO_AUTORIZADO", "El SRI reportó el comprobante como no autorizado.")
    } else if respuesta.valor("numeroComprobantes") == "0" {
        ("SIN_RESPUESTA", "El servicio de autorización del SRI respondió con numeroComprobantes=0 para esta clave.")
    } else {
        ("ERROR", invalida)
    };
    if avisos.is_empty() { avisos.push(mensaje.to_owned()); }
    Resultado { estado, mensajes: avisos, xml: None, intercambios: Vec::new() }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn recepcion_de_produccion_envia_el_xml_firmado_en_una_sola_capa_base64() {
        let clave = format!("{}2{}", "0".repeat(23), "0".repeat(25));
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<factura><descripcion>Atención &amp; salud</descripcion><ds:Signature xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\"/></factura>\n";
        let simulador = move |url: &str, soap: &str| {
            assert_eq!(url, "https://cel.sri.gob.ec/comprobantes-electronicos-ws/RecepcionComprobantesOffline");
            let solicitud = super::super::xml::leer(soap).unwrap();
            let contenido = solicitud.hijo("Body").unwrap().hijo("validarComprobante").unwrap().valor("xml");
            assert_eq!(STANDARD.decode(contenido).unwrap(), xml.as_bytes());
            (200, "<Envelope><Body><validarComprobanteResponse><RespuestaRecepcionComprobante><estado>RECIBIDA</estado><comprobantes/></RespuestaRecepcionComprobante></validarComprobanteResponse></Body></Envelope>".into())
        };

        let resultado = transmitir(&clave, xml, Some(&simulador));

        assert_eq!(resultado.estado, "RECEPCION_CONFIRMADA");
        let intercambio = Intercambio::desde_json(&resultado.intercambios[0].json()).unwrap();
        let registro = texto_original([&intercambio]);
        assert!(registro.contains(&format!("{} bytes · Base64 {} caracteres · SHA-256 {:x}",
            xml.len(), STANDARD.encode(xml).len(), Sha256::digest(xml.as_bytes()))));
    }

    #[test]
    fn una_devolucion_sin_clave_conserva_el_motivo_de_recepcion() {
        let respuesta = |detalle| format!("<Envelope><Body><validarComprobanteResponse><RespuestaRecepcionComprobante><estado>DEVUELTA</estado>{detalle}</RespuestaRecepcionComprobante></validarComprobanteResponse></Body></Envelope>");
        let estructura = "<mensajes><mensaje><identificador>35</identificador><mensaje>DOCUMENTO INVÁLIDO</mensaje></mensaje></mensajes>";
        let xml = respuesta(format!("<comprobantes><comprobante>{estructura}</comprobante></comprobantes>"));
        let otro = xml.replace("<comprobante>", "<comprobante><claveAcceso>otra</claveAcceso>");
        let en_proceso = xml.replace(">35<", ">70<");
        let rechazo = interpretar_recepcion(&xml, "clave");
        assert_eq!(rechazo.estado, "RECEPCION_RECHAZADA");
        assert_eq!(rechazo.mensajes, ["35 DOCUMENTO INVÁLIDO"]);
        assert_eq!(interpretar_recepcion(&otro, "clave").estado, "RECEPCION_INCIERTA");
        assert_eq!(interpretar_recepcion(&en_proceso, "clave").estado, "EN_PROCESO");
    }

    #[test]
    fn el_ambiente_de_la_clave_determina_el_servidor() {
        let clave = |ambiente| format!("{}{ambiente}{}", "0".repeat(23), "0".repeat(25));
        assert_eq!(destino(&clave('1')), Some(("Pruebas", "celcer.sri.gob.ec")));
        assert_eq!(destino(&clave('2')), Some(("Producción", "cel.sri.gob.ec")));
        assert_eq!(destino(&clave('0')), None);
    }

    #[test]
    fn conserva_el_cuerpo_original_de_una_respuesta_http_con_error() {
        let cuerpo = b"<soap:Fault>\n  <faultstring>Error del servicio</faultstring>\n</soap:Fault>\n";
        let salida = [cuerpo.as_slice(), b"\n500"].concat();
        assert_eq!(separar_http(&salida), (cuerpo.as_slice(), Some(500)));
        assert_eq!(separar_http(b"\n000"), (b"".as_slice(), None));
        assert_eq!(separar_http(b"cuerpo incompleto"), (b"cuerpo incompleto".as_slice(), None));
        let respuesta = Intercambio {
            servicio: "RecepcionComprobantesOffline".into(),
            ambiente: "Pruebas".into(),
            url: "https://celcer.sri.gob.ec/comprobantes-electronicos-ws/RecepcionComprobantesOffline".into(),
            http: Some(500),
            cuerpo: String::from_utf8(cuerpo.to_vec()).unwrap(),
            error: None,
            xml_recepcion: None,
        };
        let guardada = Intercambio::desde_json(&respuesta.json()).unwrap();
        assert_eq!(guardada.cuerpo, respuesta.cuerpo);
        assert!(guardada.cuerpo_exitoso().is_none());
        assert!(texto_original([&guardada]).contains("Pruebas · HTTP 500"));
    }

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
        let preciso = interpretar_compra(&respuesta.replace("12.500000", "12.500001"), clave).unwrap();
        let super::super::xml_compra::Revision::Consulta { motivo, datos } =
            super::super::xml_compra::revisar(&preciso, "1000000000001").unwrap()
        else { panic!("el precio no es representable en cuatro decimales") };
        assert!(motivo.contains("Línea 1") && motivo.contains("precio unitario"));
        assert_eq!(datos["lineas"][0]["precio"], "12.500001");
        assert_eq!(datos["lineas"][0]["impuestos"][0]["valor"], "2.88");
        assert_eq!(datos["total"], "26.88");
        assert_eq!(datos["pagos"][0]["importe"], "26.88");
        assert!(super::super::xml_compra::leer(&preciso, "1000000000001").is_err());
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
        let autorizacion = interpretar_autorizacion(&vacia, clave, "factura");
        assert_eq!(autorizacion.estado, "SIN_RESPUESTA");
        assert!(autorizacion.mensajes[0].contains("numeroComprobantes=0"));
        assert!(interpretar_compra(&vacia, clave).unwrap_err().contains("cero comprobantes"));
        let proceso = respuesta("<numeroComprobantes>0</numeroComprobantes><mensajes><mensaje><identificador>70</identificador></mensaje></mensajes>");
        assert!(interpretar_compra(&proceso, clave).unwrap_err().contains("está en procesamiento"));
        assert!(interpretar_compra("<Envelope><Body><Fault/></Body></Envelope>", clave).unwrap_err().contains("no pudo interpretar"));
    }
}

// La vigencia fiscal prevalece sobre una autorización histórica y sobre las consultas fallidas.
pub(in crate::modulos) const PRIORIDAD_ESTADO: &str = "CASE WHEN c.estado='ANULADO' THEN 0
    WHEN c.estado IN ('AUTORIZADO','PENDIENTE_ANULAR','VIGENCIA_NO_AUTORIZADO') THEN 1
    WHEN c.estado='VIGENCIA_ERROR' THEN 3 ELSE 2 END,c.id DESC";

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
        FROM com_sri_consultas c WHERE c.id_empresa=? AND c.id_documento IN ({marcas}) ORDER BY {PRIORIDAD_ESTADO}"),valores)?;
    let mut estados = BTreeMap::new();
    for (id, estado, xml) in filas {
        let valor = estados.entry(id).or_insert_with(|| (estado.clone(), false));
        if xml && estado == "AUTORIZADO" { valor.1 = true; }
    }
    Ok(estados)
}

pub(super) fn etiqueta(estado: &str) -> (&str, &str) {
    match estado {
        "PENDIENTE" => ("Pendiente de consulta", "text-bg-secondary"),
        "XML_RECIBIDO" => ("XML recibido", "text-bg-info"),
        "PENDIENTE_FIRMA" => ("Pendiente de firma", "text-bg-secondary"),
        "FIRMADO" => ("XML firmado", "text-bg-info"),
        "SIN_RESPUESTA" => ("Sin registro en el SRI", "text-bg-secondary"),
        "EN_PROCESO" => ("En proceso", "text-bg-warning"),
        "ERROR" => ("Consulta fallida", "text-bg-warning"),
        "NO_AUTORIZADO" | "VIGENCIA_NO_AUTORIZADO" => ("No autorizado", "text-bg-danger"),
        "VIGENCIA_ERROR" => ("No se pudo confirmar la vigencia", "text-bg-warning"),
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
    let eventos: Vec<(String, String, String, u64, bool)> = if existe(db, "com_sri_consultas", None)? {
        db.exec(
            format!(
                "SELECT {fecha},estado,mensajes,id,respuestas_sri IS NOT NULL FROM com_sri_consultas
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
    for (fecha, estado, mensajes, evento, tiene_respuesta) in eventos {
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
        if tiene_respuesta && puede_revisar {
            let ruta = format!("{}/facturas/{}", super::electronicos::RUTA, d.id);
            super::electronicos::enlace_respuesta(&mut html, &ruta, evento);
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

pub(super) fn pdf(db: &mut Conexion, empresa: u64, id: u64) -> mysql::Result<Response> {
    if !estados(db,empresa,&[id])?.get(&id).is_some_and(|(estado,_)|estado=="AUTORIZADO")
        || db.exec_first::<bool,_>("SELECT anulado_at IS NOT NULL FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,id))?!=Some(false) {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let autorizado: Option<String> = db.exec_first("SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=?
        AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL ORDER BY id DESC LIMIT 1",(empresa,id))?;
    Ok(autorizado.as_deref().and_then(super::ride::generar).map(respuesta_pdf).unwrap_or_else(||StatusCode::NOT_FOUND.into_response()))
}

pub(super) fn respuesta_pdf(pdf: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE,"application/pdf"),(header::CONTENT_DISPOSITION,"attachment; filename=ride.pdf"),
      (header::CACHE_CONTROL,"private, no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],pdf).into_response()
}
