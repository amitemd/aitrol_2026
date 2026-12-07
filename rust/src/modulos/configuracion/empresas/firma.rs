use serde_json::Value;

use super::Error;
use crate::modulos::clinica::cifrado::CifradoClinico;

pub(super) struct Firma {
    pub cifrada: String,
    pub vence: i64,
}

#[cfg(feature = "sri-emision")]
pub(super) fn preparar(
    nombre: &str,
    bytes: Vec<u8>,
    datos: &Value,
    cifrado: Option<&CifradoClinico>,
) -> Result<Firma, Error> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use openssl::{
        asn1::{Asn1Time, Asn1TimeRef},
        pkcs12::Pkcs12,
    };
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    if !nombre.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(extension.to_ascii_lowercase().as_str(), "p12" | "pfx")
    }) {
        return Err(Error::Campo("firma", "Selecciona un archivo P12 o PFX."));
    }
    let clave = datos["clave_firma"]
        .as_str()
        .filter(|clave| !clave.is_empty() && clave.chars().count() <= 255 && !clave.contains('\0'))
        .ok_or(Error::Campo(
            "clave_firma",
            "Ingresa la clave del certificado.",
        ))?;
    let invalida = || {
        Error::Campo(
            "firma",
            "No se pudo abrir el certificado PKCS#12 o la clave no corresponde.",
        )
    };
    let partes = Pkcs12::from_der(&bytes)
        .and_then(|p12| p12.parse2(clave))
        .map_err(|_| invalida())?;
    let certificado = partes.cert.ok_or_else(invalida)?;
    let privada = partes.pkey.ok_or_else(invalida)?;
    if !certificado
        .public_key()
        .map_err(|_| invalida())?
        .public_eq(&privada)
    {
        return Err(invalida());
    }
    let epoca = Asn1Time::from_unix(0).map_err(|_| Error::Base)?;
    let instante = |valor: &Asn1TimeRef| {
        epoca
            .diff(valor)
            .map(|dif| i64::from(dif.days) * 86400 + i64::from(dif.secs))
            .map_err(|_| invalida())
    };
    let vence = instante(certificado.not_after())?;
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Base)?
        .as_secs() as i64;
    if vence <= ahora || instante(certificado.not_before())? > ahora {
        return Err(Error::Campo(
            "firma",
            "El certificado todavía no está vigente o ya venció.",
        ));
    }
    let cifrado = cifrado.ok_or(Error::Campo(
        "firma",
        "Falta configurar la clave de cifrado de AITROL.",
    ))?;
    let plano = json!({"pkcs12": STANDARD.encode(bytes), "clave": clave});
    let cifrada = cifrado
        .cifrar(plano.to_string().into_bytes())
        .map_err(|_| Error::Base)?;
    Ok(Firma { cifrada, vence })
}

#[cfg(not(feature = "sri-emision"))]
pub(super) fn preparar(
    _: &str,
    _: Vec<u8>,
    _: &Value,
    _: Option<&CifradoClinico>,
) -> Result<Firma, Error> {
    Err(Error::Campo(
        "firma",
        "Esta instalación debe habilitar el soporte de certificados electrónicos (sri-emision).",
    ))
}
