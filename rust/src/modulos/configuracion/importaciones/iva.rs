use std::collections::BTreeMap;

use super::archivo::Fila;
use crate::modulos::comercial::venta::TARIFAS;

pub(super) fn columna(nombre: String) -> String {
    match nombre.as_str() {
        "codigo_iva" | "codigo_sri_iva" | "codigo_porcentaje_iva" => "iva_codigo".into(),
        "porcentaje_iva" | "tasa_iva" | "tarifa_iva" | "iva_porcentaje" => "iva_porcentaje".into(),
        "aplica_iva" | "grava_iva" | "con_iva" | "tiene_iva" | "lleva_iva" | "iva_si_no"
        | "iva_si_o_no" | "iva_s_n" | "iva_0_1" | "lleva_iva_si_no" | "afecto_a_iva" => {
            "tiene_iva".into()
        }
        "tratamiento_iva" | "tratamiento_de_iva" | "impuesto_iva" => "iva".into(),
        _ => nombre,
    }
}

const INVALIDO: &str = "IVA inválido o sin tarifa vigente. Indica No, Sí, un porcentaje vigente, No objeto de IVA, Exento de IVA o un código SRI en la columna IVA código.";
pub(super) const GENERAL: &str = "No se puede determinar la tarifa general vigente de IVA. Indica el porcentaje o código SRI del producto.";
pub(super) const FALTA: &str = "Completa la columna IVA para registrar este producto. Escribe Sí, No o su tratamiento específico.";

pub(super) fn generales(tarifas: &BTreeMap<u64, u64>) -> impl Iterator<Item = u64> + '_ {
    tarifas.keys().copied().filter(|codigo| crate::modulos::comercial::venta::iva_general(*codigo))
}

pub(super) fn resolver(
    fila: &Fila,
    tarifas: &BTreeMap<u64, u64>,
) -> Result<Option<u64>, &'static str> {
    let general = || {
        let mut codigos = generales(tarifas);
        let codigo = codigos.next().ok_or(GENERAL)?;
        if codigos.next().is_some() {
            return Err(GENERAL);
        }
        Ok(codigo)
    };
    let mut resultado = None;
    for campo in ["iva_codigo", "iva_porcentaje", "iva", "tiene_iva"] {
        let Some(valor) = fila
            .get(campo)
            .or_else(|| {
                fila.iter()
                    .find(|(k, _)| columna((*k).clone()) == campo)
                    .map(|(_, v)| v)
            })
            .filter(|v| !v.trim().is_empty())
        else {
            continue;
        };
        let texto = super::archivo::normalizar(valor);
        let numero = valor
            .trim()
            .trim_end_matches('%')
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok();
        let codigo = if campo == "iva_codigo" {
            numero
                .and_then(|n| {
                    TARIFAS
                        .iter()
                        .find(|(c, _)| *c as f64 == n)
                        .map(|(c, _)| *c)
                })
                .ok_or(INVALIDO)?
        } else if matches!(
            texto.as_str(),
            "no_objeto" | "no_objeto_de_iva" | "no_objeto_iva"
        ) {
            6
        } else if matches!(
            texto.as_str(),
            "exento" | "exenta" | "exento_de_iva" | "exento_iva"
        ) {
            7
        } else if matches!(texto.as_str(), "no" | "n" | "false" | "falso" | "sin_iva")
            || numero == Some(0.0)
        {
            if let Some(codigo) = resultado.filter(|_| {
                campo == "tiene_iva"
                    || matches!(texto.as_str(), "no" | "n" | "false" | "falso" | "sin_iva")
            }) {
                if tarifas.get(&codigo) == Some(&0) {
                    continue;
                }
                return Err("Las columnas de IVA contienen valores contradictorios.");
            }
            0
        } else if matches!(
            texto.as_str(),
            "si" | "s" | "true" | "verdadero" | "con_iva" | "grava_iva"
        ) || (campo != "iva_porcentaje" && numero == Some(1.0) && !valor.contains('%'))
        {
            // Una indicación afirmativa puede acompañar una tarifa explícita (p. ej. IVA 5 %).
            if let Some(codigo) = resultado {
                if tarifas.get(&codigo).is_some_and(|tasa| *tasa > 0) {
                    continue;
                }
                return Err("Las columnas de IVA contienen valores contradictorios.");
            }
            general()?
        } else if campo != "tiene_iva" {
            let tasa = numero
                .or_else(|| texto.strip_prefix("iva_").and_then(|n| n.parse().ok()))
                .ok_or(INVALIDO)?;
            // Excel guarda 15 % como 0,15 en las celdas con formato porcentual.
            let tasa = if tasa > 0.0 && tasa < 1.0 && !valor.contains('%') {
                tasa * 100.0
            } else {
                tasa
            };
            tarifas
                .iter()
                .find(|(c, t)| **c != 6 && **c != 7 && (**t as f64 - tasa).abs() < 0.000_001)
                .map(|(c, _)| *c)
                .ok_or(INVALIDO)?
        } else {
            return Err(INVALIDO);
        };
        if !tarifas.contains_key(&codigo) {
            return Err(INVALIDO);
        }
        if resultado.is_some_and(|anterior| anterior != codigo) {
            return Err("Las columnas de IVA contienen valores contradictorios.");
        }
        resultado = Some(codigo);
    }
    Ok(resultado)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn interpreta_iva_explicito_y_distingue_ausencia_de_cero() {
        let tarifas = BTreeMap::from([(0, 0), (4, 15), (5, 5), (6, 0), (7, 0)]);
        for (campo, valor, esperado) in [
            ("iva", "Sí", 4),
            ("iva", "No", 0),
            ("tiene_iva", "1", 4),
            ("iva", "15%", 4),
            ("iva_codigo", "0", 0),
            ("iva_codigo", "5", 5),
            ("iva_porcentaje", "5,00", 5),
            ("iva", "0.15", 4),
            ("iva", "Exento de IVA", 7),
            ("iva", "No objeto de IVA", 6),
        ] {
            let fila = Fila::from([(campo.into(), valor.into())]);
            assert_eq!(
                resolver(&fila, &tarifas),
                Ok(Some(esperado)),
                "{campo} {valor}"
            );
        }
        assert_eq!(resolver(&Fila::new(), &tarifas), Ok(None));
        assert!(resolver(&Fila::from([("iva".into(), "99".into())]), &tarifas).is_err());
        assert!(
            resolver(
                &Fila::from([
                    ("iva_codigo".into(), "0".into()),
                    ("tiene_iva".into(), "Sí".into())
                ]),
                &tarifas
            )
            .is_err()
        );
        assert!(
            resolver(
                &Fila::from([("iva".into(), "Sí".into())]),
                &BTreeMap::from([(2, 12), (4, 15)])
            )
            .is_err()
        );
        assert_eq!(
            resolver(
                &Fila::from([
                    ("iva_codigo".into(), "7".into()),
                    ("tiene_iva".into(), "0".into())
                ]),
                &tarifas
            ),
            Ok(Some(7))
        );
        assert_eq!(
            resolver(&Fila::from([("iva_si_no".into(), "S".into())]), &tarifas),
            Ok(Some(4))
        );
        assert!(resolver(&Fila::from([("iva".into(), "1%".into())]), &tarifas).is_err());
    }
}
