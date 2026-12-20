use super::compra::{Error, campo, numero};
use aitrol::fiscal;
use roxmltree::{Document, Node};
use serde_json::{Value, json};

pub(super) struct Recibida {
    pub emisor: String,
    pub retenido: String,
    pub numero: String,
    pub fecha: String,
    pub factura: String,
    pub fecha_factura: String,
    pub clave_factura: String,
    pub lineas: Vec<Value>,
    pub fiscal: Value,
}

fn hijo<'a, 'b>(nodo: Node<'a, 'b>, nombre: &str) -> Option<Node<'a, 'b>> {
    nodo.children()
        .find(|h| h.is_element() && h.tag_name().name() == nombre)
}
fn valor<'a, 'b>(nodo: Node<'a, 'b>, nombre: &str) -> &'a str {
    hijo(nodo, nombre)
        .and_then(|h| h.text())
        .unwrap_or_default()
        .trim()
}
fn fecha(dato: &str) -> Option<String> {
    let partes = dato.split('/').collect::<Vec<_>>();
    if partes.len() != 3 {
        return None;
    }
    let fecha = format!("{}-{}-{}", partes[2], partes[1], partes[0]);
    fiscal::fecha_iso_valida(&fecha).then_some(fecha)
}
fn serie(dato: &str) -> Option<String> {
    let digitos = dato.replace('-', "");
    (digitos.len() == 15 && digitos.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{}-{}-{}", &digitos[..3], &digitos[3..6], &digitos[6..]))
}
pub(super) fn clave_valida(clave: &str) -> bool {
    fiscal::clave_de_acceso(clave).is_some()
        && &clave[8..10] == "07"
        && matches!(clave.as_bytes()[23], b'1' | b'2')
        && clave.as_bytes()[47] == b'1'
        && fiscal::verificador(&clave[..48]) == Some(clave.as_bytes()[48] - b'0')
}

pub(super) fn leer(contenido: &str, consultada: Option<&str>) -> Result<Recibida, Error> {
    let error = |mensaje| campo("xml_retencion", mensaje);
    if contenido.len() > 1_900 * 1024 {
        return Err(error("El XML supera el tamaño permitido."));
    }
    let exterior = Document::parse(contenido).map_err(|_| error("El archivo XML no es válido."))?;
    let externo = exterior.root_element();
    let comprobante;
    let raiz = if externo.tag_name().name() == "autorizacion" {
        if valor(externo, "estado") != "AUTORIZADO" {
            return Err(error("El XML contiene una retención sin autorización."));
        }
        let texto = hijo(externo, "comprobante")
            .ok_or_else(|| error("Falta el comprobante en la autorización."))?
            .children()
            .filter_map(|n| n.text())
            .collect::<String>();
        comprobante = texto;
        &comprobante
    } else {
        contenido
    };
    let documento =
        Document::parse(raiz).map_err(|_| error("El comprobante de retención no es válido."))?;
    let retencion = documento.root_element();
    let version = retencion.attribute("version").unwrap_or_default();
    if retencion.tag_name().name() != "comprobanteRetencion"
        || !matches!(version, "1.0.0" | "2.0.0")
    {
        return Err(error(
            "Selecciona una retención electrónica versión 1.0.0 o 2.0.0.",
        ));
    }
    let emisor = hijo(retencion, "infoTributaria")
        .ok_or_else(|| error("Falta la identificación tributaria."))?;
    let datos = hijo(retencion, "infoCompRetencion")
        .ok_or_else(|| error("Faltan los datos de retención."))?;
    let clave = valor(emisor, "claveAcceso");
    let ruc = valor(emisor, "ruc");
    let fecha_emision = fecha(valor(datos, "fechaEmision"))
        .ok_or_else(|| error("La fecha de emisión no es válida."))?;
    let serie_xml = format!(
        "{}{}{}",
        valor(emisor, "estab"),
        valor(emisor, "ptoEmi"),
        valor(emisor, "secuencial")
    );
    let numero_ret =
        serie(&serie_xml).ok_or_else(|| error("La numeración de la retención no es válida."))?;
    let prefijo = format!(
        "{}07{ruc}{}{}",
        valor(datos, "fechaEmision").replace('/', ""),
        valor(emisor, "ambiente"),
        serie_xml
    );
    if !clave_valida(clave)
        || !clave.starts_with(&prefijo)
        || ruc.len() != 13
        || valor(emisor, "codDoc") != "07"
        || valor(emisor, "tipoEmision") != "1"
        || consultada.is_some_and(|c| c != clave)
        || (externo.tag_name().name() == "autorizacion"
            && valor(externo, "numeroAutorizacion") != clave)
    {
        return Err(error(
            "La clave de acceso, serie, ambiente o emisor de la retención no coincide.",
        ));
    }
    let mut retenido = valor(datos, "identificacionSujetoRetenido").to_owned();
    if valor(datos, "tipoIdentificacionSujetoRetenido") == "05"
        && retenido.len() == 10
        && retenido.bytes().all(|b| b.is_ascii_digit())
    {
        retenido.push_str("001");
    }
    let (fuente, lineas) = if version == "2.0.0" {
        let sustentos = hijo(retencion, "docsSustento")
            .ok_or_else(|| error("Falta el documento de sustento."))?;
        let mut sustentos = sustentos
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "docSustento");
        let fuente = sustentos
            .next()
            .filter(|_| sustentos.next().is_none())
            .ok_or_else(|| error("La retención debe identificar una sola factura."))?;
        let lineas = hijo(fuente, "retenciones")
            .ok_or_else(|| error("Faltan las líneas de retención."))?
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "retencion")
            .collect::<Vec<_>>();
        (fuente, lineas)
    } else {
        let lineas = hijo(retencion, "impuestos")
            .ok_or_else(|| error("Faltan los impuestos de retención."))?
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "impuesto")
            .collect::<Vec<_>>();
        (
            *lineas
                .first()
                .ok_or_else(|| error("Faltan las líneas de retención."))?,
            lineas,
        )
    };
    let factura = serie(valor(fuente, "numDocSustento"))
        .ok_or_else(|| error("La factura de sustento no tiene una numeración válida."))?;
    let fecha_factura = fecha(valor(fuente, "fechaEmisionDocSustento"))
        .ok_or_else(|| error("La factura de sustento no tiene una fecha válida."))?;
    if valor(fuente, "codDocSustento") != "01" || !(1..=100).contains(&lineas.len()) {
        return Err(error(
            "El sustento debe ser una factura y tener entre una y cien líneas.",
        ));
    }
    let mut filas = Vec::new();
    for linea in lineas {
        if version == "1.0.0"
            && (serie(valor(linea, "numDocSustento")).as_deref() != Some(&factura)
                || valor(linea, "codDocSustento") != "01"
                || fecha(valor(linea, "fechaEmisionDocSustento")).as_deref()
                    != Some(&fecha_factura))
        {
            return Err(error(
                "Todas las líneas deben corresponder a la misma factura.",
            ));
        }
        let tipo = match valor(linea, "codigo") {
            "1" => "renta",
            "2" => "iva",
            "6" => "otra",
            _ => return Err(error("Código de impuesto de retención desconocido.")),
        };
        let codigo = valor(linea, "codigoRetencion");
        let importe = |campo| {
            numero(Some(&json!(valor(linea, campo))), 2)
                .ok_or_else(|| error("Revisa los importes del XML."))
        };
        let base = importe("baseImponible")?;
        let tasa = importe("porcentajeRetener")?;
        let retenido = importe("valorRetenido")?;
        if codigo.is_empty()
            || codigo.len() > 5
            || !codigo
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
            || base == 0
            || tasa > 10_000
            || (u128::from(base) * u128::from(tasa) + 5000) / 10_000 != u128::from(retenido)
        {
            return Err(error(
                "El código, la base, el porcentaje o el valor retenido no coincide.",
            ));
        }
        filas.push(json!({"descripcion":format!("Retención {} {codigo}",tipo.to_uppercase()),"tipo_retencion":tipo,"codigo_retencion":codigo,"base_retencion":super::xml_compra::decimal(base,2),"porcentaje_retencion":super::xml_compra::decimal(tasa,2)}));
    }
    Ok(Recibida {
        emisor: ruc.to_owned(),
        retenido,
        numero: numero_ret,
        fecha: fecha_emision,
        factura,
        fecha_factura,
        clave_factura: valor(fuente, "numAutDocSustento").to_owned(),
        lineas: filas,
        fiscal: json!({"clave_acceso":clave,"ambiente":&clave[23..24],"xml_retencion":contenido,"estado_retencion":if consultada.is_some(){"Autorizada en el SRI"}else{"XML recibido"}}),
    })
}
