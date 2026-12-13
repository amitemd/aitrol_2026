use std::io::Write;

use crate::modulos::comercial::xml;

use super::guias::estado_sri;

pub(super) fn generar(
    xml_generado: &str,
    xml_autorizado: Option<&str>,
    estado: &str,
) -> Option<Vec<u8>> {
    let original = xml::leer(xml_generado).ok()?;
    let clave = original.hijo("infoTributaria")?.valor("claveAcceso");
    let clave = aitrol::fiscal::clave_de_acceso(clave).filter(|valor| &valor[8..10] == "06")?;
    let autorizacion = if estado == "AUTORIZADO" {
        let autorizacion = xml::leer(xml_autorizado?).ok()?;
        if autorizacion.nombre() != "autorizacion"
            || autorizacion.valor("estado") != "AUTORIZADO"
            || autorizacion.valor("numeroAutorizacion") != clave
            || autorizacion.valor("fechaAutorizacion").is_empty()
        {
            return None;
        }
        Some(autorizacion)
    } else {
        None
    };
    let autorizada;
    let guia = if let Some(autorizacion) = &autorizacion {
        autorizada = xml::leer(autorizacion.valor("comprobante")).ok()?;
        let emisor = autorizada.hijo("infoTributaria")?;
        if emisor.valor("claveAcceso") != clave || emisor.valor("ambiente") != &clave[23..24] {
            return None;
        }
        &autorizada
    } else {
        &original
    };
    if guia.nombre() != "guiaRemision" || original.nombre() != "guiaRemision" {
        return None;
    }
    let emisor = guia.hijo("infoTributaria")?;
    let transporte = guia.hijo("infoGuiaRemision")?;
    let destinatarios = guia.hijo("destinatarios")?;
    let numero = ["estab", "ptoEmi", "secuencial"]
        .map(|campo| emisor.valor(campo))
        .join("-");
    let ambiente = if emisor.valor("ambiente") == "2" {
        "Producción"
    } else {
        "Pruebas"
    };
    let v = |campo| emisor.valor(campo);
    let t = |campo| transporte.valor(campo);
    let mut lineas = vec![
        if autorizacion.is_some() {
            "RIDE · AUTORIZADA POR EL SRI".into()
        } else {
            format!("VISTA PREVIA · {}", estado_sri(estado).to_uppercase())
        },
        format!("Ambiente: {ambiente}  |  Emisión normal"),
        format!("Emisor: {}  |  RUC: {}", v("razonSocial"), v("ruc")),
        format!("Dirección matriz: {}", v("dirMatriz")),
        format!("Establecimiento: {}", t("dirEstablecimiento")),
        format!(
            "Fecha de emisión: {}/{}/{}",
            &clave[..2],
            &clave[2..4],
            &clave[4..8]
        ),
        format!("Clave de acceso: {clave}"),
    ];
    if let Some(autorizacion) = &autorizacion {
        lineas.push(format!(
            "Autorización: {}",
            autorizacion.valor("numeroAutorizacion")
        ));
        lineas.push(format!(
            "Fecha de autorización: {}",
            autorizacion.valor("fechaAutorizacion")
        ));
    }
    lineas.extend([
        String::new(),
        "TRANSPORTE".into(),
        format!(
            "Transportista: {}  |  Identificación: {}",
            t("razonSocialTransportista"),
            t("rucTransportista")
        ),
        format!(
            "Placa: {}  |  Desde: {}  Hasta: {}",
            t("placa"),
            t("fechaIniTransporte"),
            t("fechaFinTransporte")
        ),
        format!("Partida: {}", t("dirPartida")),
    ]);
    for destino in destinatarios
        .hijos
        .iter()
        .filter(|d| d.nombre() == "destinatario")
    {
        let d = |campo| destino.valor(campo);
        lineas.extend([
            String::new(),
            "DESTINO".into(),
            format!(
                "Destinatario: {}  |  Identificación: {}",
                d("razonSocialDestinatario"),
                d("identificacionDestinatario")
            ),
            format!(
                "Dirección: {}  |  Establecimiento: {}",
                d("dirDestinatario"),
                d("codEstabDestino")
            ),
            format!("Ruta: {}", d("ruta")),
            format!("Motivo del traslado: {}", d("motivoTraslado")),
            String::new(),
            "PRODUCTOS".into(),
        ]);
        if let Some(detalles) = destino.hijo("detalles") {
            for detalle in detalles.hijos.iter().filter(|d| d.nombre() == "detalle") {
                lineas.push(format!(
                    "{}  {}  |  Cantidad: {}",
                    detalle.valor("codigoInterno"),
                    detalle.valor("descripcion"),
                    detalle.valor("cantidad")
                ));
            }
        }
    }
    Some(documento(&format!("Guía de remisión {numero}"), &lineas, None))
}

fn win_ansi(letra: char) -> u8 {
    if letra.is_ascii() || ('\u{a0}'..='\u{ff}').contains(&letra) {
        return letra as u8;
    }
    // Los huecos de Windows-1252 se representan con el carácter de sustitución.
    const EXTENDIDO: &str = "€�‚ƒ„…†‡ˆ‰Š‹Œ�Ž��‘’“”•–—˜™š›œ�žŸ";
    EXTENDIDO
        .chars()
        .position(|c| c == letra && c != '�')
        .map_or(b'?', |indice| 0x80 + indice as u8)
}

fn literal(pdf: &mut Vec<u8>, texto: &[u8]) {
    pdf.push(b'(');
    for &byte in texto {
        if matches!(byte, b'(' | b')' | b'\\') {
            pdf.push(b'\\');
        }
        pdf.push(byte);
    }
    pdf.push(b')');
}

fn renglones(lineas: &[String]) -> Vec<Vec<u8>> {
    const ANCHO: usize = 92;
    let mut salida = Vec::new();
    for linea in lineas {
        let mut actual = Vec::new();
        for palabra in linea.split_whitespace() {
            let bytes: Vec<_> = palabra.chars().map(win_ansi).collect();
            if !actual.is_empty() {
                if actual.len() + bytes.len() < ANCHO {
                    actual.push(b' ');
                } else {
                    salida.push(std::mem::take(&mut actual));
                }
            }
            for tramo in bytes.chunks(ANCHO) {
                if !actual.is_empty() && actual.len() + tramo.len() > ANCHO {
                    salida.push(std::mem::take(&mut actual));
                }
                actual.extend(tramo);
            }
        }
        salida.push(actual);
    }
    salida
}

pub(in crate::modulos) fn documento(titulo: &str, lineas: &[String], clave: Option<&str>) -> Vec<u8> {
    let renglones = renglones(lineas);
    let paginas = renglones.chunks(if clave.is_some() { 49 } else { 53 });
    let total = paginas.len();
    let titulo: Vec<_> = titulo.chars().map(win_ansi).collect();
    let hijos = (0..total)
        .map(|p| format!("{} 0 R", 5 + p * 2))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objetos = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count {total} /Kids [{hijos}] >>").into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    for (indice, pagina) in paginas.enumerate() {
        let objeto_contenido = 6 + indice * 2;
        objetos.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {objeto_contenido} 0 R >>").into_bytes());
        let mut contenido =
            b"0.10 0.24 0.40 RG 40 790 m 555 790 l S\nBT /F1 18 Tf 40 808 Td ".to_vec();
        literal(&mut contenido, &titulo);
        contenido.extend(b" Tj ET\nBT /F2 9 Tf 40 770 Td 13 TL\n");
        for linea in pagina {
            literal(&mut contenido, linea);
            contenido.extend(b" Tj T*\n");
        }
        writeln!(
            contenido,
            "ET\nBT /F1 9 Tf 40 32 Td (Aitrol - {} / {total}) Tj ET",
            indice + 1
        )
        .unwrap();
        if indice == 0 && let Some(clave) = clave.and_then(aitrol::fiscal::clave_de_acceso) {
            codigo_barras(&mut contenido, clave);
        }
        let mut objeto = format!("<< /Length {} >>\nstream\n", contenido.len()).into_bytes();
        objeto.extend(contenido);
        objeto.extend(b"endstream");
        objetos.push(objeto);
    }
    let mut pdf = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objetos.len());
    for (indice, objeto) in objetos.into_iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj", indice + 1).unwrap();
        pdf.extend(objeto);
        pdf.extend(b"\nendobj\n");
    }
    let inicio_xref = pdf.len();
    let tam = offsets.len() + 1;
    write!(pdf, "xref\n0 {tam}\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        pdf,
        "trailer\n<< /Size {tam} /Root 1 0 R >>\nstartxref\n{inicio_xref}\n%%EOF\n"
    )
    .unwrap();
    pdf
}

fn codigo_barras(pdf: &mut Vec<u8>, clave: &str) {
    const DIGITOS: [u16; 10] = [0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064];
    const INICIO_FIN: u16 = 0x094;
    let mut x = 46.0;
    for codigo in [INICIO_FIN].into_iter().chain(clave.bytes().map(|byte| DIGITOS[usize::from(byte - b'0')])).chain([INICIO_FIN]) {
        for posicion in 0..9 {
            let ancho = if codigo & (1 << (8-posicion)) != 0 { 1.45 } else { 0.58 };
            if posicion % 2 == 0 {
                writeln!(pdf, "{x:.2} 55 {ancho:.2} 24 re f").unwrap();
            }
            x += ancho;
        }
        x += 0.58;
    }
}
