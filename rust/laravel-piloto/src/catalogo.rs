use serde_json::Value;
use std::fmt::Write;

const LIMITE: usize = 20;
const PLANTILLAS: &str =
    include_str!("../../src/modulos/configuracion/formularios/plantillas.json");
const CLINICAS: &str =
    include_str!("../../src/modulos/configuracion/formularios/modelos-clinicos.json");

pub struct Pagina {
    pub q: String,
    pub tipo: String,
    pub estado: String,
    pub filas: String,
    pub enlaces: Vec<(&'static str, String)>,
}

fn normalizar(valor: &str) -> String {
    valor
        .to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace(['ú', 'ü'], "u")
}

fn escapar(valor: &str) -> String {
    valor
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn buscar(parametro: impl Fn(&str) -> Option<String>) -> Pagina {
    let q: String = parametro("q")
        .unwrap_or_default()
        .trim()
        .chars()
        .take(120)
        .collect();
    let tipo = parametro("tipo")
        .filter(|t| matches!(t.as_str(), "sistema" | "clinico"))
        .unwrap_or_default();
    let estado = parametro("estado")
        .filter(|t| t == "original")
        .unwrap_or_default();
    let pagina = parametro("pagina")
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(0) as usize;
    let texto = normalizar(&q);
    let mut resultados = Vec::new();
    if tipo != "clinico" {
        let plantillas: Vec<Value> =
            serde_json::from_str(PLANTILLAS).expect("Plantillas del sistema");
        for item in plantillas {
            if let Some(titulo) = item["titulo"].as_str() {
                resultados.push((titulo.to_owned(), "Plantilla del sistema"));
            }
        }
    }
    if tipo != "sistema" {
        let clinicas: std::collections::BTreeMap<String, String> =
            serde_json::from_str(CLINICAS).expect("Modelos clínicos");
        for (codigo, titulo) in clinicas {
            resultados.push((format!("{codigo} · {titulo}"), "Formulario clínico"));
        }
    }
    resultados.retain(|(titulo, _)| normalizar(titulo).contains(&texto));
    let inicio = pagina.saturating_mul(LIMITE);
    let mut filas = String::new();
    for (titulo, clase) in resultados.iter().skip(inicio).take(LIMITE) {
        write!(filas, r#"<tr><th scope="row">{}</th><td>{clase}</td><td>Original</td><td>—</td><td>Solo lectura</td></tr>"#, escapar(titulo)).unwrap();
    }
    if filas.is_empty() {
        filas.push_str(
            r#"<tr><td colspan="5">No hay plantillas que coincidan con la búsqueda.</td></tr>"#,
        );
    }
    let codificado: String = q.bytes().map(|b| format!("%{b:02X}")).collect();
    let url = |n| format!("/?q={codificado}&tipo={tipo}&estado={estado}&pagina={n}");
    let mut enlaces = vec![];
    if pagina > 0 {
        enlaces.push(("Anterior", url(pagina - 1)));
    }
    if resultados.len() > inicio.saturating_add(LIMITE) {
        enlaces.push(("Siguiente", url(pagina + 1)));
    }
    Pagina {
        q,
        tipo,
        estado,
        filas,
        enlaces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtra_tildes_y_separa_catalogos() {
        let resultado = buscar(|k| match k {
            "tipo" => Some("clinico".into()),
            "q" => Some("admision".into()),
            _ => None,
        });
        assert!(resultado.filas.contains("001 · Admisión"));
        assert!(!resultado.filas.contains("Plantilla del sistema"));
        assert_eq!(resultado.tipo, "clinico");
        assert_eq!(resultado.q, "admision");
        assert_eq!(resultado.estado, "");
    }

    #[test]
    fn pagina_sin_habilitar_escrituras() {
        let primera = buscar(|_| None);
        assert_eq!(primera.filas.matches("<tr>").count(), 20);
        assert_eq!(primera.enlaces[0].0, "Siguiente");
        assert!(!primera.filas.contains("<form"));
        let fin = buscar(|k| (k == "pagina").then(|| "999".into()));
        assert_eq!(fin.enlaces.len(), 1);
        assert_eq!(fin.enlaces[0].0, "Anterior");
    }
}
