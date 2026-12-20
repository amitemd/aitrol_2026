//! Validación XSD y canonicalización XML 1.0 mediante libxml2.
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr, slice,
};

use super::{Biblioteca, Fallo, Recurso, biblioteca, criptografia};

const DS: &str = "http://www.w3.org/2000/09/xmldsig#";
const ETSI: &str = "http://uri.etsi.org/01903/v1.3.2#";
const MAX_XML: usize = 2 * 1024 * 1024;
type Puntero = *mut c_void;
type Liberar = unsafe extern "C" fn(Puntero);

pub(super) struct Motor {
    biblioteca: Biblioteca,
}

fn error(mensaje: impl Into<String>) -> Fallo {
    Fallo::nuevo("xml", mensaje)
}

#[repr(C)]
struct ErrorXml {
    dominio: c_int,
    codigo: c_int,
    mensaje: *const c_char,
    nivel: c_int,
}

#[repr(C)]
struct ObjetoXPath {
    tipo: c_int,
    nodos: Puntero,
}

unsafe extern "C" fn diagnostico(contexto: Puntero, fallo: *mut ErrorXml) {
    if contexto.is_null() || fallo.is_null() {
        return;
    }
    let fallo = unsafe { &*fallo };
    if fallo.nivel < 2 || fallo.mensaje.is_null() {
        return;
    }
    let errores = unsafe { &mut *contexto.cast::<Vec<String>>() };
    if errores.len() >= 3 {
        return;
    }
    let mensaje = unsafe { CStr::from_ptr(fallo.mensaje) }.to_string_lossy();
    let campo = mensaje
        .split_once('\'')
        .and_then(|(_, resto)| resto.split_once('\''))
        .map(|(campo, _)| campo.rsplit('}').next().unwrap_or(campo));
    let detalle = if (mensaje.starts_with("Element '") || mensaje.starts_with("Attribute '"))
        && campo.is_some_and(|c| {
            !c.is_empty()
                && c.len() <= 96
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        }) {
        format!(
            "Revisa el formato, orden o presencia de {} (regla XSD {}).",
            campo.unwrap(),
            fallo.codigo
        )
    } else {
        "Revisa la estructura del XML o la instalación de los esquemas.".to_owned()
    };
    if !errores.contains(&detalle) {
        errores.push(detalle);
    }
}

impl Motor {
    pub(super) fn abrir(proyecto: &Path) -> Result<Self, Fallo> {
        let biblioteca = biblioteca(
            proyecto,
            "AITROL_LIBXML2",
            "libxml2.so.2",
            "libxml2.dll",
            "xml",
        )?;
        let iniciar = simbolo!(biblioteca, c"xmlInitParser", unsafe extern "C" fn(), "xml");
        unsafe { iniciar() };
        Ok(Self { biblioteca })
    }

    fn documento(&self, xml: &str) -> Result<Recurso, Fallo> {
        if xml.is_empty() || xml.len() > MAX_XML || xml.contains('\0') {
            return Err(error(
                "El XML del comprobante no se pudo leer o supera el límite admitido.",
            ));
        }
        let leer = simbolo!(
            self.biblioteca,
            c"xmlReadMemory",
            unsafe extern "C" fn(*const u8, c_int, *const c_char, *const c_char, c_int) -> Puntero,
            "xml"
        );
        let liberar = simbolo!(self.biblioteca, c"xmlFreeDoc", Liberar, "xml");
        // NONET, NOERROR y NOWARNING. No se habilita DTDLOAD ni NOENT.
        let doc = unsafe {
            leer(
                xml.as_ptr(),
                xml.len() as c_int,
                ptr::null(),
                c"UTF-8".as_ptr(),
                2048 | 32 | 64,
            )
        };
        Recurso::nuevo(
            doc,
            liberar,
            error("El XML del comprobante no se pudo leer."),
        )
    }

    pub(super) fn validar(
        &self,
        proyecto: &Path,
        tipo: &str,
        xml: &str,
        firmado: bool,
    ) -> Result<(), Fallo> {
        let version = match tipo {
            "factura" => "2.1.0",
            "notaCredito" | "liquidacionCompra" | "guiaRemision" => "1.1.0",
            "notaDebito" => "1.0.0",
            "comprobanteRetencion" => "2.0.0",
            _ => return Err(error("El tipo de comprobante no tiene un XSD configurado.")),
        };
        if xml.len() > MAX_XML {
            return Err(error("El XML del comprobante supera el límite admitido."));
        }
        // roxmltree no admite DTD con las opciones predeterminadas. Se comprueba antes de entregar el XML a libxml2.
        let estructura = roxmltree::Document::parse(xml)
            .map_err(|_| error("El XML del comprobante no se pudo leer."))?;
        let raiz = estructura.root_element();
        if raiz.tag_name().name() != tipo
            || raiz.tag_name().namespace().is_some()
            || raiz.attribute("id") != Some("comprobante")
        {
            return Err(error(
                "El XML no coincide con el tipo o identificador del comprobante.",
            ));
        }
        let nombre = format!("{tipo}_V{version}.xsd");
        if raiz.attribute("version") != Some(version) {
            return Err(error(format!(
                "El comprobante debe emitirse en la versión {version} para validarlo con {nombre}."
            )));
        }
        let firmas = raiz
            .descendants()
            .filter(|n| {
                n.is_element()
                    && n.tag_name().namespace() == Some(DS)
                    && n.tag_name().name() == "Signature"
            })
            .count();
        if firmas != usize::from(firmado) {
            return Err(error(if firmado {
                "El comprobante debe contener una sola firma XML."
            } else {
                "El XML de origen ya contiene una firma."
            }));
        }
        let ruta = proyecto.join("resources/sri/schemas").join(&nombre);
        if !ruta.is_file() || !ruta.with_file_name("xmldsig-core-schema.xsd").is_file() {
            return Err(error(format!(
                "Falta el esquema {nombre} o su dependencia de firma en el servidor."
            )));
        }
        let ruta = CString::new(
            ruta.to_str()
                .ok_or_else(|| error("La ruta del esquema XSD no es válida."))?
                .replace('\\', "/"),
        )
        .map_err(|_| error("La ruta del esquema XSD no es válida."))?;
        let doc = self.documento(xml)?;
        let b = &self.biblioteca;
        let nuevo = simbolo!(
            b,
            c"xmlSchemaNewParserCtxt",
            unsafe extern "C" fn(*const c_char) -> Puntero,
            "xml"
        );
        let liberar_parser = simbolo!(b, c"xmlSchemaFreeParserCtxt", Liberar, "xml");
        let parser_errores = simbolo!(
            b,
            c"xmlSchemaSetParserStructuredErrors",
            unsafe extern "C" fn(Puntero, unsafe extern "C" fn(Puntero, *mut ErrorXml), Puntero),
            "xml"
        );
        let analizar = simbolo!(
            b,
            c"xmlSchemaParse",
            unsafe extern "C" fn(Puntero) -> Puntero,
            "xml"
        );
        let liberar_esquema = simbolo!(b, c"xmlSchemaFree", Liberar, "xml");
        let contexto = simbolo!(
            b,
            c"xmlSchemaNewValidCtxt",
            unsafe extern "C" fn(Puntero) -> Puntero,
            "xml"
        );
        let liberar_contexto = simbolo!(b, c"xmlSchemaFreeValidCtxt", Liberar, "xml");
        let establecer = simbolo!(
            b,
            c"xmlSchemaSetValidStructuredErrors",
            unsafe extern "C" fn(Puntero, unsafe extern "C" fn(Puntero, *mut ErrorXml), Puntero),
            "xml"
        );
        let validar = simbolo!(
            b,
            c"xmlSchemaValidateDoc",
            unsafe extern "C" fn(Puntero, Puntero) -> c_int,
            "xml"
        );
        let mut errores = Vec::<String>::new();
        let errores_ptr = (&mut errores as *mut Vec<String>).cast();
        let parser = Recurso::nuevo(
            unsafe { nuevo(ruta.as_ptr()) },
            liberar_parser,
            error(format!("No se pudo abrir el esquema {nombre}.")),
        )?;
        unsafe { parser_errores(parser.ptr(), diagnostico, errores_ptr) };
        let esquema = Recurso::nuevo(
            unsafe { analizar(parser.ptr()) },
            liberar_esquema,
            error(format!(
                "No se pudo preparar el esquema {nombre}. Revisa su instalación."
            )),
        )?;
        let contexto = Recurso::nuevo(
            unsafe { contexto(esquema.ptr()) },
            liberar_contexto,
            error("No se pudo preparar la validación XSD."),
        )?;
        errores.clear();
        unsafe { establecer(contexto.ptr(), diagnostico, errores_ptr) };
        if unsafe { validar(contexto.ptr(), doc.ptr()) } != 0 {
            return Err(error(format!(
                "El XML no cumple {nombre}. {}",
                errores.join(" ")
            )));
        }
        Ok(())
    }

    fn canonizar(&self, xml: &str, elemento: &str) -> Result<Vec<u8>, Fallo> {
        let doc = self.documento(xml)?;
        let b = &self.biblioteca;
        let nuevo = simbolo!(
            b,
            c"xmlXPathNewContext",
            unsafe extern "C" fn(Puntero) -> Puntero,
            "xml"
        );
        let liberar_contexto = simbolo!(b, c"xmlXPathFreeContext", Liberar, "xml");
        let evaluar = simbolo!(
            b,
            c"xmlXPathEvalExpression",
            unsafe extern "C" fn(*const u8, Puntero) -> Puntero,
            "xml"
        );
        let liberar_objeto = simbolo!(b, c"xmlXPathFreeObject", Liberar, "xml");
        let c14n = simbolo!(
            b,
            c"xmlC14NDocDumpMemory",
            unsafe extern "C" fn(
                Puntero,
                Puntero,
                c_int,
                *const *const u8,
                c_int,
                *mut *mut u8,
            ) -> c_int,
            "xml"
        );
        // xmlFree es una variable de función exportada por libxml2, no una función directa.
        let direccion = b
            .simbolo(c"xmlFree")
            .map_err(|_| error("La biblioteca XML no dispone de su liberador de memoria."))?;
        let liberar = unsafe { *direccion.as_ptr().cast::<Liberar>() };
        let contexto = Recurso::nuevo(
            unsafe { nuevo(doc.ptr()) },
            liberar_contexto,
            error("No se pudo preparar la canonicalización XML."),
        )?;
        let xpath = CString::new(format!(
            "{elemento} | {elemento}//node() | {elemento}//@* | {elemento}//namespace::*"
        ))
        .map_err(|_| error("No se pudo preparar la canonicalización XML."))?;
        let objeto = Recurso::nuevo(
            unsafe { evaluar(xpath.as_ptr().cast(), contexto.ptr()) },
            liberar_objeto,
            error("No se pudo localizar el elemento XML para firmar."),
        )?;
        let resultado = unsafe { &*objeto.ptr().cast::<ObjetoXPath>() };
        if resultado.tipo != 1 || resultado.nodos.is_null() {
            return Err(error("No se pudo localizar el elemento XML para firmar."));
        }
        let mut bytes = ptr::null_mut();
        let longitud = unsafe { c14n(doc.ptr(), resultado.nodos, 0, ptr::null(), 0, &mut bytes) };
        if longitud <= 0 || longitud as usize > MAX_XML || bytes.is_null() {
            if !bytes.is_null() {
                unsafe { liberar(bytes.cast()) }
            }
            return Err(error(
                "No se pudo canonicalizar el elemento XML para firmar.",
            ));
        }
        let contenido = unsafe { slice::from_raw_parts(bytes, longitud as usize) }.to_vec();
        unsafe { liberar(bytes.cast()) };
        Ok(contenido)
    }
}

fn digest(valor: &str) -> String {
    format!(r#"<ds:DigestMethod Algorithm="{DS}sha1"/><ds:DigestValue>{valor}</ds:DigestValue>"#)
}

pub(super) fn firmar(
    motor: &Motor,
    cripto: &criptografia::Motor,
    cert: &criptografia::Credencial<'_>,
    xml: &str,
) -> Result<String, Fallo> {
    let estructura = roxmltree::Document::parse(xml)
        .map_err(|_| error("El XML del comprobante no se pudo leer."))?;
    let rango = estructura.root_element().range();
    let cierre = xml[rango.clone()]
        .rfind("</")
        .map(|pos| rango.start + pos)
        .ok_or_else(|| error("El comprobante XML no contiene un cierre válido."))?;
    let insertar = |firma: &str| format!("{}{firma}{}", &xml[..cierre], &xml[cierre..]);
    let documento = cripto.digest(&motor.canonizar(xml, "/*")?)?;
    let mut aleatorio = [0u8; 8];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| error("No se pudo crear el identificador de firma."))?;
    let sufijo = u64::from_le_bytes(aleatorio) % 999_900_000 + 100_000;
    let id_firma = format!("Signature{sufijo}");
    let id_propiedades = format!("{id_firma}-SignedProperties{sufijo}");
    let id_clave = format!("Certificate{sufijo}");
    let id_info = format!("Signature-SignedInfo{sufijo}");
    let id_referencia = format!("Reference-ID-{sufijo}");
    let clave = format!(
        r#"<ds:KeyInfo Id="{id_clave}"><ds:X509Data><ds:X509Certificate>{}</ds:X509Certificate></ds:X509Data><ds:KeyValue><ds:RSAKeyValue><ds:Modulus>{}</ds:Modulus><ds:Exponent>{}</ds:Exponent></ds:RSAKeyValue></ds:KeyValue></ds:KeyInfo>"#,
        STANDARD.encode(&cert.der),
        STANDARD.encode(&cert.modulo),
        STANDARD.encode(&cert.exponente)
    );
    let emisor = crate::vista_acceso::escapar(&cert.emisor);
    let propiedades = format!(
        r##"<ds:Object Id="{id_firma}-Object{sufijo}"><etsi:QualifyingProperties Target="#{id_firma}"><etsi:SignedProperties Id="{id_propiedades}"><etsi:SignedSignatureProperties><etsi:SigningTime>{}</etsi:SigningTime><etsi:SigningCertificate><etsi:Cert><etsi:CertDigest>{}</etsi:CertDigest><etsi:IssuerSerial><ds:X509IssuerName>{emisor}</ds:X509IssuerName><ds:X509SerialNumber>{}</ds:X509SerialNumber></etsi:IssuerSerial></etsi:Cert></etsi:SigningCertificate></etsi:SignedSignatureProperties><etsi:SignedDataObjectProperties><etsi:DataObjectFormat ObjectReference="#{id_referencia}"><etsi:Description>compel</etsi:Description><etsi:MimeType>text/xml</etsi:MimeType></etsi:DataObjectFormat></etsi:SignedDataObjectProperties></etsi:SignedProperties></etsi:QualifyingProperties></ds:Object>"##,
        cert.hora,
        digest(&cripto.digest(&cert.der)?),
        cert.serie
    );
    let construir = |digest_propiedades: &str, digest_clave: &str, valor: &str| {
        format!(
            r##"<ds:Signature xmlns:ds="{DS}" xmlns:etsi="{ETSI}" Id="{id_firma}"><ds:SignedInfo Id="{id_info}"><ds:CanonicalizationMethod Algorithm="http://www.w3.org/TR/2001/REC-xml-c14n-20010315"/><ds:SignatureMethod Algorithm="{DS}rsa-sha1"/><ds:Reference Id="SignedPropertiesID{sufijo}" Type="http://uri.etsi.org/01903#SignedProperties" URI="#{id_propiedades}">{}</ds:Reference><ds:Reference URI="#{id_clave}">{}</ds:Reference><ds:Reference Id="{id_referencia}" URI="#comprobante"><ds:Transforms><ds:Transform Algorithm="{DS}enveloped-signature"/></ds:Transforms>{}</ds:Reference></ds:SignedInfo><ds:SignatureValue Id="SignatureValue{sufijo}">{valor}</ds:SignatureValue>{clave}{propiedades}</ds:Signature>"##,
            digest(digest_propiedades),
            digest(digest_clave),
            digest(&documento)
        )
    };
    let preliminar = insertar(&construir("", "", ""));
    let resumen_prop =
        cripto.digest(&motor.canonizar(&preliminar, &format!("//*[@Id='{id_propiedades}']"))?)?;
    let resumen_clave =
        cripto.digest(&motor.canonizar(&preliminar, &format!("//*[@Id='{id_clave}']"))?)?;
    let preparado = insertar(&construir(&resumen_prop, &resumen_clave, ""));
    let firmado = cripto.firmar(
        cert,
        &motor.canonizar(&preparado, &format!("//*[@Id='{id_info}']"))?,
    )?;
    Ok(insertar(&construir(
        &resumen_prop,
        &resumen_clave,
        &firmado,
    )))
}
