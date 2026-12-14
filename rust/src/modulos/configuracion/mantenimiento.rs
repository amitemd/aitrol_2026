use std::{
    collections::HashMap,
    fs::OpenOptions,
    io,
    path::Path,
    process::{Command, Output, Stdio},
};

use axum::{
    Json, Router,
    extract::{Path as Ruta, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

mod cola;
pub(crate) use cola::Configuracion;

use super::administracion::{self, Acceso};
use crate::{nativo::Estado, vista_acceso::escapar as e};

pub(crate) const RUTA: &str = "/configuraciones/mantenimiento";
const MENU: &str = "configuracion.mantenimiento.index";
const TITULO: &str = "Mantenimiento del servidor";
const ESTADO: &str = "/configuraciones/mantenimiento/estado";
const REINICIAR: &str = "/configuraciones/mantenimiento/reiniciar";
const SERVICIO: &str = "aitrol-rust.service";
const RECEPTOR: &str = "aitrol-rust-reiniciar.path";
const SOLICITUD: &str = "/var/lib/aitrol-mantenimiento/reiniciar";
const SIN_RECEPTOR: &str =
    "El reinicio desde la web requiere habilitar el receptor de systemd en el servidor.";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice))
        .route(ESTADO, get(estado))
        .route(REINICIAR, post(reiniciar))
        .route("/configuraciones/mantenimiento/{accion}", post(ejecutar))
}

struct Servicio {
    activo: Option<bool>,
    detalle: String,
    reinicio_disponible: bool,
    reinicio_pendiente: bool,
}

fn systemd_disponible() -> bool {
    cfg!(target_os = "linux") && Path::new("/run/systemd/system").is_dir()
}

fn systemctl(argumentos: &[&str]) -> io::Result<Output> {
    Command::new("/usr/bin/timeout")
        .args(["--kill-after=1s", "5s", "/usr/bin/systemctl"])
        .args(argumentos)
        .env_clear()
        .env("LC_ALL", "C")
        .env("SYSTEMD_COLORS", "0")
        .stdin(Stdio::null())
        .output()
}

fn receptor_activo(solicitud: &Path) -> bool {
    solicitud.parent().is_some_and(Path::is_dir)
        && systemd_disponible()
        && systemctl(&["is-active", "--quiet", RECEPTOR])
            .is_ok_and(|salida| salida.status.success())
}

fn servicio() -> Servicio {
    let solicitud = Path::new(SOLICITUD);
    let mut servicio = Servicio {
        activo: None,
        detalle: "El estado del servicio está disponible en el servidor Linux con systemd.".into(),
        reinicio_disponible: receptor_activo(solicitud),
        reinicio_pendiente: solicitud.exists(),
    };
    if !systemd_disponible() {
        return servicio;
    }
    servicio.detalle = "No se pudo consultar el estado del servicio.".into();
    if let Ok(salida) = systemctl(&["--no-pager", "--lines=0", "status", SERVICIO]) {
        servicio.activo = match salida.status.code() {
            Some(0) => Some(true),
            Some(3) => Some(false),
            _ => None,
        };
        let texto = if salida.stdout.is_empty() {
            &salida.stderr
        } else {
            &salida.stdout
        };
        if !texto.is_empty() {
            servicio.detalle = String::from_utf8_lossy(&texto[..texto.len().min(8192)])
                .trim()
                .into();
        }
    }
    servicio
}

fn sin_cache(mut respuesta: Response) -> Response {
    respuesta
        .headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    respuesta
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let configuracion = estado.mantenimiento;
    administracion::ejecutar(estado, headers, Acceso::Mantenimiento, false, move |db, sesion| {
        let cola = cola::leer(db)?;
        let mut contenido = super::vista::encabezado(TITULO, "bi-tools");
        contenido.push_str(&vista(
            &servicio(),
            filtros.get("reinicio").map(String::as_str),
        ));
        contenido.push_str(&cola.vista(
            configuracion,
            filtros.get("mantenimiento").map(String::as_str),
            RUTA,
            ESTADO,
        ));
        contenido.push_str("</div></div>");
        Ok(sin_cache(sesion.pagina(db, TITULO, MENU, &contenido)?))
    })
    .await
}

async fn estado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Mantenimiento, false, move |db, _| {
        let mut datos = cola::leer(db)?.json();
        if !filtros.get("cola").is_some_and(|valor| valor == "1") {
            let servicio = servicio();
            datos["servicio"] = json!(SERVICIO);
            datos["activo"] = json!(servicio.activo);
            datos["detalle"] = json!(servicio.detalle);
            datos["reinicio_disponible"] = json!(servicio.reinicio_disponible);
            datos["reinicio_pendiente"] = json!(servicio.reinicio_pendiente);
        }
        Ok(sin_cache(Json(datos).into_response()))
    })
    .await
}

async fn ejecutar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Ruta(clave): Ruta<String>,
) -> Response {
    let configuracion = estado.mantenimiento;
    administracion::ejecutar(estado, headers, Acceso::Mantenimiento, true, move |db, sesion| {
        let accion =
            cola::accion(&clave).ok_or(administracion::Error::Estado(StatusCode::NOT_FOUND))?;
        let resultado = |estado, codigo, datos| {
            sin_cache(if sesion.json {
                (estado, Json(datos)).into_response()
            } else {
                Redirect::to(&format!("{RUTA}?mantenimiento={codigo}")).into_response()
            })
        };
        if !configuracion.permite(accion) {
            return Ok(resultado(
                StatusCode::FORBIDDEN,
                "deshabilitada",
                json!({"message":"Esta acción está deshabilitada en el servidor."}),
            ));
        }
        if accion.requiere_postgresql() && matches!(db, crate::persistencia::Conexion::Maria(_)) {
            return Ok(resultado(
                StatusCode::SERVICE_UNAVAILABLE,
                "postgresql-requerido",
                json!({"message":cola::POSTGRESQL_REQUERIDO}),
            ));
        }
        if !cola::disponible(db)? {
            return Ok(resultado(
                StatusCode::SERVICE_UNAVAILABLE,
                "sin-tabla",
                json!({"message":cola::SIN_TABLA}),
            ));
        }
        let Some(id) = cola::registrar(db, accion, sesion.cuenta.usuario.id)? else {
            return Ok(resultado(
                StatusCode::CONFLICT,
                "ocupado",
                json!({"message":"Ya hay una acción de mantenimiento en curso."}),
            ));
        };
        let mut datos = cola::leer(db)?.json();
        datos["id"] = json!(id);
        Ok(resultado(StatusCode::ACCEPTED, "solicitada", datos))
    })
    .await
}

fn registrar_solicitud(ruta: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(ruta)?;
    Ok(())
}

async fn reiniciar(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Global, true, |_, sesion| {
        let solicitud = Path::new(SOLICITUD);
        let (estado, codigo, mensaje) = if !receptor_activo(solicitud) {
            (StatusCode::SERVICE_UNAVAILABLE, "sin-receptor", SIN_RECEPTOR)
        } else {
            match registrar_solicitud(solicitud) {
                Ok(()) => {
                    eprintln!(
                        "Mantenimiento: solicitud de reinicio de {SERVICIO}; usuario {}; empresa {}",
                        sesion.cuenta.usuario.id, sesion.empresa,
                    );
                    (StatusCode::ACCEPTED, "solicitado", "Solicitud de reinicio enviada.")
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists =>
                    (StatusCode::CONFLICT, "pendiente", "Ya hay una solicitud de reinicio pendiente."),
                Err(error) => {
                    eprintln!("Mantenimiento: no se pudo registrar el reinicio de {SERVICIO}: {error}");
                    (StatusCode::SERVICE_UNAVAILABLE, "error", "El servicio no pudo registrar la solicitud de reinicio.")
                }
            }
        };
        Ok(sin_cache(if sesion.json {
            (estado, Json(json!({"message": mensaje}))).into_response()
        } else {
            Redirect::to(&format!("{RUTA}?reinicio={codigo}")).into_response()
        }))
    }).await
}

fn vista(servicio: &Servicio, reinicio: Option<&str>) -> String {
    let (estado, color) = match servicio.activo {
        Some(true) => ("Activo", "success"),
        Some(false) => ("No activo", "warning"),
        None => ("Estado no disponible", "secondary"),
    };
    let aviso = match reinicio {
        Some("solicitado") => {
            r#"<p class="alert alert-info" role="status">Solicitud enviada. Aitrol se interrumpirá brevemente. Usa «Actualizar estado» para comprobar que volvió a estar activo.</p>"#
        }
        Some("pendiente") => {
            r#"<p class="alert alert-warning" role="status">Ya hay una solicitud de reinicio pendiente.</p>"#
        }
        Some("error") => {
            r#"<p class="alert alert-danger" role="alert">El servicio no pudo registrar la solicitud de reinicio.</p>"#
        }
        _ => "",
    };
    let nota = if !servicio.reinicio_disponible {
        format!(r#"<p class="text-body-secondary mt-3 mb-0">{SIN_RECEPTOR}</p>"#)
    } else if servicio.reinicio_pendiente {
        String::from(
            r#"<p class="text-body-secondary mt-3 mb-0">Hay un reinicio en curso o pendiente.</p>"#,
        )
    } else {
        String::new()
    };
    let deshabilitado = if !servicio.reinicio_disponible || servicio.reinicio_pendiente {
        " disabled"
    } else {
        ""
    };
    format!(
        r#"<section class="pb-3" aria-labelledby="mantenimiento-rust-titulo">{aviso}
        <div class="card mb-0"><div class="card-header d-flex justify-content-between align-items-center flex-wrap gap-3">
        <div class="d-flex flex-wrap align-items-center gap-2">
        <h2 id="mantenimiento-rust-titulo" class="h5 mb-0"><i class="bi bi-hdd-stack me-2 text-primary" aria-hidden="true"></i>Servicio Aitrol Rust</h2>
        <span class="badge text-bg-{color}">{estado}</span></div>
        <div class="d-flex flex-wrap align-items-center gap-2">
        <a class="btn btn-outline-primary" href="{RUTA}"><i class="bi bi-arrow-clockwise me-1" aria-hidden="true"></i>Actualizar estado</a>
        <form method="post" action="{REINICIAR}" data-confirmar-titulo="Reiniciar Aitrol"
            data-accion-confirmar="El servicio se interrumpirá brevemente para todos los usuarios." data-confirmar-boton="Reiniciar servicio">
        <button type="submit" class="btn btn-outline-danger"{deshabilitado}>Reiniciar servicio</button></form></div></div>
        <div class="card-body"><p><code>{SERVICIO}</code></p>
        <pre class="bg-body-tertiary border rounded p-3 mb-0" aria-label="Salida del estado del servicio">{}</pre>
        {nota}</div></div></section>"#,
        e(&servicio.detalle)
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_reinicio_no_sobrescribe_una_solicitud_pendiente() {
        let id = super::super::importaciones::identificador().unwrap();
        let ruta = std::env::temp_dir().join(format!("aitrol-reinicio-{id}"));
        registrar_solicitud(&ruta).unwrap();
        assert_eq!(
            registrar_solicitud(&ruta).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        std::fs::remove_file(ruta).unwrap();
    }

    #[test]
    fn la_vista_muestra_el_estado_y_escapa_la_salida() {
        let vista = vista(
            &Servicio {
                activo: Some(false),
                detalle: "<servicio>".into(),
                reinicio_disponible: false,
                reinicio_pendiente: false,
            },
            None,
        );
        assert!(vista.contains("No activo") && vista.contains("&lt;servicio&gt;"));
        assert!(vista.contains("disabled") && vista.contains(SIN_RECEPTOR));
    }
}
