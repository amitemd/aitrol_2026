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
use serde_json::{Value, json};

mod cola;
mod trabajo;
pub(crate) use cola::Configuracion;
pub(crate) use trabajo::procesar;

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

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice))
        .route(ESTADO, get(estado))
        .route("/configuraciones/mantenimiento/logs",get(logs))
        .route(REINICIAR, post(reiniciar))
        .route("/configuraciones/mantenimiento/{accion}", post(ejecutar))
}

struct Servicio {
    activo: Option<bool>,
    detalle: String,
    reinicio_disponible: bool,
    reinicio_pendiente: bool,
    problema_reinicio: Option<&'static str>,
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

fn estado_unidad(unidad: &str) -> Option<(String, String)> {
    if !systemd_disponible() {
        return None;
    }
    let salida = systemctl(&[
        "--no-pager",
        "show",
        "--property=LoadState,ActiveState",
        unidad,
    ])
    .ok()?;
    let texto = String::from_utf8(salida.stdout).ok()?;
    let propiedad = |buscada: &str| {
        texto
            .lines()
            .filter_map(|linea| linea.split_once('='))
            .find_map(|(campo, valor)| (campo == buscada).then(|| valor.to_owned()))
    };
    Some((propiedad("LoadState")?, propiedad("ActiveState")?))
}

fn problema_reinicio(
    solicitud: &Path,
    principal: Option<&(String, String)>,
) -> Option<&'static str> {
    match principal {
        None => return Some("El proceso web no pudo consultar systemd en este servidor."),
        Some((carga, _)) if carga != "loaded" => {
            return Some("systemd no tiene cargado aitrol-rust.service.");
        }
        _ => (),
    }
    match estado_unidad(RECEPTOR)
        .as_ref()
        .map(|(carga, estado)| (carga.as_str(), estado.as_str()))
    {
        Some(("loaded", "active")) => (),
        Some(("loaded", _)) => {
            return Some("aitrol-rust-reiniciar.path está instalado, pero no está activo.");
        }
        _ => return Some("Falta cargar aitrol-rust-reiniciar.path en systemd."),
    }
    let escribible = solicitud.parent().is_some_and(|directorio| {
        directorio.is_dir()
            && Command::new("/usr/bin/test")
                .arg("-w")
                .arg(directorio)
                .stdin(Stdio::null())
                .status()
                .is_ok_and(|estado| estado.success())
    });
    (!escribible).then_some(
        "La cuenta de Rust necesita acceso de escritura a la carpeta de solicitudes de reinicio.",
    )
}

fn servicio() -> Servicio {
    let solicitud = Path::new(SOLICITUD);
    let principal = estado_unidad(SERVICIO);
    let problema_reinicio = problema_reinicio(solicitud, principal.as_ref());
    let mut servicio = Servicio {
        activo: None,
        detalle: "El estado del servicio está disponible en el servidor Linux con systemd.".into(),
        reinicio_disponible: problema_reinicio.is_none(),
        reinicio_pendiente: solicitud.exists(),
        problema_reinicio,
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

// El informe del trabajador permite usar la cola. Nunca autoriza comandos o unidades.
fn informe(datos: &[u8], ahora: u64) -> Option<Servicio> {
    let valor: Value = serde_json::from_slice(datos).ok()?;
    if valor["servicio"] != SERVICIO || ahora.checked_sub(valor["ts"].as_u64()?)? > 90 {
        return None;
    }
    let activo = match valor["estado"].as_str()? {
        "active" => true,
        "failed" | "inactive" => false,
        _ => return None,
    };
    let pendiente = match valor["canal"].as_str()? {
        "listo" => false,
        "pendiente" => true,
        _ => return None,
    };
    Some(Servicio {
        activo: Some(activo),
        detalle: "El servicio de mantenimiento verificará el reinicio.".into(),
        reinicio_disponible: true,
        reinicio_pendiente: pendiente,
        problema_reinicio: None,
    })
}

fn trabajador(ruta: &Path, habilitado: bool) -> Option<Servicio> {
    use std::{io::Read, time::SystemTime};
    if !habilitado || !ruta.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(ruta)
        .ok()?
        .take(513)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 512 {
        return None;
    }
    informe(
        &bytes,
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let configuracion = estado.mantenimiento;
    let ruta = estado
        .raiz_proyecto
        .join("storage/framework/aitrol-rust.json");
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Mantenimiento,
        false,
        move |db, sesion| {
            let cola = cola::leer(db)?;
            let mut rust =
                trabajador(&ruta, configuracion.web && cola.tabla).unwrap_or_else(servicio);
            rust.reinicio_disponible &= !cola.ocupado;
            let mut contenido = super::vista::encabezado(TITULO, "bi-tools");
            contenido.push_str(r#"<div class="mb-3"><a class="btn btn-outline-primary" href="/configuraciones/mantenimiento/logs"><i class="bi bi-journal-text"></i> Historial del servicio Rust</a></div>"#);
            contenido.push_str(&vista(&rust, filtros.get("reinicio").map(String::as_str)));
            contenido.push_str(&cola.vista(
                configuracion,
                filtros.get("mantenimiento").map(String::as_str),
                RUTA,
                ESTADO,
            ));
            contenido.push_str("</div></div>");
            if sesion.inertia_administracion {
                super::vista::montar_administracion(&mut contenido, "Mantenimiento", ESTADO);
            }
            Ok(sin_cache(sesion.pagina(db, TITULO, MENU, &contenido)?))
        },
    )
    .await
}

async fn logs(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>)->Response{
    use std::fmt::Write as _;
    administracion::ejecutar(estado,headers,Acceso::Mantenimiento,false,move|db,s|{
        use super::administracion::Error;
        let desde=q.get("desde").map_or("",String::as_str);
        let hasta=q.get("hasta").map_or("",String::as_str);
        let descripcion=q.get("descripcion").map_or("",String::as_str).trim();
        for (campo,dia) in [("desde",desde),("hasta",hasta)] {if !dia.is_empty()&&!aitrol::fiscal::fecha_iso_valida(dia){return Err(Error::Campo(campo,"Indica una fecha válida."));}}
        if !desde.is_empty()&&!hasta.is_empty()&&desde>hasta{return Err(Error::Campo("hasta","La fecha final debe ser igual o posterior a la inicial."));}
        if descripcion.chars().count()>150{return Err(Error::Campo("descripcion","Escribe hasta 150 caracteres."));}
        let mut contenido=super::vista::encabezado("Historial del servicio Rust","bi-journal-text");
        write!(contenido,r#"<a class="btn btn-outline-secondary mb-3" href="{RUTA}">Volver a mantenimiento</a><section class="card"><div class="card-body"><form class="row g-3 align-items-end" method="get"><label class="col-md-3">Desde<input class="form-control" type="date" name="desde" value="{}"></label><label class="col-md-3">Hasta<input class="form-control" type="date" name="hasta" value="{}"></label><label class="col-md-4">Descripción<input class="form-control" name="descripcion" maxlength="150" value="{}"></label><div class="col-md-2"><button class="btn btn-primary">Filtrar</button></div></form></div><div class="table-responsive"><table class="table mb-0"><thead><tr><th>Evento del servicio</th></tr></thead><tbody>"#,e(desde),e(hasta),e(descripcion)).unwrap();
        let salida=if systemd_disponible(){
            let mut comando=Command::new("/usr/bin/timeout");
            comando.args(["--kill-after=1s","8s","/usr/bin/journalctl","--unit=aitrol-rust.service","--no-pager","--output=short-iso","--lines=200","--reverse","--quiet"]);
            if !desde.is_empty(){comando.arg(format!("--since={desde} 00:00:00"));}
            if !hasta.is_empty(){comando.arg(format!("--until={hasta} 23:59:59"));}
            comando.env_clear().env("LC_ALL","C").stdin(Stdio::null()).output().ok().filter(|s|s.status.success())
        }else{None};
        if let Some(salida)=salida {
            let texto=String::from_utf8_lossy(&salida.stdout);let filtro=descripcion.to_lowercase();let mut n=0;
            for linea in texto.lines().take(200){
                let limpia=linea.split(" {\"").next().unwrap_or("");let minuscula=limpia.to_lowercase();
                if !minuscula.contains(&filtro){continue;}
                let visible=if ["password","contraseña","authorization","bearer ","token=","secret=","db_password","private key"].iter().any(|p|minuscula.contains(p)){"Evento con credenciales omitido".to_owned()}else{limpia.chars().take(1500).collect()};
                write!(contenido,"<tr><td class=\"text-break\">{}</td></tr>",e(&visible)).unwrap();n+=1;
            }
            if n==0{contenido.push_str(r#"<tr><td class="text-body-secondary">Sin eventos para los filtros seleccionados.</td></tr>"#);}
        }else{contenido.push_str(r#"<tr><td class="text-body-secondary">El diario del servicio está disponible en Linux con systemd y acceso de lectura al servicio Aitrol.</td></tr>"#);}
        contenido.push_str("</tbody></table></div><div class=\"card-footer small text-body-secondary\">Hasta 200 eventos recientes del servicio Aitrol.</div></section></div></div>");
        let mut respuesta=sin_cache(s.pagina(db,"Historial del servicio Rust",MENU,&contenido)?);
        respuesta.headers_mut().insert("referrer-policy",header::HeaderValue::from_static("no-referrer"));Ok(respuesta)
    }).await
}

async fn estado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let web = estado.mantenimiento.web;
    let ruta = estado
        .raiz_proyecto
        .join("storage/framework/aitrol-rust.json");
    administracion::ejecutar(estado, headers, Acceso::Mantenimiento, false, move |db, _| {
        let cola = cola::leer(db)?;
        let mut datos = cola.json();
        let informe = trabajador(&ruta, web && cola.tabla);
        if let Some(rust) = &informe {
            let activo = rust.activo == Some(true);
            datos["servicioRust"] = json!({
                "estado": if activo {"Activo"} else {"No activo"},
                "color": if activo {"success"} else {"warning"},
                "disponible": rust.reinicio_disponible,
                "pendiente": rust.reinicio_pendiente,
                "nota": if rust.reinicio_pendiente {"Hay un reinicio en curso o pendiente."} else {""}
            });
        }
        if !filtros.get("cola").is_some_and(|valor| valor == "1") {
            let servicio = informe.unwrap_or_else(servicio);
            datos["servicio"] = json!(SERVICIO);
            datos["activo"] = json!(servicio.activo);
            datos["detalle"] = json!(servicio.detalle);
            datos["reinicio_disponible"] = json!(servicio.reinicio_disponible);
            datos["reinicio_pendiente"] = json!(servicio.reinicio_pendiente);
            datos["problema_reinicio"] = json!(servicio.problema_reinicio);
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
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Mantenimiento,
        true,
        move |db, sesion| {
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
            if matches!(db, crate::persistencia::Conexion::Maria(_))
            {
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
        },
    )
    .await
}

fn registrar_solicitud(ruta: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(ruta)?;
    Ok(())
}

async fn reiniciar(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    let web = estado.mantenimiento.web;
    let ruta = estado
        .raiz_proyecto
        .join("storage/framework/aitrol-rust.json");
    administracion::ejecutar(estado, headers, Acceso::Global, true, move |db, sesion| {
        let solicitud = Path::new(SOLICITUD);
        let cola = cola::leer(db)?;
        let (estado, codigo, mensaje) = if cola.ocupado || solicitud.exists() {
            (StatusCode::CONFLICT, "ocupado", "Ya hay una solicitud de mantenimiento en curso.")
        } else if let Some(informe) = trabajador(&ruta, web && cola.tabla) {
            if informe.reinicio_pendiente || cola::reiniciar(db, sesion.cuenta.usuario.id)?.is_none() {
                (StatusCode::CONFLICT, "ocupado", "Ya hay una solicitud de mantenimiento en curso.")
            } else {
                (StatusCode::ACCEPTED, "cola", "Reinicio en cola. El panel mostrará el resultado.")
            }
        } else if let Some(problema) = problema_reinicio(solicitud, estado_unidad(SERVICIO).as_ref()) {
            (StatusCode::SERVICE_UNAVAILABLE, "sin-receptor", problema)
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
        Some("ocupado") => {
            r#"<p class="alert alert-warning" role="status">Ya hay una solicitud de mantenimiento en curso.</p>"#
        }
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
    let nota = if let Some(problema) = servicio.problema_reinicio {
        format!(
            r#"<p class="text-body-secondary mt-3 mb-0">{}</p>"#,
            e(problema)
        )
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
        <span class="badge text-bg-{color}" data-rust-estado>{estado}</span></div>
        <div class="d-flex flex-wrap align-items-center gap-2">
        <a data-actualizar-servicio class="btn btn-outline-primary" href="{RUTA}"><i class="bi bi-arrow-clockwise me-1" aria-hidden="true"></i>Actualizar estado</a>
        <form method="post" action="{REINICIAR}" data-confirmar-titulo="Reiniciar Aitrol"
            data-accion-confirmar="El servicio se interrumpirá brevemente para todos los usuarios." data-confirmar-boton="Reiniciar servicio">
        <button type="submit" data-reinicio-rust class="btn btn-outline-danger"{deshabilitado}>Reiniciar servicio</button></form></div></div>
        <div class="card-body"><p><code>{SERVICIO}</code></p>
        <pre class="bg-body-tertiary border rounded p-3 mb-0" aria-label="Salida del estado del servicio">{}</pre>
        <div data-rust-nota>{nota}</div><p data-rust-resultado class="mb-0 mt-2" role="status"></p></div></div></section>"#,
        e(&servicio.detalle)
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_admite_informe_reciente_para_el_servicio_fijo() {
        let mut datos = json!({"servicio":SERVICIO, "ts":100, "estado":"active", "canal":"listo"});
        let leer = |v: &Value, ahora| informe(v.to_string().as_bytes(), ahora);
        assert_eq!(leer(&datos, 190).unwrap().activo, Some(true));
        assert!(leer(&datos, 191).is_none() && leer(&datos, 99).is_none());
        datos["canal"] = json!("pendiente");
        assert!(leer(&datos, 101).unwrap().reinicio_pendiente);
        datos["canal"] = json!("receptor");
        assert!(leer(&datos, 101).is_none());
        datos["canal"] = json!("listo");
        datos["servicio"] = json!("otro.service");
        assert!(leer(&datos, 101).is_none());
    }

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
                problema_reinicio: Some("Falta cargar el receptor."),
            },
            None,
        );
        assert!(vista.contains("No activo") && vista.contains("&lt;servicio&gt;"));
        assert!(vista.contains("disabled") && vista.contains("Falta cargar el receptor."));
    }
}
