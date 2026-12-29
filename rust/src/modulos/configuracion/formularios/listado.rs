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

pub(super) fn renderizar(
    html: &mut String,
    db: &mut Conexion,
    sesion: &Sesion,
    filtros: &Filtros,
    piloto: bool,
) -> Result<(), Error> {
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
    filtros_ui(html, filtros, piloto);
    let mut biblioteca = String::new();
    if filtros.pagina == 0 {
        super::biblioteca::listado(&mut biblioteca, sesion, filtros);
    }
    if filas.is_empty() && !biblioteca.is_empty() {
        html.push_str("</section>");
        html.push_str(&biblioteca);
        return Ok(());
    }

    html.push_str(r#"<div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th scope="col">Formulario</th><th scope="col">Tipo</th><th scope="col">Estado</th><th scope="col">Revisión publicada</th><th scope="col">Acciones</th></tr></thead><tbody>"#);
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
    html.push_str("</tbody></table></div>");
    if filtros.pagina > 0 || siguiente {
        html.push_str(
            r#"<nav class="card-footer d-flex flex-wrap gap-2" aria-label="Páginas del listado">"#,
        );
        for (mostrar, pagina, etiqueta) in [
            (
                filtros.pagina > 0,
                filtros.pagina.saturating_sub(1),
                "Anterior",
            ),
            (siguiente, filtros.pagina + 1, "Siguiente"),
        ] {
            if mostrar {
                write!(
                    html,
                    r#"<a class="btn btn-sm btn-outline-secondary" href="{}">{etiqueta}</a>"#,
                    e(&filtros.enlace(DISENO, pagina, None))
                )
                .unwrap();
            }
        }
        html.push_str("</nav>");
    }
    html.push_str("</section>");
    html.push_str(&biblioteca);
    Ok(())
}

fn filtros_ui(html: &mut String, filtros: &Filtros, piloto: bool) {
    html.push_str(r#"<section class="card clientes-directorio"><div class="card-header bg-body">"#);
    if piloto {
        let pagina = serde_json::json!({
            "component": "Formularios/Buscar",
            "url": filtros.url(DISENO, None),
            "version": "1",
            "props": {
                "errors": {}, "ruta": DISENO, "q": filtros.texto,
                "tipo": filtros.tipo, "estado": filtros.estado,
                "tipos": TIPOS, "estados": ESTADOS
            }
        });
        write!(html, r#"<div id="aitrol-filtros" data-page="{}"></div><script type="module" src="/inertia-formularios.js"></script>"#, e(&pagina.to_string())).unwrap();
    }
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
        filtros_ui(&mut original, &filtros, false);
        assert!(!original.contains("data-page"));
        assert!(!original.contains("inertia-formularios.js"));
        let mut piloto = String::new();
        filtros_ui(&mut piloto, &filtros, true);
        assert!(piloto.contains("Formularios/Buscar"));
        assert!(piloto.contains("&quot;tipo&quot;:&quot;clinico&quot;"));
        assert!(!piloto.contains("invalido"));
        assert!(!piloto.contains("<script>alert"));
        assert_eq!(piloto.split_once("<form").unwrap().1, original.split_once("<form").unwrap().1);
    }
}
