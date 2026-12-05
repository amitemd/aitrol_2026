use axum::{
    Form, Json, Router,
    extract::{DefaultBodyLimit, OriginalUri, Path, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get, post},
};
use std::collections::HashMap;

use crate::{
    modulos::{
        panel::infraestructura::{Cuenta, fecha},
        selectores,
    },
    nativo::{Estado, error_json, host_valido, id_sesion, origen_valido},
    persistencia::{Conexion, Consulta},
};

use super::{
    aplicacion, consulta, perfil, registro,
    dominio::{PanelFicha, RECURSOS, RechazoTurno, Repositorio, Unidad, VistaAgenda},
    persistencia::DatosClinicos,
    vista,
};

#[derive(Clone, Copy)]
enum Pantalla {
    Agenda,
    Ficha(u64),
    Recurso(usize),
    Hospital,
    Camas,
    Censo(Unidad),
}

pub fn rutas(origen_laravel: Option<String>) -> Router<Estado> {
    [
        ("/hospital", Pantalla::Hospital),
        ("/hospital/recepcion", Pantalla::Camas),
    ]
    .into_iter()
    .fold(Router::new(), |router, (ruta, pantalla)| {
        router.route(
            ruta,
            get(move |State(estado), headers, Query(filtros)| {
                cargar(estado, headers, filtros, pantalla)
            }),
        )
    })
    .route(
        "/hospital/servicios/{area}",
        get(
            |State(estado), headers, Path(area): Path<String>, Query(filtros)| async move {
                let Some(unidad) = Unidad::desde(&area) else {
                    return StatusCode::NOT_FOUND.into_response();
                };
                cargar(estado, headers, filtros, Pantalla::Censo(unidad)).await
            },
        ),
    )
    .merge(match origen_laravel {
        Some(origen) => rutas_ambulatorio_laravel(origen),
        None => rutas_ambulatorio_nativo(),
    })
}

fn rutas_ambulatorio_laravel(origen: String) -> Router<Estado> {
    let redirigir = move |metodo: Method, OriginalUri(uri): OriginalUri| {
        let origen = origen.clone();
        async move {
            if !matches!(metodo, Method::GET | Method::HEAD) {
                return (
                    StatusCode::CONFLICT,
                    "Ambulatorio está en Laravel. Vuelve a abrir la ficha para continuar allí.",
                )
                    .into_response();
            }

            let ruta = uri.path_and_query().map_or("/ambulatorio", |ruta| ruta.as_str());
            Redirect::temporary(&format!("{origen}{ruta}")).into_response()
        }
    };

    Router::new()
        .route("/ambulatorio", any(redirigir.clone()))
        .route("/ambulatorio/{*ruta}", any(redirigir.clone()))
        .route("/configuraciones/catalogos-ambulatorio", any(redirigir))
}

fn rutas_ambulatorio_nativo() -> Router<Estado> {
    Router::new()
    .route(
        "/ambulatorio",
        get(|State(estado), headers, Query(filtros)| cargar(estado, headers, filtros, Pantalla::Agenda)),
    )
    .route("/ambulatorio/buscar", post(buscar))
    .route("/ambulatorio/selectores/{campo}", get(buscar_opciones))
    .route("/ambulatorio/turnos", post(agendar))
    .route("/ambulatorio/turnos/{id}/reprogramar", post(reprogramar))
    .route("/ambulatorio/turnos/{id}/recepcion", post(recepcion))
    .route("/ambulatorio/turnos/{id}/atencion", post(atencion))
    .route("/ambulatorio/catalogos/cie10", get(buscar_cie10))
    .route(
        "/ambulatorio/turnos/{id}/notas",
        post(guardar_nota).layer(DefaultBodyLimit::max(524_288)),
    )
    .route(
        "/ambulatorio/turnos/{id}/registros",
        post(guardar_registro).layer(DefaultBodyLimit::max(3 * 1024 * 1024)),
    )
    .route("/ambulatorio/turnos/{id}/adjuntos/{registro}", get(descargar_adjunto))
    .route(
        "/ambulatorio/turnos/{id}",
        get(
            |State(estado), headers, Path(id): Path<u64>, Query(filtros)| {
                cargar(estado, headers, filtros, Pantalla::Ficha(id))
            },
        ),
    )
    .route(
        "/ambulatorio/recursos/{tipo}",
        get(
            |State(estado), headers, Path(tipo): Path<String>, Query(filtros)| async move {
                let Some(indice) = RECURSOS.iter().position(|(clave, _, _, _)| *clave == tipo)
                else {
                    return StatusCode::NOT_FOUND.into_response();
                };
                cargar(estado, headers, filtros, Pantalla::Recurso(indice)).await
            },
        )
        .post(
            |State(estado), headers, Path(tipo): Path<String>, Form(form)| {
                guardar_recurso(estado, headers, tipo, None, form)
            },
        )
        .layer(DefaultBodyLimit::max(65_536)),
    )
    .route(
        "/ambulatorio/recursos/{tipo}/{id}",
        post(
            |State(estado), headers, Path((tipo, id)): Path<(String, u64)>, Form(form)| {
                guardar_recurso(estado, headers, tipo, Some(id), form)
            },
        )
        .put(
            |State(estado), headers, Path((tipo, id)): Path<(String, u64)>, Form(form)| {
                guardar_recurso(estado, headers, tipo, Some(id), form)
            },
        )
        .layer(DefaultBodyLimit::max(65_536)),
    )
}

async fn buscar_cie10(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(mut parametros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(termino) = parametros.remove("q").filter(|q| (2..=100).contains(&q.trim().chars().count())) else {
        return error_json(StatusCode::UNPROCESSABLE_ENTITY, "q", "Escribe entre 2 y 100 caracteres.");
    };
    let pagina = parametros.get("page").map_or(Some(1), |pagina| pagina.parse::<u32>().ok());
    let Some(pagina) = pagina.filter(|pagina| (1..=750).contains(pagina)) else {
        return error_json(StatusCode::UNPROCESSABLE_ENTITY, "page", "La página del catálogo es inválida.");
    };
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "escribir", move |db, _, _| {
        consulta::buscar(db, &termino, pagina)
            .map(|datos| Json(datos).into_response())
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }).await
}

async fn guardar_nota(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Json(datos): Json<serde_json::Value>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let estado_cifrado = estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "escribir", move |db, empresa, cuenta| {
        let respuesta = consulta::Solicitud::leer(datos).and_then(|nota| {
            let cifrado = estado_cifrado.as_deref().ok_or(consulta::Error::Cifrado)?;
            consulta::guardar(db, cifrado, empresa, id, actor, cuenta.usuario.administrador, nota)
        });
        Ok(match respuesta {
            Ok((revision, incompleto)) => Json(serde_json::json!({"revision": revision, "incompleto": incompleto})).into_response(),
            Err(error) => {
                let (estado, campo, mensaje) = error.respuesta();
                error_json(estado, campo, mensaje)
            }
        })
    }).await
}

async fn guardar_registro(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Json(datos): Json<serde_json::Value>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let cifrado = estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "escribir", move |db, empresa, cuenta| {
        let resultado = registro::Solicitud::leer(datos).and_then(|solicitud| {
            let cifrado = cifrado.as_deref().ok_or(consulta::Error::Cifrado)?;
            let panel = solicitud.panel.clave();
            registro::guardar(db, cifrado, empresa, id, actor, cuenta.usuario.administrador, solicitud)?;
            Ok(format!("/ambulatorio/turnos/{id}?panel={panel}#panel-clinico"))
        });
        Ok(match resultado {
            Ok(destino) => Json(serde_json::json!({"destino": destino})).into_response(),
            Err(error) => {
                let (estado, campo, mensaje) = error.respuesta();
                error_json(estado, campo, mensaje)
            }
        })
    }).await
}

async fn descargar_adjunto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, archivo)): Path<(u64, u64)>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let cifrado = estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "leer", move |db, empresa, _| {
        let cifrado = cifrado.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let (mime, bytes) = registro::adjunto(db, cifrado, empresa, id, archivo)
            .map_err(|error| error.respuesta().0)?;
        let extension = match mime { "image/png" => "png", "image/jpeg" => "jpg", _ => "pdf" };
        let vista = mime.starts_with("image/") && filtros.get("vista").is_some_and(|valor| matches!(valor.as_str(), "1" | "true"));
        let disposicion = if vista { "inline" } else { "attachment" };
        Ok(([
            ("content-type", mime.to_owned()),
            ("content-disposition", format!("{disposicion}; filename=\"adjunto-clinico.{extension}\"")),
            ("cache-control", "private, no-store".into()),
            ("x-content-type-options", "nosniff".into()),
        ], bytes).into_response())
    }).await
}

async fn buscar_opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(campo): Path<String>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !matches!(
        campo.as_str(),
        "profesionales" | "consultorio" | "especialidad" | "seguro"
    ) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.index",
        "leer",
        move |db, empresa, _| {
            let fallo = |_| StatusCode::SERVICE_UNAVAILABLE;
            let Some((patron, salto, inicial)) = selectores::consulta(&parametros) else {
                return Ok(selectores::respuesta(Vec::<(String, String)>::new()));
            };
            let limite = selectores::LIMITE + 1;
            if campo == "profesionales" {
                let filas = buscar_profesionales(db, empresa, &patron, salto).map_err(fallo)?;
                return Ok(selectores::respuesta_catalogo(filas, inicial));
            }
            let filas: Vec<(String, String)> = db
                .exec(
                    format!(
                        "SELECT DISTINCT nombre, nombre AS etiqueta FROM amb_catalogos_agenda
            WHERE id_empresa = ? AND campo = ? AND LOWER(nombre) LIKE ? ESCAPE '!'
            ORDER BY nombre LIMIT {limite} OFFSET ?"
                    ),
                    (empresa, campo, patron, salto),
                )
                .map_err(fallo)?;
            Ok(selectores::respuesta_catalogo(filas, inicial))
        },
    )
    .await
}

fn buscar_profesionales(
    db: &mut Conexion,
    empresa: u64,
    patron: &str,
    salto: u64,
) -> mysql::Result<Vec<(u64, String)>> {
    let mut filas = Vec::new();
    let mut leidos = 0;
    let mut autorizados = 0;
    loop {
        let candidatos: Vec<(u64,String)> = db.exec(
            "SELECT id,name FROM users WHERE id_empresa = ? AND activo AND LOWER(name) LIKE ? ESCAPE '!'
             ORDER BY name,id LIMIT 50 OFFSET ?", (empresa,patron,leidos))?;
        if candidatos.is_empty() {
            break;
        }
        leidos += candidatos.len() as u64;
        for (id, nombre) in candidatos {
            if Cuenta::cargar(db, id)?.as_ref().is_some_and(es_clinico) {
                if autorizados >= salto {
                    filas.push((id, nombre));
                }
                autorizados += 1;
                if filas.len() > selectores::LIMITE {
                    return Ok(filas);
                }
            }
        }
    }
    Ok(filas)
}

async fn guardar_recurso(
    estado: Estado,
    headers: HeaderMap,
    tipo: String,
    id: Option<u64>,
    form: HashMap<String, String>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(&(tipo, _, _, personal)) = RECURSOS.iter().find(|(clave, _, _, _)| *clave == tipo)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some((nombre, detalle)) = aplicacion::recurso(&form, tipo) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Revisa el nombre y el detalle del recurso.",
        )
            .into_response();
    };
    let edicion = if let Some(id) = id {
        let Some(revision) = form
            .get("revision")
            .and_then(|valor| valor.parse::<u64>().ok())
            .filter(|&valor| valor > 0)
        else {
            return StatusCode::UNPROCESSABLE_ENTITY.into_response();
        };
        Some((id, revision))
    } else {
        None
    };
    let accion = if edicion.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.ficha",
        accion,
        move |db, empresa, _| {
            let resultado = DatosClinicos(db)
                .guardar_recurso(empresa, actor, tipo, personal, edicion, &nombre, &detalle)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            Ok(match resultado {
                Ok(()) => Redirect::to(&format!("/ambulatorio/recursos/{tipo}")).into_response(),
                Err(RechazoTurno::RevisionObsoleta) => (
                    StatusCode::CONFLICT,
                    "El recurso cambió. Recarga la página antes de guardarlo.",
                )
                    .into_response(),
                Err(_) => StatusCode::NOT_FOUND.into_response(),
            })
        },
    )
    .await
}

async fn buscar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if id_sesion(&estado, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(filtros) = aplicacion::filtros(&form) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Revisa las fechas y los filtros de búsqueda.",
        )
            .into_response();
    };
    if !estado.guardar_busqueda_ambulatoria(&headers, filtros) {
        return Redirect::to("/login").into_response();
    }
    Redirect::to("/ambulatorio?vista=busqueda#turnos").into_response()
}

async fn agendar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(reserva) = aplicacion::reserva(&form) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Revisa la identificación, el horario y los datos del turno.",
        )
            .into_response();
    };
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.index",
        "escribir",
        move |db, empresa, _| {
            let profesional = Cuenta::cargar(db, reserva.profesional)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if !profesional.is_some_and(|cuenta| {
                cuenta.usuario.id_empresa == Some(empresa) && es_clinico(&cuenta)
            }) {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selecciona un profesional activo con permisos clínicos.",
                )
                    .into_response());
            }
            DatosClinicos(db)
                .agendar(empresa, actor, reserva)
                .map(|resultado| responder_turno(resultado.map(|_| ())))
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
        },
    )
    .await
}

async fn recepcion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(destino) = form
        .get("estado")
        .filter(|estado| {
            matches!(
                estado.as_str(),
                "confirmado" | "espera" | "cancelado" | "ausente"
            )
        })
        .cloned()
    else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.index",
        "actualizar",
        move |db, empresa, _| {
            DatosClinicos(db)
                .recepcion(empresa, actor, id, &destino)
                .map(responder_turno)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
        },
    )
    .await
}

async fn reprogramar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let revision = form
        .get("revision")
        .and_then(|valor| valor.parse::<u64>().ok())
        .filter(|&valor| valor > 0);
    let (Some(revision), Some(horario)) = (revision, aplicacion::horario(&form)) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Revisa la fecha, duración y profesional del turno.",
        )
            .into_response();
    };
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.index",
        "actualizar",
        move |db, empresa, _| {
            let profesional = Cuenta::cargar(db, horario.profesional)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if !profesional.is_some_and(|cuenta| {
                cuenta.usuario.id_empresa == Some(empresa) && es_clinico(&cuenta)
            }) {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selecciona un profesional activo con permisos clínicos.",
                )
                    .into_response());
            }
            DatosClinicos(db)
                .reprogramar(empresa, actor, id, revision, horario)
                .map(responder_turno)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
        },
    )
    .await
}

async fn atencion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(destino) = form
        .get("estado")
        .filter(|destino| matches!(destino.as_str(), "atencion" | "atendido"))
        .cloned()
    else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    ejecutar_mutacion(
        estado,
        actor,
        "ambulatorio.ficha",
        "actualizar",
        move |db, empresa, cuenta| {
            DatosClinicos(db)
                .atencion(empresa, actor, id, &destino, cuenta.usuario.administrador)
                .map(|resultado| match resultado {
                    Ok(()) => Redirect::to(&format!("/ambulatorio/turnos/{id}")).into_response(),
                    Err(error) => responder_turno(Err(error)),
                })
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
        },
    )
    .await
}

async fn ejecutar_mutacion(
    estado: Estado,
    actor: u64,
    opcion: &'static str,
    accion: &'static str,
    operacion: impl FnOnce(&mut Conexion, u64, &Cuenta) -> Result<Response, StatusCode> + Send + 'static,
) -> Response {
    let resultado = tokio::task::spawn_blocking(move || {
        let fallo = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(estado.base).map_err(fallo)?;
        let cuenta = Cuenta::cargar(&mut db, actor)
            .map_err(fallo)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
            .ok_or(StatusCode::FORBIDDEN)?;
        if !cuenta.permiso("ambulatorio.index", "leer")
            || !cuenta.permiso(opcion, "leer")
            || !cuenta.permiso(opcion, accion)
        {
            return Err(StatusCode::FORBIDDEN);
        }
        operacion(&mut db, empresa.id, &cuenta)
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(error)) => error.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn responder_turno(resultado: Result<(), RechazoTurno>) -> Response {
    let (estado, mensaje) = match resultado {
        Ok(()) => return Redirect::to("/ambulatorio").into_response(),
        Err(RechazoTurno::NoEncontrado) => (StatusCode::NOT_FOUND, "No se encontró el turno."),
        Err(RechazoTurno::PersonaSinNombre) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Ingresa los nombres para registrar un paciente nuevo.",
        ),
        Err(RechazoTurno::CatalogoInvalido) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Selecciona una opción del catálogo de la empresa.",
        ),
        Err(RechazoTurno::Cruce) => (
            StatusCode::CONFLICT,
            "El paciente, el profesional o el consultorio ya tienen un turno en ese horario.",
        ),
        Err(RechazoTurno::TransicionInvalida) => (
            StatusCode::CONFLICT,
            "Cambió el estado del turno. Recarga la agenda.",
        ),
        Err(RechazoTurno::RevisionObsoleta) => (
            StatusCode::CONFLICT,
            "El turno cambió. Actualiza la agenda y vuelve a intentarlo.",
        ),
        Err(RechazoTurno::ProfesionalNoAutorizado) => (
            StatusCode::FORBIDDEN,
            "Solo el profesional responsable o un administrador puede cambiar el estado de la atención.",
        ),
        Err(RechazoTurno::RegistroClinicoIncompleto) => (
            StatusCode::CONFLICT,
            "Registra la nota de consulta o el informe del procedimiento antes de cerrar.",
        ),
    };
    (estado, mensaje).into_response()
}

fn es_clinico(cuenta: &Cuenta) -> bool {
    cuenta.permiso("ambulatorio.index", "leer")
        && ["leer", "escribir", "actualizar"]
            .into_iter()
            .all(|accion| cuenta.permiso("ambulatorio.ficha", accion))
}

async fn cargar(
    estado: Estado,
    headers: HeaderMap,
    filtros: HashMap<String, String>,
    pantalla: Pantalla,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let pagina = filtros
        .get("pagina")
        .or_else(|| filtros.get("page"))
        .map_or(Some(1), |valor| valor.parse::<u32>().ok());
    let Some(pagina) = pagina.filter(|&pagina| (1..=100_000).contains(&pagina)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let modo = match filtros.get("vista").map(String::as_str) {
        Some("semana") => VistaAgenda::Semana,
        Some("laboratorio") => VistaAgenda::Laboratorio,
        Some("busqueda") => match estado.busqueda_ambulatoria(&headers) {
            Some(filtros) => VistaAgenda::Busqueda(filtros),
            None => return Redirect::to("/ambulatorio").into_response(),
        },
        _ => VistaAgenda::Dia,
    };
    let resultado = tokio::task::spawn_blocking(move || {
        let fallo = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(estado.base).map_err(fallo)?;
        let cuenta = Cuenta::cargar(&mut db, usuario)
            .map_err(fallo)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
            .ok_or(StatusCode::FORBIDDEN)?;
        let ambulatorio = cuenta.permiso("ambulatorio.index", "leer");
        let ficha = ambulatorio && cuenta.permiso("ambulatorio.ficha", "leer");
        let hospital = cuenta.permiso("hospitalizacion.index", "leer");
        let recepcion = hospital && cuenta.permiso("hospitalizacion.recepcion", "leer");
        let autorizado = match pantalla {
            Pantalla::Agenda => ambulatorio && (!matches!(modo, VistaAgenda::Laboratorio) || ficha),
            Pantalla::Ficha(_) | Pantalla::Recurso(_) => ficha,
            Pantalla::Hospital => hospital,
            Pantalla::Camas => recepcion,
            Pantalla::Censo(unidad) => {
                hospital
                    && cuenta.permiso(
                        &format!("hospitalizacion.servicios.{}", unidad.clave()),
                        "leer",
                    )
            }
        };
        if !autorizado {
            return Err(StatusCode::FORBIDDEN);
        }
        let (hoy, _) = fecha(&mut db).map_err(fallo)?;
        let mut repo = DatosClinicos(&mut db);
        let html = match pantalla {
            Pantalla::Agenda => {
                let ruta = modo.consulta_paginacion();
                let laboratorio = matches!(modo, VistaAgenda::Laboratorio);
                let agenda = repo
                    .agenda(empresa.id, &hoy, modo, ficha, pagina)
                    .map_err(fallo)?;
                let escribir = cuenta.permiso("ambulatorio.index", "escribir");
                let actualizar = cuenta.permiso("ambulatorio.index", "actualizar");
                vista::agenda(
                    &cuenta.nombre,
                    hospital,
                    &hoy,
                    agenda,
                    ruta,
                    laboratorio,
                    ficha,
                    escribir,
                    actualizar,
                    pagina,
                )
            }
            Pantalla::Ficha(id) => {
                let turno = repo
                    .ficha(empresa.id, id)
                    .map_err(fallo)?
                    .ok_or(StatusCode::NOT_FOUND)?;
                let panel = PanelFicha::desde(filtros.get("panel").map_or("resumen", String::as_str))
                    .ok_or(StatusCode::NOT_FOUND)?;
                let dividida = !matches!(panel, PanelFicha::Resumen)
                    && filtros.get("vista").is_some_and(|vista| vista == "dividida");
                let principal = if dividida {
                    PanelFicha::desde(filtros.get("principal").map_or("resumen", String::as_str))
                        .ok_or(StatusCode::NOT_FOUND)?
                } else { panel };
                let trabajo = repo.panel_ficha(empresa.id, id, principal, if dividida { 1 } else { pagina }).map_err(fallo)?;
                let consulta = dividida.then(|| repo.panel_ficha(empresa.id, id, panel, pagina)).transpose().map_err(fallo)?;
                let identidad = repo.identidad_clinica(empresa.id, id).map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                let conteos = repo.conteos_historia(empresa.id, id).map_err(fallo)?;
                let proximos = repo.proximos(empresa.id, id, 1).map_err(fallo)?;
                let puede_atender = cuenta.permiso("ambulatorio.ficha", "actualizar")
                    && (cuenta.usuario.administrador || turno.id_profesional == usuario);
                let cifrado = estado.cifrado_clinico.as_deref();
                let mut notas = super::ficha::NotasFicha { estado: turno.estado.clone(), ..Default::default() };
                if let Some(cifrado) = cifrado {
                    notas.resumen = consulta::resumen(repo.0, cifrado, empresa.id, id).map_err(fallo)?;
                    let persona = perfil::persona(repo.0, empresa.id, id).map_err(|error| error.respuesta().0)?;
                    notas.perfil = match perfil::leer(repo.0, cifrado, empresa.id, persona) {
                        Ok(perfil) => Some(perfil),
                        Err(consulta::Error::Cifrado) => None,
                        Err(error) => return Err(error.respuesta().0),
                    };
                    notas.antecedentes = repo.antecedentes(empresa.id, id).map_err(fallo)?
                        .into_iter().filter_map(|(_, categoria, contenido)| {
                            cifrado.abrir(&contenido).ok().map(|datos| (categoria, datos))
                        }).collect();
                    let puede_escribir = cuenta.permiso("ambulatorio.ficha", "escribir")
                        && (cuenta.usuario.administrador || turno.id_profesional == usuario);
                    notas.escritura = puede_escribir;
                    notas.editar_consulta = puede_escribir && principal.clave() == "consulta" && consulta::Tipo::Consulta.editable(&turno.estado);
                    notas.editar_evolucion = puede_escribir && principal.clave() == "consulta" && consulta::Tipo::Evolucion.editable(&turno.estado);
                    if let (true, PanelFicha::Seccion(seccion)) = (puede_escribir, principal) {
                        notas.tipos_registro = seccion.tipos.iter().copied()
                            .filter(|tipo| !matches!(*tipo, "consulta" | "evolucion")
                                && registro::permitido(tipo, &turno.estado)).collect();
                        notas.opciones = registro::Opciones::cargar(repo.0, cifrado, empresa.id, id, &notas.tipos_registro)
                            .map_err(|error| error.respuesta().0)?;
                    }
                    if notas.editar_consulta {
                        match consulta::ultima(repo.0, cifrado, id, usuario, consulta::Tipo::Consulta) {
                            Ok(nota) => notas.consulta = nota,
                            Err(consulta::Error::Cifrado) => notas.error_consulta = true,
                            Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE),
                        }
                    }
                    if notas.editar_evolucion {
                        match consulta::ultima(repo.0, cifrado, id, usuario, consulta::Tipo::Evolucion) {
                            Ok(nota) => notas.evolucion = nota.filter(|nota| nota.incompleta),
                            Err(consulta::Error::Cifrado) => notas.error_evolucion = true,
                            Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE),
                        }
                    }
                    if let Some(nota) = &notas.consulta {
                        notas.codigos = consulta::describir(repo.0, &consulta::lista_codigos(&nota.datos["amb_cie10"])).map_err(fallo)?;
                    }
                    if let Some(nota) = &notas.evolucion {
                        notas.codigos_evolucion = consulta::describir(repo.0, &consulta::lista_codigos(&nota.datos["amb_cie10"])).map_err(fallo)?;
                    }
                }
                super::ficha::pagina(&cuenta.nombre, hospital, &turno, &identidad, &trabajo,
                    consulta.as_ref(), &conteos, proximos.first(), puede_atender, cifrado, &notas)
            }
            Pantalla::Recurso(indice) => {
                let (tipo, titulo, _, personal) = RECURSOS[indice];
                let recursos = repo
                    .recursos(empresa.id, usuario, tipo, personal, pagina)
                    .map_err(fallo)?;
                vista::recursos(
                    &cuenta.nombre,
                    hospital,
                    tipo,
                    titulo,
                    recursos,
                    pagina,
                    cuenta.permiso("ambulatorio.ficha", "escribir"),
                    cuenta.permiso("ambulatorio.ficha", "actualizar"),
                )
            }
            Pantalla::Hospital => {
                let camas = recepcion
                    .then(|| repo.indicadores(empresa.id))
                    .transpose()
                    .map_err(fallo)?;
                vista::hospital(
                    &cuenta.nombre,
                    ambulatorio,
                    &hoy,
                    camas.as_deref(),
                    |area| cuenta.permiso(&format!("hospitalizacion.servicios.{area}"), "leer"),
                )
            }
            Pantalla::Camas => {
                let camas = repo.camas(empresa.id, pagina).map_err(fallo)?;
                vista::camas(&cuenta.nombre, ambulatorio, camas, pagina)
            }
            Pantalla::Censo(unidad) => {
                let estancias = repo.censo(empresa.id, unidad, pagina).map_err(fallo)?;
                vista::censo(&cuenta.nombre, ambulatorio, unidad, estancias, pagina)
            }
        };
        Ok(html)
    })
    .await;
    match resultado {
        Ok(Ok(pagina)) => pagina.into_response(),
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(error)) => error.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
