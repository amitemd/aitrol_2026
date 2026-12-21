mod apertura;
mod api;
pub(crate) mod archivo;
mod datos;
mod iva;
mod vista;
mod productos_api;
pub(crate) mod masivos;
pub(in crate::modulos) use productos_api::documento_multipart;

use axum::{
    Form, Json, Router,
    body::to_bytes,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use std::collections::HashMap;
use tokio::sync::Semaphore;

use crate::{
    modulos::panel::{
        infraestructura::{self, Cuenta},
        presentacion,
    },
    nativo::{Estado, host_valido, id_sesion, idioma, origen_valido},
    persistencia::{Base, Conexion},
};

pub const PRODUCTOS: &str = "/configuraciones/importaciones/productos";
pub const PERSONAS: &str = "/configuraciones/personas/importaciones";
pub const PLANTILLA: &[u8] = include_bytes!(
    "../../../../../packages/modules/inventarios/resources/plantilla-productos.xlsx"
);
static OPERACIONES: Semaphore = Semaphore::const_new(2);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Clase {
    Productos,
    Personas,
}

impl Clase {
    fn ruta(self) -> &'static str {
        match self {
            Self::Productos => PRODUCTOS,
            Self::Personas => PERSONAS,
        }
    }
    fn titulo(self) -> &'static str {
        match self {
            Self::Productos => "Importar productos",
            Self::Personas => "Importar personas",
        }
    }
    fn clave(self) -> &'static str {
        match self {
            Self::Productos => "configuracion.importaciones.productos.index",
            Self::Personas => "configuracion.personas.importaciones.index",
        }
    }
    fn tabla(self) -> &'static str {
        match self {
            Self::Productos => "inv_importaciones",
            Self::Personas => "personas_importaciones",
        }
    }
    fn ambito(self) -> &'static str {
        match self {
            Self::Productos => "id_empresa",
            Self::Personas => "id_usuario",
        }
    }
    fn limite(self) -> usize {
        (match self {
            Self::Productos => 4,
            Self::Personas => 16,
        }) * 1024
            * 1024
    }
}

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            PRODUCTOS,
            get(|State(e), h| pagina(e, h, Clase::Productos, Pantalla::Inicio))
                .post(|State(e), r| subir(e, r, Clase::Productos)),
        )
        .route(
            PERSONAS,
            get(|State(e), h| pagina(e, h, Clase::Personas, Pantalla::Inicio))
                .post(|State(e), r| subir(e, r, Clase::Personas)),
        )
        .route(
            "/configuraciones/importaciones/productos/estado",
            get(|State(e), h| pagina(e, h, Clase::Productos, Pantalla::Historial)),
        )
        .route(
            "/configuraciones/personas/importaciones/estado",
            get(|State(e), h| pagina(e, h, Clase::Personas, Pantalla::Historial)),
        )
        .route(
            "/configuraciones/importaciones/productos/plantilla",
            get(|State(e), h| pagina(e, h, Clase::Productos, Pantalla::Plantilla)),
        )
        .route(
            "/configuraciones/importaciones/productos/{id}/revisar",
            get(|State(e), h, Path(id)| {
                pagina(
                    e,
                    h,
                    Clase::Productos,
                    Pantalla::Revision(id, None, HashMap::new()),
                )
            }),
        )
        .route(
            "/configuraciones/importaciones/productos/{id}/confirmar",
            post(confirmar).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .route(
            "/configuraciones/personas/importaciones/token",
            post(api::emitir),
        )
        .route("/api/v1/personas/consultar", post(api::consultar))
        .merge(productos_api::rutas())
        .merge(masivos::rutas())
}

enum Pantalla {
    Inicio,
    Historial,
    Plantilla,
    Revision(String, Option<&'static str>, HashMap<String, String>),
}

fn permiso(cuenta: &Cuenta, clase: Clase) -> Option<u64> {
    let empresa = cuenta.empresa?;
    match clase {
        Clase::Productos if cuenta.usuario.administrador => Some(empresa.id),
        Clase::Personas if cuenta.es_global() => Some(cuenta.usuario.id),
        _ => None,
    }
}

async fn pagina(estado: Estado, headers: HeaderMap, clase: Clase, seccion: Pantalla) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let idioma = idioma(&estado, &headers);
    let contexto = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, id)? else {
            return Ok(Redirect::to("/login").into_response());
        };
        let Some(ambito) = permiso(&cuenta, clase) else {
            return Ok(StatusCode::FORBIDDEN.into_response());
        };
        let contenido = match seccion {
            Pantalla::Plantilla => {
                return Ok((
                    [
                        (
                            header::CONTENT_TYPE,
                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        ),
                        (
                            header::CONTENT_DISPOSITION,
                            "attachment; filename=\"plantilla-productos.xlsx\"",
                        ),
                        (header::CACHE_CONTROL, "private, no-store"),
                    ],
                    PLANTILLA,
                )
                    .into_response());
            }
            Pantalla::Historial => {
                return Ok((
                    [(header::CACHE_CONTROL, "private, no-store")],
                    Html(vista::historial(
                        clase,
                        &datos::historial(&mut db, clase, ambito)?,
                    )),
                )
                    .into_response());
            }
            Pantalla::Inicio => vista::inicio(
                clase,
                &datos::historial(&mut db, clase, ambito)?,
                cuenta
                    .empresa
                    .is_some_and(|e| e.configuracion_inicial_pendiente),
            ),
            Pantalla::Revision(id, error, formulario) if uuid_valido(&id) => {
                let Some((nombre, filas)) = datos::preparada(&mut db, ambito, &id)? else {
                    return Ok(StatusCode::NOT_FOUND.into_response());
                };
                let revision = datos::revision(&mut db, ambito, &filas)?;
                let elegidas = datos::selecciones(&mut db, ambito, &revision, &filas, &formulario)?;
                vista::revision(&id, &nombre, &filas, &revision, error, &elegidas)
            }
            Pantalla::Revision(..) => return Ok(StatusCode::NOT_FOUND.into_response()),
        };
        let (_, anio) = infraestructura::fecha(&mut db)?;
        let seleccion = contexto.and_then(|(empresa, sucursal, periodo)| {
            (cuenta.usuario.id_empresa == Some(empresa)).then_some((sucursal, periodo))
        });
        let cabecera = cuenta.cabecera(&mut db, seleccion, anio)?;
        Ok::<_, mysql::Error>(
            presentacion::shell(&cabecera, idioma, clase.titulo(), clase.clave(), &contenido)
                .into_response(),
        )
    })
    .await;
    resultado
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

async fn subir(estado: Estado, solicitud: Request, clase: Clase) -> Response {
    if !origen_valido(&estado, solicitud.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, solicitud.headers()) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        Ok::<_, mysql::Error>(
            Cuenta::cargar(&mut db, usuario)?.and_then(|cuenta| permiso(&cuenta, clase)),
        )
    })
    .await;
    let ambito = match resultado {
        Ok(Ok(Some(id))) => id,
        Ok(Ok(None)) => return StatusCode::FORBIDDEN.into_response(),
        _ => {
            return aviso(
                StatusCode::SERVICE_UNAVAILABLE,
                "No se pudo consultar el permiso.",
            );
        }
    };
    let Some(nombre) = solicitud
        .headers()
        .get("x-aitrol-archivo")
        .and_then(|valor| valor.to_str().ok())
        .and_then(decodificar_nombre)
    else {
        return aviso(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Selecciona un archivo válido.",
        );
    };
    let minuscula = nombre.to_ascii_lowercase();
    let excel = minuscula.ends_with(".xlsx");
    if !excel && !(clase == Clase::Productos && minuscula.ends_with(".csv")) {
        return aviso(
            StatusCode::UNPROCESSABLE_ENTITY,
            "El formato del archivo es inválido.",
        );
    }
    let Ok(bytes) = to_bytes(solicitud.into_body(), clase.limite()).await else {
        return aviso(
            StatusCode::PAYLOAD_TOO_LARGE,
            "El archivo supera el tamaño permitido.",
        );
    };
    if bytes.is_empty() {
        return aviso(StatusCode::UNPROCESSABLE_ENTITY, "El archivo está vacío.");
    }
    let (id, recepcion) = match encolar_archivo(estado.base, clase, ambito, usuario, nombre, excel, bytes) {
        Ok(cola) => cola,
        Err(status) => return aviso(status, "No se pudo iniciar la importación. Si hay otra en curso, vuelve a intentar."),
    };
    if recepcion.await == Ok(true) {
        (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({"id": id, "url": clase.ruta()})),
        )
            .into_response()
    } else {
        aviso(
            StatusCode::SERVICE_UNAVAILABLE,
            "No se pudo iniciar la importación.",
        )
    }
}

fn encolar_archivo(base: Base, clase: Clase, ambito: u64, usuario: u64, nombre: String, excel: bool,
    bytes: impl AsRef<[u8]> + Send + 'static) -> Result<(String, tokio::sync::oneshot::Receiver<bool>), StatusCode> {
    let turno = OPERACIONES.try_acquire().map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let id = identificador().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let trabajo = id.clone();
    let (registrada, recepcion) = tokio::sync::oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let _turno = turno;
        let mut db = match Conexion::abrir(base) {
            Ok(db) => db,
            Err(_) => return,
        };
        let guardada =
            datos::crear(&mut db, clase, ambito, usuario, &trabajo, &nombre, excel).is_ok();
        let _ = registrada.send(guardada);
        if !guardada {
            return;
        }
        let personas = clase == Clase::Personas;
        let limite = if personas {
            archivo::FILAS_PERSONAS
        } else {
            archivo::FILAS_PRODUCTOS
        };
        let filas = match archivo::leer(bytes.as_ref(), excel, personas) {
            Ok(filas) if !filas.is_empty() && filas.len() <= limite => filas,
            resultado => {
                let motivo = resultado
                    .err()
                    .unwrap_or(if personas {
                        "El archivo no contiene filas o supera 150.000 registros."
                    } else {
                        "El archivo no contiene filas o supera 20.000 registros."
                    });
                let _ = datos::fallar(&mut db, clase, ambito, &trabajo, motivo);
                return;
            }
        };
        drop(bytes);
        let resultado = match clase {
            Clase::Productos => datos::preparar(&mut db, ambito, usuario, &trabajo, &filas),
            Clase::Personas => {
                datos::procesar(&mut db, clase, ambito, usuario, &trabajo, &filas, None)
            }
        };
        if resultado.is_err() {
            let _ = datos::fallar(
                &mut db,
                clase,
                ambito,
                &trabajo,
                "No se pudo guardar la importación.",
            );
        }
    });
    Ok((id, recepcion))
}

async fn confirmar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(formulario): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !uuid_valido(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(recepcion) = encolar_confirmacion(estado.base.clone(), usuario, id.clone(), formulario.clone()) else {
        return aviso(
            StatusCode::TOO_MANY_REQUESTS,
            "Hay importaciones en curso. Vuelve a intentarlo.",
        );
    };
    match recepcion.await {
        Ok(Ok(StatusCode::SEE_OTHER)) => Redirect::to(PRODUCTOS).into_response(),
        Ok(Ok(StatusCode::OK)) => {
            Redirect::to(&format!("{PRODUCTOS}/{id}/revisar")).into_response()
        }
        Ok(Ok(status)) => status.into_response(),
        Ok(Err(error)) => {
            pagina(
                estado,
                headers,
                Clase::Productos,
                Pantalla::Revision(id, Some(error), formulario),
            )
            .await
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

type Confirmacion = tokio::sync::oneshot::Receiver<Result<StatusCode, &'static str>>;

fn encolar_confirmacion(base: Base, usuario: u64, trabajo: String, campos: HashMap<String, String>) -> Result<Confirmacion, StatusCode> {
    let turno = OPERACIONES.try_acquire().map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let (confirmada, recepcion) = tokio::sync::oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let _turno = turno;
        let Ok(mut db) = Conexion::abrir(base) else {
            return;
        };
        let Some(empresa) = Cuenta::cargar(&mut db, usuario)
            .ok()
            .flatten()
            .and_then(|cuenta| permiso(&cuenta, Clase::Productos))
        else {
            let _ = confirmada.send(Ok(StatusCode::FORBIDDEN));
            return;
        };
        let (filas, seleccion) =
            match datos::confirmar(&mut db, empresa, usuario, &trabajo, &campos) {
                Ok(Some(datos::Confirmacion::Importar(filas, seleccion))) => (filas, seleccion),
                Ok(Some(datos::Confirmacion::Revalidada)) => {
                    let _ = confirmada.send(Ok(StatusCode::OK));
                    return;
                }
                Ok(None) => {
                    let _ = confirmada.send(Ok(StatusCode::CONFLICT));
                    return;
                }
                Err(apertura::Error::Datos(mensaje)) => {
                    let _ = confirmada.send(Err(mensaje));
                    return;
                }
                Err(apertura::Error::Base) => return,
            };
        let _ = confirmada.send(Ok(StatusCode::SEE_OTHER));
        if let Err(error) = datos::procesar(
            &mut db,
            Clase::Productos,
            empresa,
            usuario,
            &trabajo,
            &filas,
            seleccion,
        ) {
            let mensaje = match error {
                apertura::Error::Datos(mensaje) => mensaje,
                apertura::Error::Base => "No se pudo terminar la importación.",
            };
            let _ = datos::fallar(&mut db, Clase::Productos, empresa, &trabajo, mensaje);
        }
    });
    Ok(recepcion)
}

fn aviso(estado: StatusCode, mensaje: &str) -> Response {
    (estado, Json(serde_json::json!({"message": mensaje}))).into_response()
}

fn decodificar_nombre(codificado: &str) -> Option<String> {
    if codificado.len() > 3072 {
        return None;
    }
    let mut bytes = codificado.as_bytes().iter().copied();
    let mut nombre = Vec::new();
    while let Some(byte) = bytes.next() {
        let valor = if byte == b'%' {
            let alto = char::from(bytes.next()?).to_digit(16)?;
            let bajo = char::from(bytes.next()?).to_digit(16)?;
            (alto * 16 + bajo) as u8
        } else {
            byte
        };
        nombre.push(valor);
    }
    let nombre = String::from_utf8(nombre).ok()?;
    (!nombre.is_empty()
        && nombre.chars().count() <= 255
        && !nombre
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\')))
    .then_some(nombre)
}

pub(in crate::modulos) fn identificador() -> Option<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

pub fn uuid_valido(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
