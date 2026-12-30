use std::{
    io,
    path::{Path, PathBuf},
};

use axum::{
    body::Body,
    http::{Method, Uri, header},
    response::Response,
};

#[derive(Clone)]
pub struct RecursosPublicos {
    directorio: PathBuf,
}

impl RecursosPublicos {
    pub async fn abrir(directorio: &Path) -> io::Result<Self> {
        Ok(Self {
            directorio: tokio::fs::canonicalize(directorio).await?,
        })
    }

    pub async fn responder(&self, metodo: &Method, url: &Uri) -> Option<Response> {
        if metodo != Method::GET && metodo != Method::HEAD {
            return None;
        }

        let (ruta, tipo) = recurso_web(url.path())?;
        let archivo = self.directorio.join(ruta);
        if tokio::fs::canonicalize(&archivo).await.ok()? != archivo {
            return None;
        }

        let metadatos = tokio::fs::metadata(&archivo).await.ok()?;
        if !metadatos.is_file() {
            return None;
        }
        let (cuerpo, longitud) = if metodo == Method::HEAD {
            (Body::empty(), metadatos.len())
        } else {
            let contenido = tokio::fs::read(archivo).await.ok()?;
            let longitud = contenido.len() as u64;
            (Body::from(contenido), longitud)
        };

        Response::builder()
            .header(header::CONTENT_TYPE, tipo)
            .header(header::CONTENT_LENGTH, longitud.to_string())
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, cache_recurso(ruta))
            .body(cuerpo)
            .ok()
    }
}

fn cache_recurso(ruta: &str) -> &'static str {
    let modulo = ruta.strip_prefix("inertia-chunk-")
        .and_then(|nombre| nombre.strip_suffix(".js"));
    if modulo.is_some_and(|nombre| {
        let bytes = nombre.as_bytes();
        bytes.len() > 9 && bytes[bytes.len() - 9] == b'-' && bytes[bytes.len() - 8..]
            .iter().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(b))
    }) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

pub(crate) fn es_recurso_adminlte(ruta: &str) -> bool {
    ruta.starts_with("/adminlte/") && recurso_web(ruta).is_some()
}

fn recurso_web(ruta: &str) -> Option<(&str, &'static str)> {
    let ruta = ruta.strip_prefix('/')?;
    if !ruta.split('/').all(|parte| {
        !parte.is_empty()
            && !parte.starts_with('.')
            && parte
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    }) {
        return None;
    }

    if let Some(recurso) = ruta.strip_prefix("pdfjs/") {
        let tipo = match recurso {
            "pdf.min.mjs"
            | "pdf.worker.min.mjs"
            | "wasm/jbig2_nowasm_fallback.js"
            | "wasm/openjpeg_nowasm_fallback.js" => "text/javascript; charset=utf-8",
            "wasm/jbig2.wasm" | "wasm/openjpeg.wasm" | "wasm/qcms_bg.wasm" => "application/wasm",
            "iccs/CGATS001Compat-v2-micro.icc" => "application/octet-stream",
            _ => {
                let (carpeta, archivo) = recurso.split_once('/')?;
                if archivo.contains('/') {
                    return None;
                }
                match (carpeta, archivo.rsplit_once('.')?.1) {
                    ("cmaps", "bcmap") | ("standard_fonts", "pfb") => "application/octet-stream",
                    ("standard_fonts", "ttf") => "font/ttf",
                    _ => return None,
                }
            }
        };
        return Some((ruta, tipo));
    }

    let extension = ruta.rsplit_once('.')?.1;
    let permitido = match extension {
        "css" => !ruta.contains('/') || ruta.starts_with("adminlte/css/"),
        "js" => !ruta.contains('/') || ruta.starts_with("adminlte/js/"),
        "jpg" | "png" => {
            !ruta.contains('/')
                || ruta.starts_with("auth-erp/")
                || ruta.starts_with("adminlte/assets/img/")
        }
        "ico" => ruta == "favicon.ico",
        "txt" => ruta == "robots.txt",
        _ => false,
    };
    if !permitido {
        return None;
    }

    let tipo = match extension {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "text/plain; charset=utf-8",
    };
    Some((ruta, tipo))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::{body::to_bytes, http::StatusCode};

    #[test]
    fn solo_los_modulos_inertia_con_huella_son_inmutables() {
        for nombre in ["inertia-chunk-Consulta-CNJPMVI5.js", "inertia-chunk-runtime.esm-Dl7u-rp8.js"] {
            assert_eq!(cache_recurso(nombre), "public, max-age=31536000, immutable");
        }
        for nombre in ["inertia-formularios.js", "inertia-chunk-Consulta.js", "listados.js"] {
            assert_eq!(cache_recurso(nombre), "no-cache");
        }
    }

    #[tokio::test]
    async fn sirve_el_css_real_con_el_mismo_tamano_para_get_y_head() {
        let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("../public");
        let recursos = RecursosPublicos::abrir(&public).await.unwrap();
        let ruta = "/auth.css?v=2".parse().unwrap();
        let get = recursos.responder(&Method::GET, &ruta).await.unwrap();
        let head = recursos.responder(&Method::HEAD, &ruta).await.unwrap();

        assert_eq!(
            get.headers()[header::CONTENT_TYPE],
            "text/css; charset=utf-8"
        );
        assert_eq!(
            get.headers()[header::CONTENT_LENGTH],
            head.headers()[header::CONTENT_LENGTH]
        );
        assert!(to_bytes(head.into_body(), 0).await.unwrap().is_empty());
        let cuerpo = to_bytes(get.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            cuerpo.as_ref(),
            tokio::fs::read(public.join("auth.css")).await.unwrap()
        );
        assert!(recursos.responder(&Method::POST, &ruta).await.is_none());
    }

    #[tokio::test]
    async fn sirve_select2_y_jquery_desde_el_origen_de_aitrol() {
        let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("../public");
        let recursos = RecursosPublicos::abrir(&public).await.unwrap();
        for (ruta, tipo) in [
            (
                "/adminlte/js/jquery-3.7.1.min.js",
                "text/javascript; charset=utf-8",
            ),
            (
                "/adminlte/js/select2-4.0.13.full.min.js",
                "text/javascript; charset=utf-8",
            ),
            (
                "/adminlte/css/select2-4.0.13.min.css",
                "text/css; charset=utf-8",
            ),
            ("/aitrol-select2.css", "text/css; charset=utf-8"),
            ("/selectores.js", "text/javascript; charset=utf-8"),
        ] {
            let respuesta = recursos
                .responder(&Method::GET, &ruta.parse().unwrap())
                .await
                .unwrap();
            assert_eq!(respuesta.status(), StatusCode::OK);
            assert_eq!(respuesta.headers()[header::CONTENT_TYPE], tipo);
            assert!(
                !to_bytes(respuesta.into_body(), 120_000)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[tokio::test]
    async fn sirve_el_motor_pdf_con_su_worker_y_recursos_desde_aitrol() {
        let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("../public");
        let recursos = RecursosPublicos::abrir(&public).await.unwrap();
        for (ruta, tipo) in [
            ("/visor-pdf-clinico.js", "text/javascript; charset=utf-8"),
            ("/pdfjs/pdf.min.mjs", "text/javascript; charset=utf-8"),
            (
                "/pdfjs/pdf.worker.min.mjs",
                "text/javascript; charset=utf-8",
            ),
            (
                "/pdfjs/standard_fonts/LiberationSans-Regular.ttf",
                "font/ttf",
            ),
            ("/pdfjs/wasm/openjpeg.wasm", "application/wasm"),
        ] {
            let respuesta = recursos
                .responder(&Method::GET, &ruta.parse().unwrap())
                .await
                .unwrap();
            assert_eq!(respuesta.status(), StatusCode::OK);
            assert_eq!(respuesta.headers()[header::CONTENT_TYPE], tipo);
            assert!(
                !to_bytes(respuesta.into_body(), 5_000_000)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn deja_rutas_php_y_adjuntos_fuera_del_servidor_de_estaticos() {
        for ruta in [
            "/index.php",
            "/.env",
            "/storage/informe.png",
            "/adminlte/../auth.css",
            "/adminlte/css/%2e%2e/auth.css",
            "/adminlte/css/demo.php",
            "/api/v1/clientes",
            "/pdfjs/modelo.pdf",
            "/pdfjs/wasm/script.js",
            "/pdfjs/standard_fonts/interno/archivo.ttf",
        ] {
            assert!(recurso_web(ruta).is_none(), "{ruta}");
        }
        assert!(recurso_web("/adminlte/css/adminlte.min.css").is_some());
        assert!(recurso_web("/auth-erp/empresas.jpg").is_some());
    }
}
