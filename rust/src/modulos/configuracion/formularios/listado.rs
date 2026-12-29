use std::{collections::HashMap, fmt::Write};

use crate::modulos::comercial::codificar_busqueda;

use super::{Conexion, Consulta, DISENO, EDITOR, Error, Sesion, e, pagina, predeterminados};
use predeterminados::Base;

const POR_PAGINA: usize = 20;
const TIPOS: &[(&str, &str)] = &[
    ("", "Todos los tipos"),
    ("predeterminado", "Predeterminados"),
    ("personalizado", "Personalizados"),
    ("sistema", "Plantillas del sistema"),
    ("clinico", "Formularios clínicos"),
];
const ESTADOS: &[(&str, &str)] = &[
    ("", "Todos los estados"),
    ("original", "Original"),
    ("borrador", "Borrador"),
    ("listo", "Lista para publicar"),
    ("publicado", "Con versión publicada"),
];

#[derive(Default)]
pub(super) struct Filtros {
    texto: String,
    tipo: &'static str,
    estado: &'static str,
    pagina: u64,
}

impl Filtros {
    pub(super) fn leer(query: &HashMap<String, String>) -> Self {
        let opcion = |clave, opciones: &[(&'static str, &'static str)]| {
            opciones
                .iter()
                .find_map(|&(valor, _)| {
                    (query.get(clave).is_some_and(|v| v == valor)).then_some(valor)
                })
                .unwrap_or("")
        };
        let texto = query.get("q").map_or("", |valor| valor.trim());
        Self {
            texto: texto
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect(),
            tipo: opcion("tipo", TIPOS),
            estado: opcion("estado", ESTADOS),
            pagina: pagina(query),
        }
    }

    pub(super) fn url(&self, ruta: &str, extra: Option<&str>) -> String {
        self.enlace(ruta, self.pagina, extra)
    }

    fn enlace(&self, ruta: &str, pagina: u64, extra: Option<&str>) -> String {
        let mut parametros = Vec::with_capacity(5);
        if !self.texto.is_empty() {
            parametros.push(format!("q={}", codificar_busqueda(&self.texto)));
        }
        if !self.tipo.is_empty() {
            parametros.push(format!("tipo={}", self.tipo));
        }
        if !self.estado.is_empty() {
            parametros.push(format!("estado={}", self.estado));
        }
        if pagina > 0 {
            parametros.push(format!("pagina={pagina}"));
        }
        parametros.extend(extra.map(str::to_owned));
        if parametros.is_empty() {
            ruta.to_owned()
        } else {
            format!("{ruta}?{}", parametros.join("&"))
        }
    }

    fn activa(&self) -> bool {
        !self.texto.is_empty() || !self.tipo.is_empty() || !self.estado.is_empty()
    }

    pub(super) fn coincide(&self, nombre: &str) -> bool {
        self.texto.is_empty() || sin_acentos(nombre).contains(&sin_acentos(&self.texto))
    }

    pub(super) fn admite(&self, tipo: &str) -> bool {
        (self.tipo.is_empty() || self.tipo == tipo) && matches!(self.estado, "" | "original")
    }
}

const ACENTOS: [char; 6] = ['á', 'é', 'í', 'ó', 'ú', 'ü'];
const VOCALES: [char; 6] = ['a', 'e', 'i', 'o', 'u', 'u'];

fn sin_acentos(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| {
            ACENTOS
                .iter()
                .position(|&letra| letra == c)
                .map_or(c, |i| VOCALES[i])
        })
        .collect()
}

fn columna_busqueda(columna: &str) -> String {
    ACENTOS
        .into_iter()
        .zip(VOCALES)
        .fold(format!("LOWER({columna})"), |sql, (letra, vocal)| {
            format!("REPLACE({sql},'{letra}','{vocal}')")
        })
}

struct Registro {
    id: u64,
    titulo: String,
    revision: u64,
    probada: Option<u64>,
    publicada: Option<u64>,
    titulo_publicado: Option<String>,
    modal: bool,
}

type Fila = (
    u64,
    String,
    u64,
    Option<u64>,
    Option<u64>,
    Option<String>,
    Option<String>,
);

impl From<Fila> for Registro {
    fn from((id, titulo, revision, probada, publicada, titulo_publicado, modo): Fila) -> Self {
        Self {
            id,
            titulo,
            revision,
            probada,
            publicada,
            titulo_publicado,
            modal: modo.as_deref() == Some("modal"),
        }
    }
}

fn estado(registro: Option<&Registro>) -> &'static str {
    match registro {
        None => "original",
        Some(r) if r.publicada == Some(r.revision) => "publicado",
        Some(r) if r.probada == Some(r.revision) => "listo",
        Some(_) => "borrador",
    }
}

const COLUMNAS: &str = "f.id, f.titulo, f.revision, f.revision_probada, v.revision, v.titulo";
const ORIGEN: &str = "FROM formularios_dinamicos f
    LEFT JOIN formularios_versiones v ON v.id_formulario=f.id AND v.revision=(
        SELECT MAX(p.revision) FROM formularios_versiones p WHERE p.id_formulario=f.id)
    WHERE f.id_empresa=?";

fn originales(
    db: &mut Conexion,
    sesion: &Sesion,
    filtros: &Filtros,
) -> Result<Vec<(Base, Option<Registro>)>, Error> {
    let bases: Vec<_> = Base::ACTIVAS
        .iter()
        .copied()
        .filter(|base| sesion.cuenta.permiso(base.permiso(), "actualizar"))
        .collect();
    if !matches!(filtros.tipo, "" | "predeterminado") || bases.is_empty() {
        return Ok(Vec::new());
    }
    let columna = predeterminados::columna_base(db, "f");
    let marcadores = vec!["?"; bases.len()].join(",");
    let params = std::iter::once(mysql::Value::from(sesion.empresa))
        .chain(bases.iter().map(|base| base.clave().into()))
        .collect();
    let filas: Vec<(
        u64,
        String,
        u64,
        Option<u64>,
        Option<u64>,
        Option<String>,
        String,
    )> = db.exec(
        format!(
            "SELECT {COLUMNAS}, {columna} {ORIGEN} AND {columna} IN ({marcadores}) ORDER BY f.id"
        ),
        mysql::Params::Positional(params),
    )?;
    let mut registros = HashMap::new();
    for (id, titulo, revision, probada, publicada, titulo_publicado, clave) in filas {
        registros.entry(clave).or_insert_with(|| {
            Registro::from((
                id,
                titulo,
                revision,
                probada,
                publicada,
                titulo_publicado,
                None,
            ))
        });
    }
    let texto = sin_acentos(&filtros.texto);
    Ok(bases
        .into_iter()
        .filter_map(|base| {
            let registro = registros.remove(base.clave());
            let coincide = sin_acentos(base.titulo()).contains(&texto)
                || registro.as_ref().is_some_and(|r| {
                    sin_acentos(&r.titulo).contains(&texto)
                        || r.titulo_publicado
                            .as_deref()
                            .is_some_and(|nombre| sin_acentos(nombre).contains(&texto))
                });
            (coincide
                && (filtros.estado.is_empty()
                    || filtros.estado == estado(registro.as_ref())
                    || (filtros.estado == "publicado"
                        && registro.as_ref().is_some_and(|r| r.publicada.is_some()))))
            .then_some((base, registro))
        })
        .collect())
}

fn personalizados(
    db: &mut Conexion,
    empresa: u64,
    filtros: &Filtros,
    salto: u64,
    limite: usize,
) -> Result<Vec<Fila>, Error> {
    if !matches!(filtros.tipo, "" | "personalizado") || filtros.estado == "original" {
        return Ok(Vec::new());
    }
    let mut sql = format!(
        "SELECT {COLUMNAS}, {} {ORIGEN}{}",
        super::apertura::presentacion(db),
        predeterminados::exclusion(db, "f")
    );
    let mut parametros = vec![empresa.into()];
    sql.push_str(match filtros.estado {
        "publicado" => " AND v.revision IS NOT NULL",
        "listo" => " AND COALESCE(v.revision,0)<>f.revision AND f.revision_probada=f.revision",
        "borrador" => {
            " AND COALESCE(v.revision,0)<>f.revision AND COALESCE(f.revision_probada,0)<>f.revision"
        }
        _ => "",
    });
    if !filtros.texto.is_empty() {
        let patron = format!(
            "%{}%",
            sin_acentos(&filtros.texto)
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_")
        );
        write!(
            sql,
            " AND ({} LIKE ? ESCAPE '!' OR {} LIKE ? ESCAPE '!')",
            columna_busqueda("f.titulo"),
            columna_busqueda("v.titulo")
        )
        .unwrap();
        parametros.extend([mysql::Value::from(&patron), patron.into()]);
    }
    sql.push_str(" ORDER BY LOWER(f.titulo), f.id LIMIT ? OFFSET ?");
    parametros.extend([mysql::Value::from(limite as u64), salto.into()]);
    Ok(db.exec(sql, mysql::Params::Positional(parametros))?)
}

pub(super) const VERSION: &str = "formularios-4";

#[derive(Default)]
pub(super) struct Resultados {
    filas: String,
    biblioteca: String,
    enlaces: Vec<(&'static str, String)>,
}

pub(super) fn cabeceras(respuesta: &mut super::Response) {
    let headers = respuesta.headers_mut();
    headers.append("vary", axum::http::HeaderValue::from_static("X-Inertia"));
    headers.insert(
        "cache-control",
        axum::http::HeaderValue::from_static("private, no-store"),
    );
}

pub(super) fn recargar(filtros: &Filtros) -> super::Response {
    super::piloto::recargar(filtros.url(DISENO, None))
}

impl Resultados {
    fn pagina(&self, filtros: &Filtros) -> serde_json::Value {
        serde_json::json!({
            "component": "Formularios/Buscar",
            "url": filtros.url(DISENO, None),
            "version": VERSION,
            "props": {
                "errors": {}, "ruta": DISENO, "q": filtros.texto,
                "tipo": filtros.tipo, "estado": filtros.estado,
                "tipos": TIPOS, "estados": ESTADOS,
                "filas": self.filas, "biblioteca": self.biblioteca,
                "enlaces": self.enlaces,
                "nueva": filtros.url(&format!("{DISENO}/crear"), None)
            }
        })
    }

    pub(super) fn respuesta(&self, filtros: &Filtros) -> super::Response {
        use axum::response::IntoResponse;
        let mut respuesta =
            ([("x-inertia", "true")], axum::Json(self.pagina(filtros))).into_response();
        cabeceras(&mut respuesta);
        respuesta
    }

    pub(super) fn renderizar(&self, html: &mut String, filtros: &Filtros, piloto: bool) {
        if piloto {
            write!(html, r#"<div id="aitrol-filtros" data-page="{}"></div><script type="module" src="/inertia-formularios.js?v=4"></script><div data-fd-original>"#, e(&self.pagina(filtros).to_string())).unwrap();
        }
        filtros_ui(html, filtros);
        if !self.filas.is_empty() {
            html.push_str(r#"<div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th scope="col">Formulario</th><th scope="col">Tipo</th><th scope="col">Estado</th><th scope="col">Revisión publicada</th><th scope="col">Acciones</th></tr></thead><tbody>"#);
            html.push_str(&self.filas);
            html.push_str("</tbody></table></div>");
        }
        if !self.enlaces.is_empty() {
            html.push_str(r#"<nav class="card-footer d-flex flex-wrap gap-2" aria-label="Páginas del listado">"#);
            for (etiqueta, url) in &self.enlaces {
                write!(
                    html,
                    r#"<a class="btn btn-sm btn-outline-secondary" href="{}">{etiqueta}</a>"#,
                    e(url)
                )
                .unwrap();
            }
            html.push_str("</nav>");
        }
        html.push_str("</section>");
        html.push_str(&self.biblioteca);
        if piloto {
            html.push_str("</div>");
        }
    }
}

pub(super) fn consultar(
    db: &mut Conexion,
    sesion: &Sesion,
    filtros: &Filtros,
) -> Result<Resultados, Error> {
    let bases = originales(db, sesion, filtros)?;
    let salto = filtros.pagina * POR_PAGINA as u64;
    let cuantos = bases.len() as u64;
    let mut filas: Vec<_> = bases
        .into_iter()
        .skip(salto.min(cuantos) as usize)
        .map(|(base, registro)| (Some(base), registro))
        .collect();
    let adicionales = personalizados(
        db,
        sesion.empresa,
        filtros,
        salto.saturating_sub(cuantos),
        POR_PAGINA + 1 - filas.len(),
    )?;
    filas.extend(
        adicionales
            .into_iter()
            .map(|fila| (None, Some(Registro::from(fila)))),
    );
    let mut resultado = Resultados::default();
    if filtros.pagina == 0 {
        super::biblioteca::listado(&mut resultado.biblioteca, sesion, filtros);
    }
    if filas.is_empty() && !resultado.biblioteca.is_empty() {
        return Ok(resultado);
    }
    let html = &mut resultado.filas;
    if filas.is_empty() {
        let texto = if filtros.pagina > 0 {
            "En esta página no hay formularios."
        } else if filtros.activa() {
            "No hay formularios que coincidan con los filtros."
        } else {
            "Aún no hay formularios en esta lista."
        };
        write!(html, r#"<tr><td colspan="5" class="clientes-vacio text-center text-body-secondary">{texto}</td></tr>"#).unwrap();
    }
    let siguiente = filas.len() > POR_PAGINA;
    for (base, registro) in filas.iter().take(POR_PAGINA) {
        fila_ui(html, *base, registro.as_ref(), filtros, sesion);
    }
    if filtros.pagina > 0 {
        resultado
            .enlaces
            .push(("Anterior", filtros.enlace(DISENO, filtros.pagina - 1, None)));
    }
    if siguiente {
        resultado.enlaces.push((
            "Siguiente",
            filtros.enlace(DISENO, filtros.pagina + 1, None),
        ));
    }
    Ok(resultado)
}

fn filtros_ui(html: &mut String, filtros: &Filtros) {
    html.push_str(r#"<section class="card clientes-directorio"><div class="card-header bg-body">"#);
    write!(html, r#"
        <form method="get" action="{DISENO}" role="search" class="row g-2 align-items-end">
            <div class="col-12 col-lg"><label class="form-label" for="fd-listado-q">Buscar formulario</label>
            <input type="search" class="form-control" id="fd-listado-q" name="q" maxlength="120" placeholder="Nombre, módulo o código clínico" value="{}"></div>"#,
        e(&filtros.texto)).unwrap();
    for (clave, etiqueta, actual, opciones) in [
        ("tipo", "Tipo", filtros.tipo, TIPOS),
        ("estado", "Estado", filtros.estado, ESTADOS),
    ] {
        write!(html, r#"<div class="col-6 col-lg-auto"><label class="form-label" for="fd-listado-{clave}">{etiqueta}</label>
            <select class="form-select" id="fd-listado-{clave}" name="{clave}">"#).unwrap();
        for &(valor, nombre) in opciones {
            let seleccionado = if valor == actual { " selected" } else { "" };
            write!(
                html,
                r#"<option value="{valor}"{seleccionado}>{nombre}</option>"#
            )
            .unwrap();
        }
        html.push_str("</select></div>");
    }
    html.push_str(r#"<div class="col-auto d-flex gap-2"><button class="btn btn-primary" type="submit"><i class="bi bi-search me-1" aria-hidden="true"></i>Buscar</button>"#);
    if filtros.activa() {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{DISENO}">Limpiar</a>"#
        )
        .unwrap();
    }
    html.push_str("</div></form></div>");
}

fn fila_ui(
    html: &mut String,
    base: Option<Base>,
    registro: Option<&Registro>,
    filtros: &Filtros,
    sesion: &Sesion,
) {
    let escribe = sesion.cuenta.permiso(EDITOR, "escribir");
    let publica = sesion.cuenta.permiso(EDITOR, "actualizar");
    let titulo_base = base.map(Base::titulo);
    let titulo = registro
        .map(|r| r.titulo.as_str())
        .or(titulo_base)
        .unwrap_or_default();
    let tipo = if base.is_some() {
        "Predeterminado"
    } else {
        "Personalizado"
    };
    let (clase, etiqueta) = match estado(registro) {
        "publicado" => ("bg-success-subtle text-success-emphasis", "Publicada"),
        "listo" => ("bg-info-subtle text-info-emphasis", "Lista para publicar"),
        "borrador" => ("bg-warning-subtle text-warning-emphasis", "Borrador"),
        _ => ("bg-secondary-subtle text-secondary-emphasis", "Original"),
    };
    write!(html, r#"<tr><th scope="row">{}</th><td>{tipo}"#, e(titulo)).unwrap();
    if let Some(nombre) = titulo_base.filter(|nombre| *nombre != titulo) {
        write!(
            html,
            r#"<small class="d-block text-body-secondary">{}</small>"#,
            e(nombre)
        )
        .unwrap();
    }
    write!(
        html,
        r#"</td><td><span class="badge {clase}">{etiqueta}</span>"#
    )
    .unwrap();
    if let Some(r) = registro {
        write!(
            html,
            r#"<small class="d-block text-body-secondary mt-1">Revisión {}</small>"#,
            r.revision
        )
        .unwrap();
    }
    let publicada = registro
        .and_then(|r| r.publicada)
        .map_or("—".into(), |rev| {
            let nombre = registro
                .and_then(|r| r.titulo_publicado.as_deref())
                .filter(|t| *t != titulo)
                .map(|t| format!(r#"<small class="d-block mt-1">{}</small>"#, e(t)))
                .unwrap_or_default();
            format!(r#"<span class="badge text-bg-success">Versión {rev}</span>{nombre}"#)
        });
    write!(
        html,
        r#"</td><td>{publicada}</td><td><div class="d-flex flex-wrap gap-2">"#
    )
    .unwrap();
    if escribe {
        let editor = registro
            .map(|r| format!("{DISENO}/{}/editar", r.id))
            .or_else(|| base.map(|b| format!("{DISENO}/predeterminados/{}", b.clave())));
        if let Some(url) = editor {
            let etiqueta = if registro.is_some() {
                "Editar"
            } else {
                "Personalizar"
            };
            write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{}"><i class="bi bi-pencil me-1" aria-hidden="true"></i>{etiqueta}</a>"#,
                e(&filtros.url(&url, None))).unwrap();
        }
    }
    if let Some(r) = registro {
        if let Some(base) = base
            && r.publicada.is_some()
            && sesion.cuenta.permiso(base.permiso(), "escribir")
            && let Some(ruta) = base.ruta()
        {
            write!(
                html,
                r#"<a class="btn btn-sm btn-outline-success" href="{ruta}">Abrir publicada</a>"#
            )
            .unwrap();
        }
        write!(
            html,
            r#"<a class="btn btn-sm btn-outline-secondary" href="{}">Sandbox</a>"#,
            e(&filtros.url(&format!("{DISENO}/{}/sandbox", r.id), None))
        )
        .unwrap();
        if publica && r.modal && base.is_none() {
            let url = filtros.url(&format!("{DISENO}/{}/apertura", r.id), None);
            write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{}"><i class="bi bi-window me-1" aria-hidden="true"></i>Configurar apertura</a>"#, e(&url)).unwrap();
        }
        if base.is_none() && r.publicada.is_some() && sesion.cuenta.permiso(super::CATALOGO, "leer")
        {
            let url = format!("{}/{}", super::PUBLICADOS, r.id);
            write!(
                html,
                r#"<a class="btn btn-sm btn-outline-success" href="{url}">Abrir publicada</a>"#
            )
            .unwrap();
            if sesion.cuenta.permiso(super::CATALOGO, "actualizar") {
                write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="{url}/respuestas">Respuestas</a>"#).unwrap();
            }
        }
        if publica && estado(registro) == "listo" {
            publicar(html, r.id, r.revision, filtros);
        }
    } else if !escribe {
        html.push_str("—");
    }
    html.push_str("</div></td></tr>");
}

pub(super) fn publicar(html: &mut String, id: u64, revision: u64, filtros: &Filtros) {
    write!(html, r#"<form method="post" action="{}"><input name="revision" type="hidden" value="{revision}">
        <button class="btn btn-primary btn-sm" type="submit">Publicar revisión {revision}</button></form>"#,
        e(&filtros.url(&format!("{DISENO}/{id}/publicar"), None))).unwrap();
}

#[cfg(test)]
mod pruebas_piloto {
    use super::*;

    #[test]
    fn piloto_conserva_el_formulario_y_escapa_los_filtros() {
        let filtros = Filtros::leer(&HashMap::from([
            ("q".to_owned(), r#""><script>alert(1)</script>"#.to_owned()),
            ("tipo".to_owned(), "clinico".to_owned()),
            ("estado".to_owned(), "invalido".to_owned()),
        ]));
        let mut original = String::new();
        Resultados::default().renderizar(&mut original, &filtros, false);
        assert!(!original.contains("data-page"));
        assert!(!original.contains("inertia-formularios.js"));
        let mut piloto = String::new();
        Resultados::default().renderizar(&mut piloto, &filtros, true);
        assert!(piloto.contains("Formularios/Buscar"));
        assert!(piloto.contains("&quot;tipo&quot;:&quot;clinico&quot;"));
        assert!(!piloto.contains("invalido"));
        assert!(!piloto.contains("<script>alert"));
        assert!(piloto.contains(&original));
    }

    #[tokio::test]
    async fn visita_inertia_conserva_filtros_paginacion_y_alternativa() {
        let filtros = Filtros::leer(&HashMap::from([
            ("q".into(), "control".into()),
            ("pagina".into(), "1".into()),
            ("estado".into(), "publicado".into()),
        ]));
        let anterior = filtros.enlace(DISENO, 0, None);
        let datos = Resultados {
            filas: "<tr><td>Control</td></tr>".into(),
            enlaces: vec![("Anterior", anterior.clone())],
            ..Default::default()
        };
        let respuesta = datos.respuesta(&filtros);
        assert_eq!(respuesta.headers()["x-inertia"], "true");
        assert_eq!(respuesta.headers()["vary"], "X-Inertia");
        assert_eq!(respuesta.headers()["cache-control"], "private, no-store");
        let bytes = axum::body::to_bytes(respuesta.into_body(), 65536)
            .await
            .unwrap();
        let pagina: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(pagina["props"]["enlaces"][0][1], anterior);
        assert_eq!(pagina["props"]["filas"], datos.filas);
        let uri: axum::http::Uri = pagina["url"].as_str().unwrap().parse().unwrap();
        assert_eq!(uri.path(), DISENO);
        let parametros =
            axum::extract::Query::<HashMap<String, String>>::try_from_uri(&uri).unwrap();
        assert_eq!(parametros["q"], "control");
        assert_eq!(parametros["estado"], "publicado");
        assert_eq!(parametros["pagina"], "1");
        let recarga = recargar(&filtros);
        assert_eq!(recarga.status(), 409);
        assert_eq!(
            recarga.headers()["x-inertia-location"],
            filtros.url(DISENO, None)
        );
    }
}
