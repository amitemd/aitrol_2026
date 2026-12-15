use serde_json::{Value, json};

use super::{
    compra::{Error, PAGOS, campo, numero},
    venta::TARIFAS,
    xml::{self, Nodo},
};
use aitrol::fiscal;

pub struct Factura {
    pub numero: String,
    pub fecha: String,
    pub ruc: String,
    pub proveedor: String,
    pub direccion: Option<String>,
    pub subtotal: u64,
    pub impuesto: u64,
    pub lineas: Vec<Linea>,
    pub fiscal: Value,
}

pub struct Linea {
    pub codigo: String,
    pub descripcion: String,
    pub cantidad: u64,
    pub precio: u64,
    pub descuento: u64,
    pub tasa: u64,
    pub iva_codigo: Option<u64>,
    pub subtotal: u64,
    pub impuesto: u64,
}

const FECHA_SERIE: &str = "La fecha, numeración o clave de acceso del XML es incorrecta.";
const FACTOR_BASE: u64 = 100_000;

pub(super) enum Revision {
    Registrable(Factura),
    Consulta { motivo: String, datos: Value },
}

struct Importes {
    subtotal: u64,
    impuesto: u64,
    lineas: Vec<Linea>,
    pagos: Vec<Value>,
}

pub fn leer(contenido: &str, ruc_empresa: &str) -> Result<Factura, Error> {
    match revisar(contenido, ruc_empresa)? {
        Revision::Registrable(factura) => Ok(factura),
        Revision::Consulta { motivo, .. } => Err(error_xml(motivo)),
    }
}

pub(super) fn revisar(contenido: &str, ruc_empresa: &str) -> Result<Revision, Error> {
    let doc = xml::leer(contenido).map_err(error_xml)?;
    let interno;
    let (doc, autorizacion) = if doc.nombre() == "autorizacion" {
        validar(
            doc.valor("estado") == "AUTORIZADO",
            "El XML contiene un comprobante sin autorización.",
        )?;
        interno = xml::leer(doc.valor("comprobante")).map_err(error_xml)?;
        (&interno, Some(doc.valor("numeroAutorizacion")))
    } else {
        (&doc, None)
    };
    validar(
        doc.nombre() == "factura",
        "Carga el XML de una factura electrónica.",
    )?;
    let emisor = doc
        .hijo("infoTributaria")
        .ok_or_else(|| error_xml(FECHA_SERIE))?;
    let factura = doc
        .hijo("infoFactura")
        .ok_or_else(|| error_xml(FECHA_SERIE))?;
    let clave = emisor.valor("claveAcceso");
    let ruc = emisor.valor("ruc");
    let ambiente = emisor.valor("ambiente");
    let fecha = fecha_iso(factura.valor("fechaEmision")).ok_or_else(|| error_xml(FECHA_SERIE))?;
    let serie = ["estab", "ptoEmi", "secuencial"].map(|n| emisor.valor(n));
    validar(
        ruc.len() == 13
            && ruc.bytes().all(|b| b.is_ascii_digit())
            && matches!(ambiente, "1" | "2")
            && serie
                .iter()
                .zip([3, 3, 9])
                .all(|(s, len)| s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
            && autorizacion.is_none_or(|a| a == clave),
        FECHA_SERIE,
    )?;
    let prefijo = format!(
        "{}{}{}01{ruc}{ambiente}{}",
        &fecha[8..],
        &fecha[5..7],
        &fecha[..4],
        serie.concat()
    );
    let numero = fiscal::numero_de_compra(clave)
        .filter(|_| clave.starts_with(&prefijo))
        .ok_or_else(|| error_xml(FECHA_SERIE))?;
    let proveedor = emisor.valor("razonSocial");
    validar(
        !proveedor.is_empty() && proveedor.chars().count() <= 255,
        "El XML no contiene una razón social válida del proveedor.",
    )?;
    let direccion: String = emisor.valor("dirMatriz").chars().take(255).collect();
    let comprador = factura.valor("identificacionComprador");
    let tipo_comprador = factura.valor("tipoIdentificacionComprador");
    let coincide = comprador == ruc_empresa
        || (matches!(tipo_comprador, "05" | "")
            && comprador.len() == 10
            && comprador.bytes().all(|b| b.is_ascii_digit())
            && ruc_empresa.strip_suffix("001") == Some(comprador));
    validar(
        !ruc_empresa.is_empty() && coincide,
        "El comprador del XML no coincide con la empresa activa.",
    )?;
    // La identidad y la autorización se comprueban también para la consulta.
    // Solo el registro necesita convertir los decimales a las unidades del libro.
    let importes = match leer_importes(doc, factura) {
        Ok(importes) => importes,
        Err(Error::Campo(_, motivo)) => {
            let datos = vista_original(doc, emisor, factura, &numero, &fecha);
            return Ok(Revision::Consulta { motivo, datos });
        }
        Err(error) => return Err(error),
    };
    Ok(Revision::Registrable(Factura {
        numero,
        fecha,
        ruc: ruc.to_owned(),
        proveedor: proveedor.to_owned(),
        direccion: (!direccion.is_empty()).then_some(direccion),
        subtotal: importes.subtotal,
        impuesto: importes.impuesto,
        lineas: importes.lineas,
        fiscal: json!({"clave_acceso":clave,"ambiente":ambiente,"pagos":importes.pagos,"xml_recibido":contenido,"fuente_compra":"archivo"}),
    }))
}

fn vista_original(doc: &Nodo<'_>, emisor: &Nodo<'_>, factura: &Nodo<'_>, numero: &str, fecha: &str) -> Value {
    let impuestos = |nodo: &Nodo<'_>, grupo, nombre| {
        filas(nodo, grupo, nombre).map(|i| json!({
            "codigo": i.valor("codigo"), "tarifa": i.valor("tarifa"),
            "base": i.valor("baseImponible"), "valor": i.valor("valor")
        })).collect::<Vec<_>>()
    };
    let lineas: Vec<_> = filas(doc, "detalles", "detalle").map(|l| {
        let codigo = match l.valor("codigoPrincipal") {
            "" => l.valor("codigoAuxiliar"),
            codigo => codigo,
        };
        json!({
            "codigo":codigo, "descripcion":l.valor("descripcion"), "cantidad":l.valor("cantidad"),
            "precio":l.valor("precioUnitario"), "descuento":campo_opcional(l,"descuento"),
            "subtotal":l.valor("precioTotalSinImpuesto"), "impuestos":impuestos(l,"impuestos","impuesto")
        })
    }).collect();
    let pagos: Vec<_> = filas(factura, "pagos", "pago").map(|p| json!({
        "codigo":p.valor("formaPago"), "importe":p.valor("total"),
        "plazo":p.valor("plazo"), "unidad":p.valor("unidadTiempo")
    })).collect();
    json!({
        "numero":numero, "fecha":fecha, "ruc":emisor.valor("ruc"), "proveedor":emisor.valor("razonSocial"),
        "clave_acceso":emisor.valor("claveAcceso"), "comprador":factura.valor("razonSocialComprador"),
        "identificacion":factura.valor("identificacionComprador"), "moneda":factura.valor("moneda"),
        "subtotal":factura.valor("totalSinImpuestos"), "total":factura.valor("importeTotal"),
        "descuento":factura.valor("totalDescuento"), "propina":factura.valor("propina"),
        "impuestos":impuestos(factura,"totalConImpuestos","totalImpuesto"), "pagos":pagos, "lineas":lineas
    })
}

fn leer_importes(doc: &Nodo<'_>, factura: &Nodo<'_>) -> Result<Importes, Error> {
    validar(
        matches!(
            factura.valor("moneda").to_uppercase().as_str(),
            "DOLAR" | "DÓLAR" | "USD"
        ) && valor(campo_opcional(factura, "propina"), 2, 1_000_000)? == 0,
        "La carga de compras admite facturas en USD sin propina.",
    )?;

    let lineas = filas(doc, "detalles", "detalle")
        .take(101)
        .enumerate()
        .map(|(i, linea)| leer_linea(linea).map_err(|e| match e {
            Error::Campo(c, mensaje) => Error::Campo(c, format!("Línea {}. {mensaje}", i + 1)),
            otro => otro,
        }))
        .collect::<Result<Vec<_>, _>>()?;
    validar(
        (1..=100).contains(&lineas.len()),
        "La factura debe tener entre 1 y 100 líneas.",
    )?;
    let subtotal = lineas.iter().map(|l| l.subtotal).sum::<u64>();
    let impuesto = lineas.iter().map(|l| l.impuesto).sum::<u64>();
    let total = subtotal + impuesto;
    validar(
        subtotal == valor(factura.valor("totalSinImpuestos"), 2, 10_000_000_000_000)?
            && total == valor(factura.valor("importeTotal"), 2, 10_000_000_000_000)?,
        "Los totales de la factura no coinciden con el detalle de sus líneas.",
    )?;
    let mut pagos = Vec::new();
    let mut total_pagos = 0;
    for pago in filas(factura, "pagos", "pago") {
        let codigo = pago.valor("formaPago");
        validar(
            PAGOS.iter().any(|(c, _)| *c == codigo),
            "La factura contiene un código de pago desconocido.",
        )?;
        let importe = valor(pago.valor("total"), 2, 10_000_000_000_000)?;
        total_pagos += importe;
        pagos.push(json!({"codigo":codigo,"importe":decimal(importe,2),"plazo":pago.valor("plazo"),"unidad_tiempo":pago.valor("unidadTiempo")}));
        validar(
            pagos.len() <= 20,
            "La factura supera el número de formas de pago admitidas.",
        )?;
    }
    validar(
        pagos.is_empty() || total_pagos == total,
        "Los importes de las formas de pago no coinciden con el total de la factura.",
    )?;
    Ok(Importes { subtotal, impuesto, lineas, pagos })
}

fn leer_linea(detalle: &Nodo<'_>) -> Result<Linea, Error> {
    let descripcion = detalle.valor("descripcion");
    validar(
        !descripcion.is_empty() && descripcion.chars().count() <= 255,
        "El concepto de cada línea debe tener entre 1 y 255 caracteres.",
    )?;
    let cantidad = valor_campo(detalle.valor("cantidad"), 3, 1_000_000, "La cantidad")?;
    let precio = valor_campo(detalle.valor("precioUnitario"), 4, 100_000, "El precio unitario")?;
    let descuento = valor(campo_opcional(detalle, "descuento"), 2, 100_000_000_000)?;
    let bruto_sin_redondear = cantidad * precio;
    let bruto = (bruto_sin_redondear + FACTOR_BASE / 2) / FACTOR_BASE;
    let base = bruto
        .checked_sub(descuento)
        .ok_or_else(|| error_xml("El descuento supera el subtotal de la línea."))?;
    validar(
        cantidad > 0
            && precio > 0
            && bruto > 0
            && base == valor(detalle.valor("precioTotalSinImpuesto"), 2, 100_000_000_000)?,
        "Un subtotal de línea no coincide con su cantidad, precio y descuento.",
    )?;
    let mut impuestos = filas(detalle, "impuestos", "impuesto");
    let (tasa, impuesto, codigo_iva) = if let Some(iva) = impuestos.next() {
        validar(
            impuestos.next().is_none(),
            "La carga de compras admite una tarifa de IVA por línea.",
        )?;
        validar(
            iva.valor("codigo") == "2",
            "El XML incluye un impuesto distinto del IVA.",
        )?;
        let tasa = valor(iva.valor("tarifa"), 2, 100)?;
        let importe = valor(iva.valor("valor"), 2, 100_000_000_000)?;
        let codigo = iva
            .valor("codigoPorcentaje")
            .parse::<u64>()
            .ok()
            .filter(|codigo| {
                TARIFAS
                    .iter()
                    .any(|(id, porcentaje)| id == codigo && porcentaje * 100 == tasa)
            });
        // Algunos emisores calculan el IVA antes de expresar la base en centavos.
        let iva_base_exacta = bruto_sin_redondear.checked_sub(descuento * FACTOR_BASE).map(|base| {
            let divisor = u128::from(FACTOR_BASE) * 10_000;
            (u128::from(base) * u128::from(tasa) + divisor / 2) / divisor
        });
        validar(
            importe == (base * tasa + 5000) / 10_000 || iva_base_exacta == Some(u128::from(importe)),
            "El IVA de una línea no coincide con su base y tarifa.",
        )?;
        (tasa, importe, codigo)
    } else {
        (0, 0, Some(0))
    };
    let codigo = match detalle.valor("codigoPrincipal") {
        "" => detalle.valor("codigoAuxiliar"),
        codigo => codigo,
    };
    Ok(Linea {
        codigo: codigo.to_owned(),
        descripcion: descripcion.to_owned(),
        cantidad,
        precio,
        descuento,
        tasa,
        iva_codigo: codigo_iva,
        subtotal: base,
        impuesto,
    })
}

fn filas<'n, 'a>(
    nodo: &'n Nodo<'a>,
    grupo: &str,
    nombre: &'n str,
) -> impl Iterator<Item = &'n Nodo<'a>> {
    nodo.hijo(grupo)
        .into_iter()
        .flat_map(|grupo| &grupo.hijos)
        .filter(move |fila| fila.nombre() == nombre)
}

fn campo_opcional<'n>(nodo: &'n Nodo<'_>, nombre: &str) -> &'n str {
    nodo.hijo(nombre).map_or("0", |nodo| nodo.texto.trim())
}

fn fecha_iso(texto: &str) -> Option<String> {
    let mut partes = texto.split('/');
    let (dia, mes, anio) = (partes.next()?, partes.next()?, partes.next()?);
    if partes.next().is_some() || dia.len() != 2 || mes.len() != 2 || anio.len() != 4 {
        return None;
    }
    let fecha = format!("{anio}-{mes}-{dia}");
    fiscal::fecha_iso_valida(&fecha).then_some(fecha)
}

fn valor(texto: &str, escala: u32, maximo: u64) -> Result<u64, Error> {
    valor_campo(texto, escala, maximo, "El importe")
}

fn valor_campo(texto: &str, escala: u32, maximo: u64, campo: &str) -> Result<u64, Error> {
    let (entero, fraccion) = texto.split_once('.').unwrap_or((texto, ""));
    validar(
        !entero.is_empty()
            && entero.bytes().all(|b| b.is_ascii_digit())
            && fraccion.bytes().all(|b| b.is_ascii_digit())
            && (!texto.contains('.') || !fraccion.is_empty()),
        "El XML contiene una cantidad, precio o importe inválido.",
    )?;
    let decimales = fraccion.trim_end_matches('0');
    if decimales.len() > escala as usize || fraccion.len() > 9 {
        return Err(error_xml(format!("{campo} supera la precisión de {escala} decimales del registro de compras.")));
    }
    if entero.len() > 14 {
        return Err(error_xml(format!("{campo} supera la longitud admitida para el registro de compras.")));
    }
    let compacto = format!("{entero}.{decimales}");
    numero(Some(&json!(compacto)), escala)
        .filter(|n| *n <= maximo * 10_u64.pow(escala))
        .ok_or_else(|| error_xml(format!("{campo} supera el máximo de {maximo} admitido para registrar la compra.")))
}

pub fn decimal(n: u64, escala: u32) -> String {
    let factor = 10_u64.pow(escala);
    format!(
        "{}.{:0ancho$}",
        n / factor,
        n % factor,
        ancho = escala as usize
    )
}

fn validar(valido: bool, mensaje: &'static str) -> Result<(), Error> {
    if valido {
        Ok(())
    } else {
        Err(error_xml(mensaje))
    }
}

fn error_xml(mensaje: impl Into<String>) -> Error {
    campo("xml_compra", mensaje)
}
#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    pub(crate) fn comprobante() -> &'static str {
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <factura id="comprobante" version="1.1.0">
          <infoTributaria><ambiente>1</ambiente><razonSocial>Proveedor &amp; Asociados</razonSocial>
            <ruc>1792049504001</ruc><claveAcceso>1501202601179204950400110010020000000771234567817</claveAcceso>
            <estab>001</estab><ptoEmi>002</ptoEmi><secuencial>000000077</secuencial><dirMatriz>Quito</dirMatriz>
          </infoTributaria>
          <infoFactura><fechaEmision>15/01/2026</fechaEmision><tipoIdentificacionComprador>04</tipoIdentificacionComprador>
            <identificacionComprador>1000000000001</identificacionComprador><totalSinImpuestos>24.00</totalSinImpuestos>
            <importeTotal>26.88</importeTotal><moneda>DÓLAR</moneda>
            <pagos><pago><formaPago>20</formaPago><total>26.88</total></pago></pagos>
          </infoFactura>
          <detalles><detalle><codigoPrincipal>P</codigoPrincipal><descripcion>Material &#65; &amp; B</descripcion>
            <cantidad>2.000000</cantidad><precioUnitario>12.500000</precioUnitario><descuento>1.00</descuento>
            <precioTotalSinImpuesto>24.00</precioTotalSinImpuesto>
            <impuestos><impuesto><codigo>2</codigo><codigoPorcentaje>2</codigoPorcentaje><tarifa>12</tarifa><valor>2.88</valor></impuesto></impuestos>
          </detalle></detalles>
        </factura>"#
    }

    pub(crate) fn autorizado() -> String {
        format!(
            r#"<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>1501202601179204950400110010020000000771234567817</numeroAutorizacion>
        <comprobante><![CDATA[{}]]></comprobante></autorizacion>"#,
            comprobante()
        )
    }

    pub(crate) fn autorizado_con_iva_sobre_base_exacta() -> String {
        autorizado()
            .replace("<precioUnitario>12.500000</precioUnitario>", "<precioUnitario>0.8174</precioUnitario>")
            .replace("<descuento>1.00</descuento>", "<descuento>0.00</descuento>")
            .replace("24.00", "1.63")
            .replace("26.88", "1.88")
            .replace("<codigoPorcentaje>2</codigoPorcentaje><tarifa>12</tarifa><valor>2.88</valor>",
                "<codigoPorcentaje>4</codigoPorcentaje><tarifa>15</tarifa><baseImponible>1.63</baseImponible><valor>0.25</valor>")
    }

    #[test]
    fn admite_iva_sobre_la_base_exacta_y_rechaza_una_diferencia_que_no_es_redondeo() {
        let xml = autorizado_con_iva_sobre_base_exacta();
        let factura = leer(&xml, "1000000000001").unwrap();
        assert_eq!((factura.subtotal, factura.impuesto), (163, 25));
        let alterado = xml.replace("<valor>0.25</valor>", "<valor>0.26</valor>").replace("1.88", "1.89");
        assert!(matches!(leer(&alterado, "1000000000001"), Err(Error::Campo(_, mensaje)) if mensaje.contains("IVA de una línea")));
    }

    #[test]
    fn lee_factura_y_autorizacion_con_los_mismos_importes() {
        for xml in [comprobante().to_owned(), autorizado()] {
            let factura = leer(&xml, "1000000000001").unwrap();
            assert_eq!(
                (
                    factura.numero.as_str(),
                    factura.proveedor.as_str(),
                    factura.subtotal,
                    factura.impuesto
                ),
                ("001-002-000000077", "Proveedor & Asociados", 2400, 288)
            );
            assert_eq!(
                (
                    factura.lineas[0].descripcion.as_str(),
                    factura.lineas[0].iva_codigo
                ),
                ("Material A & B", Some(2))
            );
            assert_eq!(factura.fiscal["xml_recibido"], xml);
        }
    }

    #[test]
    fn la_consulta_conserva_los_importes_como_texto_y_exige_el_comprador_y_la_autorizacion() {
        for (antes, original, campo) in [
            ("2.000000", "2.000001", "cantidad"),
            ("12.500000", "123456789012345678901.123456", "precio"),
            ("12.500000", "100001.00", "precio"),
        ] {
            let xml = autorizado().replace(&format!(">{antes}<"), &format!(">{original}<"));
            let Revision::Consulta { datos, .. } = revisar(&xml, "1000000000001").unwrap() else {
                panic!("se permitió registrar un importe no representable");
            };
            assert_eq!(datos["lineas"][0][campo], original);
            assert_eq!(datos["proveedor"], "Proveedor & Asociados");
            assert!(leer(&xml, "1000000000001").is_err());
            assert!(revisar(&xml, "1000000000002").is_err());
            assert!(revisar(&xml.replace(">AUTORIZADO<", ">NO AUTORIZADO<"), "1000000000001").is_err());
        }
    }

    #[test]
    fn rechaza_empresa_ajena_formato_ambiguo_e_importes_inconsistentes() {
        assert!(leer(comprobante(), "1000000000002").is_err());
        for xml in [
            comprobante().replace("<valor>2.88</valor>", "<valor>2.89</valor>"),
            comprobante().replace("<total>26.88</total>", "<total>26.87</total>"),
            comprobante().replace(
                "<cantidad>2.000000</cantidad>",
                "<cantidad>2.000001</cantidad>",
            ),
            comprobante().replace("<factura ", "<!DOCTYPE factura><factura "),
            comprobante().replace("</infoFactura>", "</factura>"),
            autorizado().replace(">AUTORIZADO<", ">NO AUTORIZADO<"),
            autorizado().replace("</numeroAutorizacion>", "0</numeroAutorizacion>"),
        ] {
            assert!(leer(&xml, "1000000000001").is_err(), "{xml}");
        }
    }
}
