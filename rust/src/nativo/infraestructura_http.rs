use super::{Estado, host_valido};
use axum::{
    Router,
    body::to_bytes,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{
    fs,
    io::{Read, Write},
    path::{Path as Archivo, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

const MAXIMO: usize = 64 * 1024 * 1024;

#[derive(Clone, Default)]
pub(super) struct Configuracion {
    claves: Arc<Vec<String>>,
    local: bool,
}

impl Configuracion {
    pub(super) fn nueva(entorno: &str, clave: &str, anteriores: &str) -> Self {
        Self {
            claves: Arc::new(
                std::iter::once(clave)
                    .chain(anteriores.split(',').map(str::trim))
                    .filter(|c| !c.is_empty())
                    .map(str::to_owned)
                    .collect(),
            ),
            local: entorno == "local",
        }
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/adminlte/{*page}", get(demo))
        .route("/sanctum/csrf-cookie", get(csrf))
        .route("/storage/{*path}", get(descargar).put(recibir))
}

fn destino(raiz: &Archivo, ruta: &str, crear: bool) -> Option<PathBuf> {
    if ruta.is_empty()
        || ruta.len() > 1024
        || ruta.contains(['\\', ':'])
        || ruta.chars().any(char::is_control)
    {
        return None;
    }
    let partes = ruta.split('/').collect::<Vec<_>>();
    if partes
        .iter()
        .any(|p| p.is_empty() || matches!(*p, "." | "..") || p.ends_with('.') || p.ends_with(' '))
    {
        return None;
    }
    let raiz = raiz.canonicalize().ok()?;
    let mut carpeta = raiz.clone();
    for parte in &partes[..partes.len() - 1] {
        carpeta.push(parte);
        match fs::symlink_metadata(&carpeta) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Err(e) if crear && e.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&carpeta).ok()?
            }
            _ => return None,
        }
        if carpeta.canonicalize().ok()? != carpeta {
            return None;
        }
    }
    let archivo = carpeta.join(partes.last()?);
    match fs::symlink_metadata(&archivo) {
        Ok(m)
            if m.is_file()
                && !m.file_type().is_symlink()
                && archivo.canonicalize().ok()? == archivo =>
        {
            Some(archivo)
        }
        Err(e) if crear && e.kind() == std::io::ErrorKind::NotFound => Some(archivo),
        _ => None,
    }
}

fn leer(archivo: &Archivo) -> Result<Vec<u8>, StatusCode> {
    let mut datos = Vec::new();
    fs::File::open(archivo)
        .and_then(|f| f.take(MAXIMO as u64 + 1).read_to_end(&mut datos))
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if datos.len() > MAXIMO {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(datos)
}

async fn demo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(pagina): Path<String>,
    metodo: axum::http::Method,
    uri: axum::http::Uri,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Ok(recursos) =
        crate::recursos_publicos::RecursosPublicos::abrir(&estado.raiz_proyecto.join("public"))
            .await
    {
        if let Some(respuesta) = recursos.responder(&metodo, &uri).await {
            return respuesta;
        }
    }
    if !estado.infraestructura_http.local {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !pagina.strip_suffix(".html").is_some_and(|p| {
        p.split('/').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
    }) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let raiz = estado.raiz_proyecto.join("resources/views/adminlte/demo");
    match tokio::task::spawn_blocking(move || {
        destino(&raiz, &pagina, false)
            .ok_or(StatusCode::NOT_FOUND)
            .and_then(|f| leer(&f))
    })
    .await
    {
        Ok(Ok(datos)) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=UTF-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            datos,
        )
            .into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn csrf(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers)
        || headers
            .get(header::ORIGIN)
            .is_some_and(|_| !super::origen_valido(&estado, &headers))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(token) = crate::credenciales::secreto_recuperacion() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let cookie = format!(
        "XSRF-TOKEN={token}; Path=/; SameSite=Strict; Max-Age=1800{}",
        if super::origen_peticion(&estado, &headers).is_some_and(|origen| origen.starts_with("https://")) {
            "; Secure"
        } else {
            ""
        }
    );
    (
        StatusCode::NO_CONTENT,
        [
            (header::SET_COOKIE, cookie.as_str()),
            (header::CACHE_CONTROL, "no-store"),
        ],
    )
        .into_response()
}

fn autorizado(config: &Configuracion, uri: &axum::http::Uri, subir: bool, ahora: u64) -> bool {
    let Some(query) = uri.query() else {
        return false;
    };
    let mut firma = None;
    let mut vence = None;
    let mut upload = None;
    let mut partes = Vec::new();
    for parametro in query.split('&') {
        let Some((clave, valor)) = parametro.split_once('=') else {
            return false;
        };
        match clave {
            "signature" if firma.is_none() => {
                firma = Some(valor);
                continue;
            }
            "expires" if vence.is_none() => vence = valor.parse::<u64>().ok(),
            "upload" if upload.is_none() => upload = Some(valor),
            _ => return false,
        }
        partes.push(parametro);
    }
    if vence.is_none_or(|v| v < ahora)
        || subir != upload.is_some_and(|v| matches!(v, "1" | "true" | "on" | "yes"))
    {
        return false;
    }
    let Some(firma) = firma.filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
    else {
        return false;
    };
    let Ok(bytes) = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&firma[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let mensaje = format!("{}?{}", uri.path().trim_end_matches('/'), partes.join("&"));
    config.claves.iter().any(|clave| {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(clave.as_bytes()).expect("HMAC acepta cualquier clave");
        mac.update(mensaje.as_bytes());
        mac.verify_slice(&bytes).is_ok()
    })
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(ruta): Path<String>,
    uri: axum::http::Uri,
) -> Response {
    if !host_valido(&estado, &headers)
        || !autorizado(&estado.infraestructura_http, &uri, false, ahora())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let raiz = estado.archivos_privados.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        destino(&raiz, &ruta, false)
            .ok_or(StatusCode::NOT_FOUND)
            .and_then(|f| leer(&f))
    })
    .await;
    match resultado {
        Ok(Ok(datos)) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream"),
                (header::CONTENT_DISPOSITION, "attachment"),
                (header::CACHE_CONTROL, "private, no-store"),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; sandbox",
                ),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            datos,
        )
            .into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn recibir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(ruta): Path<String>,
    solicitud: Request,
) -> Response {
    if !host_valido(&estado, &headers)
        || !autorizado(&estado.infraestructura_http, solicitud.uri(), true, ahora())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(datos) = to_bytes(solicitud.into_body(), MAXIMO).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let raiz = estado.archivos_privados.clone();
    let resultado = tokio::task::spawn_blocking(move || -> Result<(), StatusCode> {
        let archivo = destino(&raiz, &ruta, true).ok_or(StatusCode::NOT_FOUND)?;
        let id = crate::credenciales::secreto_recuperacion()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let temporal = archivo.with_file_name(format!(".carga-{id}.tmp"));
        let mut opciones = fs::OpenOptions::new();
        opciones.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.mode(0o600);
        }
        let mut file = opciones
            .open(&temporal)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let escrito = file.write_all(&datos).and_then(|_| file.sync_all());
        drop(file);
        let resultado = escrito.and_then(|_| fs::rename(&temporal, &archivo));
        if resultado.is_err() {
            let _ = fs::remove_file(&temporal);
        }
        resultado.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    })
    .await;
    match resultado {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn firma_relativa_impide_cambiar_la_ruta_la_operacion_y_el_vencimiento() {
        let configuracion = Configuracion::nueva("production", "clave-de-prueba", "anterior");
        let firmar = |ruta: &str, clave: &str| {
            let mut hmac = Hmac::<Sha256>::new_from_slice(clave.as_bytes()).unwrap();
            hmac.update(ruta.as_bytes());
            format!("{ruta}&signature={:x}", hmac.finalize().into_bytes())
                .parse::<axum::http::Uri>()
                .unwrap()
        };
        let descarga = firmar("/storage/expedientes/a.pdf?expires=100", "anterior");
        assert!(autorizado(&configuracion, &descarga, false, 100));
        assert!(!autorizado(&configuracion, &descarga, true, 100));
        assert!(!autorizado(&configuracion, &descarga, false, 101));
        let otra = descarga
            .to_string()
            .replace("a.pdf", "b.pdf")
            .parse()
            .unwrap();
        assert!(!autorizado(&configuracion, &otra, false, 99));
        let subida = firmar(
            "/storage/expedientes/a.pdf?expires=100&upload=1",
            "clave-de-prueba",
        );
        assert!(autorizado(&configuracion, &subida, true, 99));
        assert!(!autorizado(&configuracion, &subida, false, 99));
    }
}
