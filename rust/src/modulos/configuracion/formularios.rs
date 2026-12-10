use std::{
    collections::{BTreeSet, HashMap},
    fmt::Write,
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, entero};

pub const DISENO: &str = "/configuraciones/formularios-dinamicos";
pub const PUBLICADOS: &str = "/formularios-dinamicos";
const EDITOR: &str = "disenador-formularios.index";
const CATALOGO: &str = "formularios-dinamicos.index";
const TIPOS: [(&str, &str); 5] = [
    ("texto", "Texto"),
    ("parrafo", "Párrafo"),
    ("numero", "Número"),
    ("fecha", "Fecha"),
    ("opciones", "Lista de opciones"),
];

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(DISENO, get(disenador).post(crear))
        .route("/configuraciones/formularios-dinamicos/crear", get(nuevo))
        .route(
            "/configuraciones/formularios-dinamicos/{id}",
            post(actualizar),
        )
        .route(
            "/configuraciones/formularios-dinamicos/{id}/editar",
            get(editar),
        )
        .route(
            "/configuraciones/formularios-dinamicos/{id}/sandbox",
            get(sandbox).post(probar),
        )
        .route(
            "/configuraciones/formularios-dinamicos/{id}/publicar",
            post(publicar),
        )
        .route(PUBLICADOS, get(catalogo))
        .route("/formularios-dinamicos/{id}", get(abrir).post(enviar))
        .route("/formularios-dinamicos/{id}/respuestas", get(historial))
        .layer(DefaultBodyLimit::max(512 * 1024))
}

type Formulario = (u64, u64, String, String, Option<u64>);

fn borrador(db: &mut Conexion, empresa: u64, id: u64, bloquear: bool) -> Result<Formulario, Error> {
    let condicion = if bloquear { " FOR UPDATE" } else { "" };
    db.exec_first(format!("SELECT id, revision, titulo, campos, revision_probada FROM formularios_dinamicos WHERE id_empresa = ? AND id = ?{condicion}"), (empresa, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn version(db: &mut Conexion, empresa: u64, id: u64) -> Result<Formulario, Error> {
    db.exec_first("SELECT v.id, v.revision, v.titulo, v.campos, NULL FROM formularios_versiones v JOIN formularios_dinamicos f ON f.id = v.id_formulario WHERE f.id_empresa = ? AND f.id = ? ORDER BY v.revision DESC LIMIT 1", (empresa, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn campos(documento: &Formulario) -> Result<Vec<Value>, Error> {
    serde_json::from_str(&documento.3).map_err(|_| Error::Base)
}

fn revision(enviada: &Value, actual: u64) -> Result<(), Error> {
    if entero(enviada) != Some(actual) {
        return Err(Error::Conflicto(
            "La revisión cambió. Vuelve a abrir el formulario.",
        ));
    }
    Ok(())
}

async fn disenador(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(EDITOR), false, move |db, sesion| {
        let pagina = pagina(&query);
        let filas: Vec<(u64, u64, String, Option<u64>, Option<u64>)> = db.exec(
            "SELECT f.id, f.revision, f.titulo, f.revision_probada, (SELECT MAX(v.revision) FROM formularios_versiones v WHERE v.id_formulario = f.id)
             FROM formularios_dinamicos f WHERE f.id_empresa = ? ORDER BY f.id DESC LIMIT 21 OFFSET ?", (sesion.empresa, pagina * 20))?;
        let mut html = encabezado("Diseñador de formularios", "Formularios publicados", PUBLICADOS);
        write!(html, r#"<div class="mb-3"><a class="btn btn-primary" href="{DISENO}/crear">Nuevo formulario</a></div><div class="card"><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Formulario</th><th>Revisión actual</th><th>Versión publicada</th><th>Acciones</th></tr></thead><tbody>"#).unwrap();
        if filas.is_empty() {
            html.push_str(r#"<tr><td colspan="4">Aún no hay formularios en esta empresa.</td></tr>"#);
        }
        for (id, rev, titulo, probada, publicada) in filas.iter().take(20) {
            let estado = if *publicada == Some(*rev) { "Publicada" } else if *probada == Some(*rev) { "Lista para publicar" } else { "Borrador" };
            write!(html, r#"<tr><th scope="row">{}</th><td>{rev} · {estado}</td><td>{}</td><td><div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary btn-sm" href="{DISENO}/{id}/editar">Editar borrador</a><a class="btn btn-outline-secondary btn-sm" href="{DISENO}/{id}/sandbox">Sandbox</a>"#, e(titulo), publicada.map_or_else(|| "Sin publicar".into(), |v| v.to_string())).unwrap();
            if *probada == Some(*rev) && *publicada != Some(*rev) {
                write!(html, r#"<form method="post" action="{DISENO}/{id}/publicar"><input name="revision" type="hidden" value="{rev}"><button class="btn btn-primary btn-sm">Publicar revisión {rev}</button></form>"#).unwrap();
            }
            html.push_str("</div></td></tr>");
        }
        html.push_str("</tbody></table></div></div>");
        navegacion(&mut html, DISENO, pagina, filas.len());
        sesion.pagina(db, "Diseñador de formularios", EDITOR, &html)
    }).await
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    abrir_editor(estado, headers, None).await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    abrir_editor(estado, headers, Some(id)).await
}

async fn abrir_editor(estado: Estado, headers: HeaderMap, id: Option<u64>) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), false, move |db, sesion| {
        let formulario = id.map(|id| borrador(db, sesion.empresa, id, false)).transpose()?;
        let titulo = if id.is_some() { "Editar borrador" } else { "Nuevo formulario" };
        let mut html = encabezado(titulo, "Volver al diseñador", DISENO);
        let accion = id.map_or_else(|| DISENO.to_owned(), |id| format!("{DISENO}/{id}"));
        write!(html, r#"<form class="card" data-formulario-diseno method="post" action="{accion}"><div class="card-body">"#).unwrap();
        if let Some((id, rev, ..)) = formulario.as_ref() {
            write!(html, r#"<input type="hidden" name="revision" value="{rev}"><a class="btn btn-outline-primary mb-3" href="{DISENO}/{id}/sandbox">Abrir sandbox</a>"#).unwrap();
        }
        write!(html, r#"<label class="form-label" for="formulario-titulo">Nombre del formulario</label><input class="form-control mb-3" id="formulario-titulo" name="titulo" required maxlength="120" value="{}"><h2 class="h6">Campos</h2><div data-formulario-campos>"#, e(formulario.as_ref().map_or("", |documento| &documento.2))).unwrap();
        let campos = formulario.as_ref().map(campos).transpose()?.unwrap_or_else(|| vec![Value::Null]);
        for (indice, campo) in campos.iter().enumerate() {
            campo_editor(&mut html, &indice.to_string(), campo);
        }
        html.push_str("</div><template data-formulario-plantilla>");
        campo_editor(&mut html, "__IDX__", &Value::Null);
        html.push_str(r#"</template><button class="btn btn-outline-primary" type="button" data-formulario-agregar>Añadir campo</button></div><div class="card-footer text-end"><button class="btn btn-primary">Guardar borrador</button></div></form><script src="/formularios-dinamicos.js" defer></script>"#);
        sesion.pagina(db, titulo, EDITOR, &html)
    }).await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    guardar(estado, headers, Some(id), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), true, move |db, sesion| {
        let titulo = texto(&datos["titulo"], 120).ok_or(Error::CampoDetallado("titulo".into(), "Indica un nombre de hasta 120 caracteres.".into()))?;
        let campos = validar_campos(&datos)?.to_string();
        let id = db.escritura(|db| -> Result<u64, Error> {
            if let Some(id) = id {
                let formulario = borrador(db, sesion.empresa, id, true)?;
                revision(&datos["revision"], formulario.1)?;
                db.exec_drop("UPDATE formularios_dinamicos SET titulo = ?, campos = ?, revision = revision + 1, revision_probada = NULL, probado_por = NULL, updated_at = CURRENT_TIMESTAMP WHERE id_empresa = ? AND id = ?", (titulo, &campos, sesion.empresa, id))?;
                return Ok(id);
            }
            let sql = "INSERT INTO formularios_dinamicos (id_empresa, titulo, campos, created_at, updated_at) VALUES (?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)";
            let parametros = (sesion.empresa, titulo, &campos);
            if matches!(db, Conexion::Maria(_)) {
                db.exec_drop(sql, parametros)?;
                return db.exec_first("SELECT LAST_INSERT_ID()", ())?.ok_or(Error::Base);
            }
            db.exec_first(format!("{sql} RETURNING id"), parametros)?.ok_or(Error::Base)
        })?;
        Ok(sesion.resultado(&format!("{DISENO}/{id}/editar"), "Borrador guardado.", false))
    }).await
}

async fn sandbox(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    ejecucion(estado, headers, id, true).await
}

async fn abrir(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    ejecucion(estado, headers, id, false).await
}

async fn ejecucion(estado: Estado, headers: HeaderMap, id: u64, sandbox: bool) -> Response {
    let menu = if sandbox { EDITOR } else { CATALOGO };
    administracion::ejecutar(estado, headers, Acceso::Lectura(menu), false, move |db, sesion| {
        let documento = if sandbox { borrador(db, sesion.empresa, id, false)? } else { version(db, sesion.empresa, id)? };
        let destino = if sandbox { DISENO } else { PUBLICADOS };
        let accion = if sandbox { format!("{DISENO}/{id}/sandbox") } else { format!("{PUBLICADOS}/{id}") };
        let mut html = encabezado(&documento.2, "Volver", destino);
        if sandbox {
            html.push_str(r#"<div class="alert alert-warning">Sandbox. Usa datos ficticios.</div>"#);
            if documento.4 == Some(documento.1) {
                html.push_str(r#"<div class="alert alert-success" role="status">Prueba superada. Esta revisión está lista para publicar.</div>"#);
            }
        }
        write!(html, r#"<form class="card" method="post" action="{accion}"><div class="card-body"><p>Revisión {}</p><input type="hidden" name="revision" value="{}">"#, documento.1, documento.1).unwrap();
        if !sandbox {
            let mut aleatorio = [0u8; 32];
            getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
            write!(html, r#"<input type="hidden" name="clave" value="{:x}">"#, Sha256::digest(aleatorio)).unwrap();
        }
        for (indice, campo) in campos(&documento)?.iter().enumerate() {
            campo_ejecucion(&mut html, indice, campo);
        }
        write!(html, r#"</div><div class="card-footer text-end"><button class="btn btn-primary">{}</button></div></form>"#, if sandbox { "Validar prueba" } else { "Enviar respuesta" }).unwrap();
        sesion.pagina(db, &documento.2, menu, &html)
    }).await
}

async fn probar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), true, move |db, sesion| {
        db.escritura(|db| -> Result<(), Error> {
            let formulario = borrador(db, sesion.empresa, id, true)?;
            revision(&datos["revision"], formulario.1)?;
            validar_respuestas(&datos["respuestas"], &campos(&formulario)?)?;
            db.exec_drop("UPDATE formularios_dinamicos SET revision_probada = revision, probado_por = ? WHERE id_empresa = ? AND id = ?", (sesion.cuenta.usuario.id, sesion.empresa, id))?;
            Ok(())
        })?;
        Ok(sesion.resultado(&format!("{DISENO}/{id}/sandbox"), "Prueba superada.", false))
    }).await
}

async fn publicar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "actualizar"), true, move |db, sesion| {
        db.escritura(|db| -> Result<(), Error> {
            let (_, rev, titulo, campos, probada) = borrador(db, sesion.empresa, id, true)?;
            revision(&datos["revision"], rev)?;
            if probada != Some(rev) {
                return Err(Error::Conflicto("Prueba la revisión actual en el sandbox antes de publicarla."));
            }
            let publicada: Option<u64> = db.exec_first("SELECT id FROM formularios_versiones WHERE id_formulario = ? AND revision = ?", (id, rev))?;
            if publicada.is_none() {
                db.exec_drop("INSERT INTO formularios_versiones (id_formulario, revision, titulo, campos, publicado_por, publicado_at) VALUES (?, ?, ?, ?, ?, CURRENT_TIMESTAMP)", (id, rev, titulo, campos, sesion.cuenta.usuario.id))?;
            }
            Ok(())
        })?;
        Ok(sesion.resultado(DISENO, "Versión publicada.", false))
    }).await
}

async fn catalogo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(CATALOGO), false, move |db, sesion| {
        let pagina = pagina(&query);
        let filas: Vec<(u64, String, u64)> = db.exec(
            "SELECT f.id, v.titulo, v.revision FROM formularios_dinamicos f JOIN formularios_versiones v ON v.id_formulario = f.id
             WHERE f.id_empresa = ? AND v.revision = (SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario = f.id)
             ORDER BY v.titulo, f.id LIMIT 21 OFFSET ?", (sesion.empresa, pagina * 20))?;
        let mut html = encabezado("Formularios publicados", "Diseñador de formularios", DISENO);
        if query.get("guardado").is_some_and(|estado| estado == "1") {
            html.push_str(r#"<div class="alert alert-success" role="status">Respuesta registrada.</div>"#);
        }
        html.push_str(r#"<div class="card"><ul class="list-group list-group-flush">"#);
        if filas.is_empty() {
            html.push_str(r#"<li class="list-group-item">Aún no hay formularios publicados.</li>"#);
        }
        for (id, titulo, rev) in filas.iter().take(20) {
            write!(html, r#"<li class="list-group-item d-flex flex-wrap justify-content-between gap-2"><span>{} · Versión {rev}</span><div class="d-flex gap-2"><a class="btn btn-outline-primary btn-sm" href="{PUBLICADOS}/{id}">Abrir formulario</a><a class="btn btn-outline-secondary btn-sm" href="{PUBLICADOS}/{id}/respuestas">Ver respuestas</a></div></li>"#, e(titulo)).unwrap();
        }
        html.push_str("</ul></div>");
        navegacion(&mut html, PUBLICADOS, pagina, filas.len());
        sesion.pagina(db, "Formularios publicados", CATALOGO, &html)
    }).await
}

async fn enviar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, Acceso::Permiso(CATALOGO, "escribir"), true, move |db, sesion| {
        let token = datos["clave"].as_str().filter(|valor| valor.len() == 64 && valor.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or(Error::Conflicto("Vuelve a abrir el formulario antes de enviarlo."))?;
        let cifrado = cifrado.ok_or(Error::Base)?;
        db.escritura(|db| -> Result<(), Error> {
            borrador(db, sesion.empresa, id, true)?;
            let documento = version(db, sesion.empresa, id)?;
            revision(&datos["revision"], documento.1)?;
            let respuestas = validar_respuestas(&datos["respuestas"], &campos(&documento)?)?;
            let actor = sesion.cuenta.usuario.id;
            let clave = format!("{:x}", Sha256::digest(format!("{}:{actor}:{token}", documento.0)));
            let existente: Option<u64> = db.exec_first("SELECT id FROM formularios_respuestas WHERE clave = ?", (&clave,))?;
            if existente.is_none() {
                let contenido = cifrado.sellar_valor(&respuestas).map_err(|_| Error::Base)?;
                db.exec_drop("INSERT INTO formularios_respuestas (id_version, id_usuario, clave, contenido, created_at) VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP)", (documento.0, actor, clave, contenido))?;
            }
            Ok(())
        })?;
        Ok(sesion.resultado(&format!("{PUBLICADOS}?guardado=1"), "Respuesta registrada.", false))
    }).await
}

async fn historial(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, Acceso::Permiso(CATALOGO, "actualizar"), false, move |db, sesion| {
        let documento = version(db, sesion.empresa, id)?;
        let pagina = pagina(&query);
        let filas: Vec<(String, String, u64, String)> = db.exec(
            "SELECT CAST(r.created_at AS CHAR), r.contenido, v.revision, v.campos FROM formularios_respuestas r JOIN formularios_versiones v ON v.id = r.id_version
             JOIN formularios_dinamicos f ON f.id = v.id_formulario WHERE f.id_empresa = ? AND f.id = ? ORDER BY r.id DESC LIMIT 21 OFFSET ?"
                .replace("AS CHAR", db.sql("AS CHAR", "AS TEXT")), (sesion.empresa, id, pagina * 20))?;
        let titulo = format!("Respuestas · {}", documento.2);
        let mut html = encabezado(&titulo, "Volver a formularios publicados", PUBLICADOS);
        if filas.is_empty() {
            html.push_str(r#"<div class="card card-body">Aún no hay respuestas.</div>"#);
        }
        for (fecha, contenido, rev, esquema) in filas.iter().take(20) {
            let campos: Vec<Value> = serde_json::from_str(esquema).map_err(|_| Error::Base)?;
            let contenido = cifrado.as_ref().ok_or(Error::Base)?.abrir(contenido).map_err(|_| Error::Base)?;
            write!(html, r#"<details class="card mb-2"><summary class="card-header">{} · Versión {rev}</summary><dl class="card-body mb-0">"#, e(fecha)).unwrap();
            for (indice, campo) in campos.iter().enumerate() {
                let respuesta = contenido.get(indice).or_else(|| contenido.get(indice.to_string())).and_then(Value::as_str).unwrap_or("Sin respuesta");
                write!(html, r#"<dt>{}</dt><dd class="text-break">{}</dd>"#, e(campo["etiqueta"].as_str().unwrap_or("")), e(respuesta)).unwrap();
            }
            html.push_str("</dl></details>");
        }
        navegacion(&mut html, &format!("{PUBLICADOS}/{id}/respuestas"), pagina, filas.len());
        sesion.pagina(db, &titulo, CATALOGO, &html)
    }).await
}

fn encabezado(titulo: &str, etiqueta: &str, destino: &str) -> String {
    format!(
        r#"<div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3"><h1 class="h4 mb-0">{}</h1><a class="btn btn-outline-secondary" href="{destino}">{etiqueta}</a></div>"#,
        e(titulo)
    )
}

fn pagina(query: &HashMap<String, String>) -> u64 {
    query
        .get("pagina")
        .and_then(|valor| valor.parse::<u32>().ok())
        .map_or(0, u64::from)
}

fn navegacion(html: &mut String, url: &str, pagina: u64, total: usize) {
    if pagina > 0 {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary me-2" href="{url}?pagina={}">Anterior</a>"#,
            pagina - 1
        )
        .unwrap();
    }
    if total > 20 {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{url}?pagina={}">Siguiente</a>"#,
            pagina + 1
        )
        .unwrap();
    }
}

fn campo_editor(html: &mut String, indice: &str, campo: &Value) {
    let tipo = campo["tipo"].as_str().unwrap_or("texto");
    let requerido = if campo["requerido"].as_bool() == Some(true) {
        "checked"
    } else {
        ""
    };
    let oculto = if tipo == "opciones" { "" } else { "hidden" };
    let opciones = campo["opciones"]
        .as_array()
        .map(|valor| {
            valor
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    write!(html, r#"<fieldset class="border rounded p-3 mb-3" data-formulario-campo><legend class="visually-hidden">Configuración del campo</legend><div class="row g-3 align-items-end"><div class="col-md-5"><label class="form-label" for="etiqueta-{indice}">Etiqueta</label><input class="form-control" id="etiqueta-{indice}" name="etiqueta[{indice}]" required maxlength="120" value="{}"></div><div class="col-md-3"><label class="form-label" for="tipo-{indice}">Tipo</label><select class="form-select" id="tipo-{indice}" name="tipo[{indice}]" data-formulario-tipo>"#, e(campo["etiqueta"].as_str().unwrap_or(""))).unwrap();
    for (clave, nombre) in TIPOS {
        let seleccion = if clave == tipo { "selected" } else { "" };
        write!(
            html,
            r#"<option value="{clave}" {seleccion}>{nombre}</option>"#
        )
        .unwrap();
    }
    write!(html, r#"</select></div><div class="col-md-2"><label class="form-check mb-2"><input class="form-check-input" type="checkbox" value="1" name="requerido[{indice}]" {requerido}> Obligatorio</label></div><div class="col-md-2 text-md-end"><button class="btn btn-outline-danger btn-sm" type="button" data-formulario-quitar>Quitar campo</button></div><div class="col-12" data-formulario-opciones {oculto}><label class="form-label" for="opciones-{indice}">Opciones, una por línea</label><textarea class="form-control" id="opciones-{indice}" name="opciones[{indice}]" rows="3" maxlength="2000">{}</textarea></div></div></fieldset>"#, e(&opciones)).unwrap();
}

fn campo_ejecucion(html: &mut String, indice: usize, campo: &Value) {
    let requerido = if campo["requerido"].as_bool() == Some(true) {
        "required"
    } else {
        ""
    };
    let atributos = format!(r#"id="respuesta-{indice}" name="respuestas[{indice}]" {requerido}"#);
    write!(
        html,
        r#"<div class="mb-3"><label class="form-label" for="respuesta-{indice}">{}</label>"#,
        e(campo["etiqueta"].as_str().unwrap_or(""))
    )
    .unwrap();
    match campo["tipo"].as_str() {
        Some("parrafo") => write!(
            html,
            r#"<textarea class="form-control" {atributos} rows="3" maxlength="4000"></textarea>"#
        )
        .unwrap(),
        Some("opciones") => {
            write!(html, r#"<select class="form-select" {atributos}><option value="">Selecciona una opción</option>"#).unwrap();
            for opcion in campo["opciones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let opcion = e(opcion);
                write!(html, r#"<option value="{opcion}">{opcion}</option>"#).unwrap();
            }
            html.push_str("</select>");
        }
        tipo => {
            let formato = match tipo {
                Some("fecha") => r#"type="date""#,
                Some("numero") => r#"type="number" step="any" min="-1000000000" max="1000000000""#,
                _ => r#"type="text" maxlength="250""#,
            };
            write!(
                html,
                r#"<input class="form-control" {atributos} {formato}>"#
            )
            .unwrap();
        }
    }
    html.push_str("</div>");
}

fn texto(valor: &Value, limite: usize) -> Option<&str> {
    valor
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= limite)
}

fn validar_campos(datos: &Value) -> Result<Value, Error> {
    let error = || {
        Error::CampoDetallado(
            "campos".into(),
            "Revisa el nombre, tipo y opciones de cada campo. Se permiten de 1 a 30 campos.".into(),
        )
    };
    let etiquetas = datos["etiqueta"]
        .as_object()
        .filter(|mapa| (1..=30).contains(&mapa.len()))
        .ok_or_else(error)?;
    let indices = etiquetas
        .keys()
        .map(|clave| {
            clave
                .parse::<usize>()
                .map(|indice| (indice, clave))
                .map_err(|_| error())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut campos = Vec::with_capacity(etiquetas.len());
    for (_, clave) in indices {
        let etiqueta = texto(&etiquetas[clave], 120).ok_or_else(error)?;
        let tipo = datos["tipo"][clave]
            .as_str()
            .filter(|tipo| TIPOS.iter().any(|(clave, _)| clave == tipo))
            .ok_or_else(error)?;
        let mut opciones = Vec::new();
        if tipo == "opciones" {
            let lista = texto(&datos["opciones"][clave], 2000).ok_or_else(error)?;
            for opcion in lista
                .lines()
                .map(str::trim)
                .filter(|opcion| !opcion.is_empty())
            {
                if !opciones.contains(&opcion) {
                    opciones.push(opcion);
                }
            }
            if !(2..=30).contains(&opciones.len())
                || opciones.iter().any(|s| s.chars().count() > 120)
            {
                return Err(error());
            }
        }
        campos.push(json!({"etiqueta": etiqueta, "tipo": tipo, "requerido": datos["requerido"][clave].as_str() == Some("1"), "opciones": opciones}));
    }
    Ok(json!(campos))
}

fn validar_respuestas(datos: &Value, campos: &[Value]) -> Result<Value, Error> {
    let mut respuestas = Vec::with_capacity(campos.len());
    for (indice, campo) in campos.iter().enumerate() {
        let valor = datos
            .get(indice)
            .or_else(|| datos.get(indice.to_string()))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let valido = if valor.is_empty() {
            campo["requerido"].as_bool() != Some(true)
        } else {
            match campo["tipo"].as_str() {
                Some("texto") => valor.chars().count() <= 250,
                Some("parrafo") => valor.chars().count() <= 4000,
                Some("numero") => valor
                    .parse::<f64>()
                    .is_ok_and(|n| (-1e9..=1e9).contains(&n)),
                Some("fecha") => fecha_valida(valor),
                Some("opciones") => campo["opciones"].as_array().is_some_and(|opciones| {
                    opciones.iter().any(|opcion| opcion.as_str() == Some(valor))
                }),
                _ => false,
            }
        };
        if !valido {
            return Err(Error::CampoDetallado(
                format!("respuestas.{indice}"),
                format!(
                    "Revisa el campo {}.",
                    campo["etiqueta"].as_str().unwrap_or("")
                ),
            ));
        }
        respuestas.push((!valor.is_empty()).then_some(valor));
    }
    Ok(json!(respuestas))
}

fn fecha_valida(valor: &str) -> bool {
    let bytes = valor.as_bytes();
    if bytes.len() != 10
        || !bytes.iter().enumerate().all(|(i, byte)| {
            if i == 4 || i == 7 {
                *byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let anio = valor[..4].parse::<u16>().unwrap();
    let dias = match &valor[5..7] {
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        "04" | "06" | "09" | "11" => 30,
        "02" if anio.is_multiple_of(400)
            || (anio.is_multiple_of(4) && !anio.is_multiple_of(100)) =>
        {
            29
        }
        "02" => 28,
        _ => 0,
    };
    anio > 0 && (1..=dias).contains(&valor[8..].parse::<u8>().unwrap())
}
