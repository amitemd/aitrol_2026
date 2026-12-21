use std::{
    ffi::OsString,
    io::{self, Read, Write},
};

use aitrol::fiscal::{DatosEmision, TipoDocumento};
use serde_json::{Value, json};

use super::{Error, TIPOS, Tipo, factura_xml, firma, sri, validar_xml, xml};

fn error(mensaje: impl Into<String>) -> io::Error {
    io::Error::other(mensaje.into())
}

fn fiscal(error_fiscal: Error) -> io::Error {
    match error_fiscal {
        Error::Campo(_, mensaje) | Error::Conflicto(mensaje) => error(mensaje),
        Error::CampoDetallado(_, mensaje) => error(mensaje),
        _ => error("El motor fiscal no pudo completar la operación de certificación."),
    }
}

fn validar_pruebas(contenido: &str) -> io::Result<(Tipo, String)> {
    let raiz = xml::leer(contenido).map_err(error)?;
    let info = raiz
        .hijo("infoTributaria")
        .ok_or_else(|| error("El XML no contiene información tributaria."))?;
    let clave = aitrol::fiscal::clave_de_acceso(info.valor("claveAcceso"))
        .ok_or_else(|| error("La clave de acceso no es válida."))?;
    if clave.as_bytes()[23] != b'1' || info.valor("ambiente") != "1" {
        return Err(error(
            "La certificación solo admite comprobantes del ambiente de pruebas (1).",
        ));
    }
    if aitrol::fiscal::verificador(&clave[..48]) != Some(clave.as_bytes()[48] - b'0') {
        return Err(error(
            "El dígito verificador de la clave fiscal es incorrecto.",
        ));
    }
    let tipo = TIPOS
        .into_iter()
        .find(|t| !t.recibido() && t.codigo == &clave[8..10])
        .ok_or_else(|| error("Tipo de comprobante no admitido."))?;
    validar_xml(tipo, clave, contenido).map_err(fiscal)?;
    Ok((tipo, clave.to_owned()))
}

fn factura_ejemplo(
    fecha: &str,
    ruc: &str,
    razon: &str,
    secuencial: u32,
    punto: &str,
    tipo_cliente: &str,
    identificacion: &str,
    nombre: &str,
) -> io::Result<String> {
    if !matches!(tipo_cliente, "06" | "07")
        || (tipo_cliente == "07" && identificacion != "9999999999999")
    {
        return Err(error(
            "Usa un comprador de prueba con pasaporte sintético o consumidor final.",
        ));
    }
    let mut aleatorio = [0u8; 4];
    getrandom::fill(&mut aleatorio).map_err(|_| error("No se pudo generar la clave fiscal."))?;
    let identidad = aitrol::fiscal::identidad(DatosEmision {
        fecha,
        tipo: TipoDocumento::Factura,
        ruc,
        ambiente: 1,
        establecimiento: "001",
        punto_emision: punto,
        secuencial,
        codigo_numerico: u32::from_le_bytes(aleatorio) % 100_000_000,
    })
    .ok_or_else(|| error("Revisa el RUC, fecha y punto de emisión de pruebas."))?;
    let datos = json!({
        "emisor":{"ruc":ruc,"razon_social":razon,"direccion":"DOMICILIO DE CERTIFICACION","direccion_sucursal":"DOMICILIO DE CERTIFICACION"},
        "cliente":{"nombre":nombre,"identificacion":identificacion,"tipo_sri":tipo_cliente},
        "forma_pago":"01","tipo_emision":"1",
        "lineas":[{"iva_codigo":4,"descuento":"0.00","codigo_producto":"CERT01"}]
    });
    factura_xml::construir(
        fecha,
        &identidad.clave_acceso,
        &datos,
        (100, 15, 0, 115),
        &[(
            "SERVICIO DE CERTIFICACION".into(),
            1000,
            10000,
            1500,
            100,
            15,
        )],
    )
    .map_err(fiscal)
}

fn identidad_derivada(
    fecha: &str,
    ruc: &str,
    tipo: TipoDocumento,
    punto: &str,
    secuencial: u32,
) -> io::Result<aitrol::fiscal::IdentidadElectronica> {
    let mut aleatorio = [0u8; 4];
    getrandom::fill(&mut aleatorio).map_err(|_| error("No se pudo generar la clave fiscal."))?;
    aitrol::fiscal::identidad(DatosEmision {
        fecha,
        tipo,
        ruc,
        ambiente: 1,
        establecimiento: "001",
        punto_emision: punto,
        secuencial,
        codigo_numerico: u32::from_le_bytes(aleatorio) % 100_000_000,
    })
    .ok_or_else(|| error("Revisa la identidad del comprobante de pruebas."))
}

fn derivado(
    codigo: &str,
    autorizado: &str,
    hoy: &str,
    secuencial: u32,
) -> io::Result<(Tipo, String)> {
    use super::super::{compra, liquidacion, nota_credito, nota_debito, retencion};
    let autorizacion = xml::leer(autorizado).map_err(error)?;
    if autorizacion.nombre() != "autorizacion" || autorizacion.valor("estado") != "AUTORIZADO" {
        return Err(error(
            "Se requiere la autorización de pruebas emitida por el SRI.",
        ));
    }
    let origen = autorizacion.valor("comprobante");
    let (tipo_origen, clave_origen) = validar_pruebas(origen)?;
    if autorizacion.valor("numeroAutorizacion") != clave_origen {
        return Err(error("La autorización no coincide con su XML."));
    }
    let comprobante = xml::leer(origen).map_err(error)?;
    let emisor = comprobante
        .hijo("infoTributaria")
        .ok_or_else(|| error("Falta la información del emisor."))?;
    let fecha = format!(
        "{}-{}-{}",
        &clave_origen[4..8],
        &clave_origen[2..4],
        &clave_origen[..2]
    );
    let numero = [
        &clave_origen[24..27],
        &clave_origen[27..30],
        &clave_origen[30..39],
    ]
    .join("-");
    let tipo_documento = match codigo {
        "03" => TipoDocumento::LiquidacionCompra,
        "04" => TipoDocumento::NotaCredito,
        "05" => TipoDocumento::NotaDebito,
        "06" => TipoDocumento::GuiaRemision,
        "07" => TipoDocumento::Retencion,
        _ => return Err(error("Selecciona 03, 04, 05, 06 o 07.")),
    };
    let identidad = identidad_derivada(
        hoy,
        emisor.valor("ruc"),
        tipo_documento,
        &clave_origen[27..30],
        secuencial,
    )?;
    let clave = &identidad.clave_acceso;
    let contenido = if codigo == "07" {
        if tipo_origen.codigo != "03" {
            return Err(error(
                "La retención de ejemplo requiere una liquidación de compra autorizada.",
            ));
        }
        let proveedor = comprobante
            .hijo("infoLiquidacionCompra")
            .ok_or_else(|| error("Falta el proveedor de la liquidación."))?;
        retencion::ejemplo_certificacion(
            emisor,
            proveedor,
            &numero,
            &fecha,
            &clave_origen,
            hoy,
            &identidad,
        )
    } else {
        if tipo_origen.codigo != "01" {
            return Err(error("Se requiere una factura de pruebas autorizada."));
        }
        let comprador = comprobante
            .hijo("infoFactura")
            .ok_or_else(|| error("Falta el comprador de la factura."))?;
        if comprador.valor("tipoIdentificacionComprador") != "06" {
            return Err(error(
                "La factura de ejemplo debe identificar a un comprador de pruebas con pasaporte sintético.",
            ));
        }
        match codigo {
            "03" => {
                let datos = json!({"emisor":{"ruc":emisor.valor("ruc"),"razon_social":emisor.valor("razonSocial"),"direccion":emisor.valor("dirMatriz")},
                    "proveedor":{"tipo_sri":"06","nombre":"PROVEEDOR PRUEBA SRI","identificacion":"AITROLPRUEBA2026","direccion":"DOMICILIO DE CERTIFICACION"},
                    "numero":identidad.numero,"clave_acceso":clave,"ambiente":"1","forma_pago":"01","lineas":[{"iva_codigo":4,"descuento_centavos":0}]});
                liquidacion::generar_xml(&datos, hoy, &[compra::linea_certificacion()])
                    .map_err(|_| error("No se pudo preparar la liquidación."))?
            }
            "04" => {
                nota_credito::ejemplo_certificacion(emisor, comprador, &numero, &fecha, clave, hoy)
            }
            "05" => nota_debito::generar(
                emisor,
                comprador,
                clave,
                hoy,
                &numero,
                &fecha,
                "PRUEBA DE CERTIFICACION",
                4,
                15,
                20,
                3,
            ),
            "06" => crate::modulos::inventarios::guia_certificacion(
                emisor,
                comprador,
                &numero,
                &clave_origen,
                &fecha,
                hoy,
                &identidad,
            )
            .map_err(fiscal)?,
            _ => unreachable!(),
        }
    };
    let (tipo, _) = validar_pruebas(&contenido)?;
    Ok((tipo, contenido))
}

fn ride_autorizado(autorizado: &str) -> io::Result<Vec<u8>> {
    let autorizacion = xml::leer(autorizado).map_err(error)?;
    let contenido = autorizacion.valor("comprobante");
    let (tipo, clave) = validar_pruebas(contenido)?;
    if autorizacion.valor("estado") != "AUTORIZADO"
        || autorizacion.valor("numeroAutorizacion") != clave
    {
        return Err(error("Se requiere el XML de autorización del SRI."));
    }
    if tipo.guia() {
        crate::modulos::inventarios::guia_pdf::generar(contenido, Some(autorizado), "AUTORIZADO")
    } else {
        super::super::ride::generar(autorizado)
    }
    .ok_or_else(|| error("No se pudo representar el comprobante autorizado."))
}

fn registrar_resultado(resultado: sri::Resultado) -> Value {
    json!({"estado":resultado.estado,"mensajes":resultado.mensajes,"xml_autorizado":resultado.xml,
        "intercambios":resultado.intercambios.iter().map(sri::Intercambio::json).collect::<Vec<_>>()})
}

/// Prueba explícita del SRI sin conexión a una base de datos.
/// La contraseña se utiliza únicamente por entrada estándar y nunca se imprime.
pub(crate) fn ejecutar(
    argumentos: impl Iterator<Item = OsString>,
    mut entrada: impl Read,
    mut salida: impl Write,
) -> io::Result<()> {
    let argumentos = argumentos.collect::<Vec<_>>();
    let uso = || {
        error(
            "Uso: homologar-sri factura <fecha ISO> <RUC> <razón social> <secuencial> <punto> <06|07> <identificación> <nombre>; derivado <03|04|05|06|07> <xml autorizado> <fecha ISO> <secuencial>; firmar <xml> <P12>; enviar <xml firmado>; consultar <xml firmado>; vigencia <xml firmado>; ride <xml autorizado> <pdf>.",
        )
    };
    let accion = argumentos
        .first()
        .and_then(|v| v.to_str())
        .ok_or_else(uso)?;
    if accion == "factura" && argumentos.len() == 9 {
        let campos = argumentos[1..]
            .iter()
            .map(|v| v.to_str().ok_or_else(uso))
            .collect::<io::Result<Vec<_>>>()?;
        let factura = factura_ejemplo(
            campos[0],
            campos[1],
            campos[2],
            campos[3].parse().map_err(|_| uso())?,
            campos[4],
            campos[5],
            campos[6],
            campos[7],
        )?;
        firma::validar_xml(&std::env::current_dir()?, "factura", &factura, false)
            .map_err(fiscal)?;
        return salida.write_all(factura.as_bytes());
    }
    if accion == "derivado" && argumentos.len() == 5 {
        let codigo = argumentos[1].to_str().ok_or_else(uso)?;
        let autorizado = std::fs::read_to_string(&argumentos[2])?;
        let fecha = argumentos[3].to_str().ok_or_else(uso)?;
        let secuencial = argumentos[4]
            .to_str()
            .ok_or_else(uso)?
            .parse()
            .map_err(|_| uso())?;
        let (tipo, contenido) = derivado(codigo, &autorizado, fecha, secuencial)?;
        firma::validar_xml(&std::env::current_dir()?, tipo.xml, &contenido, false)
            .map_err(fiscal)?;
        return salida.write_all(contenido.as_bytes());
    }
    if accion == "ride" && argumentos.len() == 3 {
        let contenido = std::fs::read_to_string(&argumentos[1])?;
        let pdf = ride_autorizado(&contenido)?;
        let mut archivo = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&argumentos[2])?;
        return archivo.write_all(&pdf);
    }
    if !matches!(accion, "firmar" | "enviar" | "consultar" | "vigencia")
        || argumentos.len() != if accion == "firmar" { 3 } else { 2 }
    {
        return Err(uso());
    }
    let contenido = std::fs::read_to_string(&argumentos[1])?;
    if contenido.len() > sri::LIMITE_XML_RECEPCION {
        return Err(error("El XML supera el límite de 320 KB del SRI."));
    }
    let (tipo, clave) = validar_pruebas(&contenido)?;
    let proyecto = std::env::current_dir()?;
    if accion == "firmar" {
        let certificado = std::fs::read(&argumentos[2])?;
        let mut password = String::new();
        entrada.by_ref().take(1024).read_to_string(&mut password)?;
        let clave_certificado = password.trim_end_matches(['\r', '\n']);
        firma::validar_xml(&proyecto, tipo.xml, &contenido, false).map_err(fiscal)?;
        let firmado = firma::firmar_certificacion(
            &proyecto,
            &certificado,
            clave_certificado,
            tipo.xml,
            &contenido,
        )
        .map_err(fiscal)?;
        validar_pruebas(&firmado)?;
        firma::validar_xml(&proyecto, tipo.xml, &firmado, true).map_err(fiscal)?;
        return salida.write_all(firmado.as_bytes());
    }
    firma::validar_xml(&proyecto, tipo.xml, &contenido, true).map_err(fiscal)?;
    let consulta = sri::consultar(
        &clave,
        tipo.xml,
        #[cfg(test)]
        None,
    );
    let mut evidencia = vec![registrar_resultado(consulta)];
    if accion == "enviar"
        && matches!(
            evidencia[0]["estado"].as_str(),
            Some("SIN_RESPUESTA" | "NO_AUTORIZADO")
        )
    {
        let recepcion = sri::transmitir(
            &clave,
            &contenido,
            #[cfg(test)]
            None,
        );
        let recibida = matches!(
            recepcion.estado,
            "RECEPCION_CONFIRMADA" | "EN_PROCESO" | "RECIBIDA"
        );
        evidencia.push(registrar_resultado(recepcion));
        if recibida {
            evidencia.push(registrar_resultado(sri::consultar(
                &clave,
                tipo.xml,
                #[cfg(test)]
                None,
            )));
        }
    }
    serde_json::to_writer_pretty(&mut salida,&json!({"ambiente":"PRUEBAS","tipo":tipo.codigo,"clave_acceso":clave,"evidencia":evidencia})).map_err(io::Error::other)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn rechaza_xml_de_produccion_antes_del_transporte() {
        let factura = factura_ejemplo(
            "2026-12-20",
            "1790012345001",
            "PRUEBA SRI",
            999,
            "001",
            "07",
            "9999999999999",
            "CONSUMIDOR FINAL",
        )
        .unwrap();
        assert!(validar_pruebas(&factura).is_ok());
        assert!(
            validar_pruebas(&factura.replace("<ambiente>1</ambiente>", "<ambiente>2</ambiente>"))
                .is_err()
        );
    }
    #[test]
    fn prepara_los_seis_tipos_en_el_motor_nativo() {
        let fecha = "2026-12-20";
        let proyecto = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let factura = factura_ejemplo(
            fecha,
            "1790012345001",
            "PRUEBA SRI",
            100,
            "001",
            "06",
            "AITROLPRUEBA2026",
            "CLIENTE PRUEBA",
        )
        .unwrap();
        let autorizar = |contenido: &str| {
            let (_, clave) = validar_pruebas(contenido).unwrap();
            format!(
                "<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>{fecha}T10:00:00</fechaAutorizacion><comprobante><![CDATA[{contenido}]]></comprobante></autorizacion>"
            )
        };
        let autorizada = autorizar(&factura);
        let mut liquidacion = String::new();
        for (i, codigo) in ["03", "04", "05", "06"].into_iter().enumerate() {
            let (tipo, contenido) = derivado(codigo, &autorizada, fecha, 101 + i as u32).unwrap();
            assert_eq!(tipo.codigo, codigo);
            firma::validar_xml(proyecto, tipo.xml, &contenido, false).unwrap();
            if codigo == "03" {
                liquidacion = contenido;
            }
        }
        let (tipo, contenido) = derivado("07", &autorizar(&liquidacion), fecha, 107).unwrap();
        assert_eq!(tipo.codigo, "07");
        firma::validar_xml(proyecto, tipo.xml, &contenido, false).unwrap();
    }
    #[test]
    #[ignore = "requiere las autorizaciones de certificación ya obtenidas y guardadas fuera de Git"]
    fn genera_rides_desde_autorizaciones_reales() {
        let base =
            std::path::PathBuf::from(std::env::var_os("AITROL_HOMOLOGACION_EVIDENCIA").unwrap())
                .canonicalize()
                .unwrap();
        let objetivo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .canonicalize()
            .unwrap();
        assert!(base.starts_with(objetivo));
        for (codigo, archivo) in [
            ("01", "01-factura-autorizada.xml"),
            ("03", "03-liquidacion-autorizado.xml"),
            ("04", "04-nota-credito-autorizado.xml"),
            ("05", "05-nota-debito-autorizado.xml"),
            ("06", "06-guia-remision-autorizado.xml"),
            ("07", "07-retencion-autorizado.xml"),
        ] {
            let autorizado = std::fs::read_to_string(base.join(archivo)).unwrap();
            let pdf = ride_autorizado(&autorizado).unwrap();
            assert!(pdf.starts_with(b"%PDF"));
            std::fs::write(base.join(format!("{codigo}-ride.pdf")), pdf).unwrap();
        }
    }
}
