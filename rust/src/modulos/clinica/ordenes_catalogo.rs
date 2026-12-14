use std::{
    collections::{BTreeSet, HashMap},
    fmt::Write,
    sync::LazyLock,
};

use serde_json::{Value, json};

use crate::{modulos::configuracion::administracion::Error, vista_acceso::escapar as e};

struct Grupo {
    nombre: String,
    opciones: Vec<(String, String)>,
}

static CATALOGO: LazyLock<HashMap<String, Vec<Grupo>>> = LazyLock::new(|| {
    let catalogo: serde_json::Map<String, Value> =
        serde_json::from_str(include_str!("ordenes_catalogo.json"))
            .expect("Catálogo de órdenes hospitalarias válido");
    catalogo
        .into_iter()
        .map(|(area, grupos)| {
            let grupos = grupos
                .as_array()
                .expect("Grupos de órdenes")
                .iter()
                .map(|grupo| Grupo {
                    nombre: grupo["nombre"]
                        .as_str()
                        .expect("Nombre de grupo")
                        .to_owned(),
                    opciones: serde_json::from_value(grupo["opciones"].clone())
                        .expect("Opciones del grupo"),
                })
                .collect();
            (area, grupos)
        })
        .collect()
});

fn etiqueta(area: &str) -> &'static str {
    match area {
        "laboratorio" => "Exámenes de laboratorio",
        "imagenes" => "Estudios de imágenes",
        _ => "Procedimientos",
    }
}

pub(super) fn formulario(html: &mut String, area: &str) {
    let grupos = &CATALOGO[area];
    let buscar = match area {
        "laboratorio" => "Buscar examen",
        "imagenes" => "Buscar estudio",
        _ => "Buscar procedimiento",
    };
    write!(html, r#"<fieldset class="hosp-orden-catalogo" data-orden-catalogo>
        <legend>{}</legend>
        <div class="hosp-form-grid hosp-orden-filtros">
            <label>{buscar}<input type="search" data-orden-buscar autocomplete="off"></label>
            <label>Buscar agrupador<input type="search" data-orden-agrupador autocomplete="off"></label>"#, etiqueta(area)).unwrap();
    if area == "laboratorio" {
        html.push_str(r#"<label>Perfil del catálogo<select data-orden-perfil><option value="">Todos los perfiles</option>"#);
        for grupo in grupos
            .iter()
            .filter(|grupo| grupo.nombre.starts_with("PERFIL "))
        {
            write!(
                html,
                r#"<option value="{}">{}</option>"#,
                e(&grupo.nombre),
                e(&grupo.nombre)
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    }
    html.push_str(r#"</div><div class="hosp-orden-barra"><label><input type="checkbox" data-orden-solo> Ver seleccionados</label>
        <span data-orden-total aria-live="polite">0 seleccionados</span></div>
        <p data-orden-vacio hidden>Sin coincidencias con estos filtros.</p>"#);
    write!(html, r#"<div class="hosp-orden-lista" data-orden-tipo="{area}" role="region" aria-label="Opciones del catálogo" tabindex="0">"#).unwrap();
    for grupo in grupos {
        write!(html, r#"<section class="hosp-orden-grupo" data-orden-grupo="{}"><h3>{}</h3><div class="hosp-orden-items">"#,
            e(&grupo.nombre), e(&grupo.nombre)).unwrap();
        for (id, nombre) in &grupo.opciones {
            write!(html, r#"<label><input type="checkbox" name="hosp_items[]" value="{}"><span>{}</span></label>"#, e(id), e(nombre)).unwrap();
        }
        html.push_str("</div></section>");
    }
    html.push_str("</div></fieldset>");
}

pub(super) fn validar(area: &str, datos: &Value) -> Result<(String, Vec<Value>), Error> {
    let grupos = CATALOGO.get(area).ok_or(Error::Campo(
        "hosp_items[]",
        "Esta área no admite este catálogo.",
    ))?;
    let valores = datos["hosp_items"]
        .as_array()
        .filter(|valores| !valores.is_empty())
        .ok_or(Error::Campo(
            "hosp_items[]",
            "Selecciona al menos una opción del catálogo.",
        ))?;
    let ids = valores
        .iter()
        .map(|valor| {
            valor.as_str().ok_or(Error::Campo(
                "hosp_items[]",
                "Revisa las opciones del catálogo.",
            ))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let items: Vec<_> = grupos
        .iter()
        .flat_map(|grupo| {
            grupo.opciones.iter().filter_map(|(id, nombre)| {
                ids.contains(id.as_str())
                    .then_some((id, nombre, &grupo.nombre))
            })
        })
        .collect();
    if items.len() != ids.len() {
        return Err(Error::Campo(
            "hosp_items[]",
            "Una opción no pertenece al catálogo de esta solicitud.",
        ));
    }
    let sufijo = if items.len() > 1 {
        format!(" +{}", items.len() - 1)
    } else {
        String::new()
    };
    let titulo: String = items[0]
        .1
        .to_uppercase()
        .chars()
        .take(180 - sufijo.len())
        .collect();
    let items = items
        .into_iter()
        .map(|(id, nombre, grupo)| json!({"id":id,"nombre":nombre,"grupo":grupo}))
        .collect();
    Ok((titulo + &sufijo, items))
}

pub(in crate::modulos::clinica) fn mostrar(html: &mut String, datos: &Value, area: &str) {
    let Some(items) = datos["items"].as_array().filter(|items| !items.is_empty()) else {
        return;
    };
    write!(
        html,
        r#"<div class="hosp-orden-seleccion"><strong>{}</strong><ul>"#,
        etiqueta(area)
    )
    .unwrap();
    for item in items {
        if let (Some(nombre), Some(grupo)) = (item["nombre"].as_str(), item["grupo"].as_str()) {
            write!(html, "<li>{} <small>· {}</small></li>", e(nombre), e(grupo)).unwrap();
        }
    }
    html.push_str("</ul></div>");
}
