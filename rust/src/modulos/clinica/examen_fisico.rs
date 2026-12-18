//! Catálogo compartido por la valoración de Emergencia y el literal H del 008.
use crate::{modulos::configuracion::administracion::Error, vista_acceso::escapar as e};
use serde_json::Value;
use std::fmt::Write;

type Area = (&'static str, &'static str);
const REGIONALES: &[Area] = &[
    ("1R", "Piel - faneras"),
    ("2R", "Cabeza"),
    ("3R", "Ojos"),
    ("4R", "Oídos"),
    ("5R", "Nariz"),
    ("6R", "Boca"),
    ("7R", "Orofaringe"),
    ("8R", "Cuello"),
    ("9R", "Axilas - mamas"),
    ("10R", "Tórax"),
    ("11R", "Abdomen"),
    ("12R", "Columna vertebral"),
    ("13R", "Ingle - periné"),
    ("14R", "Miembros superiores"),
    ("15R", "Miembros inferiores"),
];
const SISTEMICAS: &[Area] = &[
    ("1S", "Órganos de los sentidos"),
    ("2S", "Respiratorio"),
    ("3S", "Cardio - vascular"),
    ("4S", "Digestivo"),
    ("5S", "Genital"),
    ("6S", "Urinario"),
    ("7S", "Músculo - esquelético"),
    ("8S", "Endócrino"),
    ("9S", "Hemo - linfático"),
    ("10S", "Neurológico"),
];
pub(super) const GRUPOS: [(&str, &[Area]); 2] =
    [("Regional", REGIONALES), ("Sistémico", SISTEMICAS)];
const TOTAL: usize = REGIONALES.len() + SISTEMICAS.len();
pub(super) const LIMITE: usize = 6000;

fn areas() -> impl Iterator<Item = Area> {
    REGIONALES.iter().chain(SISTEMICAS).copied()
}

// Distinguir un cliente anterior que omite el selector de quitar la última casilla.
pub(super) fn seleccion(datos: &Value, accion: &str) -> Result<Option<Vec<&'static str>>, Error> {
    let entrada = datos.get("hosp_examen");
    if entrada.is_none() && datos.get("hosp_examen_presente").is_none() {
        return Ok(None);
    }
    let error = || Error::Campo("hosp_examen", "Revisa las áreas del examen físico.");
    if accion != "valoracion" {
        return Err(error());
    }
    let Some(entrada) = entrada else {
        return Ok(Some(Vec::new()));
    };
    let lista = entrada
        .as_array()
        .filter(|l| l.len() <= TOTAL)
        .ok_or_else(error)?;
    let seleccion: Vec<_> = areas()
        .filter_map(|(codigo, _)| {
            lista
                .iter()
                .any(|v| v.as_str() == Some(codigo))
                .then_some(codigo)
        })
        .collect();
    if seleccion.len() != lista.len() {
        return Err(error());
    }
    Ok(Some(seleccion))
}

pub(super) fn marcadas(datos: &Value) -> Vec<&'static str> {
    let Some(lista) = datos["examen_areas"].as_array() else {
        return Vec::new();
    };
    areas()
        .filter_map(|(codigo, _)| {
            lista
                .iter()
                .any(|v| v.as_str() == Some(codigo))
                .then_some(codigo)
        })
        .collect()
}

fn prefijo(nombre: &str) -> String {
    format!("ESTADO {}:", nombre.to_uppercase())
}

// Un rótulo generado y todavía vacío no constituye un hallazgo clínico.
pub(super) fn hallazgos(datos: &Value) -> String {
    let texto = datos["campos"]["examen_fisico"]
        .as_str()
        .unwrap_or_default();
    if datos.get("examen_areas").is_none() {
        return texto.to_owned();
    }
    let rotulos: Vec<_> = areas().map(|(_, nombre)| prefijo(nombre)).collect();
    texto
        .lines()
        .filter(|linea| !rotulos.iter().any(|r| linea.trim() == r))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

pub(super) fn editor(html: &mut String, datos: &Value, estado: &str) {
    let seleccion = marcadas(datos);
    write!(html, r#"<section class="hosp-examen" data-ed-examen>
        <header><h3>Examen físico</h3><small class="amb-muted" data-ed-examen-estado>{estado}</small></header>
        <label for="ed-examen-hallazgos">Marca las áreas con patología y describe los hallazgos. Cada selección se imprime con una X en el 008.</label>
        <input type="hidden" name="hosp_examen_presente" value="1">
        <details open><summary>Seleccionar áreas del examen
        <span data-ed-examen-total aria-live="polite">{} / {TOTAL}</span></summary>"#, seleccion.len()).unwrap();
    cuadricula(html, &seleccion, true);
    write!(html, r#"</details><textarea id="ed-examen-hallazgos" name="hosp_campos[examen_fisico]"
        rows="6" maxlength="{LIMITE}" data-ed-hallazgos placeholder="Describe los hallazgos de las áreas seleccionadas o escribe una observación libre.">{}</textarea>
        <small class="amb-muted" data-ed-examen-aviso role="status"></small></section>"#,
        e(datos["campos"]["examen_fisico"].as_str().unwrap_or_default())).unwrap();
}

pub(super) fn cuadricula(html: &mut String, seleccion: &[&str], editable: bool) {
    for (titulo, grupo) in GRUPOS {
        write!(
            html,
            r#"<fieldset><legend>{titulo}</legend><div class="hosp-examen-opciones">"#
        )
        .unwrap();
        for &(codigo, nombre) in grupo {
            let marca = if seleccion.contains(&codigo) {
                " checked"
            } else {
                ""
            };
            let atributos = if editable {
                format!(r#"name="hosp_examen[]" data-ed-area="{}""#, e(&prefijo(nombre)))
            } else {
                "disabled".into()
            };
            write!(html, r#"<label><input type="checkbox" {atributos} value="{codigo}"{marca}><small>{codigo}</small><span>{nombre}</span></label>"#).unwrap();
        }
        html.push_str("</div></fieldset>");
    }
}

pub(super) fn resumen(html: &mut String, datos: &Value) {
    let seleccion = marcadas(datos);
    let texto = hallazgos(datos);
    if seleccion.is_empty() && texto.is_empty() {
        return;
    }
    html.push_str(r#"<section class="hosp-examen-resumen"><strong>Examen físico</strong>"#);
    for (titulo, grupo) in GRUPOS {
        let nombres: Vec<_> = grupo
            .iter()
            .filter(|(codigo, _)| seleccion.contains(codigo))
            .map(|(codigo, nombre)| format!("{codigo} {nombre}"))
            .collect();
        if !nombres.is_empty() {
            write!(
                html,
                "<p><strong>{titulo}</strong> {}</p>",
                nombres.join(" · ")
            )
            .unwrap();
        }
    }
    if !texto.is_empty() {
        write!(html, r#"<p class="hosp-registro-nota">{}</p>"#, e(&texto)).unwrap();
    }
    html.push_str("</section>");
}
