//! Datos opcionales del 008. Se guardan en la misma valoración cifrada.
use crate::{modulos::configuracion::administracion::Error, vista_acceso::escapar as e};
use serde_json::Value;
use std::fmt::Write;

type Campos = &'static [(&'static str, &'static str)];
pub(super) const GRUPOS: &[(&str, Campos)] = &[
    (
        "B–C. Llegada e inicio de atención",
        &[
            ("llegada", "Forma de llegada"),
            ("fuente", "Fuente de información"),
            ("entrega", "Institución o persona que entrega al paciente"),
            ("tel_entrega", "Teléfono de quien entrega"),
            ("contacto", "En caso necesario llamar a"),
            ("parentesco", "Parentesco"),
            ("direccion_contacto", "Dirección del contacto"),
            ("tel_contacto", "Teléfono del contacto"),
            ("condicion", "Condición de llegada"),
        ],
    ),
    (
        "D. Accidente, violencia o intoxicación",
        &[
            ("evento_fecha", "Fecha y hora del evento"),
            ("evento_lugar", "Lugar del evento"),
            ("evento_direccion", "Dirección del evento"),
            ("custodia", "Custodia policial"),
            ("accidente", "Accidente"),
            ("violencia", "Violencia"),
            ("notificacion", "Notificación"),
            ("intoxicacion", "Intoxicación u otro evento"),
            ("aliento", "Sugestivo de aliento alcohólico"),
            ("evento_nota", "Observaciones del evento"),
        ],
    ),
    (
        "G. Antropometría y otros controles",
        &[
            ("peso", "Peso (kg)"),
            ("talla", "Talla (m)"),
            ("perimetro", "Perímetro cefálico (cm)"),
            ("glicemia", "Glicemia capilar (mg/dl)"),
            ("pupila_der", "Reacción pupila derecha"),
            ("pupila_izq", "Reacción pupila izquierda"),
            ("capilar", "Tiempo de llenado capilar"),
        ],
    ),
    ("I. Examen físico de trauma o crítico", &[("trauma", "Hallazgos de trauma o paciente crítico")]),
    (
        "J. Embarazo y parto",
        &[
            ("gestas", "Gestas"),
            ("partos", "Partos"),
            ("abortos", "Abortos"),
            ("cesareas", "Cesáreas"),
            ("fum", "Fecha de última menstruación"),
            ("semanas", "Semanas de gestación"),
            ("movimiento_fetal", "Movimiento fetal"),
            ("fcf", "Frecuencia cardiaca fetal"),
            ("ruptura", "Ruptura de membranas"),
            ("tiempo", "Tiempo"),
            ("afu", "AFU"),
            ("presentacion", "Presentación"),
            ("dilatacion", "Dilatación"),
            ("borramiento", "Borramiento"),
            ("plano", "Plano"),
            ("pelvis", "Pelvis viable"),
            ("sangrado", "Sangrado vaginal"),
            ("contracciones", "Contracciones"),
            ("score_mama", "Score MAMÁ"),
            ("embarazo", "Observaciones de embarazo y parto"),
        ],
    ),
];

fn opciones(k: &str) -> &'static [&'static str] {
    match k {
        "llegada" => &["AMBULATORIO", "AMBULANCIA", "OTRO TRANSPORTE"],
        "condicion" => &["ESTABLE", "INESTABLE", "FALLECIDO"],
        "custodia" | "notificacion" | "aliento" | "ruptura" | "pelvis" | "sangrado" | "movimiento_fetal" => {
            &["SÍ", "NO"]
        }
        "accidente" => &[
            "ACCIDENTE DE TRÁNSITO",
            "CAÍDA",
            "QUEMADURA",
            "MORDEDURA",
            "AHOGAMIENTO",
            "CUERPO EXTRAÑO",
            "APLASTAMIENTO",
            "OTRO ACCIDENTE",
        ],
        "violencia" => &[
            "VIOLENCIA POR ARMA DE FUEGO",
            "VIOLENCIA POR ARMA C. PUNZANTE",
            "VIOLENCIA POR RIÑA",
            "VIOLENCIA FAMILIAR",
            "PRESUNTA VIOLENCIA FÍSICA",
            "PRESUNTA VIOLENCIA PSICOLÓGICA",
            "PRESUNTA VIOLENCIA SEXUAL",
        ],
        "intoxicacion" => &[
            "INTOXICACIÓN ALCOHÓLICA",
            "INTOXICACIÓN ALIMENTARIA",
            "INTOXICACIÓN POR DROGAS",
            "INHALACIÓN DE GASES",
            "OTRA INTOXICACIÓN",
            "PICADURA",
            "ENVENENAMIENTO",
            "ANAFILAXIA",
        ],
        _ => &[],
    }
}

pub(super) fn indice(datos: &Value, k: &str) -> Option<usize> {
    opciones(k).iter().position(|&v| datos[k] == v).map(|v| v + 1)
}

pub(super) fn contiene(k: &str) -> bool {
    GRUPOS.iter().any(|(_, campos)| campos.iter().any(|(id, _)| *id == k))
}

fn limite(k: &str) -> usize {
    match k {
        "trauma" | "evento_nota" | "embarazo" => 2000,
        "gestas" | "partos" | "abortos" | "cesareas" | "fcf" => 3,
        "semanas" => 8,
        "peso" | "talla" | "glicemia" | "perimetro" | "afu" => 7,
        "pupila_der" | "pupila_izq" | "capilar" | "plano" | "borramiento" | "dilatacion" | "tiempo"
        | "contracciones" => 12,
        "presentacion" | "tel_contacto" | "tel_entrega" | "parentesco" => 24,
        _ => 120,
    }
}

pub(super) fn validar(k: &str, v: &str) -> Result<(), Error> {
    let lista = opciones(k);
    let valido = match k {
        "evento_fecha" => super::servicios::fecha_hora_valida(v),
        "fum" => aitrol::fiscal::fecha_iso_valida(v),
        "gestas" | "partos" | "abortos" | "cesareas" | "fcf" => v.bytes().all(|c| c.is_ascii_digit()),
        "peso" | "talla" | "perimetro" | "glicemia" | "afu" => {
            let n = v.replace(',', ".");
            n.bytes().all(|b| b.is_ascii_digit() || b == b'.') && n.parse::<f32>().is_ok()
        }
        _ => lista.is_empty() || lista.contains(&v),
    };
    if !valido || v.chars().count() > limite(k) {
        return Err(Error::Campo("hosp_campos", "Revisa el valor y el formato de los datos del 008."));
    }
    Ok(())
}

pub(super) fn editor(html: &mut String, datos: &Value) {
    for &(titulo, campos) in GRUPOS {
        let abrir = if campos.iter().any(|(k, _)| datos[*k].is_string()) { " open" } else { "" };
        write!(html,r#"<details class="hosp-triaje-grupo"{abrir}><summary>{titulo} · 008</summary><div class="hosp-form-grid">"#).unwrap();
        for &(k, nombre) in campos {
            let valor = datos[k].as_str().unwrap_or_default();
            let lista = opciones(k);
            let max = limite(k);
            write!(html, "<label>{nombre}").unwrap();
            if !lista.is_empty() {
                write!(html, r#"<select name="hosp_campos[{k}]"><option value="">Sin registrar</option>"#)
                    .unwrap();
                for &v in lista {
                    let seleccionado = if v == valor { " selected" } else { "" };
                    write!(html, r#"<option value="{v}"{seleccionado}>{v}</option>"#).unwrap();
                }
                html.push_str("</select>");
            } else if max == 2000 {
                write!(
                    html,
                    r#"<textarea name="hosp_campos[{k}]" rows="3" maxlength="{max}">{}</textarea>"#,
                    e(valor)
                )
                .unwrap();
            } else {
                let tipo = match k {
                    "evento_fecha" => "datetime-local",
                    "fum" => "date",
                    "tel_contacto" | "tel_entrega" => "tel",
                    _ => "text",
                };
                let modo = match k {
                    "gestas" | "partos" | "abortos" | "cesareas" | "fcf" => {
                        r#" inputmode="numeric" pattern="[0-9]+""#
                    }
                    "peso" | "talla" | "perimetro" | "glicemia" | "afu" => {
                        r#" inputmode="decimal" pattern="[0-9]+([.,][0-9]+)?""#
                    }
                    _ => "",
                };
                write!(
                    html,
                    r#"<input name="hosp_campos[{k}]" type="{tipo}"{modo} maxlength="{max}" value="{}">"#,
                    e(valor)
                )
                .unwrap();
            }
            html.push_str("</label>");
        }
        html.push_str("</div></details>");
    }
}
