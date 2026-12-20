#[derive(Clone, Copy)]
pub enum TipoDocumento {
    Factura,
    LiquidacionCompra,
    NotaCredito,
    NotaDebito,
    Retencion,
    GuiaRemision,
}

impl TipoDocumento {
    fn codigo(self) -> &'static str {
        match self {
            Self::Factura => "01",
            Self::LiquidacionCompra => "03",
            Self::NotaCredito => "04",
            Self::NotaDebito => "05",
            Self::Retencion => "07",
            Self::GuiaRemision => "06",
        }
    }
}

pub struct DatosEmision<'a> {
    pub fecha: &'a str,
    pub tipo: TipoDocumento,
    pub ruc: &'a str,
    pub ambiente: u8,
    pub establecimiento: &'a str,
    pub punto_emision: &'a str,
    pub secuencial: u32,
    pub codigo_numerico: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct IdentidadElectronica {
    pub numero: String,
    pub clave_acceso: String,
}

pub fn identidad(datos: DatosEmision<'_>) -> Option<IdentidadElectronica> {
    let DatosEmision {
        fecha,
        tipo,
        ruc,
        ambiente,
        establecimiento,
        punto_emision,
        secuencial,
        codigo_numerico,
    } = datos;
    if !fecha_iso_valida(fecha)
        || !digitos(ruc, 13)
        || !matches!(ambiente, 1 | 2)
        || !serie_valida(establecimiento)
        || !serie_valida(punto_emision)
        || !(1..=999_999_999).contains(&secuencial)
        || codigo_numerico > 99_999_999
    {
        return None;
    }
    let fecha = format!("{}{}{}", &fecha[8..10], &fecha[5..7], &fecha[..4]);
    let codigo = tipo.codigo();
    let base = format!(
        "{fecha}{codigo}{ruc}{ambiente}{establecimiento}{punto_emision}{secuencial:09}{codigo_numerico:08}1"
    );
    Some(IdentidadElectronica {
        numero: format!("{establecimiento}-{punto_emision}-{secuencial:09}"),
        clave_acceso: format!("{base}{}", verificador(&base)?),
    })
}

pub fn verificador(base: &str) -> Option<u8> {
    if !digitos(base, 48) {
        return None;
    }
    let suma: usize = base
        .bytes()
        .rev()
        .enumerate()
        .map(|(pos, digito)| usize::from(digito - b'0') * (2 + pos % 6))
        .sum();
    Some(match 11 - suma % 11 {
        11 => 0,
        10 => 1,
        digito => digito as u8,
    })
}

pub fn clave_de_acceso(valor: &str) -> Option<&str> {
    digitos(valor, 49).then_some(valor)
}

pub fn numero_de_compra(clave: &str) -> Option<String> {
    let clave = clave_de_acceso(clave)?;
    if &clave[8..10] != "01" || !matches!(clave.as_bytes()[23], b'1' | b'2') {
        return None;
    }
    Some(format!(
        "{}-{}-{}",
        &clave[24..27],
        &clave[27..30],
        &clave[30..39]
    ))
}

pub fn serie_valida(valor: &str) -> bool {
    digitos(valor, 3) && valor != "000"
}

pub fn fecha_iso_valida(fecha: &str) -> bool {
    if fecha.len() != 10
        || fecha.as_bytes()[4] != b'-'
        || fecha.as_bytes()[7] != b'-'
        || !fecha
            .bytes()
            .enumerate()
            .all(|(pos, byte)| matches!(pos, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let (anio, mes, dia): (u16, u8, u8) = (
        fecha[..4].parse().unwrap(),
        fecha[5..7].parse().unwrap(),
        fecha[8..].parse().unwrap(),
    );
    let ultimo = match mes {
        2 => {
            28 + u8::from(
                anio.is_multiple_of(400) || (anio.is_multiple_of(4) && !anio.is_multiple_of(100)),
            )
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    anio > 0 && (1..=ultimo).contains(&dia)
}

fn digitos(valor: &str, longitud: usize) -> bool {
    valor.len() == longitud && valor.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_claves_de_factura_y_retencion_coinciden_con_laravel() {
        // Vectores de AutorizacionSri::digitoVerificador con código numérico fijo.
        for (tipo, clave) in [
            (
                TipoDocumento::Factura,
                "1501202601179001234500110010020000000050012345618",
            ),
            (
                TipoDocumento::Retencion,
                "1501202607179001234500110010020000000050012345616",
            ),
        ] {
            let documento = identidad(DatosEmision {
                fecha: "2026-01-15",
                tipo,
                ruc: "1790012345001",
                ambiente: 1,
                establecimiento: "001",
                punto_emision: "002",
                secuencial: 5,
                codigo_numerico: 123456,
            })
            .unwrap();
            assert_eq!(documento.clave_acceso, clave);
            assert_eq!(documento.numero, "001-002-000000005");
        }
        assert_eq!(
            numero_de_compra("1501202601179001234500110010020000000050012345618").as_deref(),
            Some("001-002-000000005")
        );
        assert!(numero_de_compra("1501202607179001234500110010020000000050012345616").is_none());
    }

    #[test]
    fn no_compone_una_clave_con_fecha_o_serie_invalidas() {
        assert!(!fecha_iso_valida("2026-02-29"));
        assert!(!fecha_iso_valida("2026-1-05"));
        assert!(!fecha_iso_valida("٢٠٢٦-01-05"));
        assert!(fecha_iso_valida("2028-02-29"));
        let entrada = DatosEmision {
            fecha: "2026-01-15",
            tipo: TipoDocumento::Factura,
            ruc: "1790012345001",
            ambiente: 1,
            establecimiento: "001",
            punto_emision: "000",
            secuencial: 1,
            codigo_numerico: 0,
        };
        assert!(identidad(entrada).is_none());
    }
}
