use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, Sesion, entero};

mod lienzo;
mod datos;
mod codigo;
mod objetos;
mod consultas;
mod listado;
mod piloto;
pub(crate) use piloto::Piloto;
mod biblioteca;
mod apertura;
pub(crate) use apertura::origen_activo;
pub(in crate::modulos) mod predeterminados;

pub const DISENO: &str = "/configuraciones/formularios-dinamicos";
pub const PUBLICADOS: &str = "/formularios-dinamicos";
const EDITOR: &str = "disenador-formularios.index";
pub(crate) const CATALOGO: &str = "formularios-dinamicos.index";
const MAX_CAMPOS: usize = 30;
const RECURSOS_EDITOR: &str = r#"<script src="/formularios-dinamicos.js?v=8" defer></script>"#;
const ESTILOS_LIENZO: &str = r#"<link rel="stylesheet" href="/formularios-lienzo.css?v=12">"#;
const RECURSOS_LIENZO: &str = r#"<script src="/formularios-lienzo.js?v=20" defer></script>"#;
const TIPOS: [(&str, &str); 5] = [
    ("texto", "Texto"),
    ("parrafo", "Párrafo"),
    ("numero", "Número"),
    ("fecha", "Fecha"),
    ("opciones", "Lista de opciones"),
];

pub(crate) fn clave_publicada(id: u64) -> String {
    format!("{CATALOGO}:{id}")
}

pub(crate) struct AccesoPublicado {
    pub id: u64,
    pub titulo: String,
    pub menu: bool,
    pub pagina: String,
    pub modal: bool,
    pub boton: String,
    pub flotante: bool,
}

pub(crate) fn accesos_publicados(
    db: &mut impl Consulta,
    empresa: u64,
) -> mysql::Result<Vec<AccesoPublicado>> {
    if !crate::modulos::panel::infraestructura::existe(db, "formularios_versiones", None)? {
        return Ok(Vec::new());
    }
    let menu = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(v.campos, '$[0].lienzo.menu'))",
        "(v.campos::json->0->'lienzo'->>'menu')",
    );
    let pagina = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(v.campos, '$[0].lienzo.pagina'))",
        "(v.campos::json->0->'lienzo'->>'pagina')",
    );
    let presentacion = apertura::presentacion(db);
    let apertura = db.sql(
        "JSON_EXTRACT(f.campos, '$[0].apertura_modal')",
        "(f.campos::json->0->'apertura_modal')::text",
    );
    let filas: Vec<(u64, String, Option<String>, Option<String>, Option<String>, Option<String>)> = db.exec(format!(
        "SELECT f.id, v.titulo, {menu}, {pagina}, {presentacion}, {apertura} FROM formularios_dinamicos f
         JOIN formularios_versiones v ON v.id_formulario = f.id
         WHERE f.id_empresa = ? AND v.revision = (SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario = f.id)
         AND ({menu} = 'true' OR COALESCE({pagina}, '') <> '' OR {apertura} IS NOT NULL)
         ORDER BY v.titulo, f.id"), (empresa,))?;
    Ok(filas.into_iter().map(|(id, titulo, menu, pagina, modo, config)| {
        let modal = modo.as_deref() == Some("modal");
        let ajuste: Value = config.filter(|_| modal).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        AccesoPublicado {
            id,
            menu: menu.as_deref() == Some("true"),
            pagina: ajuste["pagina"].as_str().map(str::to_owned).or(pagina).unwrap_or_default(),
            boton: ajuste["boton"].as_str().filter(|s| !s.is_empty()).unwrap_or(&titulo).to_owned(),
            flotante: ajuste["posicion"] == "flotante",
            titulo,
            modal,
        }
    }).collect())
}

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(DISENO, get(disenador).post(crear))
        .route("/configuraciones/formularios-dinamicos/{id}/apertura", get(apertura::ver).post(apertura::guardar))
        .route("/configuraciones/formularios-dinamicos/crear", get(nuevo))
        .route("/configuraciones/formularios-dinamicos/objetos", get(objetos_de_datos))
        .route("/configuraciones/formularios-dinamicos/consulta", get(fuentes_sql).post(previsualizar_sql))
        .route("/configuraciones/formularios-dinamicos/predeterminados/{base}", get(formulario_predeterminado))
        .route("/configuraciones/formularios-dinamicos/predeterminados/{base}/opciones/{campo}", get(opciones_predeterminadas))
        .route(
            "/configuraciones/formularios-dinamicos/{id}",
            post(actualizar).put(actualizar),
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
        .route("/formularios-dinamicos/{id}/opciones/{campo}", get(opciones_publicadas))
        .route("/configuraciones/formularios-dinamicos/{id}/opciones/{campo}", get(opciones_borrador))
        .route("/formularios-dinamicos/{id}/respuestas", get(historial))
        .layer(DefaultBodyLimit::max(512 * 1024))
}

async fn opciones_publicadas(State(estado): State<Estado>, headers: HeaderMap, Path((id,campo)): Path<(u64,usize)>, Query(q): Query<HashMap<String,String>>) -> Response {
    buscar_opciones(estado, headers, id, campo, q, false).await
}

async fn opciones_borrador(State(estado): State<Estado>, headers: HeaderMap, Path((id,campo)): Path<(u64,usize)>, Query(q): Query<HashMap<String,String>>) -> Response {
    buscar_opciones(estado, headers, id, campo, q, true).await
}

async fn buscar_opciones(estado: Estado, headers: HeaderMap, id: u64, campo: usize, q: HashMap<String,String>, sandbox: bool) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(if sandbox { EDITOR } else { CATALOGO }), false, move |db, sesion| {
        let formulario = if sandbox { borrador(db, sesion.empresa, id, false)? } else { version(db, sesion.empresa, id)? };
        let campos = campos(&formulario)?;
        datos::autorizar(&campos, &sesion)?;
        let campo = campos.get(campo).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        opciones_sql(db, &sesion, campo, &q)
    }).await
}

fn opciones_sql(db: &mut Conexion, sesion: &Sesion, campo: &Value, q: &HashMap<String, String>) -> Result<Response, Error> {
    let termino = q.get("q").map(String::as_str).unwrap_or("");
    let pagina = q.get("page").and_then(|n| n.parse::<u64>().ok()).unwrap_or(1);
    let opciones = consultas::buscar(db, sesion.empresa, &sesion.cuenta, campo, termino, pagina)?;
    Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")], Json(opciones)).into_response())
}

async fn formulario_predeterminado(State(estado): State<Estado>, headers: HeaderMap, Path(clave): Path<String>, Query(query): Query<HashMap<String, String>>) -> Response {
    let filtros = listado::Filtros::leer(&query);
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), false, move |db, sesion| {
        let base = predeterminados::Base::desde(&clave).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !sesion.cuenta.permiso(base.permiso(), "actualizar") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        if let Some(id) = predeterminados::id_borrador(db, sesion.empresa, base)? {
            return Ok(axum::response::Redirect::to(&filtros.url(&format!("{DISENO}/{id}/editar"), None)).into_response());
        }
        Editor { id:None, revision:None, titulo:base.titulo(), modal:false, lienzo:base.plantilla(), error:None, guardado:false, filtros }.mostrar(db, &sesion)
    }).await
}

async fn opciones_predeterminadas(State(estado): State<Estado>, headers: HeaderMap, Path((clave, campo)): Path<(String,usize)>, Query(q): Query<HashMap<String,String>>) -> Response {
    let Some(base) = predeterminados::Base::desde(&clave) else { return StatusCode::NOT_FOUND.into_response(); };
    administracion::ejecutar(estado, headers, Acceso::Operativo(base.permiso(), "escribir"), false, move |db, sesion| {
        let revision = q.get("revision").and_then(|v| v.parse().ok()).ok_or(Error::Campo("revision", "Reabre el formulario."))?;
        let extension = predeterminados::cargar(db, sesion.empresa, base)?;
        opciones_sql(db, &sesion, extension.campo(campo, revision)?, &q)
    }).await
}

async fn objetos_de_datos(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(EDITOR), false, |db, sesion| {
        let mut respuesta = Json(objetos::explorar(db, &sesion)?).into_response();
        respuesta.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
        Ok(respuesta)
    }).await
}

async fn fuentes_sql(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), false, |_, sesion| {
        Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(consultas::fuentes(&sesion))).into_response())
    }).await
}

async fn previsualizar_sql(State(estado): State<Estado>, request: Request) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await { Ok(datos) => datos, Err(r) => return r };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), true, move |db, sesion| {
        let vista = consultas::vista_previa(db, &sesion, &datos)?;
        Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(vista)).into_response())
    }).await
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
    let filtros = listado::Filtros::leer(&query);
    let visita = headers.get("x-inertia").is_some_and(|v| v == "true");
    let version = headers.get("x-inertia-version").is_none_or(|v| v == listado::VERSION);
    administracion::ejecutar(estado, headers, Acceso::Lectura(EDITOR), false, move |db, sesion| {
        let activo = sesion.inertia_formularios;
        if visita && (!activo || !version) {
            return Ok(listado::recargar(&filtros));
        }
        let resultados = listado::consultar(db, &sesion, &filtros)?;
        if visita {
            return Ok(resultados.respuesta(&filtros));
        }
        let alta = if sesion.cuenta.permiso(EDITOR, "escribir") {
            format!(r#"<a class="btn btn-primary" data-fd-nuevo href="{}"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nuevo formulario</a>"#,
                e(&filtros.url(&format!("{DISENO}/crear"), None)))
        } else {
            String::new()
        };
        let mut html = encabezado("Diseñador de formularios", "bi-ui-checks-grid", "Formularios publicados", PUBLICADOS, &alta);
        if query.get("publicado").is_some_and(|estado| estado == "1") {
            html.push_str(r#"<p class="alert alert-success" role="status" data-fd-aviso data-workspace-menu-changed>Versión publicada.</p>"#);
        }
        if query.get("apertura").is_some_and(|valor| valor == "1") {
            html.push_str(r#"<p class="alert alert-success" role="status" data-fd-aviso>Apertura guardada. Si la ventana ya estaba abierta, actualízala para ver el cambio.</p>"#);
        }
        resultados.renderizar(&mut html, &filtros, activo);
        html.push_str(CIERRE_CONTENIDO);
        let mut respuesta = sesion.pagina(db, "Diseñador de formularios", EDITOR, &html)?;
        listado::cabeceras(&mut respuesta);
        Ok(respuesta)
    }).await
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Some(plantilla) = q.get("plantilla").cloned() {
        return administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), false, move |db, sesion| {
            let (titulo, lienzo) = biblioteca::iniciar(&sesion, &plantilla)?;
            Editor { id: None, revision: None, titulo: &titulo, modal: false, lienzo, error: None,
                guardado: false, filtros: listado::Filtros::leer(&q) }.mostrar(db, &sesion)
        }).await;
    }
    abrir_editor(estado, headers, None, false, listado::Filtros::leer(&q)).await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>, Query(q): Query<HashMap<String, String>>) -> Response {
    abrir_editor(estado, headers, Some(id), q.get("guardado").is_some_and(|valor| valor == "1"), listado::Filtros::leer(&q)).await
}

async fn abrir_editor(estado: Estado, headers: HeaderMap, id: Option<u64>, guardado: bool, filtros: listado::Filtros) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(EDITOR, "escribir"),
        false,
        move |db, sesion| {
            let formulario = id
                .map(|id| borrador(db, sesion.empresa, id, false))
                .transpose()?;
            let campos = formulario
                .as_ref()
                .map(campos)
                .transpose()?
                .unwrap_or_default();
            let titulo = formulario
                .as_ref()
                .map_or("", |documento| documento.2.as_str());
            let revision = formulario.as_ref().map(|documento| documento.1);
            predeterminados::autorizar_diseno(&campos, &sesion)?;
            datos::autorizar(&campos, &sesion)?;
            Editor {
                id,
                revision,
                titulo,
                modal: es_modal(&campos),
                lienzo: lienzo::estado(&campos),
                error: None,
                guardado,
                filtros,
            }
            .mostrar(db, &sesion)
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, request: Request) -> Response {
    guardar(estado, headers, None, listado::Filtros::leer(&q), request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    guardar(estado, headers, Some(id), listado::Filtros::leer(&q), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    filtros: listado::Filtros,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "escribir"), true, move |db, sesion| {
        let validado = texto(&datos["titulo"], 120)
            .ok_or_else(|| Error::CampoDetallado("titulo".into(), "Indica un nombre de hasta 120 caracteres.".into()))
            .and_then(|titulo| {
                let campos = validar_campos(&datos)?;
                let esquema = campos.as_array().ok_or(Error::Base)?;
                datos::autorizar(esquema, &sesion)?;
                predeterminados::autorizar_diseno(esquema, &sesion)?;
                Ok((titulo, campos))
            });
        let (titulo, campos, base) = match validado {
            Ok((titulo, campos)) => (titulo, campos.to_string(), predeterminados::base_de(campos.as_array().ok_or(Error::Base)?)),
            Err(error @ (Error::CampoDetallado(..) | Error::Campo(..))) if !sesion.json => {
                let mensaje = match error { Error::CampoDetallado(_, mensaje) => mensaje, Error::Campo(_, mensaje) => mensaje.into(), _ => unreachable!() };
                let revision_enviada = entero(&datos["revision"]);
                if let Some(id) = id {
                    let formulario = borrador(db, sesion.empresa, id, false)?;
                    revision(&datos["revision"], formulario.1)?;
                }
                let campos = campos_enviados(&datos).into_iter().take(MAX_CAMPOS)
                    .map(|(_, campo)| campo).collect::<Vec<_>>();
                return Editor { id, revision: revision_enviada, titulo: datos["titulo"].as_str().unwrap_or(""),
                    modal: seleccion_modal(&datos), lienzo: lienzo::entrada(&datos).unwrap_or_else(|| lienzo::estado(&campos)),
                    error: Some(&mensaje), guardado: false, filtros }.mostrar(db, &sesion);
            }
            Err(error) => return Err(error),
        };
        let (id, revision_actual) = db.escritura(|db| -> Result<(u64, u64), Error> {
            if let Some(id) = id {
                let formulario = borrador(db, sesion.empresa, id, true)?;
                revision(&datos["revision"], formulario.1)?;
                let anterior = self::campos(&formulario)?;
                if predeterminados::base_de(&anterior) != base {
                    return Err(Error::Conflicto("El formulario ya tiene un destino predeterminado."));
                }
                let campos = if let Some(ajuste) = anterior.first().and_then(|c| c.get("apertura_modal")) {
                    let mut nuevos: Value = serde_json::from_str(&campos).map_err(|_| Error::Base)?;
                    nuevos[0]["apertura_modal"] = ajuste.clone();
                    nuevos.to_string()
                } else {
                    campos.clone()
                };
                db.exec_drop("UPDATE formularios_dinamicos SET titulo = ?, campos = ?, revision = revision + 1, revision_probada = NULL, probado_por = NULL, updated_at = CURRENT_TIMESTAMP WHERE id_empresa = ? AND id = ?", (titulo, &campos, sesion.empresa, id))?;
                return Ok((id, formulario.1 + 1));
            }
            if let Some(base) = base {
                db.exec_first::<u64,_>("SELECT id FROM erp_empresas WHERE id=? FOR UPDATE", (sesion.empresa,))?.ok_or(Error::Base)?;
                if predeterminados::id_borrador(db, sesion.empresa, base)?.is_some() {
                    return Err(Error::Conflicto("Ya existe un borrador de este formulario. Ábrelo desde Formularios predeterminados."));
                }
            }
            let sql = "INSERT INTO formularios_dinamicos (id_empresa, titulo, campos, created_at, updated_at) VALUES (?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)";
            let parametros = (sesion.empresa, titulo, &campos);
            if matches!(db, Conexion::Maria(_)) {
                db.exec_drop(sql, parametros)?;
                return db.exec_first("SELECT id, revision FROM formularios_dinamicos WHERE id = LAST_INSERT_ID() AND id_empresa = ?", (sesion.empresa,))?.ok_or(Error::Base);
            }
            db.exec_first(format!("{sql} RETURNING id, revision"), parametros)?.ok_or(Error::Base)
        })?;
        if sesion.json && sesion.inertia_formularios {
            return Ok(respuesta_borrador(id, revision_actual, &filtros, sesion.cuenta.permiso(EDITOR, "leer")));
        }
        let destino = if datos["siguiente"] == "probar" && sesion.cuenta.permiso(EDITOR, "leer") {
            filtros.url(&format!("{DISENO}/{id}/sandbox"), None)
        } else {
            filtros.url(&format!("{DISENO}/{id}/editar"), Some("guardado=1"))
        };
        Ok(sesion.resultado(&destino, "Borrador guardado.", false))
    }).await
}

fn respuesta_borrador(id: u64, revision: u64, filtros: &listado::Filtros, lectura: bool) -> Response {
    let base = format!("{DISENO}/{id}");
    Json(json!({
        "message": "Borrador guardado.",
        "revision": revision,
        "accion": filtros.url(&base, None),
        "editar": filtros.url(&format!("{base}/editar"), None),
        "sandbox": lectura.then(|| filtros.url(&format!("{base}/sandbox"), None))
    })).into_response()
}

async fn sandbox(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    ejecucion(estado, headers, id, Some(listado::Filtros::leer(&q))).await
}

async fn abrir(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    ejecucion(estado, headers, id, None).await
}

async fn ejecucion(estado: Estado, headers: HeaderMap, id: u64, filtros: Option<listado::Filtros>) -> Response {
    let sandbox = filtros.is_some();
    let menu = if sandbox { EDITOR } else { CATALOGO };
    administracion::ejecutar(estado, headers, Acceso::Lectura(menu), false, move |db, sesion| {
        let documento = if sandbox { borrador(db, sesion.empresa, id, false)? } else { version(db, sesion.empresa, id)? };
        let mut campos = campos(&documento)?;
        if sandbox { predeterminados::autorizar_diseno(&campos, &sesion)?; }
        else if predeterminados::base_de(&campos).is_some() { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let destino = if sandbox { DISENO } else { PUBLICADOS };
        let volver = filtros.as_ref().map_or_else(|| destino.to_owned(), |f| f.url(destino, None));
        let accion = filtros.as_ref().map_or_else(|| format!("{PUBLICADOS}/{id}"), |f| f.url(&format!("{DISENO}/{id}/sandbox"), None));
        let mut acciones = String::new();
        if let Some(filtros) = &filtros {
            if sesion.cuenta.permiso(EDITOR, "escribir") {
                write!(acciones, r#"<a class="btn btn-outline-primary" href="{}">Editar borrador</a>"#,
                    e(&filtros.url(&format!("{DISENO}/{id}/editar"), None))).unwrap();
            }
            if documento.4 == Some(documento.1) && sesion.cuenta.permiso(EDITOR, "actualizar") {
                let publicada: Option<u64> = db.exec_first("SELECT id FROM formularios_versiones WHERE id_formulario=? AND revision=?", (id, documento.1))?;
                if publicada.is_none() {
                    listado::publicar(&mut acciones, id, documento.1, filtros);
                }
            }
        }
        if !sandbox && es_modal(&campos) && sesion.cuenta.permiso(EDITOR, "actualizar") && sesion.cuenta.permiso(EDITOR, "leer") {
            write!(acciones, r#"<a class="btn btn-outline-primary" href="{DISENO}/{id}/apertura">Configurar apertura</a>"#).unwrap();
        }
        let mut html = encabezado(&documento.2, if sandbox { "bi-ui-checks-grid" } else { "bi-card-checklist" }, "Volver al listado", &volver, &acciones);
        if sandbox {
            html.push_str(r#"<div class="alert alert-warning">Sandbox. Usa datos ficticios.</div>"#);
            if documento.4 == Some(documento.1) {
                html.push_str(r#"<div class="alert alert-success" role="status">Prueba superada. Esta revisión está lista para publicar.</div>"#);
            }
        }
        datos::autorizar(&campos, &sesion)?;
        datos::cargar_catalogos(db, &sesion, &mut campos)?;
        for (indice, campo) in campos.iter_mut().enumerate().filter(|(_, campo)| consultas::remoto(campo)) {
            campo["url_busqueda"] = json!(format!("{destino}/{id}/opciones/{indice}"));
        }
        let modal = es_modal(&campos).then(|| format!(r#"data-formulario-modal="{}""#, e(&documento.2))).unwrap_or_default();
        let puede_enviar = sesion.cuenta.permiso(menu, "escribir");
        write!(html, r#"<form class="card" {modal} data-formulario-ejecucion method="post" action="{}"><div class="card-body"><p>Revisión {}</p><input type="hidden" name="revision" value="{}">"#, e(&accion), documento.1, documento.1).unwrap();
        if !sandbox && es_modal(&campos) && !acciones.is_empty() {
            write!(html, r#"<a class="btn btn-sm btn-outline-secondary mb-3" data-fd-configurar href="{DISENO}/{id}/apertura">Configurar apertura</a>"#).unwrap();
        }
        if let Some(destino) = datos::destino(datos::operacion(&campos)) {
            let modo = if sandbox { "Operación simulada" } else { "Destino del envío" };
            let etiqueta = destino.etiqueta;
            write!(html, r#"<p class="alert alert-info">{modo} · {etiqueta}</p>"#).unwrap();
        }
        if let Some(archivos) = campos.first().and_then(|campo| campo["lienzo"]["codigo"]["archivos"].as_array()) {
            let reglas: Vec<_> = archivos.iter().flat_map(|archivo| archivo["acciones"].as_array().into_iter().flatten()).collect();
            if !reglas.is_empty() {
                write!(html, r#"<input type="hidden" data-formulario-reglas value="{}">"#, e(&json!(reglas).to_string())).unwrap();
            }
        }
        if !sandbox {
            let mut aleatorio = [0u8; 32];
            getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
            write!(html, r#"<input type="hidden" name="clave" value="{:x}">"#, Sha256::digest(aleatorio)).unwrap();
        }
        let deshabilitado = if puede_enviar { "" } else { "disabled" };
        write!(html, r#"<fieldset {deshabilitado}><legend class="visually-hidden">Campos del formulario</legend>"#).unwrap();
        let boton_personalizado = if sandbox && predeterminados::solo_diseno(&campos)
            && campos[0]["lienzo"]["elementos"].as_array().is_some_and(Vec::is_empty) {
            html.push_str(r#"<p class="text-body-secondary mb-0">Esta revisión no incluye componentes adicionales.</p>"#);
            false
        } else {
            lienzo::renderizar(&mut html, &campos, destino)
        };
        html.push_str(r#"</fieldset><p class="alert alert-info mt-3 mb-0" role="status" data-formulario-aviso hidden></p></div>"#);
        if puede_enviar && !boton_personalizado {
            write!(html, r#"<div class="card-footer text-end"><button class="btn btn-primary">{}</button></div>"#, if sandbox { "Validar prueba" } else { "Enviar respuesta" }).unwrap();
        }
        html.push_str("</form>");
        html.push_str(RECURSOS_EDITOR);
        if campos.first().is_some_and(|campo| campo.get("lienzo").is_some()) {
            html.push_str(ESTILOS_LIENZO);
        }
        html.push_str(CIERRE_CONTENIDO);
        if sesion.inertia_formularios && puede_enviar {
            piloto::montar_ejecucion(&mut html, sandbox, documento.1, &volver);
        }
        let activa = if sandbox { EDITOR.to_owned() } else { clave_publicada(id) };
        sesion.pagina(db, &documento.2, &activa, &html)
    }).await
}

async fn probar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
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
            let mut campos = campos(&formulario)?;
            predeterminados::autorizar_diseno(&campos, &sesion)?;
            datos::autorizar(&campos, &sesion)?;
            datos::validar_vinculos_completos(&campos)?;
            datos::cargar_catalogos(db, &sesion, &mut campos)?;
            consultas::recuperar(db, sesion.empresa, &sesion.cuenta, &mut campos, &datos["respuestas"])?;
            let respuestas = validar_respuestas(&datos["respuestas"], &campos)?;
            datos::validar_destino(&campos, &respuestas)?;
            db.exec_drop("UPDATE formularios_dinamicos SET revision_probada = revision, probado_por = ? WHERE id_empresa = ? AND id = ?", (sesion.cuenta.usuario.id, sesion.empresa, id))?;
            Ok(())
        })?;
        let filtros = listado::Filtros::leer(&q);
        if sesion.inertia_formularios && sesion.json {
            let mut acciones = String::new();
            if sesion.cuenta.permiso(EDITOR, "actualizar") {
                let documento = borrador(db, sesion.empresa, id, false)?;
                let publicada: Option<u64> = db.exec_first("SELECT id FROM formularios_versiones WHERE id_formulario=? AND revision=?", (id, documento.1))?;
                if publicada.is_none() && entero(&datos["revision"]) == Some(documento.1) && documento.4 == Some(documento.1) {
                    listado::publicar(&mut acciones, id, documento.1, &filtros);
                }
            }
            return Ok(Json(json!({"message":"Prueba superada.", "acciones":acciones})).into_response());
        }
        Ok(sesion.resultado(&filtros.url(&format!("{DISENO}/{id}/sandbox"), None), "Prueba superada.", false))
    }).await
}

async fn publicar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Permiso(EDITOR, "actualizar"), true, move |db, sesion| {
        db.escritura(|db| -> Result<(), Error> {
            let documento = borrador(db, sesion.empresa, id, true)?;
            let esquema = campos(&documento)?;
            predeterminados::autorizar_diseno(&esquema, &sesion)?;
            if predeterminados::base_de(&esquema).is_some() {
                db.exec_first::<u64,_>("SELECT id FROM erp_empresas WHERE id=? FOR UPDATE", (sesion.empresa,))?.ok_or(Error::Base)?;
            }
            datos::autorizar(&esquema, &sesion)?;
            datos::validar_vinculos_completos(&esquema)?;
            let (_, rev, titulo, _, probada) = documento;
            revision(&datos["revision"], rev)?;
            if probada != Some(rev) {
                return Err(Error::Conflicto("Prueba la revisión actual en el sandbox antes de publicarla."));
            }
            let publicada: Option<u64> = db.exec_first("SELECT id FROM formularios_versiones WHERE id_formulario = ? AND revision = ?", (id, rev))?;
            if publicada.is_none() {
                let mut version = esquema;
                if let Some(objeto) = version.first_mut().and_then(Value::as_object_mut) {
                    objeto.remove("apertura_modal");
                }
                let campos = serde_json::to_string(&version).map_err(|_| Error::Base)?;
                db.exec_drop("INSERT INTO formularios_versiones (id_formulario, revision, titulo, campos, publicado_por, publicado_at) VALUES (?, ?, ?, ?, ?, CURRENT_TIMESTAMP)", (id, rev, titulo, campos, sesion.cuenta.usuario.id))?;
            }
            Ok(())
        })?;
        Ok(sesion.resultado(&listado::Filtros::leer(&q).url(DISENO, Some("publicado=1")), "Versión publicada.", true))
    }).await
}

async fn catalogo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let visita = headers.get("x-inertia").is_some_and(|v| v == "true");
    let version = headers.get("x-inertia-version").is_none_or(|v| v == listado::VERSION);
    administracion::ejecutar(estado, headers, Acceso::Lectura(CATALOGO), false, move |db, sesion| {
        let pagina = pagina(&query);
        let url = piloto::url_catalogo(pagina);
        if visita && (!sesion.inertia_formularios || !version) {
            return Ok(piloto::recargar(url));
        }
        let exclusion = predeterminados::exclusion(db, "v");
        let filas: Vec<(u64, String, u64)> = db.exec(
            format!("SELECT f.id, v.titulo, v.revision FROM formularios_dinamicos f JOIN formularios_versiones v ON v.id_formulario = f.id
             WHERE f.id_empresa = ?{exclusion} AND v.revision = (SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario = f.id)
             ORDER BY v.titulo, f.id LIMIT 21 OFFSET ?"), (sesion.empresa, pagina * 20))?;
        let mut html = encabezado("Formularios publicados", "bi-card-checklist", "Diseñador de formularios", DISENO, "");
        if query.get("guardado").is_some_and(|estado| estado == "1") {
            html.push_str(r#"<div class="alert alert-success" role="status">Respuesta registrada.</div>"#);
        }
        let inicio = html.len();
        html.push_str(r#"<section class="card clientes-directorio overflow-hidden"><ul class="list-group list-group-flush">"#);
        let mut integrados = 0;
        if pagina == 0 {
            let base_sql = predeterminados::columna_base(db,"v");
            let bases:Vec<(u64,String,u64,String)> = db.exec(format!("SELECT f.id,v.titulo,v.revision,{base_sql}
                FROM formularios_dinamicos f JOIN formularios_versiones v ON v.id_formulario=f.id
                WHERE f.id_empresa=? AND COALESCE({base_sql},'') <> ''
                AND v.revision=(SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario=f.id)
                ORDER BY v.titulo,f.id"),(sesion.empresa,))?;
            for (id,titulo,rev,clave) in bases {
                let Some(base)=predeterminados::Base::desde(&clave) else { continue; };
                let abrir=sesion.cuenta.permiso(base.permiso(),"escribir");
                let editar=sesion.cuenta.permiso(base.permiso(),"actualizar") && sesion.cuenta.permiso(EDITOR,"leer") && sesion.cuenta.permiso(EDITOR,"escribir");
                if !abrir && !editar {continue;}
                integrados+=1;
                write!(html,r#"<li class="list-group-item d-flex flex-wrap justify-content-between gap-2"><span>{} · Versión {rev}<small class="d-block text-body-secondary">{}</small></span><div class="d-flex gap-2">"#,e(&titulo),e(base.titulo())).unwrap();
                if abrir && let Some(ruta)=base.ruta() {
                    write!(html,r#"<a class="btn btn-outline-primary btn-sm" href="{ruta}">Abrir en el módulo</a>"#).unwrap();
                }
                if editar {
                    write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{DISENO}/{id}/editar">Editar en el diseñador</a>"#).unwrap();
                }
                html.push_str("</div></li>");
            }
        }
        if filas.is_empty() && integrados == 0 {
            html.push_str(r#"<li class="list-group-item clientes-vacio text-center text-body-secondary">Aún no hay formularios publicados.</li>"#);
        }
        for (id, titulo, rev) in filas.iter().take(20) {
            write!(html, r#"<li class="list-group-item d-flex flex-wrap justify-content-between gap-2"><span>{} · Versión {rev}</span><div class="d-flex gap-2"><a class="btn btn-outline-primary btn-sm" href="{PUBLICADOS}/{id}">Abrir formulario</a>"#, e(titulo)).unwrap();
            if sesion.cuenta.permiso(EDITOR, "leer") && sesion.cuenta.permiso(EDITOR, "escribir") {
                write!(html, r#"<a class="btn btn-outline-secondary btn-sm" href="{DISENO}/{id}/editar">Editar en el diseñador</a>"#).unwrap();
            }
            if sesion.cuenta.permiso(CATALOGO, "actualizar") {
                write!(html, r#"<a class="btn btn-outline-secondary btn-sm" href="{PUBLICADOS}/{id}/respuestas">Ver respuestas</a>"#).unwrap();
            }
            html.push_str("</div></li>");
        }
        html.push_str("</ul></section>");
        if sesion.inertia_formularios {
            let contenido = html.split_off(inicio);
            let props = piloto::catalogo(pagina, filas.len(), &contenido);
            if visita {
                return Ok(piloto::respuesta("Publicados", url, props));
            }
            piloto::montar(&mut html, "Publicados", props);
            html.push_str(r#"<div data-fd-original>"#);
            html.push_str(&contenido);
        }
        navegacion(&mut html, PUBLICADOS, pagina, filas.len());
        if sesion.inertia_formularios {
            html.push_str("</div>");
        }
        html.push_str(CIERRE_CONTENIDO);
        let mut respuesta = sesion.pagina(db, "Formularios publicados", CATALOGO, &html)?;
        listado::cabeceras(&mut respuesta);
        Ok(respuesta)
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
            let mut campos = campos(&documento)?;
            if predeterminados::base_de(&campos).is_some() { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
            datos::autorizar(&campos, &sesion)?;
            let actor = sesion.cuenta.usuario.id;
            let clave = format!("{:x}", Sha256::digest(format!("{}:{actor}:{token}", documento.0)));
            let existente: Option<u64> = db.exec_first("SELECT id FROM formularios_respuestas WHERE clave = ?", (&clave,))?;
            if existente.is_none() {
                datos::cargar_catalogos(db, &sesion, &mut campos)?;
                consultas::recuperar(db, sesion.empresa, &sesion.cuenta, &mut campos, &datos["respuestas"])?;
                let respuestas = validar_respuestas(&datos["respuestas"], &campos)?;
                datos::escribir_destino(db, &sesion, &campos, &respuestas)?;
                let respuestas = datos::vincular(&campos, respuestas);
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
        let mut html = encabezado(&titulo, "bi-card-checklist", "Volver a formularios publicados", PUBLICADOS, "");
        if sesion.inertia_formularios && !filas.is_empty() {
            piloto::montar(&mut html, "Historial", json!({}));
        }
        if filas.is_empty() {
            html.push_str(r#"<div class="card card-body">Aún no hay respuestas.</div>"#);
        }
        for (fecha, contenido, rev, esquema) in filas.iter().take(20) {
            let campos: Vec<Value> = serde_json::from_str(esquema).map_err(|_| Error::Base)?;
            let contenido = cifrado.as_ref().ok_or(Error::Base)?.abrir(contenido).map_err(|_| Error::Base)?;
            write!(html, r#"<details class="card mb-2" data-fd-respuesta><summary class="card-header">{} · Versión {rev}</summary><dl class="card-body mb-0">"#, e(fecha)).unwrap();
            for (indice, campo) in campos.iter().enumerate() {
                let respuesta = datos::respuesta_visible(&contenido, indice, campo);
                write!(html, r#"<dt>{}</dt><dd class="text-break">{}</dd>"#, e(campo["etiqueta"].as_str().unwrap_or("")), e(&respuesta)).unwrap();
            }
            html.push_str("</dl></details>");
        }
        navegacion(&mut html, &format!("{PUBLICADOS}/{id}/respuestas"), pagina, filas.len());
        html.push_str(CIERRE_CONTENIDO);
        sesion.pagina(db, &titulo, CATALOGO, &html)
    }).await
}

const CIERRE_CONTENIDO: &str = "</div></div>";

struct Editor<'a> {
    id: Option<u64>,
    revision: Option<u64>,
    titulo: &'a str,
    modal: bool,
    lienzo: Value,
    error: Option<&'a str>,
    guardado: bool,
    filtros: listado::Filtros,
}

fn plantillas_iniciales() -> Value {
    json!([
        {"titulo":"Solicitud de insumos","icono":"box-seam","elementos":[
            {"tipo":"texto","etiqueta":"Solicitante","ancho":6,"requerido":true},
            {"tipo":"texto","etiqueta":"Área solicitante","ancho":6,"requerido":true},
            {"tipo":"texto","etiqueta":"Insumo y presentación","ancho":8,"requerido":true},
            {"tipo":"numero","etiqueta":"Cantidad solicitada","ancho":4,"requerido":true},
            {"tipo":"fecha","etiqueta":"Fecha requerida","ancho":6,"requerido":true},
            {"tipo":"opciones","etiqueta":"Prioridad","ancho":6,"opciones":["Normal","Urgente"],"requerido":true},
            {"tipo":"parrafo","etiqueta":"Justificación","ancho":12}
        ]},
        {"titulo":"Reporte de incidencia","icono":"tools","elementos":[
            {"tipo":"texto","etiqueta":"Área o ubicación","ancho":6,"requerido":true},
            {"tipo":"fecha","etiqueta":"Fecha de la incidencia","ancho":6,"requerido":true},
            {"tipo":"opciones","etiqueta":"Categoría","ancho":6,"opciones":["Equipos","Instalaciones","Sistemas","Otra"],"requerido":true},
            {"tipo":"correo","etiqueta":"Correo de contacto","ancho":6},
            {"tipo":"parrafo","etiqueta":"¿Qué ocurrió?","ancho":12,"requerido":true},
            {"tipo":"parrafo","etiqueta":"Acciones realizadas","ancho":12}
        ]},
        {"titulo":"Encuesta de satisfacción","icono":"chat-square-heart","elementos":[
            {"tipo":"texto","etiqueta":"Servicio recibido","ancho":12,"requerido":true},
            {"tipo":"radio","etiqueta":"¿Cómo califica la atención?","opciones":["Muy buena","Buena","Regular","Mala"],"ancho":12,"requerido":true},
            {"tipo":"parrafo","etiqueta":"¿Qué podríamos mejorar?","ancho":12}
        ]}
    ])
}

impl Editor<'_> {
    fn mostrar(&self, db: &mut Conexion, sesion: &Sesion) -> Result<Response, Error> {
        let predeterminado = predeterminados::Base::desde(self.lienzo["base"].as_str().unwrap_or(""));
        if predeterminado.is_some_and(|base| !sesion.cuenta.permiso(base.permiso(), "actualizar")) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let titulo = if !self.titulo.trim().is_empty() {
            self.titulo
        } else if self.id.is_some() {
            "Editar borrador"
        } else {
            "Nuevo formulario"
        };
        let sandbox = self.id.map_or_else(String::new, |id| format!(
            r#"<a class="btn btn-outline-primary" href="{}">Abrir sandbox</a>"#,
            e(&self.filtros.url(&format!("{DISENO}/{id}/sandbox"), None))
        ));
        let mut html = encabezado(
            titulo,
            "bi-ui-checks-grid",
            "Volver al listado",
            &self.filtros.url(DISENO, None),
            &sandbox,
        );
        if let Some(error) = self.error {
            write!(
                html,
                r#"<div class="alert alert-danger" role="alert" data-aitrol-mensaje="error">{}</div>"#,
                e(error)
            )
            .unwrap();
        } else if self.guardado {
            html.push_str(r#"<div class="alert alert-success" role="status" data-aitrol-mensaje="success">Borrador guardado.</div>"#);
        }
        let ruta = self.id.map_or_else(|| DISENO.to_owned(), |id| format!("{DISENO}/{id}"));
        let accion = self.filtros.url(&ruta, None);
        write!(html, r#"<form class="card clientes-directorio" data-formulario-visual method="post" action="{}">"#, e(&accion)).unwrap();
        if let Some(revision) = self.revision {
            write!(
                html,
                r#"<div class="card-header d-flex gap-2 align-items-center"><span class="fw-semibold">Editar borrador</span>
                <span class="badge text-bg-secondary">Revisión {revision}</span></div>
                <input type="hidden" name="revision" value="{revision}">"#
            )
            .unwrap();
        }
        html.push_str(r#"<div class="card-body">"#);
        let (pagina, modal) = if self.modal {
            ("", "selected")
        } else {
            ("selected", "")
        };
        let presentacion = if predeterminado.is_some() { "disabled" } else { "" };
        write!(html, r#"<div class="row g-3 mb-3">
            <div class="col-md-8"><label class="form-label" for="formulario-titulo">Nombre del formulario</label><input class="form-control disable-adminlte-validations" id="formulario-titulo" name="titulo" required maxlength="120" value="{}" aria-describedby="formulario-titulo-error"><div class="invalid-feedback" id="formulario-titulo-error">Escribe el nombre del formulario.</div></div>
            <div class="col-md-4"><label class="form-label" for="formulario-presentacion">Presentación</label><select class="form-select" id="formulario-presentacion" name="presentacion" {presentacion}><option value="pagina" {pagina}>Página</option><option value="modal" {modal}>Ventana modal</option></select></div>
            </div>"#, e(self.titulo)).unwrap();
        if let Some(base) = predeterminado {
            let (hoy, anio) = crate::modulos::panel::infraestructura::fecha(db)?;
            let periodo = sesion.periodo_con_anio(anio);
            let original = base.vista_previa(&hoy, periodo, &self.lienzo, &sesion.cuenta);
            write!(html, r#"<details class="card mb-3" open><summary class="card-header fw-semibold">Formulario original</summary>
                <iframe class="fd-vista-original" title="Vista del formulario original" sandbox loading="lazy" srcdoc="{}"></iframe></details>
                <template data-lienzo-zonas>"#, e(&original)).unwrap();
            for (clave, etiqueta) in base.zonas() {
                write!(html, r#"<option value="{clave}">{}</option>"#, e(etiqueta)).unwrap();
            }
            html.push_str(r#"</template><p class="small text-body-secondary">Elige una zona y coloca los componentes en el lienzo. Ajusta su tamaño con las asas o desde Propiedades.</p>"#);
        }
        if self.id.is_none() && predeterminado.is_none() && self.error.is_none() && self.titulo.is_empty() {
            html.push_str(r#"<section class="fd-inicio" data-fd-inicio hidden><strong>Empieza con una plantilla o añade campos al lienzo vacío</strong>
                <div class="d-flex flex-wrap gap-2 my-2">"#);
            for plantilla in plantillas_iniciales().as_array().unwrap() {
                write!(html, r#"<button type="button" class="btn btn-outline-primary btn-sm" data-fd-plantilla="{}"><i class="bi bi-{} me-2" aria-hidden="true"></i>{}</button>"#,
                    e(&plantilla.to_string()), plantilla["icono"].as_str().unwrap(), e(plantilla["titulo"].as_str().unwrap())).unwrap();
            }
            html.push_str(r#"</div><small>Estas plantillas registran respuestas. No generan movimientos de inventario ni órdenes de trabajo.</small></section>"#);
        }
        if self.id.is_none() && predeterminado.is_none() && !self.titulo.is_empty() && self.error.is_none() {
            let mensaje = if self.lienzo["operacion"].as_str().is_some_and(|v| !v.is_empty()) {
                "Plantilla vinculada. El sandbox simula la operación. Al enviar el formulario publicado se actualizará el catálogo correspondiente."
            } else {
                "Copia independiente para registrar respuestas. El formulario original y sus operaciones se conservan."
            };
            write!(html, r#"<p class="alert alert-info">{mensaje}</p>"#).unwrap();
        }
        html.push_str(r#"<div class="fd-edicion d-flex flex-wrap align-items-center gap-2 mb-2">
            <button type="button" class="btn btn-sm btn-outline-secondary" data-fd-deshacer disabled><i class="bi bi-arrow-counterclockwise"></i> Deshacer</button>
            <button type="button" class="btn btn-sm btn-outline-secondary" data-fd-rehacer disabled><i class="bi bi-arrow-clockwise"></i> Rehacer</button>
            <span class="small me-auto" data-fd-resumen role="status"></span>"#);
        if sesion.cuenta.permiso(EDITOR, "leer") {
            html.push_str(r#"<button type="submit" name="siguiente" value="probar" class="btn btn-sm btn-outline-primary" data-fd-probar disabled>Guardar y probar</button>"#);
        }
        html.push_str(r#"</div>"#);
        lienzo::herramientas(&mut html, &self.lienzo);
        html.push_str(r#"</div><div class="card-footer d-flex flex-wrap gap-2 align-items-center justify-content-between"><small>Guarda el borrador y valida una respuesta de prueba antes de publicar.</small><button class="btn btn-primary" type="submit" data-lienzo-guardar disabled>Guardar borrador</button></div></form>"#);
        html.push_str(ESTILOS_LIENZO);
        html.push_str(RECURSOS_EDITOR);
        html.push_str(RECURSOS_LIENZO);
        if sesion.inertia_formularios {
            piloto::montar(&mut html, "Editor", json!({"revision": self.revision}));
        }
        html.push_str(CIERRE_CONTENIDO);
        let mut respuesta = sesion.pagina(db, titulo, EDITOR, &html)?;
        if self.error.is_some() {
            *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
        }
        Ok(respuesta)
    }
}

fn seleccion_modal(datos: &Value) -> bool {
    datos["presentacion"].as_str() == Some("modal")
}

fn es_modal(campos: &[Value]) -> bool {
    campos.first().is_some_and(seleccion_modal)
}

fn encabezado(titulo: &str, icono: &str, etiqueta: &str, destino: &str, accion: &str) -> String {
    format!(
        r#"<header class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-wrap justify-content-between align-items-center gap-3">
            <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
                <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
                <div class="text-break"><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">Configuración</p></div>
            </div>
            <div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-secondary" href="{}">{etiqueta}</a>{accion}</div>
        </div>
        </header><div class="app-content pb-3"><div class="container-fluid">"#,
        e(titulo), e(destino)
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

fn campo_ejecucion(html: &mut String, indice: usize, campo: &Value) {
    campo_render(html, indice, campo, &format!("respuesta-{indice}"), &format!("respuestas[{indice}]"));
}

fn campo_render(html: &mut String, indice: usize, campo: &Value, id: &str, nombre: &str) {
    let id = e(id);
    let nombre = e(nombre);
    let requerido = if campo["requerido"].as_bool() == Some(true) {
        "required"
    } else {
        ""
    };
    let mut atributos = format!(r#"id="{id}" name="{nombre}" {requerido}"#);
    if let (Some(selector), Some(columna)) = (campo["valor_consulta"]["selector"].as_u64(), campo["valor_consulta"]["columna"].as_str()) {
        write!(atributos, r#" readonly data-formulario-origen-sql="{selector}" data-formulario-columna-sql="{}""#, e(columna)).unwrap();
    }
    let etiqueta = e(campo["etiqueta"].as_str().unwrap_or(""));
    let control = campo["control"].as_str().unwrap_or("");
    let ayuda = || {
        campo["ayuda"]
            .as_str()
            .filter(|valor| !valor.is_empty())
            .map(|valor| format!(r#"<p class="form-text fd-texto mb-0">{}</p>"#, e(valor)))
            .unwrap_or_default()
    };
    if control == "check" {
        write!(html, r#"<div class="form-check"><input class="form-check-input" type="checkbox" value="1" {atributos}><label class="form-check-label" for="{id}">{etiqueta}</label></div>"#).unwrap();
        html.push_str(&ayuda());
        return;
    }
    if control == "radio" {
        write!(
            html,
            r#"<fieldset><legend class="form-label fs-6 mb-1">{etiqueta}</legend>"#
        )
        .unwrap();
        for (i, opcion) in campo["opciones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .enumerate()
        {
            write!(html, r#"<div class="form-check"><input class="form-check-input" type="radio" id="{id}-{i}" name="{nombre}" value="{}" {requerido}><label class="form-check-label" for="{id}-{i}">{}</label></div>"#, e(opcion), e(opcion)).unwrap();
        }
        html.push_str("</fieldset>");
        html.push_str(&ayuda());
        return;
    }
    write!(
        html,
        r#"<label class="form-label" for="{id}">{etiqueta}</label>"#,
    )
    .unwrap();
    match campo["tipo"].as_str() {
        Some("parrafo") => write!(
            html,
            r#"<textarea class="form-control" {atributos} rows="3" maxlength="4000"></textarea>"#
        )
        .unwrap(),
        Some("opciones") => {
            if let Some(url) = campo["url_busqueda"].as_str() {
                write!(atributos, r#" data-select2-url="{}" data-select2-min="1" data-select2-placeholder="Escribe para buscar" data-formulario-sql-remoto"#, e(url)).unwrap();
            }
            if let Some(filas) = campo.get("filas_consulta").filter(|_| campo["consulta_sql"]["completar"].as_object().is_some_and(|c| !c.is_empty())) {
                write!(atributos, r#" data-formulario-filas-sql="{}""#, e(&filas.to_string())).unwrap();
            }
            write!(html, r#"<select class="form-select" data-select2-notificar data-formulario-indice-sql="{indice}" {atributos}><option value="">Selecciona una opción</option>"#).unwrap();
            for opcion in campo["opciones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let nombre = campo["etiquetas_catalogo"][opcion].as_str().unwrap_or(opcion);
                write!(html, r#"<option value="{}">{}</option>"#, e(opcion), e(nombre)).unwrap();
            }
            html.push_str("</select>");
            if !consultas::remoto(campo) && (campo["origen"].is_string() || campo["consulta_sql"].is_object()) && campo["opciones"].as_array().is_some_and(Vec::is_empty) {
                html.push_str(r#"<p class="form-text mb-0">Todavía no hay opciones disponibles para la empresa.</p>"#);
            }
        }
        tipo => {
            if let Some(longitud) = datos::longitud_mascara(campo) {
                write!(html, r#"<input class="form-control" {atributos} type="text" inputmode="numeric" maxlength="{longitud}" pattern="[0-9]{{{longitud}}}" data-formulario-digitos="{longitud}"><p class="form-text mb-0">Ingresa {longitud} dígitos.</p>"#).unwrap();
                html.push_str(&ayuda());
                return;
            }
            let formato = match tipo {
                Some("fecha") => r#"type="date""#,
                Some("numero") => r#"type="number" step="any" min="-1000000000" max="1000000000""#,
                _ => match control {
                    "correo" => r#"type="email" maxlength="250" autocomplete="email""#,
                    "telefono" => r#"type="tel" maxlength="30" autocomplete="tel""#,
                    "hora" => r#"type="time""#,
                    _ => r#"type="text" maxlength="250""#,
                },
            };
            write!(
                html,
                r#"<input class="form-control" {atributos} {formato}>"#
            )
            .unwrap();
        }
    }
    html.push_str(&ayuda());
}

fn texto(valor: &Value, limite: usize) -> Option<&str> {
    valor
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= limite)
}

fn campos_enviados(datos: &Value) -> Vec<(usize, Value)> {
    let mut campos = datos["etiqueta"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(clave, etiqueta)| {
            let indice = clave.parse::<usize>().ok()?;
            if indice.to_string() != *clave {
                return None;
            }
            Some((
                indice,
                json!({
                    "etiqueta": etiqueta,
                    "tipo": datos["tipo"][clave],
                    "requerido": datos["requerido"][clave].as_str() == Some("1"),
                    "opciones": datos["opciones"][clave],
                }),
            ))
        })
        .collect::<Vec<_>>();
    campos.sort_unstable_by_key(|(indice, _)| *indice);
    campos
}

fn validar_campos(datos: &Value) -> Result<Value, Error> {
    if datos.get("lienzo").is_some() {
        return lienzo::guardar(datos);
    }
    let error = || {
        Error::CampoDetallado(
            "campos".into(),
            format!(
                "Indica el nombre y el tipo de cada campo. Se permiten de 1 a {MAX_CAMPOS} campos."
            ),
        )
    };
    let etiquetas = datos["etiqueta"]
        .as_object()
        .filter(|mapa| (1..=MAX_CAMPOS).contains(&mapa.len()))
        .ok_or_else(error)?;
    let enviados = campos_enviados(datos);
    if enviados.len() != etiquetas.len() {
        return Err(error());
    }
    let mut campos = Vec::with_capacity(etiquetas.len());
    for (_, campo) in enviados {
        let etiqueta = texto(&campo["etiqueta"], 120).ok_or_else(error)?;
        let tipo = campo["tipo"]
            .as_str()
            .filter(|tipo| TIPOS.iter().any(|(clave, _)| clave == tipo))
            .ok_or_else(error)?;
        campos.push(validar_campo(
            etiqueta,
            tipo,
            campo["requerido"].as_bool() == Some(true),
            &campo["opciones"],
        )?);
    }
    if seleccion_modal(datos) {
        campos[0]["presentacion"] = json!("modal");
    }
    Ok(json!(campos))
}

fn validar_campo(
    etiqueta: &str,
    tipo: &str,
    requerido: bool,
    valor_opciones: &Value,
) -> Result<Value, Error> {
    let mut opciones = Vec::new();
    if tipo == "opciones" {
        let error_opciones = || {
            Error::CampoDetallado(
                "campos".into(),
                format!(
                    "En «{etiqueta}», usa de 2 a 30 opciones distintas de hasta 120 caracteres, una por línea."
                ),
            )
        };
        let lista = texto(valor_opciones, 2000).ok_or_else(error_opciones)?;
        for opcion in lista
            .lines()
            .map(str::trim)
            .filter(|opcion| !opcion.is_empty())
        {
            if !opciones.contains(&opcion) {
                opciones.push(opcion);
            }
        }
        if !(2..=30).contains(&opciones.len()) || opciones.iter().any(|s| s.chars().count() > 120) {
            return Err(error_opciones());
        }
    }
    Ok(json!({"etiqueta": etiqueta, "tipo": tipo, "requerido": requerido, "opciones": opciones}))
}

fn validar_respuestas(datos: &Value, campos: &[Value]) -> Result<Value, Error> {
    let mut respuestas = Vec::with_capacity(campos.len());
    let enviado = |indice: usize| datos.get(indice).or_else(|| datos.get(indice.to_string()))
        .and_then(Value::as_str).unwrap_or("").trim();
    for (indice, campo) in campos.iter().enumerate() {
        let valor = match (campo["valor_consulta"]["selector"].as_u64(), campo["valor_consulta"]["columna"].as_str()) {
            (Some(selector), Some(columna)) => campos.get(selector as usize).and_then(|c| c["filas_consulta"]
                [enviado(selector as usize)][columna].as_str()).unwrap_or("").trim(),
            _ => enviado(indice),
        };
        let valido = if valor.is_empty() {
            campo["requerido"].as_bool() != Some(true)
        } else if let Some(longitud) = datos::longitud_mascara(campo) {
            valor.len() == longitud && valor.bytes().all(|byte| byte.is_ascii_digit())
        } else if let Some(control) = campo["control"].as_str() {
            match control {
                "check" => {
                    valor == "1" || (valor == "0" && campo["requerido"].as_bool() != Some(true))
                }
                "hora" => valor.split_once(':').is_some_and(|(h, m)| {
                    h.len() == 2
                        && m.len() == 2
                        && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
                        && h < "24"
                        && m < "60"
                }),
                "correo" => {
                    valor.chars().count() <= 250
                        && !valor.chars().any(char::is_whitespace)
                        && valor.split_once('@').is_some_and(|(usuario, dominio)| {
                            !usuario.is_empty() && !dominio.is_empty() && !dominio.contains('@')
                        })
                }
                "telefono" => {
                    valor.len() <= 30
                        && valor.bytes().any(|b| b.is_ascii_digit())
                        && valor
                            .bytes()
                            .all(|b| b.is_ascii_digit() || b"+- ().".contains(&b))
                }
                "radio" => campo["opciones"].as_array().is_some_and(|opciones| {
                    opciones.iter().any(|opcion| opcion.as_str() == Some(valor))
                }),
                _ => false,
            }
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
        respuestas.push(if campo["control"].as_str() == Some("check") {
            Some(if valor == "1" { "1" } else { "0" })
        } else {
            (!valor.is_empty()).then_some(valor)
        });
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

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn plantillas_admiten_respuestas_validas_y_exigen_datos_obligatorios() {
        let ejemplos = [
            json!(["Ana", "Bodega", "Cajas", "5", "2026-12-17", "Normal", ""]),
            json!(["Oficina", "2026-12-17", "Equipos", "ana@example.org", "Sin señal", ""]),
            json!(["Recepción", "Buena", ""]),
        ];
        let plantillas = plantillas_iniciales();
        let lista = plantillas.as_array().unwrap();
        assert_eq!(lista.len(), ejemplos.len());
        for (plantilla, ejemplo) in lista.iter().zip(ejemplos) {
            let esquema = validar_campos(&json!({"lienzo": plantilla})).unwrap();
            let campos = esquema.as_array().unwrap();
            assert_eq!(campos.len(), ejemplo.as_array().unwrap().len());
            assert!(validar_respuestas(&ejemplo, campos).is_ok());
            assert!(validar_respuestas(&json!([]), campos).is_err());
            let mut html = String::new();
            lienzo::renderizar(&mut html, campos, PUBLICADOS);
            assert!(html.contains(campos[0]["etiqueta"].as_str().unwrap()));
        }
    }

    #[test]
    fn agrega_campos_en_orden_y_conserva_el_esquema_anterior() {
        let anterior = validar_campos(&json!({
            "etiqueta": {"0": "Nombre"},
            "tipo": {"0": "texto"},
            "requerido": {"0": "1"},
        }))
        .unwrap();
        let nuevo = validar_campos(&json!({
            "presentacion": "modal",
            "etiqueta": {"0": "Nombre", "10": "Fecha", "2": "Turno"},
            "tipo": {"0": "texto", "10": "fecha", "2": "opciones"},
            "requerido": {"0": "1", "2": "1"},
            "opciones": {"2": " Mañana \r\nTarde\r\nMañana"},
        }))
        .unwrap();
        assert!(!es_modal(anterior.as_array().unwrap()));
        assert!(es_modal(nuevo.as_array().unwrap()));
        assert_eq!(nuevo[1]["opciones"], json!(["Mañana", "Tarde"]));
        assert_eq!(nuevo[2]["etiqueta"], "Fecha");
        let respuesta = json!({"0": "Ana"});
        assert!(validar_respuestas(&respuesta, anterior.as_array().unwrap()).is_ok());
        assert!(validar_respuestas(&respuesta, nuevo.as_array().unwrap()).is_err());
        let completa = json!({"0": "Ana", "1": "Tarde", "2": "2026-12-10"});
        assert!(validar_respuestas(&completa, nuevo.as_array().unwrap()).is_ok());
    }

    #[test]
    fn conserva_las_opciones_escritas_si_el_campo_es_invalido() {
        let datos = json!({
            "lienzo": {"elementos": [{"tipo": "opciones", "etiqueta": "Turno", "opciones": ["<Mañana>", "<Mañana>"]}]},
        });
        assert!(validar_campos(&datos).is_err());
        let mut html = String::new();
        lienzo::herramientas(&mut html, &lienzo::entrada(&datos).unwrap());
        assert_eq!(html.matches("&lt;Mañana&gt;").count(), 2);
    }

    #[test]
    fn publica_componentes_y_guarda_solo_los_campos_de_respuesta() {
        let datos = json!({
            "lienzo": {
                "ancho": 850, "alto": 500, "menu": true, "pagina": "dashboard",
                "elementos": [
                    {"tipo":"panel","etiqueta":"Contacto","hijos":[
                        {"tipo":"correo","etiqueta":"Correo","requerido":true,"ancho":6},
                        {"tipo":"check","etiqueta":"Recibir novedades"}
                    ]},
                    {"tipo":"html","etiqueta":"Nota","contenido":"<script>prueba</script>"},
                    {"tipo":"boton","etiqueta":"Registrar","accion":"enviar"}
                ]
            }
        });
        let mut invalido = datos.clone();
        invalido["lienzo"]["pagina"] = json!("https://example.invalid");
        assert!(validar_campos(&invalido).is_err());

        let campos = validar_campos(&datos).unwrap();
        let campos = campos.as_array().unwrap();
        assert_eq!(campos.len(), 2);
        assert_eq!(campos[0]["tipo"], "texto");
        assert_eq!(lienzo::estado(campos)["ancho"], 850);
        assert!(validar_respuestas(&json!(["sin-arroba"]), campos).is_err());
        assert_eq!(
            validar_respuestas(&json!(["correo@prueba.invalid"]), campos).unwrap(),
            json!(["correo@prueba.invalid", "0"])
        );
        let mut html = String::new();
        assert!(lienzo::renderizar(&mut html, campos, PUBLICADOS));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("&lt;script&gt;prueba&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn valida_configuracion_avanzada_y_enmascara_el_historial() {
        let diseno = json!({"lienzo": {"elementos": [
            {"tipo":"texto","etiqueta":"Identificación","clave_dato":"documento","requerido":true,
                "mascara_captura":"identificacion","mascara_historial":"ultimos4"},
            {"tipo":"opciones","etiqueta":"Especialidad","clave_dato":"especialidad","origen":"especialidad"},
            {"tipo":"boton","etiqueta":"Ir al campo","accion":"enfocar","destino":"documento","color":"success","estilo_boton":"contorno"},
            {"tipo":"html","etiqueta":"Aviso","codigo_html":"<p class=\"text-primary\"><strong>Datos de prueba</strong></p>"},
        ]}});
        let esquema = validar_campos(&diseno).unwrap();
        let mut campos = esquema.as_array().unwrap().clone();
        campos[1]["opciones"] = json!(["41"]);
        campos[1]["etiquetas_catalogo"] = json!({"41":"Especialidad sintética"});

        assert!(validar_respuestas(&json!(["0123", "41"]), &campos).is_err());
        assert!(validar_respuestas(&json!(["0123456789", "42"]), &campos).is_err());
        let respuestas = validar_respuestas(&json!(["0123456789", "41"]), &campos).unwrap();
        let registro = datos::vincular(&campos, respuestas);
        assert_eq!(registro["datos"]["documento"], "0123456789");
        assert_eq!(registro["datos"]["especialidad"], "41");
        assert_eq!(datos::respuesta_visible(&registro, 0, &campos[0]), "••••6789");
        assert_eq!(datos::respuesta_visible(&registro, 1, &campos[1]), "Especialidad sintética");

        let mut html = String::new();
        assert!(!lienzo::renderizar(&mut html, &campos, PUBLICADOS));
        assert!(html.contains(r#"class="btn btn-outline-success" data-formulario-enfocar="documento""#));
        assert!(html.contains(r#"<option value="41">Especialidad sintética</option>"#));
        assert!(html.contains(r#"<p class="text-primary"><strong>Datos de prueba</strong></p>"#));

        let mut invalido = diseno.clone();
        invalido["lienzo"]["elementos"][3]["codigo_html"] = json!("<p onclick=\"prueba()\">Texto</p>");
        assert!(validar_campos(&invalido).is_err());
        let mut clave_duplicada = diseno;
        clave_duplicada["lienzo"]["elementos"][1]["clave_dato"] = json!("documento");
        assert!(validar_campos(&clave_duplicada).is_err());
    }

    #[test]
    fn conserva_la_posicion_libre_en_el_lienzo_y_los_paneles() {
        let mut diseno = json!({"lienzo": {"elementos": [
            {"tipo":"texto","etiqueta":"Nombre","posicion":{"x":24,"y":16}},
            {"tipo":"panel","etiqueta":"Acciones","hijos":[
                {"tipo":"boton","etiqueta":"Cancelar","accion":"volver","ancho":3,"posicion":{"x":160,"y":40}}
            ]},
        ]}});
        let campos = validar_campos(&diseno).unwrap();
        let campos = campos.as_array().unwrap();
        let estado = lienzo::estado(campos);
        assert_eq!(estado["elementos"][1]["hijos"][0]["posicion"], json!({"x":160,"y":40}));
        let mut html = String::new();
        assert!(!lienzo::renderizar(&mut html, campos, PUBLICADOS));
        assert_eq!(html.matches("fd-posicion-libre").count(), 2);
        assert!(html.contains("--fd-pos-x:24px;--fd-pos-y:16px"));
        assert!(html.contains("--fd-pos-x:160px;--fd-pos-y:40px"));
        diseno["lienzo"]["elementos"][0]["posicion"]["x"] = json!(-1);
        assert!(validar_campos(&diseno).is_err());
    }

    #[test]
    fn publica_la_plantilla_completa_con_controles_vinculados() {
        let mut datos = json!({"lienzo": {
            "operacion": "editar_especialidad",
            "elementos": [
                {"tipo":"texto","etiqueta":"Nuevo nombre","clave_dato":"nombre","referencia":"c1","vinculo":"especialidades.nombre"},
                {"tipo":"opciones","etiqueta":"Especialidad","clave_dato":"especialidad","referencia":"c2","vinculo":"especialidades.registro"},
            ],
            "codigo": {
                "html": "<section class=\"f-datos\"><h2>Datos</h2><control ref=\"c2\"/><control ref=\"c1\"/></section>",
                "css": ".f-datos h2 { color: #123456; }",
                "archivos": [{"nombre":"formulario.js","contenido": "aitrol.acciones([{\"evento\":\"cambio\",\"campo\":\"especialidad\",\"accion\":\"enfocar\",\"valor\":\"nombre\"}]);"}]
            }
        }});
        let esquema = validar_campos(&datos).unwrap();
        let campos = esquema.as_array().unwrap();
        assert_eq!(campos[1]["origen"], "especialidad");
        assert_eq!(campos[0]["lienzo"]["codigo"]["archivos"][0]["acciones"][0]["valor"], "nombre");
        let mut html = String::new();
        lienzo::renderizar(&mut html, campos, PUBLICADOS);
        assert!(html.contains("#fd-formulario-personalizado .f-datos h2{color:#123456;}"));
        assert!(html.contains("<section class=\"f-datos\"><h2>Datos</h2>"));
        assert!(html.find("respuestas[1]").unwrap() < html.find("respuestas[0]").unwrap());
        datos["lienzo"]["operacion"] = json!("crear_especialidad");
        assert!(validar_campos(&datos).is_err());
        datos["lienzo"]["operacion"] = json!("editar_especialidad");
        datos["lienzo"]["codigo"]["html"] = json!("<section><control ref=\"c1\"/><control ref=\"c1\"/></section>");
        assert!(validar_campos(&datos).is_err());
    }

    #[test]
    fn completa_campos_de_consulta_con_la_fila_del_servidor() {
        let diseno = json!({"lienzo":{"elementos":[
            {"tipo":"opciones","etiqueta":"Producto","requerido":true,"consulta_sql":{
                "sql":"SELECT id, nombre, codigo FROM productos", "valor":"id", "etiqueta":"nombre",
                "completar":{"codigo_articulo":"codigo"}}},
            {"tipo":"texto","etiqueta":"Código","clave_dato":"codigo_articulo"}
        ]}});
        let esquema = validar_campos(&diseno).unwrap();
        let mut campos = esquema.as_array().unwrap().clone();
        campos[0]["opciones"] = json!(["15"]);
        campos[0]["filas_consulta"] = json!({"15":{"codigo":"ART-15"}});
        assert_eq!(validar_respuestas(&json!(["15", "CAMBIO AJENO"]), &campos).unwrap(), json!(["15", "ART-15"]));
        assert!(validar_respuestas(&json!(["99", "ART-15"]), &campos).is_err());
        let mut html = String::new();
        campo_ejecucion(&mut html, 1, &campos[1]);
        assert!(html.contains("readonly data-formulario-origen-sql=\"0\""));
    }

    #[test]
    fn guarda_borrador_con_vinculos_pendientes_y_exige_completarlos_para_probarlo() {
        let mut diseno = json!({"lienzo": {
            "operacion": "asignar_especialidad",
            "elementos": [
                {"tipo":"texto","etiqueta":"Nombre"},
                {"tipo":"texto","etiqueta":"Apellido"},
            ]
        }});
        let borrador = validar_campos(&diseno).unwrap();
        let campos = borrador.as_array().unwrap();
        assert_eq!(datos::operacion(campos), "asignar_especialidad");
        let Err(Error::CampoDetallado(_, mensaje)) = datos::validar_destino(campos, &json!({})) else {
            panic!("Una revisión incompleta no puede superar la prueba");
        };
        assert!(mensaje.contains("Profesional a modificar"));
        assert!(mensaje.contains("Especialidad asignada"));

        diseno["lienzo"]["elementos"] = json!([
            {"tipo":"opciones","etiqueta":"Profesional","vinculo":datos::PROFESIONAL},
            {"tipo":"opciones","etiqueta":"Especialidad","vinculo":datos::ESPECIALIDAD}
        ]);
        let listo = validar_campos(&diseno).unwrap();
        assert!(datos::validar_vinculos_completos(listo.as_array().unwrap()).is_ok());
    }

    #[test]
    fn valida_columnas_segun_la_operacion_del_explorador() {
        let mut diseno = json!({"lienzo": {
            "operacion": "editar_espacio",
            "elementos": [
                {"tipo":"texto","etiqueta":"Nombre nuevo","vinculo":"especialidades.nombre"},
                {"tipo":"opciones","etiqueta":"Espacio","vinculo":"especialidades.registro","origen":"seguro",
                    "vinculo_previo":{"origen":"seguro","requerido":false}},
                {"tipo":"check","etiqueta":"Quirófano","vinculo":"espacios.quirofano","requerido":true},
            ]
        }});
        let campos = validar_campos(&diseno).unwrap();
        assert_eq!(campos[1]["origen"], "consultorio");
        assert!(campos[1].get("vinculo_previo").is_none());
        assert_eq!(campos[0]["lienzo"]["elementos"][1]["vinculo_previo"],
            json!({"origen":"seguro","requerido":false}));
        assert_eq!(campos[2]["requerido"], false);
        diseno["lienzo"]["operacion"] = json!("editar_seguro");
        assert!(validar_campos(&diseno).is_err());
        diseno["lienzo"]["elementos"].as_array_mut().unwrap().pop();
        let campos = validar_campos(&diseno).unwrap();
        assert_eq!(campos[1]["origen"], "seguro");
        diseno["lienzo"]["elementos"].as_array_mut().unwrap()
            .push(json!({"tipo":"texto","etiqueta":"Duplicado","vinculo":"especialidades.nombre"}));
        assert!(validar_campos(&diseno).is_err());
    }
}
