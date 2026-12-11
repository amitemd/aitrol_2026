use std::fmt::Write;

use serde_json::{Value, json};

use crate::vista_acceso::escapar as e;

use super::super::administracion::Error;
use super::{MAX_CAMPOS, campo_ejecucion, seleccion_modal, texto, validar_campo};

const MAX_ELEMENTOS: usize = 60;
pub(super) const PAGINAS: [(&str, &str); 6] = [
    ("dashboard", "Panel general"),
    ("clientes.index", "Clientes"),
    ("proveedores.index", "Proveedores"),
    ("inventarios.productos.index", "Productos"),
    ("contabilidad.asientos.index", "Asientos contables"),
    ("auditoria.logs.index", "Bitácora"),
];
const PALETA: [(&str, &str, &str); 17] = [
    ("texto", "Input de texto", "bi-input-cursor-text"),
    ("parrafo", "Área de texto", "bi-textarea-t"),
    ("numero", "Número", "bi-123"),
    ("fecha", "Fecha", "bi-calendar-event"),
    ("hora", "Hora", "bi-clock"),
    ("correo", "Correo", "bi-envelope"),
    ("telefono", "Teléfono", "bi-telephone"),
    ("opciones", "Selector", "bi-menu-button-wide"),
    ("radio", "Opción única", "bi-ui-radios"),
    ("check", "Casilla", "bi-check-square"),
    ("boton", "Botón", "bi-hand-index"),
    ("panel", "Panel", "bi-card-heading"),
    ("etiqueta", "Etiqueta", "bi-fonts"),
    ("titulo", "Título HTML", "bi-type-h2"),
    ("html", "Bloque HTML", "bi-code-slash"),
    ("aviso", "Aviso", "bi-info-circle"),
    ("separador", "Separador", "bi-hr"),
];

fn entero(valor: &Value, minimo: u64, maximo: u64, normal: u64) -> u64 {
    valor
        .as_u64()
        .filter(|valor| (minimo..=maximo).contains(valor))
        .unwrap_or(normal)
}

pub(super) fn estado(campos: &[Value]) -> Value {
    if let Some(guardado) = campos.first().and_then(|campo| campo.get("lienzo")) {
        return guardado.clone();
    }
    let elementos = campos.iter().map(|campo| json!({
        "tipo": campo["tipo"], "etiqueta": campo["etiqueta"], "requerido": campo["requerido"],
        "opciones": campo["opciones"], "ancho": 12,
    })).collect::<Vec<_>>();
    json!({"ancho":1080,"alto":340,"menu":false,"pagina":"","elementos":elementos})
}

pub(super) fn entrada(datos: &Value) -> Option<Value> {
    let valor = &datos["lienzo"];
    if valor.is_object() {
        return Some(valor.clone());
    }
    serde_json::from_str::<Value>(valor.as_str()?)
        .ok()
        .filter(Value::is_object)
}

fn error(mensaje: &str) -> Error {
    Error::CampoDetallado("lienzo".into(), mensaje.into())
}

pub(super) fn guardar(datos: &Value) -> Result<Value, Error> {
    let diseno = entrada(datos).ok_or_else(|| error("El diseño del formulario no es válido."))?;
    let mut campos = Vec::new();
    let mut cantidad = 0;
    let elementos = normalizar(&diseno["elementos"], true, &mut campos, &mut cantidad)?;
    if !(1..=MAX_CAMPOS).contains(&campos.len()) {
        return Err(error(
            "Incluye entre 1 y 30 campos que puedan recibir una respuesta.",
        ));
    }
    let pagina = diseno["pagina"].as_str().unwrap_or("");
    if !pagina.is_empty() && !PAGINAS.iter().any(|(clave, _)| *clave == pagina) {
        return Err(error(
            "Selecciona una página disponible para el acceso directo.",
        ));
    }
    campos[0]["lienzo"] = json!({
        "ancho": entero(&diseno["ancho"], 320, 1440, 1080),
        "alto": entero(&diseno["alto"], 240, 1400, 340),
        "menu": diseno["menu"].as_bool() == Some(true), "pagina": pagina,
        "elementos": elementos,
    });
    if seleccion_modal(datos) {
        campos[0]["presentacion"] = json!("modal");
    }
    Ok(json!(campos))
}

fn normalizar(
    nodos: &Value,
    raiz: bool,
    campos: &mut Vec<Value>,
    cantidad: &mut usize,
) -> Result<Vec<Value>, Error> {
    let nodos = nodos
        .as_array()
        .ok_or_else(|| error("Revisa los componentes del lienzo."))?;
    let mut resultado = Vec::new();
    for nodo in nodos {
        *cantidad += 1;
        if *cantidad > MAX_ELEMENTOS {
            return Err(error("El lienzo admite hasta 60 componentes."));
        }
        let tipo = nodo["tipo"]
            .as_str()
            .filter(|tipo| PALETA.iter().any(|(clave, _, _)| clave == tipo))
            .ok_or_else(|| error("El lienzo contiene un componente desconocido."))?;
        let etiqueta = texto(&nodo["etiqueta"], 120).unwrap_or("");
        if etiqueta.is_empty() && tipo != "separador" {
            return Err(error("Escribe una etiqueta para cada componente."));
        }
        let contenido = nodo["contenido"].as_str().unwrap_or("").trim();
        if contenido.chars().count() > 2000 {
            return Err(error(
                "El texto de un componente admite hasta 2000 caracteres.",
            ));
        }
        let mut objeto = json!({
            "tipo":tipo, "etiqueta":etiqueta, "contenido":contenido,
            "ancho":entero(&nodo["ancho"], 1, 12, 12),
            "alto":entero(&nodo["alto"], 0, 320, 0),
        });
        match tipo {
            "panel" if raiz => {
                objeto["hijos"] = json!(normalizar(&nodo["hijos"], false, campos, cantidad)?)
            }
            "panel" => return Err(error("Coloca los paneles directamente en el lienzo.")),
            "boton" => {
                let accion = nodo["accion"].as_str().unwrap_or("enviar");
                if !matches!(accion, "enviar" | "reiniciar" | "volver") {
                    return Err(error("Selecciona una acción válida para el botón."));
                }
                objeto["accion"] = json!(accion);
            }
            "etiqueta" | "titulo" | "html" | "aviso" | "separador" => {}
            control => {
                let tipo_base = match control {
                    "correo" | "telefono" | "hora" | "check" => "texto",
                    "radio" => "opciones",
                    base => base,
                };
                let requerido = nodo["requerido"].as_bool() == Some(true);
                let opciones = nodo["opciones"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        nodo["opciones"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                let mut campo = validar_campo(etiqueta, tipo_base, requerido, &json!(opciones))?;
                if control != tipo_base {
                    campo["control"] = json!(control);
                }
                objeto["campo"] = json!(campos.len());
                campo["ayuda"] = json!(contenido);
                objeto["requerido"] = json!(requerido);
                objeto["opciones"] = campo["opciones"].clone();
                campos.push(campo);
            }
        }
        resultado.push(objeto);
    }
    Ok(resultado)
}

pub(super) fn herramientas(html: &mut String, estado: &Value) {
    write!(html, r#"<input type="hidden" name="lienzo" data-lienzo-estado value="{}"><noscript><p class="alert alert-warning">Activa JavaScript para usar el diseñador visual.</p></noscript>
        <template data-lienzo-paginas><option value="">Sin acceso adicional en una página</option>"#, e(&estado.to_string())).unwrap();
    for (clave, etiqueta) in PAGINAS {
        write!(html, r#"<option value="{clave}">{etiqueta}</option>"#).unwrap();
    }
    html.push_str(r#"</template>
        <div class="fd-editor" data-lienzo-editor hidden>
        <aside class="fd-herramientas" aria-labelledby="fd-caja-titulo">
        <h2 class="fd-cabecera" id="fd-caja-titulo"><i class="bi bi-tools" aria-hidden="true"></i>Caja de herramientas</h2>
        <div class="fd-paleta"><label class="visually-hidden" for="fd-buscar">Buscar controles</label>
        <input class="form-control form-control-sm" type="search" id="fd-buscar" placeholder="Buscar controles" data-lienzo-buscar>"#);
    for (grupo, controles) in [
        ("Entrada de datos", &PALETA[..7]),
        ("Selección", &PALETA[7..10]),
        ("Acciones y contenido", &PALETA[10..]),
    ] {
        write!(html, r#"<details class="fd-grupo" open><summary>{grupo}</summary>"#).unwrap();
        for (tipo, nombre, icono) in controles {
            write!(html, r#"<button class="fd-herramienta" type="button" draggable="true" data-lienzo-agregar="{tipo}"><i class="bi {icono}" aria-hidden="true"></i>{nombre}</button>"#).unwrap();
        }
        html.push_str("</details>");
    }
    html.push_str(r#"<p class="fd-sin-resultados" data-lienzo-sin-resultados hidden>Sin controles para esta búsqueda.</p></div></aside>
        <section class="fd-escenario" aria-label="Lienzo de diseño">
            <h2 class="fd-cabecera"><i class="bi bi-grid-1x2" aria-hidden="true"></i>Diseño del formulario</h2>
            <div class="fd-barra" role="group" aria-label="Tamaño de la vista">
            <button class="btn btn-sm btn-outline-secondary" type="button" data-lienzo-vista="0" aria-pressed="true">Lienzo</button>
            <button class="btn btn-sm btn-outline-secondary" type="button" data-lienzo-vista="390" aria-pressed="false">Móvil</button>
            <button class="btn btn-sm btn-outline-secondary" type="button" data-lienzo-vista="1080" aria-pressed="false">Escritorio</button>
            <output class="small ms-auto text-body-secondary" data-lienzo-medidas></output></div>
            <div class="fd-mesa"><div class="fd-visor" data-lienzo-visor><div class="fd-lienzo" data-lienzo-superficie>
                <div class="fd-cuadricula" data-lienzo-nodos></div>
                <span class="fd-ajuste fd-ajuste-lienzo" data-lienzo-ajuste aria-hidden="true"></span>
            </div></div></div>
        </section>
        <div class="fd-lateral">
            <section class="fd-estructura" aria-labelledby="fd-estructura-titulo">
                <h2 class="fd-cabecera" id="fd-estructura-titulo"><i class="bi bi-diagram-3" aria-hidden="true"></i>Estructura</h2>
                <div data-lienzo-estructura></div>
            </section>
            <aside class="fd-inspector" aria-labelledby="fd-propiedades-titulo">
                <h2 class="fd-cabecera" id="fd-propiedades-titulo"><i class="bi bi-sliders" aria-hidden="true"></i>Propiedades</h2>
                <div data-lienzo-propiedades></div>
            </aside>
        </div>
        </div>"#);
}

pub(super) fn renderizar(html: &mut String, campos: &[Value], volver: &str) -> bool {
    let Some(diseno) = campos.first().and_then(|campo| campo.get("lienzo")) else {
        html.push_str(r#"<div class="row g-3">"#);
        for (indice, campo) in campos.iter().enumerate() {
            html.push_str(r#"<div class="col-12">"#);
            campo_ejecucion(html, indice, campo);
            html.push_str("</div>");
        }
        html.push_str("</div>");
        return false;
    };
    let ancho = entero(&diseno["ancho"], 320, 1440, 1080);
    let alto = entero(&diseno["alto"], 240, 1400, 340);
    write!(html, r#"<div class="fd-publicado" style="--fd-ancho:{ancho}px;--fd-alto:{alto}px"><div class="fd-cuadricula">"#).unwrap();
    let boton = renderizar_nodos(html, &diseno["elementos"], campos, volver);
    html.push_str("</div></div>");
    boton
}

fn renderizar_nodos(html: &mut String, nodos: &Value, campos: &[Value], volver: &str) -> bool {
    let mut enviar = false;
    for nodo in nodos.as_array().into_iter().flatten() {
        let ancho = entero(&nodo["ancho"], 1, 12, 12);
        let alto = entero(&nodo["alto"], 0, 320, 0);
        let etiqueta = e(nodo["etiqueta"].as_str().unwrap_or(""));
        let contenido = e(nodo["contenido"].as_str().unwrap_or(""));
        write!(
            html,
            r#"<div class="fd-componente" style="--fd-columnas:{ancho};min-height:{alto}px">"#
        )
        .unwrap();
        match nodo["tipo"].as_str().unwrap_or_default() {
            "panel" => {
                write!(html, r#"<fieldset class="fd-panel"><legend>{etiqueta}</legend><div class="fd-cuadricula">"#).unwrap();
                enviar |= renderizar_nodos(html, &nodo["hijos"], campos, volver);
                html.push_str("</div></fieldset>");
            }
            "boton" => match nodo["accion"].as_str() {
                Some("reiniciar") => write!(html, r#"<button type="reset" class="btn btn-outline-secondary">{etiqueta}</button>"#).unwrap(),
                Some("volver") => write!(html, r#"<a href="{volver}" class="btn btn-outline-secondary">{etiqueta}</a>"#).unwrap(),
                _ => {
                    write!(html, r#"<button type="submit" class="btn btn-primary">{etiqueta}</button>"#).unwrap();
                    enviar = true;
                }
            },
            "titulo" => write!(html, r#"<h2 class="h5 mb-0">{etiqueta}</h2>"#).unwrap(),
            "etiqueta" => write!(html, r#"<p class="fw-semibold mb-0">{etiqueta}</p>"#).unwrap(),
            "html" => write!(html, r#"<article class="fd-texto"><h2 class="h6">{etiqueta}</h2><p class="mb-0">{contenido}</p></article>"#).unwrap(),
            "aviso" => write!(html, r#"<aside class="alert alert-info fd-texto mb-0"><strong>{etiqueta}</strong><div>{contenido}</div></aside>"#).unwrap(),
            "separador" => html.push_str("<hr>"),
            _ => {
                if let Some(indice) = nodo["campo"].as_u64().map(|campo| campo as usize) {
                    if let Some(campo) = campos.get(indice) {
                        campo_ejecucion(html, indice, campo);
                    }
                }
            }
        }
        html.push_str("</div>");
    }
    enviar
}
