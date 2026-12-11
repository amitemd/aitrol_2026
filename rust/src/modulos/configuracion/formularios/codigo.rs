use std::{collections::HashSet, fmt::Write};

use serde_json::{Value, json};

use crate::vista_acceso::escapar;

use super::{super::administracion::Error, datos};

const LIMITE: usize = 12_000;

pub(super) fn validar(
    diseno: &Value,
    elementos: &[Value],
    claves: &HashSet<&str>,
) -> Result<Value, Error> {
    let codigo = &diseno["codigo"];
    let html = codigo["html"].as_str().unwrap_or("").trim();
    let css = codigo["css"].as_str().unwrap_or("").trim();
    let usar_html = habilitado(codigo);
    if html.len() > LIMITE {
        return Err(error("El HTML admite hasta 12 KB."));
    }
    if usar_html {
        let mut referencias = HashSet::new();
        for elemento in elementos {
            let referencia = elemento["referencia"]
                .as_str()
                .filter(|r| datos::clave_valida(r))
                .ok_or_else(|| {
                    error("Cada objeto principal debe tener una referencia en el HTML.")
                })?;
            if !referencias.insert(referencia) {
                return Err(error(
                    "Las referencias HTML de los objetos deben ser diferentes.",
                ));
            }
        }
        let mut usados = HashSet::new();
        plantilla(html, |referencia| {
            (referencias.contains(referencia) && usados.insert(referencia.to_owned())).then(String::new)
        }).ok_or_else(|| error("Revisa el HTML. Usa etiquetas de contenido y cada referencia de control una sola vez."))?;
        if usados.len() != referencias.len() {
            return Err(error(
                "Incluye en el HTML todos los objetos principales del formulario.",
            ));
        }
    }
    if estilos(css).is_none() {
        return Err(error(
            "Revisa el CSS. Usa selectores simples y propiedades de color, texto, bordes o espaciado sin recursos externos.",
        ));
    }
    let mut archivos = Vec::new();
    let mut nombres = HashSet::new();
    for archivo in codigo["archivos"].as_array().into_iter().flatten() {
        let nombre = archivo["nombre"]
            .as_str()
            .filter(|n| {
                n.len() <= 64
                    && n.ends_with(".js")
                    && n.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
            .ok_or_else(|| {
                error("Usa un nombre de archivo .js con letras, números, puntos o guiones.")
            })?;
        if archivos.len() >= 4 || !nombres.insert(nombre) {
            return Err(error(
                "Agrega hasta cuatro archivos JavaScript con nombres distintos.",
            ));
        }
        let texto = archivo["contenido"].as_str().unwrap_or("").trim();
        let reglas = acciones(texto, claves)
            .ok_or_else(|| error("Usa aitrol.acciones([...]); con acciones mensaje o enfocar y eventos inicio o cambio."))?;
        archivos.push(json!({"nombre":nombre, "contenido":texto, "acciones":reglas}));
    }
    Ok(json!({"html":html,"usar_html":usar_html,"css":css,"archivos":archivos}))
}

pub(super) fn habilitado(codigo: &Value) -> bool {
    codigo["html"]
        .as_str()
        .is_some_and(|html| !html.trim().is_empty())
        && codigo["usar_html"].as_bool() != Some(false)
}

fn error(mensaje: &str) -> Error {
    Error::CampoDetallado("lienzo".into(), mensaje.into())
}

fn acciones(texto: &str, claves: &HashSet<&str>) -> Option<Vec<Value>> {
    if texto.len() > LIMITE {
        return None;
    }
    let json = texto.strip_prefix("aitrol.acciones(")?.strip_suffix(");")?;
    let reglas: Vec<Value> = serde_json::from_str(json).ok()?;
    if reglas.len() > 16 {
        return None;
    }
    reglas
        .iter()
        .map(|regla| {
            let evento = regla["evento"].as_str()?;
            let campo = regla["campo"].as_str().unwrap_or("");
            if !matches!(evento, "inicio" | "cambio")
                || (evento == "cambio" && !claves.contains(campo))
            {
                return None;
            }
            let accion = regla["accion"].as_str()?;
            let valor = regla["valor"].as_str()?;
            if !matches!(accion, "mensaje" | "enfocar")
                || valor.is_empty()
                || valor.chars().count() > 240
                || (accion == "enfocar" && !claves.contains(valor))
            {
                return None;
            }
            Some(json!({"evento":evento,"campo":campo,"accion":accion,"valor":valor}))
        })
        .collect()
}

pub(super) fn plantilla(
    mut texto: &str,
    mut control: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    texto = texto.trim();
    if texto.len() > LIMITE {
        return None;
    }
    let fuente = format!(
        "<plantilla>{}</plantilla>",
        texto
            .replace("<br>", "<br/>")
            .replace("<hr>", "<hr/>")
            .replace("&nbsp;", " ")
    );
    let documento = roxmltree::Document::parse(&fuente).ok()?;
    let mut salida = String::new();
    for nodo in documento.root_element().children() {
        escribir(&mut salida, nodo, "plantilla", &mut control, 0)?;
    }
    Some(salida)
}

fn escribir(
    salida: &mut String,
    nodo: roxmltree::Node<'_, '_>,
    padre: &str,
    control: &mut impl FnMut(&str) -> Option<String>,
    nivel: u8,
) -> Option<()> {
    const ETIQUETAS: &[&str] = &[
        "section", "div", "article", "header", "footer", "p", "span", "strong", "em", "small",
        "ul", "ol", "li", "br", "hr", "h2", "h3", "h4",
    ];
    if nodo.is_text() {
        salida.push_str(&escapar(nodo.text().unwrap_or("")));
        return Some(());
    }
    if nodo.is_comment() {
        return Some(());
    }
    if nivel >= 20 || !nodo.is_element() || nodo.tag_name().namespace().is_some() {
        return None;
    }
    let tag = nodo.tag_name().name();
    if tag == "control" {
        if !matches!(
            padre,
            "plantilla" | "section" | "div" | "article" | "header" | "footer"
        ) || nodo.has_children()
            || nodo.attributes().len() != 1
        {
            return None;
        }
        salida.push_str(&control(nodo.attribute("ref")?)?);
        return Some(());
    }
    if !ETIQUETAS.contains(&tag) {
        return None;
    }
    write!(salida, "<{tag}").ok()?;
    for atributo in nodo.attributes() {
        if atributo.name() != "class"
            || atributo.namespace().is_some()
            || !atributo
                .value()
                .split_ascii_whitespace()
                .all(|clase| clase.starts_with("f-") && clase.len() > 2 && identificador_css(clase))
        {
            return None;
        }
        write!(salida, r#" class="{}""#, escapar(atributo.value())).ok()?;
    }
    salida.push('>');
    if matches!(tag, "br" | "hr") {
        return (!nodo.has_children()).then_some(());
    }
    for hijo in nodo.children() {
        escribir(salida, hijo, tag, control, nivel + 1)?;
    }
    write!(salida, "</{tag}>").ok()
}

fn identificador_css(texto: &str) -> bool {
    !texto.is_empty()
        && texto.len() <= 64
        && texto
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

pub(super) fn estilos(mut css: &str) -> Option<String> {
    const PROPIEDADES: &[&str] = &[
        "color",
        "background-color",
        "font-size",
        "font-weight",
        "line-height",
        "text-align",
        "text-decoration",
        "letter-spacing",
        "border",
        "border-color",
        "border-width",
        "border-style",
        "border-radius",
        "padding",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
        "margin",
        "margin-top",
        "margin-right",
        "margin-bottom",
        "margin-left",
        "gap",
        "display",
        "grid-template-columns",
        "align-items",
        "justify-content",
        "flex-direction",
        "flex-wrap",
        "width",
        "max-width",
    ];
    if css.len() > LIMITE {
        return None;
    }
    let mut salida = String::new();
    while !css.trim().is_empty() {
        let (selectores, resto) = css.split_once('{')?;
        let (declaraciones, siguiente) = resto.split_once('}')?;
        for (indice, selector) in selectores.split(',').enumerate() {
            let selector = selector.trim();
            if selector.is_empty()
                || !selector
                    .split_ascii_whitespace()
                    .all(|parte| identificador_css(parte.strip_prefix('.').unwrap_or(parte)))
            {
                return None;
            }
            if indice > 0 {
                salida.push(',');
            }
            write!(salida, "#fd-formulario-personalizado {selector}").ok()?;
        }
        salida.push('{');
        for declaracion in declaraciones
            .split(';')
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let (propiedad, valor) = declaracion.split_once(':')?;
            let (propiedad, valor) = (propiedad.trim(), valor.trim());
            if !PROPIEDADES.contains(&propiedad)
                || valor.is_empty()
                || valor.len() > 160
                || !valor
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b" #.,%()-".contains(&c))
                || (valor.contains('(') && !color_numerico(valor))
            {
                return None;
            }
            write!(salida, "{propiedad}:{valor};").ok()?;
        }
        salida.push('}');
        css = siguiente;
    }
    Some(salida)
}

fn color_numerico(valor: &str) -> bool {
    let Some((funcion, numeros)) = valor.split_once('(') else {
        return false;
    };
    matches!(funcion, "rgb" | "rgba" | "hsl" | "hsla")
        && numeros.strip_suffix(')').is_some_and(|numeros| {
            numeros
                .bytes()
                .all(|c| c.is_ascii_digit() || b" .,%+-".contains(&c))
        })
}
