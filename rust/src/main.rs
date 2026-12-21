mod consola;
mod catastro_sri;
mod credenciales;
mod correo;
mod identificacion;
mod laravel;
mod modulos;
mod nativo;
mod openapi;
mod personas;
mod permisos;
mod persistencia;
#[cfg(any(windows, target_os = "linux"))]
mod postgresql;
mod preferencias_mysql;
mod preferencias_panel;
mod recursos_publicos;
mod vista_acceso;

use std::{env, error::Error, io, net::SocketAddr, path::PathBuf, process::ExitCode};

use axum::{
    Router,
    body::Bytes,
    extract::{ConnectInfo, OriginalUri, Request, State},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use tokio::net::TcpListener;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let mut argumentos = env::args_os().skip(1);
    match argumentos.next() {
        None => servidor(false)?,
        Some(comando) if comando == "--nativo" && argumentos.next().is_none() => servidor(true)?,
        Some(comando) if comando == "formularios-web" && argumentos.next().is_none() => {
            nativo::formularios_web::ejecutar()?;
        }
        Some(comando) if comando == "verificar-clave" && argumentos.next().is_none() => {
            return Ok(credenciales::verificar(io::stdin().lock())?);
        }
        Some(comando) if comando == "validar-identificacion" && argumentos.next().is_none() => {
            return Ok(identificacion::validar_entrada(io::stdin().lock())?);
        }
        Some(comando) if comando == "motor-fiscal" && argumentos.next().is_none() => {
            modulos::configuracion::empresas::firma::ejecutar_cli(io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if comando == "preferencias-panel" && argumentos.next().is_none() => {
            preferencias_panel::procesar(io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if comando == "paginar-directorio" && argumentos.next().is_none() => {
            modulos::directorios::ejecutar(io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if comando == "consultar-persona" && argumentos.next().is_none() => {
            personas::consultar(io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if comando == "homologar-sri" => {
            modulos::comercial::homologar_sri(argumentos, io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if comando == "catastro-sri" => {
            catastro_sri::ejecutar(argumentos)?;
        }
        Some(comando) if comando == "resolver-permisos" && argumentos.next().is_none() => {
            permisos::resolver(io::stdin().lock(), io::stdout().lock())?;
        }
        Some(comando) if consola::reconoce(&comando) => {
            return Ok(consola::ejecutar(&comando, argumentos)?);
        }
        Some(_) => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Comando desconocido").into()),
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn servidor(nativo: bool) -> Result<(), Box<dyn Error>> {
    let project_root = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .unwrap_or(env::current_dir()?);
    let address: SocketAddr = env::var("AITROL_LISTEN")
        .unwrap_or_else(|_| "127.0.0.1:8081".into())
        .parse()?;
    let legacy = match if nativo { Err(env::VarError::NotPresent) } else { env::var("AITROL_LARAVEL_ADDRESS") } {
        Ok(upstream) => Some(laravel::Laravel::new(address, upstream.parse()?)?),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    let base_path = env::var("AITROL_BASE_PATH").unwrap_or_else(|_| "/".into());
    let mount = base_path.trim_end_matches('/');
    if !mount.is_empty()
        && (!mount.starts_with('/')
            || mount[1..].split('/').any(|part| {
                part.is_empty()
                    || part == "."
                    || part == ".."
                    || !part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            }))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "AITROL_BASE_PATH no es válido",
        ).into());
    }

    let document = openapi::load(&project_root, if mount.is_empty() { "/" } else { mount })?;
    let document = Bytes::from(serde_json::to_vec(&document)?);
    let recursos = recursos_publicos::RecursosPublicos::abrir(&project_root.join("public")).await?;
    let swagger = include_str!("swagger.html").replace(
        "__INTERACTIVO__", if legacy.is_some() { "true" } else { "false" },
    );
    let mut routes = Router::new()
        .route("/up", get(|| async {
            Html(concat!(
                "<!doctype html><html lang=\"en\"><title>Aitrol</title>",
                "<h2>Application up</h2><p>HTTP request received.</p></html>"
            ))
        }))
        .route("/docs/api", get(move || async move { Html(swagger) }))
        .route("/docs/swagger.js", get(|| async {
            ([("content-type", "text/javascript; charset=utf-8")], include_str!("swagger.js"))
        }))
        .route("/openapi.json", get(move || async move {
            ([("content-type", "application/json")], document)
        }));
    if nativo {
        if !mount.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "El modo nativo local requiere AITROL_BASE_PATH=/").into());
        }
        routes = routes.merge(nativo::rutas(&project_root, address).await?);
    }
    let routes = routes.layer(middleware::from_fn_with_state(nativo, response_headers))
        .fallback(
            move |ConnectInfo(peer): ConnectInfo<SocketAddr>,
                  OriginalUri(uri): OriginalUri,
                  request: Request| async move {
                if let Some(respuesta) = recursos.responder(request.method(), request.uri()).await {
                    return respuesta;
                }
                match legacy {
                    Some(laravel) => laravel.forward(peer, uri, request).await,
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            },
        );
    let app = if mount.is_empty() {
        routes
    } else {
        Router::new().nest(mount, routes)
    };

    let listener = TcpListener::bind(&address).await?;
    eprintln!("Aitrol escucha en http://{}{mount}", listener.local_addr()?);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn response_headers(State(nativo): State<bool>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    if nativo {
        headers.insert("x-aitrol-runtime", HeaderValue::from_static("rust-native"));
    }
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "SAMEORIGIN"),
        ("referrer-policy", "same-origin"),
        ("permissions-policy", "camera=(), microphone=(), payment=(), usb=()"),
        ("cache-control", "private, no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    if headers
        .get("content-type")
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"))
    {
        let politica = concat!(
            "default-src 'self'; script-src 'self' https://cdn.jsdelivr.net; ",
            "style-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; img-src 'self' data:; ",
            "font-src 'self' data: https://cdn.jsdelivr.net; frame-ancestors 'self'; ",
            "form-action 'self'; base-uri 'none'; object-src 'none'"
        );
        headers.insert("content-security-policy", HeaderValue::from_static(politica));
    }
    response
}
