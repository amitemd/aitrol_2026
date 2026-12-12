use std::{collections::HashSet, fmt::Write};

use serde_json::{Value, json};

use crate::vista_acceso::escapar as e;

use super::super::administracion::Error;
use super::{MAX_CAMPOS, campo_ejecucion, codigo, datos, seleccion_modal, texto, validar_campo};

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
    let operacion = diseno["operacion"].as_str().unwrap_or("");
    let base = diseno["base"].as_str().filter(|s| !s.is_empty())
        .map(|s| super::predeterminados::Base::desde(s).ok_or_else(|| error("Selecciona un formulario predeterminado disponible."))).transpose()?;
    let mut elementos = normalizar(&diseno["elementos"], true, operacion, &mut campos, &mut cantidad)?;
    if let Some(base) = base {
        let origen = diseno["elementos"].as_array().ok_or_else(|| error("Revisa las zonas del formulario."))?;
        for (nodo, entrada) in elementos.iter_mut().zip(origen) {
            if let Some(zona) = entrada["zona"].as_str() {
                if !base.zonas().iter().any(|(clave, _)| *clave == zona) {
                    return Err(error("Selecciona una zona disponible en el formulario original."));
                }
                nodo["zona"] = json!(zona);
            }
        }
    }
    if campos.len() > MAX_CAMPOS || (campos.is_empty() && base.is_none()) {
        return Err(error(
            "Incluye entre 1 y 30 campos que puedan recibir una respuesta.",
        ));
    }
    let mut claves = HashSet::new();
    for clave in campos.iter().filter_map(|campo| campo["clave_dato"].as_str()) {
        if !claves.insert(clave) {
            return Err(error("Usa una clave de dato distinta para cada campo."));
        }
    }
    let nodos = elementos.iter().chain(elementos.iter().flat_map(|nodo| nodo["hijos"].as_array().into_iter().flatten()));
    for nodo in nodos.filter(|nodo| nodo["accion"] == "enfocar") {
        if !nodo["destino"].as_str().is_some_and(|clave| claves.contains(clave)) {
            return Err(error("Selecciona un campo con una clave de dato para la acción de enfocar."));
        }
    }
    let pagina = diseno["pagina"].as_str().unwrap_or("");
    if !pagina.is_empty() && !PAGINAS.iter().any(|(clave, _)| *clave == pagina) {
        return Err(error(
            "Selecciona una página disponible para el acceso directo.",
        ));
    }
    datos::validar_operacion(operacion, &campos)?;
    if let Some(base) = base { super::predeterminados::validar(base, &campos, &elementos, &diseno)?; }
    let codigo = codigo::validar(&diseno, &elementos, &claves)?;
    super::consultas::validar_campos(&mut campos)?;
    if campos.is_empty() {
        campos.push(json!({}));
    }
    campos[0]["lienzo"] = json!({
        "ancho": entero(&diseno["ancho"], 320, 1440, 1080),
        "alto": entero(&diseno["alto"], 240, 1400, 340),
        "menu": diseno["menu"].as_bool() == Some(true), "pagina": pagina,
        "elementos": elementos, "nativo": true, "codigo": codigo, "operacion": operacion,
    });
    if let Some(base) = base { campos[0]["lienzo"]["base"] = json!(base.clave()); }
    if seleccion_modal(datos) {
        campos[0]["presentacion"] = json!("modal");
    }
    Ok(json!(campos))
}

fn normalizar(
    nodos: &Value,
    raiz: bool,
    operacion: &str,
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
        if let Some(referencia) = nodo["referencia"].as_str().filter(|referencia| datos::clave_valida(referencia)) {
            objeto["referencia"] = json!(referencia);
        }
        if let Some(posicion) = nodo.get("posicion") {
            let (x, y) = posicion_valida(posicion)
                .ok_or_else(|| error("Usa coordenadas válidas para colocar el objeto en el lienzo."))?;
            objeto["posicion"] = json!({"x": x, "y": y});
        }
        match tipo {
            "panel" if raiz => {
                objeto["hijos"] = json!(normalizar(&nodo["hijos"], false, operacion, campos, cantidad)?)
            }
            "panel" => return Err(error("Coloca los paneles directamente en el lienzo.")),
            "boton" => {
                let accion = nodo["accion"].as_str().unwrap_or("enviar");
                if !matches!(accion, "enviar" | "reiniciar" | "volver" | "enfocar" | "mensaje") {
                    return Err(error("Selecciona una acción válida para el botón."));
                }
                objeto["accion"] = json!(accion);
                if let Some(color) = nodo["color"].as_str().filter(|color| !color.is_empty()) {
                    if !color_boton_valido(color) {
                        return Err(error("Selecciona un color disponible para el botón."));
                    }
                    objeto["color"] = json!(color);
                }
                if let Some(estilo) = nodo["estilo_boton"].as_str().filter(|estilo| !estilo.is_empty()) {
                    if !matches!(estilo, "solido" | "contorno") {
                        return Err(error("Selecciona un estilo disponible para el botón."));
                    }
                    objeto["estilo_boton"] = json!(estilo);
                }
                if accion == "enfocar" {
                    objeto["destino"] = json!(texto(&nodo["destino"], 48).unwrap_or(""));
                } else if accion == "mensaje" {
                    let mensaje = texto(&nodo["mensaje"], 240).ok_or_else(|| error("Escribe un mensaje de hasta 240 caracteres para el botón."))?;
                    objeto["mensaje"] = json!(mensaje);
                }
            }
            "html" => {
                let codigo = nodo["codigo_html"].as_str().unwrap_or("").trim();
                if !codigo.is_empty() {
                    if html_permitido(codigo).is_none() {
                        return Err(error("Revisa el HTML. Usa etiquetas de texto y listas, con clases de estilo disponibles y etiquetas cerradas."));
                    }
                    objeto["codigo_html"] = json!(codigo);
                }
            }
            "etiqueta" | "titulo" | "aviso" | "separador" => {}
            control => {
                let tipo_base = match control {
                    "correo" | "telefono" | "hora" | "check" => "texto",
                    "radio" => "opciones",
                    base => base,
                };
                let vinculo = nodo["vinculo"].as_str().unwrap_or("");
                if !vinculo.is_empty() && !datos::VINCULOS.iter().any(|campo| campo.alias == vinculo && campo.control == control) {
                    return Err(error("El tipo de control debe coincidir con la columna vinculada."));
                }
                let requerido = if vinculo.is_empty() { nodo["requerido"].as_bool() == Some(true) }
                    else { datos::destino(operacion).is_some_and(|destino| destino.requeridos.contains(&vinculo)) };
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
                let vinculado = datos::origen(operacion, vinculo);
                let origen = vinculado.unwrap_or_else(|| nodo["origen"].as_str().unwrap_or(""));
                let consulta = nodo.get("consulta_sql").filter(|c| !c.is_null());
                let mut campo = if let Some(consulta) = consulta {
                    if control != "opciones" || !vinculo.is_empty() || !origen.is_empty() {
                        return Err(error("Usa la consulta SQL como origen de un selector sin otro vínculo de datos."));
                    }
                    json!({"etiqueta": etiqueta, "tipo": tipo_base, "requerido": requerido,
                        "opciones": [], "consulta_sql": super::consultas::esquema(consulta)?})
                } else if origen.is_empty() {
                    validar_campo(etiqueta, tipo_base, requerido, &json!(opciones))?
                } else {
                    if control != "opciones" || (vinculado.is_none() && !datos::CATALOGOS.iter().any(|(clave, _)| *clave == origen)) {
                        return Err(error("Elige un catálogo disponible para el selector."));
                    }
                    json!({"etiqueta": etiqueta, "tipo": tipo_base, "requerido": requerido,
                        "opciones": [], "origen": origen})
                };
                let clave = nodo["clave_dato"].as_str().unwrap_or("").trim();
                if !clave.is_empty() {
                    if !datos::clave_valida(clave) {
                        return Err(error("La clave de dato empieza con una letra minúscula y admite hasta 48 letras minúsculas, números o guiones bajos."));
                    }
                    campo["clave_dato"] = json!(clave);
                }
                if !vinculo.is_empty() {
                    campo["vinculo"] = json!(vinculo);
                    if let Some(anterior) = nodo["vinculo_previo"].as_object() {
                        let origen_anterior = anterior.get("origen").and_then(Value::as_str)
                            .filter(|origen| control == "opciones" && datos::CATALOGOS.iter().any(|(clave, _)| clave == origen))
                            .unwrap_or("");
                        objeto["vinculo_previo"] = json!({
                            "origen": origen_anterior,
                            "requerido": anterior.get("requerido").and_then(Value::as_bool).unwrap_or(false),
                        });
                    }
                }
                let mascara_captura = nodo["mascara_captura"].as_str().unwrap_or("");
                if !mascara_captura.is_empty() {
                    if control != "texto" || !matches!(mascara_captura, "identificacion" | "ruc") {
                        return Err(error("Selecciona una máscara de identificación para un campo de texto."));
                    }
                    campo["mascara_captura"] = json!(mascara_captura);
                }
                let mascara_historial = nodo["mascara_historial"].as_str().unwrap_or("");
                if !mascara_historial.is_empty() {
                    if !matches!(mascara_historial, "oculto" | "ultimos4") {
                        return Err(error("Selecciona una máscara de historial válida."));
                    }
                    campo["mascara_historial"] = json!(mascara_historial);
                }
                if control != tipo_base {
                    campo["control"] = json!(control);
                }
                objeto["campo"] = json!(campos.len());
                campo["ayuda"] = json!(contenido);
                objeto["requerido"] = json!(requerido);
                if !origen.is_empty() {
                    objeto["opciones"] = json!(opciones.lines().collect::<Vec<_>>());
                } else {
                    objeto["opciones"] = campo["opciones"].clone();
                }
                for propiedad in ["origen", "consulta_sql", "clave_dato", "mascara_captura", "mascara_historial", "vinculo"] {
                    if let Some(valor) = campo.get(propiedad) {
                        objeto[propiedad] = valor.clone();
                    }
                }
                campos.push(campo);
            }
        }
        resultado.push(objeto);
    }
    Ok(resultado)
}

fn posicion_valida(posicion: &Value) -> Option<(u64, u64)> {
    let x = posicion["x"].as_u64().filter(|x| *x <= 1440)?;
    let y = posicion["y"].as_u64().filter(|y| *y <= 6000)?;
    Some((x, y))
}

fn color_boton_valido(color: &str) -> bool {
    matches!(color, "primary" | "secondary" | "success" | "danger" | "warning" | "info")
}

fn clase_boton(nodo: &Value) -> String {
    let guardar = nodo["accion"].as_str().unwrap_or("enviar") == "enviar";
    let color = nodo["color"].as_str().filter(|color| color_boton_valido(color))
        .unwrap_or(if guardar { "primary" } else { "secondary" });
    let contorno = nodo["estilo_boton"].as_str()
        .map_or(!guardar, |estilo| estilo == "contorno");
    format!("btn btn-{}{color}", if contorno { "outline-" } else { "" })
}

fn html_permitido(codigo: &str) -> Option<String> {
    if codigo.len() > 6000 {
        return None;
    }
    let contenido = format!("<fragmento>{}</fragmento>", codigo.replace("<br>", "<br/>").replace("&nbsp;", "\u{a0}"));
    let documento = roxmltree::Document::parse(&contenido).ok()?;
    let mut salida = String::new();
    for nodo in documento.root_element().children() {
        escribir_html(&mut salida, nodo, 0)?;
    }
    Some(salida)
}

fn escribir_html(salida: &mut String, nodo: roxmltree::Node<'_, '_>, profundidad: u8) -> Option<()> {
    const ETIQUETAS: &[&str] = &["div", "p", "span", "strong", "b", "em", "i", "u", "small", "ul", "ol", "li", "br", "h2", "h3", "h4", "blockquote"];
    const CLASES: &[&str] = &["text-primary", "text-success", "text-danger", "text-muted", "text-center", "text-end", "small", "lead", "fw-semibold", "mt-2", "mb-2", "border", "rounded", "px-2", "py-2", "bg-body-tertiary"];
    if nodo.is_text() {
        salida.push_str(&e(nodo.text().unwrap_or("")));
        return Some(());
    }
    let etiqueta = nodo.tag_name().name();
    if profundidad >= 20 || !nodo.is_element() || nodo.tag_name().namespace().is_some() || !ETIQUETAS.contains(&etiqueta) {
        return None;
    }
    write!(salida, "<{etiqueta}").unwrap();
    for atributo in nodo.attributes() {
        if atributo.name() != "class" || atributo.namespace().is_some()
            || !atributo.value().split_ascii_whitespace().all(|clase| CLASES.contains(&clase))
        {
            return None;
        }
        write!(salida, r#" class="{}""#, e(atributo.value())).unwrap();
    }
    salida.push('>');
    if etiqueta != "br" {
        for hijo in nodo.children() {
            escribir_html(salida, hijo, profundidad + 1)?;
        }
        write!(salida, "</{etiqueta}>").unwrap();
    } else if nodo.has_children() {
        return None;
    }
    Some(())
}

pub(super) fn herramientas(html: &mut String, estado: &Value) {
    write!(html, r#"<input type="hidden" name="lienzo" data-lienzo-estado value="{}"><noscript><p class="alert alert-warning">Activa JavaScript para usar el diseñador visual.</p></noscript>
        <template data-lienzo-catalogos><option value="">Opciones manuales</option>"#, e(&estado.to_string())).unwrap();
    for (clave, etiqueta) in datos::CATALOGOS {
        write!(html, r#"<option value="{clave}">{etiqueta}</option>"#).unwrap();
    }
    html.push_str(r#"</template><template data-lienzo-operaciones>"#);
    for destino in datos::OPERACIONES {
        let tabla = match destino.categoria { "" => "Usuarios", "producto" => "Productos", _ => "Catálogos de Ambulatorio" };
        write!(html, r#"<option value="{}" data-tabla="{tabla}" data-requeridos="{}">{}</option>"#,
            destino.id, e(&destino.requeridos.join(" ")), destino.etiqueta).unwrap();
    }
    html.push_str(r#"</template><template data-lienzo-vinculos>"#);
    for vinculo in datos::VINCULOS {
        write!(html, r#"<option value="{}">{}</option>"#, vinculo.alias, vinculo.etiqueta).unwrap();
    }
    html.push_str(r#"</template><template data-lienzo-paginas><option value="">Sin acceso adicional en una página</option>"#);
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
        if grupo == "Selección" {
            html.push_str(r#"<button class="fd-herramienta" type="button" data-lienzo-accion="nuevo-buscador"><i class="bi bi-search" aria-hidden="true"></i>Buscador Select2</button>"#);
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
    if let Some(estilo) = diseno["codigo"]["css"].as_str().and_then(codigo::estilos).filter(|estilo| !estilo.is_empty()) {
        write!(html, "<style>{estilo}</style>").unwrap();
    }
    let elementos = diseno["elementos"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut personalizado_envia = false;
    let personalizado = diseno["codigo"]["html"].as_str().filter(|_| codigo::habilitado(&diseno["codigo"]))
        .and_then(|texto| codigo::plantilla(texto, |referencia| {
            let nodo = elementos.iter().find(|nodo| nodo["referencia"].as_str() == Some(referencia))?;
            let mut objeto = String::new();
            personalizado_envia |= renderizar_nodos(&mut objeto, std::slice::from_ref(nodo), campos, volver, None);
            Some(objeto)
        }));
    let clase = if personalizado.is_some() { "fd-codigo-formulario" } else { "fd-cuadricula" };
    write!(html, r#"<div class="fd-publicado" id="fd-formulario-personalizado" style="--fd-ancho:{ancho}px;--fd-alto:{alto}px"><div class="{clase}">"#).unwrap();
    let boton = if let Some(personalizado) = personalizado {
        html.push_str(&personalizado);
        personalizado_envia
    } else {
        renderizar_nodos(html, elementos, campos, volver, None)
    };
    html.push_str("</div></div>");
    boton
}

pub(super) fn renderizar_extension(campos: &[Value], instancia: &str, zona: &str) -> String {
    let diseno = &campos[0]["lienzo"];
    let nodos: Vec<_> = diseno["elementos"].as_array().into_iter().flatten()
        .filter(|nodo| nodo["zona"].as_str().unwrap_or("adicional") == zona).cloned().collect();
    if nodos.is_empty() { return String::new(); }
    let ancho = entero(&diseno["ancho"], 320, 1440, 1080);
    let alto_inicial = nodos.iter().filter_map(|nodo| {
        let (_, y) = posicion_valida(&nodo["posicion"])?;
        Some(y + entero(&nodo["alto"], 0, 320, 0).max(64))
    }).max().unwrap_or_default();
    let mut html = format!(r#"<div class="fd-publicado fd-extension mt-3" data-campos-personalizados data-formulario-zona="{zona}" style="--fd-ancho:{ancho}px;--fd-alto:0px"><div class="fd-cuadricula" style="--fd-pos-alto:{alto_inicial}px">"#);
    renderizar_nodos(&mut html, &nodos, campos, "", Some(instancia));
    html.push_str("</div></div>");
    html
}

fn renderizar_nodos(html: &mut String, nodos: &[Value], campos: &[Value], volver: &str, instancia: Option<&str>) -> bool {
    let mut enviar = false;
    for nodo in nodos {
        let ancho = entero(&nodo["ancho"], 1, 12, 12);
        let alto = entero(&nodo["alto"], 0, 320, 0);
        let etiqueta = e(nodo["etiqueta"].as_str().unwrap_or(""));
        let contenido = e(nodo["contenido"].as_str().unwrap_or(""));
        let clave = nodo["clave_dato"].as_str().map_or_else(String::new, |clave| format!(r#" data-formulario-clave="{}""#, e(clave)));
        let (clase, posicion) = posicion_valida(&nodo["posicion"]).map_or(
            ("", String::new()),
            |(x, y)| (" fd-posicion-libre", format!(";--fd-pos-x:{x}px;--fd-pos-y:{y}px")),
        );
        write!(
            html,
            r#"<div class="fd-componente{clase}"{clave} style="--fd-columnas:{ancho};--fd-alto-objeto:{alto}px;min-height:{alto}px{posicion}">"#
        )
        .unwrap();
        match nodo["tipo"].as_str().unwrap_or_default() {
            "panel" => {
                write!(html, r#"<fieldset class="fd-panel"><legend>{etiqueta}</legend><div class="fd-cuadricula">"#).unwrap();
                enviar |= renderizar_nodos(html, nodo["hijos"].as_array().map(Vec::as_slice).unwrap_or_default(), campos, volver, instancia);
                html.push_str("</div></fieldset>");
            }
            "boton" => {
                let clase = clase_boton(nodo);
                match nodo["accion"].as_str() {
                    Some("reiniciar") => write!(html, r#"<button type="reset" class="{clase}">{etiqueta}</button>"#).unwrap(),
                    Some("volver") => write!(html, r#"<a href="{volver}" class="{clase}">{etiqueta}</a>"#).unwrap(),
                    Some("enfocar") => write!(html, r#"<button type="button" class="{clase}" data-formulario-enfocar="{}">{etiqueta}</button>"#, e(nodo["destino"].as_str().unwrap_or(""))).unwrap(),
                    Some("mensaje") => write!(html, r#"<button type="button" class="{clase}" data-formulario-mensaje="{}">{etiqueta}</button>"#, e(nodo["mensaje"].as_str().unwrap_or(""))).unwrap(),
                    _ => {
                        write!(html, r#"<button type="submit" class="{clase}">{etiqueta}</button>"#).unwrap();
                        enviar = true;
                    }
                }
            }
            "titulo" => write!(html, r#"<h2 class="h5 mb-0">{etiqueta}</h2>"#).unwrap(),
            "etiqueta" => write!(html, r#"<p class="fw-semibold mb-0">{etiqueta}</p>"#).unwrap(),
            "html" => {
                if let Some(marcado) = nodo["codigo_html"].as_str().and_then(html_permitido) {
                    write!(html, r#"<article class="fd-html"><h2 class="h6">{etiqueta}</h2>{marcado}</article>"#).unwrap();
                } else {
                    write!(html, r#"<article class="fd-texto"><h2 class="h6">{etiqueta}</h2><p class="mb-0">{contenido}</p></article>"#).unwrap();
                }
            }
            "aviso" => write!(html, r#"<aside class="alert alert-info fd-texto mb-0"><strong>{etiqueta}</strong><div>{contenido}</div></aside>"#).unwrap(),
            "separador" => html.push_str("<hr>"),
            _ => {
                if let Some(indice) = nodo["campo"].as_u64().map(|campo| campo as usize) {
                    if let Some(campo) = campos.get(indice) {
                        if let Some(instancia) = instancia {
                            if let Some(clave) = campo["clave_dato"].as_str() {
                                super::campo_render(html, indice, campo, &format!("{instancia}-{indice}"), &format!("campos_personalizados[{clave}]"));
                            }
                        } else { campo_ejecucion(html, indice, campo); }
                    }
                }
            }
        }
        html.push_str("</div>");
    }
    enviar
}
