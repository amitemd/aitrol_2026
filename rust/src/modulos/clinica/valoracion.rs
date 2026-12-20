use std::{collections::HashSet, fmt::Write, sync::LazyLock};

use serde_json::{Map, Value, json};

use crate::{modulos::configuracion::administracion::Error, persistencia::Conexion, vista_acceso::escapar as e};

use super::{consulta, hospital::texto_mayusculo, perfil::Perfil};

pub(super) const CATEGORIAS: &[(&str, &str)] = &[
    ("patologicos", "Patológicos"), ("familiares", "Familiares"),
    ("quirurgicos", "Quirúrgicos"), ("ginecologicos", "Ginecológicos"),
    ("pediatricos", "Pediátricos"), ("farmacologicos", "Farmacológicos"),
    ("clinicos", "Clínicos"), ("traumatologicos", "Traumatológicos"),
    ("habitos", "Hábitos"), ("otros", "Otros antecedentes"),
];
const ALERGENOS: &[&str] = &[
    "MANÍ", "CHOCOLATE", "CAMARÓN", "PESCADO", "HUEVO", "LECHE", "TRIGO",
    "PENICILINA", "LÁTEX", "POLEN", "ÁCAROS",
];
static CATALOGO: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("antecedentes_hospitalarios.json"))
        .expect("El catálogo de antecedentes contiene JSON válido")
});

pub(super) fn procedimientos_quirurgicos() -> &'static Map<String, Value> {
    CATALOGO["quirurgicos"].as_object().expect("El catálogo incluye procedimientos quirúrgicos")
}

pub(super) fn catalogo_antecedentes(categoria: &str) -> Option<&'static Map<String, Value>> {
    CATALOGO.get(categoria)?.as_object()
}

pub(super) fn dibujar(html: &mut String, datos: &Value, perfil: &Perfil) {
    let alergias = perfil.datos.get("alergias_hospitalarias").and_then(Value::as_array);
    html.push_str(r#"<fieldset class="hosp-triaje-grupo"><legend>Antecedentes y alergias</legend>
        <p class="amb-muted" data-ed-alergias-alerta aria-live="polite"></p><label>Agregar o quitar alergias
        <select multiple name="hosp_alergia" data-ed-alergias data-select2-nativo>"#);
    let actuales: Vec<_> = alergias.into_iter().flatten().filter_map(Value::as_str).collect();
    for &alergia in &actuales {
        write!(html, r#"<option selected value="{}">{}</option>"#,e(alergia),e(alergia)).unwrap();
    }
    for &alergia in ALERGENOS.iter().filter(|v| !actuales.contains(v)) {
        write!(html, r#"<option value="{}">{}</option>"#,e(alergia),e(alergia)).unwrap();
    }
    write!(html,r#"</select></label><input type="hidden" name="revision_alergias" value="{}"><div class="hosp-form-grid hosp-antecedentes-grid">"#,perfil.revision).unwrap();
    for (id,titulo) in CATEGORIAS {
        let modal = format!("ed-antecedente-{id}");
        let nombre = if matches!(*id,"otros"|"habitos") { titulo.to_string() } else { format!("Antecedentes {}", titulo.to_lowercase()) };
        let grupos = CATALOGO[id].as_object();
        write!(html,r#"<div data-ed-antecedente><div class="hosp-antecedente-titulo"><label for="{modal}-texto">{nombre}</label>"#).unwrap();
        if grupos.is_some() {
            write!(html,r#"<button type="button" data-ed-catalogo aria-haspopup="dialog" aria-controls="{modal}" aria-label="Abrir catálogo de {nombre}" title="Abrir catálogo">
                <svg width="18" height="18" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M2 5h3m2 0h11M2 10h3m2 0h11M2 15h3m2 0h11"/></svg></button>"#).unwrap();
        }
        write!(html,r#"</div><textarea id="{modal}-texto" name="hosp_antecedentes[{id}]" maxlength="2000" rows="3" data-ed-texto>{}</textarea>"#,
            e(datos["antecedentes"][id].as_str().unwrap_or_default())).unwrap();
        if let Some(grupos) = grupos {
            write!(html,r#"<dialog id="{modal}" class="hosp-antecedente-dialog" aria-label="{nombre}">
                <header class="amb-panel-head"><h3>{nombre}</h3><button type="button" aria-label="Cerrar" data-ed-cerrar>×</button></header>
                <div class="hosp-panel-contenido"><input type="search" aria-label="Buscar antecedente" placeholder="Buscar antecedente…" data-ed-filtrar>"#).unwrap();
            for (grupo, opciones) in grupos {
                write!(html,r#"<section data-ed-grupo><h4>{}</h4><div class="hosp-form-grid">"#,e(grupo)).unwrap();
                for opcion in opciones.as_array().into_iter().flatten() {
                    let Some(nombre) = opcion["nombre"].as_str() else { continue };
                    let requerido = opcion["requiere_detalle"].as_bool().unwrap_or(false);
                    let detalle = match (*id, opcion["detalle"].as_str()) {
                        ("familiares", Some(campo)) => format!("Indique el familiar. {campo}"),
                        ("familiares", None) => "Indique el familiar y, si corresponde, el detalle".into(),
                        (_, campo) => campo.unwrap_or("Detalle adicional (opcional)").to_owned(),
                    };
                    write!(html,r#"<div data-ed-opcion><label><input type="checkbox" value="{0}"> {0}</label>
                        <label data-ed-detalle hidden><input type="text" disabled maxlength="120" aria-label="{0}. {1}" placeholder="{1}"{2}></label></div>"#,
                        e(nombre),e(&detalle),if requerido {r#" data-ed-exigido aria-required="true""#} else {""}).unwrap();
                }
                html.push_str("</div></section>");
            }
            html.push_str(r#"</div><footer class="amb-panel-head"><button class="amb-btn" type="button" data-ed-limpiar>Limpiar selección</button>
                <button class="amb-btn" type="button" data-ed-cerrar>Cancelar</button>
                <button class="amb-btn" type="button" data-ed-aplicar>Aplicar y guardar</button></footer></dialog>"#);
        }
        html.push_str("</div>");
    }
    html.push_str(r#"</div></fieldset><fieldset class="hosp-triaje-grupo"><legend>Diagnósticos CIE-10</legend><div class="hosp-form-grid">"#);
    for (clasificacion,titulo) in [("presuntivo","Presuntivos"),("definitivo","Definitivos")] {
        write!(html,r#"<label>{titulo}<select name="hosp_cie_{clasificacion}" multiple data-select2-min="2"
            data-select2-url="/hospital/servicios/emergencia/catalogos/cie10"
            data-select2-placeholder="Buscar por código o descripción">"#).unwrap();
        for dx in datos["diagnosticos"].as_array().into_iter().flatten().filter(|d|d["tipo"]==clasificacion) {
            if let (Some(codigo),Some(descripcion))=(dx["codigo"].as_str(),dx["descripcion"].as_str()) {
                write!(html,r#"<option selected value="{}">{} · {}</option>"#,e(codigo),e(codigo),e(descripcion)).unwrap();
            }
        }
        html.push_str("</select></label>");
    }
    html.push_str("</div></fieldset>");
}

pub(super) fn antecedentes(datos: &Value) -> Result<Map<String, Value>, Error> {
    let mut antecedentes = Map::new();
    if datos.is_null() { return Ok(antecedentes); }
    let entrada = datos.as_object().ok_or(Error::Campo("hosp_antecedentes","Revisa los antecedentes."))?;
    if entrada.keys().any(|clave| !CATEGORIAS.iter().any(|(id,_)|*id==clave)) {
        return Err(Error::Campo("hosp_antecedentes","Selecciona una categoría válida."));
    }
    for (clave,_) in CATEGORIAS {
        if let Some(texto)=texto_mayusculo(datos,clave,2000)? {
            antecedentes.insert((*clave).into(),json!(texto));
        }
    }
    Ok(antecedentes)
}

fn lista(datos: &Value, campo: &'static str, limite: usize) -> Result<Option<Vec<String>>, Error> {
    let mut vistos = HashSet::new();
    let error = || Error::Campo(campo,"Revisa la selección y la longitud de cada elemento.");
    let elementos: Vec<String> = match &datos[campo] {
        Value::Null => return Ok(None),
        Value::String(valor) => serde_json::from_str(valor).map_err(|_|error())?,
        valor => serde_json::from_value(valor.clone()).map_err(|_|error())?,
    };
    if elementos.len()>20 { return Err(error()); }
    elementos.into_iter().map(|valor| {
        let valor=valor.trim().to_uppercase();
        if valor.is_empty() || valor.chars().count()>limite || valor.chars().any(char::is_control) || !vistos.insert(valor.clone()) {
            return Err(error());
        }
        Ok(valor)
    }).collect::<Result<Vec<_>,_>>().map(Some)
}

pub(super) fn alergias(datos: &Value) -> Result<Option<Vec<String>>, Error> {
    lista(datos,"hosp_lista_alergias",100)
}

pub(super) fn diagnosticos(db: &mut Conexion, datos: &Value) -> Result<Option<Value>, Error> {
    let presuntivos=lista(datos,"hosp_cie_presuntivo_lista",12)?;
    let definitivos=lista(datos,"hosp_cie_definitivo_lista",12)?;
    if presuntivos.is_none() && definitivos.is_none() { return Ok(None); }
    let presuntivos=presuntivos.unwrap_or_default();
    let definitivos=definitivos.unwrap_or_default();
    let codigos: Vec<_> = presuntivos.iter().chain(&definitivos).map(String::as_str).collect();
    let filas=consulta::describir(db,&codigos)?;
    if filas.len()!=codigos.len() { return Err(Error::Campo("diagnosticos","Selecciona códigos CIE-10 distintos del catálogo.")); }
    let mut registros=Vec::new();
    for (tipo,codigos) in [("presuntivo",presuntivos),("definitivo",definitivos)] {
        for codigo in codigos {
            let descripcion=filas.iter().find(|(id,_)|id==&codigo).map(|(_,texto)|texto)
                .ok_or(Error::Campo("diagnosticos","Selecciona diagnósticos del catálogo."))?;
            registros.push(json!({"tipo":tipo,"codigo":codigo,"descripcion":descripcion}));
        }
    }
    Ok(Some(json!(registros)))
}

pub(super) fn resumen(html: &mut String, datos: &Value) {
    antecedentes_visibles(html,datos);
    for (tipo,titulo) in [("presuntivo","Diagnósticos presuntivos CIE-10"),("definitivo","Diagnósticos definitivos CIE-10")] {
        diagnosticos_visibles(html,datos,tipo,titulo);
    }
}

pub(super) fn antecedentes_visibles(html: &mut String, datos: &Value) {
    alergias_visibles(html,&datos["alergias"]);
    for (id,titulo) in CATEGORIAS {
        if let Some(valor)=datos["antecedentes"][id].as_str() {
            write!(html,r#"<p class="hosp-registro-nota"><strong>{}</strong> {}</p>"#,e(titulo),e(valor)).unwrap();
        }
    }
}

pub(super) fn alergias_visibles(html: &mut String, datos: &Value) {
    if let Some(alergias)=datos.as_array().filter(|v| !v.is_empty()) {
        html.push_str(r#"<div class="amb-allergy amb-allergy-note"><strong>Alergias registradas</strong><ul>"#);
        for nombre in alergias.iter().filter_map(Value::as_str) { write!(html,"<li>{}</li>",e(nombre)).unwrap(); }
        html.push_str("</ul></div>");
    }
}

pub(super) fn diagnosticos_visibles(html:&mut String,datos:&Value,tipo:&str,titulo:&str) {
    let filas: Vec<_> = datos["diagnosticos"].as_array().into_iter().flatten()
        .filter(|dx|dx["tipo"]==tipo).filter_map(|dx|Some((dx["codigo"].as_str()?,dx["descripcion"].as_str()?))).collect();
    if filas.is_empty() { return; }
    write!(html,"<h3>{}</h3><ul>",e(titulo)).unwrap();
    for (codigo,descripcion) in filas { write!(html,"<li><strong>{}</strong> {}</li>",e(codigo),e(descripcion)).unwrap(); }
    html.push_str("</ul>");
}
