use std::path::Path;

#[derive(Clone, Default)]
pub(crate) struct Piloto {
    activo: bool,
    administracion: bool,
    directorios: bool,
    inventarios: bool,
    modulos: Vec<&'static str>,
    usuarios: Vec<u64>,
    empresas: Vec<u64>,
}

impl Piloto {
    pub(crate) fn leer(proyecto: &Path, valor: &impl Fn(&str) -> String) -> Self {
        if valor("INERTIA_ENABLED") != "true"
            || !proyecto.join("public/inertia-formularios.js").is_file()
        {
            return Self::default();
        }
        let ids = |clave| {
            let lista = valor(clave);
            if lista.trim().is_empty() {
                return Some(Vec::new());
            }
            lista
                .split(',')
                .map(|id| id.trim().parse::<u64>().ok().filter(|id| *id > 0))
                .collect::<Option<Vec<_>>>()
        };
        match (ids("INERTIA_USUARIOS_IDS"), ids("INERTIA_EMPRESAS_IDS")) {
            (Some(usuarios), Some(empresas)) => Self {
                activo: valor("INERTIA_FORMULARIOS") == "true",
                administracion: valor("INERTIA_ADMINISTRACION") == "true",
                inventarios: valor("INERTIA_INVENTARIOS") == "true",
                modulos: [
                    ("compras", "COMPRAS"), ("ventas", "VENTAS"),
                    ("contabilidad", "CONTABILIDAD"), ("tributario", "TRIBUTARIO"),
                    ("caja-bancos", "CAJA_BANCOS"), ("rrhh", "RRHH"),
                    ("ambulatorio", "AMBULATORIO"), ("hospitalizacion", "HOSPITALIZACION"),
                    ("emergencia", "EMERGENCIA"), ("reportes", "REPORTES"),
                ].into_iter().filter_map(|(nombre, variable)| {
                    (valor(&format!("INERTIA_{variable}")) == "true").then_some(nombre)
                }).collect(),
                directorios: valor("INERTIA_DIRECTORIOS") == "true",
                usuarios,
                empresas,
            },
            _ => Self::default(),
        }
    }

    pub(in crate::modulos::configuracion) fn permite(&self, usuario: u64, empresa: u64) -> bool {
        self.activo && self.en_ambito(usuario, empresa)
    }

    pub(in crate::modulos::configuracion) fn permite_administracion(
        &self,
        usuario: u64,
        empresa: u64,
    ) -> bool {
        self.administracion && self.en_ambito(usuario, empresa)
    }

    pub(in crate::modulos) fn permite_directorios(&self, usuario: u64, empresa: u64) -> bool {
        self.directorios && self.en_ambito(usuario, empresa)
    }

    pub(in crate::modulos) fn permite_inventarios(&self, usuario: u64, empresa: u64) -> bool {
        self.inventarios && self.en_ambito(usuario, empresa)
    }

    pub(in crate::modulos) fn permite_modulo(&self, menu: &str, usuario: u64, empresa: u64) -> bool {
        let nombre = if menu.split('.').any(|parte| parte == "reportes") {
            "reportes"
        } else {
            menu.split('.').next().unwrap_or_default()
        };
        self.modulos.contains(&nombre) && self.en_ambito(usuario, empresa)
    }

    fn en_ambito(&self, usuario: u64, empresa: u64) -> bool {
        (self.usuarios.is_empty() || self.usuarios.contains(&usuario))
            && (self.empresas.is_empty() || self.empresas.contains(&empresa))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distingue_la_prueba_del_envio_real_sin_copiar_el_formulario_en_inertia() {
        for (sandbox, componente) in [(true, "Prueba"), (false, "Responder")] {
            let mut html = String::from("<form>dato privado</form>");
            montar_ejecucion(&mut html, sandbox, 12, PUBLICADOS);
            assert!(html.contains(&format!("Formularios/{componente}")));
            assert_eq!(html.matches("dato privado").count(), 1);
            assert!(html.contains(PUBLICADOS));
        }
    }

    #[test]
    fn piloto_exige_compilacion_interruptores_y_ambos_ambitos() {
        let raiz = std::env::temp_dir().join(format!("aitrol-piloto-{}", std::process::id()));
        std::fs::create_dir_all(raiz.join("public")).unwrap();
        let leer = |global: &str, modulo: &str, usuarios: &str| {
            Piloto::leer(&raiz, &|clave| {
                match clave {
                    "INERTIA_ENABLED" => global,
                    "INERTIA_FORMULARIOS" => modulo,
                    "INERTIA_ADMINISTRACION" => "true",
                    "INERTIA_USUARIOS_IDS" => usuarios,
                    "INERTIA_EMPRESAS_IDS" => "4",
                    _ => "",
                }
                .to_owned()
            })
        };
        assert!(!leer("true", "true", "").permite(2, 4));
        let archivo = raiz.join("public/inertia-formularios.js");
        std::fs::write(&archivo, "export {};").unwrap();
        assert!(!leer("false", "true", "").permite(2, 4));
        assert!(!leer("true", "false", "").permite(2, 4));
        assert!(!leer("true", "true", "error").permite(2, 4));
        assert!(leer("true", "true", "").permite(2, 4));
        let admin = leer("true", "false", "2");
        assert!(!admin.permite_directorios(2, 4));
        let comercial = Piloto::leer(&raiz, &|clave| match clave {
            "INERTIA_ENABLED" | "INERTIA_DIRECTORIOS" => "true".into(),
            "INERTIA_USUARIOS_IDS" => "2".into(),
            "INERTIA_EMPRESAS_IDS" => "4".into(),
            _ => String::new(),
        });
        assert!(comercial.permite_directorios(2, 4));
        assert!(!comercial.permite_inventarios(2, 4));
        let inventario = Piloto::leer(&raiz, &|clave| match clave {
            "INERTIA_ENABLED" | "INERTIA_INVENTARIOS" => "true".into(),
            "INERTIA_USUARIOS_IDS" => "2".into(),
            "INERTIA_EMPRESAS_IDS" => "4".into(),
            _ => String::new(),
        });
        assert!(inventario.permite_inventarios(2, 4));
        assert!(!inventario.permite_inventarios(3, 4));
        assert!(!inventario.permite_inventarios(2, 5));
        assert!(!inventario.permite_directorios(2, 4));
        let modulos = Piloto::leer(&raiz, &|clave| match clave {
            "INERTIA_ENABLED" | "INERTIA_COMPRAS" | "INERTIA_EMERGENCIA" => "true".into(),
            "INERTIA_USUARIOS_IDS" => "2".into(),
            "INERTIA_EMPRESAS_IDS" => "4".into(),
            _ => String::new(),
        });
        assert!(modulos.permite_modulo("compras.documentos.index", 2, 4));
        assert!(modulos.permite_modulo("emergencia", 2, 4));
        assert!(!modulos.permite_modulo("compras.documentos.index", 3, 4));
        assert!(!modulos.permite_modulo("compras.documentos.index", 2, 5));
        assert!(!modulos.permite_modulo("compras-extra", 2, 4));
        assert!(!modulos.permite_modulo("ventas", 2, 4));
        assert!(!modulos.permite_modulo("compras.reportes.index", 2, 4));
        assert!(!comercial.permite_directorios(2, 3));
        assert!(!comercial.permite_directorios(1, 4));
        assert!(!comercial.permite_administracion(2, 4));
        assert!(admin.permite_administracion(2, 4));
        assert!(!admin.permite_administracion(3, 4));
        assert!(!admin.permite_administracion(2, 5));
        assert!(!leer("false", "true", "2").permite_administracion(2, 4));
        assert!(!leer("true", "true", "error").permite_administracion(2, 4));
        let piloto = leer("true", "true", "1, 2");
        assert!(piloto.permite(2, 4));
        assert!(!piloto.permite(3, 4));
        assert!(!piloto.permite(2, 5));
        std::fs::remove_file(archivo).unwrap();
        std::fs::remove_dir(raiz.join("public")).unwrap();
        std::fs::remove_dir(raiz).unwrap();
    }
}

use super::{PUBLICADOS, Response, e, listado};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use std::fmt::Write;

fn pagina(nombre: &str, url: String, mut props: Value) -> Value {
    props["errors"] = json!({});
    json!({"component":format!("Formularios/{nombre}"), "version":listado::VERSION, "url":url, "props":props})
}

pub(super) fn montar(html: &mut String, nombre: &str, props: Value) {
    let datos = pagina(nombre, String::new(), props);
    write!(html, r#"<div id="aitrol-formularios" data-page="{}"></div><script type="module" src="/inertia-formularios.js?v=4"></script>"#, e(&datos.to_string())).unwrap();
}

pub(super) fn montar_ejecucion(html: &mut String, sandbox: bool, revision: u64, volver: &str) {
    let nombre = if sandbox { "Prueba" } else { "Responder" };
    montar(
        html,
        nombre,
        json!({"revision": revision, "volver": volver}),
    );
}

pub(super) fn recargar(url: String) -> Response {
    let mut respuesta = (
        axum::http::StatusCode::CONFLICT,
        [("x-inertia-location", url)],
    )
        .into_response();
    listado::cabeceras(&mut respuesta);
    respuesta
}

pub(super) fn respuesta(nombre: &str, url: String, props: Value) -> Response {
    let mut respuesta = (
        [("x-inertia", "true")],
        axum::Json(pagina(nombre, url, props)),
    )
        .into_response();
    listado::cabeceras(&mut respuesta);
    respuesta
}

pub(super) fn url_catalogo(numero: u64) -> String {
    if numero == 0 {
        PUBLICADOS.to_owned()
    } else {
        format!("{PUBLICADOS}?pagina={numero}")
    }
}

pub(super) fn catalogo(numero: u64, total: usize, contenido: &str) -> Value {
    json!({
        "contenido": contenido,
        "anterior": numero.checked_sub(1).map(url_catalogo),
        "siguiente": (total > 20).then(|| url_catalogo(numero+1))
    })
}

#[cfg(test)]
mod pruebas_paginas {
    use super::*;

    #[test]
    fn catalogo_conserva_los_limites_de_navegacion_y_el_html_alternativo() {
        let primera = catalogo(0, 21, "<section>Lista</section>");
        assert!(primera["anterior"].is_null());
        assert_eq!(primera["siguiente"], format!("{PUBLICADOS}?pagina=1"));
        let ultima = catalogo(1, 20, "");
        assert!(ultima["siguiente"].is_null());
        assert_eq!(ultima["anterior"], PUBLICADOS);
        let mut html = String::new();
        montar(&mut html, "Publicados", primera);
        assert!(!html.contains("<section>"));
        assert!(html.contains("Formularios/Publicados"));
    }

    #[tokio::test]
    async fn borrador_devuelve_revision_y_rutas_con_filtros_y_respeta_lectura() {
        let filtros = listado::Filtros::leer(&std::collections::HashMap::from([(
            "tipo".into(),
            "clinico".into(),
        )]));
        for lectura in [true, false] {
            let respuesta = super::super::respuesta_borrador(19, 4, &filtros, lectura);
            let bytes = axum::body::to_bytes(respuesta.into_body(), 8192)
                .await
                .unwrap();
            let datos: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(datos["revision"], 4);
            assert_eq!(
                datos["accion"],
                format!("{}/19?tipo=clinico", super::super::DISENO)
            );
            assert_eq!(
                datos["editar"],
                format!("{}/19/editar?tipo=clinico", super::super::DISENO)
            );
            assert_eq!(datos["sandbox"].is_string(), lectura);
        }
    }
}
