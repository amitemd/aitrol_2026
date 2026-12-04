use std::{
    io::{self, Read},
    process::ExitCode,
};

use serde_json::Value;

pub fn validar_entrada(mut entrada: impl Read) -> io::Result<ExitCode> {
    let mut datos = Vec::new();
    entrada.by_ref().take(1025).read_to_end(&mut datos)?;
    if datos.len() > 1024 {
        return Err(entrada_invalida());
    }
    let documento: Value = serde_json::from_slice(&datos).map_err(|_| entrada_invalida())?;
    let tipo = documento["tipo"].as_str().ok_or_else(entrada_invalida)?;
    let numero = documento["numero"].as_str().ok_or_else(entrada_invalida)?;

    Ok(if formato_valido(tipo, numero)? {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

pub(crate) fn formato_valido(tipo: &str, numero: &str) -> io::Result<bool> {
    let numero = numero.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b']);
    match tipo {
        "cedula" | "ruc" => {
            let longitud = if tipo == "cedula" { 10 } else { 13 };
            Ok(numero.len() == longitud && numero.bytes().all(|byte| byte.is_ascii_digit()))
        }
        "pasaporte" => Ok(numero.len() <= 30
            && numero.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && numero.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')),
        _ => Err(entrada_invalida()),
    }
}

fn entrada_invalida() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Entrada de identificación inválida")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn conserva_formatos_y_normalizacion_del_dominio() {
        for (tipo, numero) in [
            ("cedula", "\t0123456789\0"),
            ("ruc", " 0123456789001 "),
            ("pasaporte", "a0-z"),
            ("pasaporte", "Z"),
        ] {
            assert!(formato_valido(tipo, numero).unwrap());
        }
        for (tipo, numero) in [
            ("cedula", "012345678"),
            ("ruc", "0123456789001\u{a0}"),
            ("pasaporte", "-AB"),
            ("pasaporte", "AB 9"),
            ("pasaporte", "ÉC"),
            ("pasaporte", "1234567890123456789012345678901"),
        ] {
            assert!(!formato_valido(tipo, numero).unwrap());
        }
    }

    #[test]
    fn distingue_rechazo_de_formato_de_un_fallo_en_el_protocolo() {
        assert_eq!(validar_entrada(&br#"{"tipo":"ruc","numero":"ABC"}"#[..]).unwrap(), ExitCode::from(2));
        assert!(validar_entrada(&br#"{"tipo":"otro","numero":"ABC"}"#[..]).is_err());
        assert!(validar_entrada(&br#"{"tipo":"ruc","numero":12}"#[..]).is_err());
        assert!(validar_entrada(&[b' '; 1025][..]).is_err());
    }
}
