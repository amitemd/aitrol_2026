use axum::{
    Form, Json, Router,
    extract::{DefaultBodyLimit, FromRequest, OriginalUri, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{any, delete, get, post, put},
};
use std::collections::HashMap;

use crate::{
    modulos::{
        panel::infraestructura::{Cuenta, fecha},
        selectores,
    },
    nativo::{Estado, error_json, espera_json, host_valido, id_sesion, origen_valido},
    persistencia::{Conexion, Consulta},
};

use super::{
    aplicacion, catalogos, consulta, medicacion, perfil, registro, seguimiento,
    dominio::{PanelFicha, RECURSOS, RechazoTurno, Repositorio, Unidad, VistaAgenda},
    persistencia::DatosClinicos,
    vista,
};

#[derive(Clone, Copy)]
enum Pantalla {
    Agenda,
    Seguimientos,
    Seguimiento(u64),
    Medicacion(u64),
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
            get(move |State(estado), headers, Query(filtros):Query<HashMap<String,String>>| async move {
                if matches!(pantalla,Pantalla::Camas) && (filtros.contains_key("censo")||filtros.contains_key("busqueda")) {
                    super::hospital::censo_recepcion(estado,headers,filtros).await
                } else { cargar(estado, headers, filtros, pantalla).await }
            }),
        )
    })
    .route(
        "/hospital/servicios/{area}",
        get(
            |State(estado), headers, Path(area): Path<String>, Query(filtros)| async move {
                if matches!(area.as_str(), "emergencia" | "cirugia") {
                    let unidad = Unidad::desde(&area).expect("unidad hospitalaria");
                    cargar(estado, headers, filtros, Pantalla::Censo(unidad)).await
                } else if area == "farmacia" {
                    super::dispensacion::bandeja(estado, headers, filtros).await
                } else {
                    super::servicios::bandeja(estado, headers, area, filtros).await
                }
            },
        ),
    )
    .merge(super::hospital::rutas())
    .merge(super::cirugia_agenda::rutas())
    .merge(super::servicios::rutas())
    .merge(super::dispensacion::rutas())
    .merge(super::emergencia::rutas())
    .merge(super::cuenta::rutas())
    .merge(super::expediente::rutas())
    .merge(super::pendientes::rutas())
    .merge(match origen_laravel {
        Some(origen) => rutas_ambulatorio_laravel(origen),
        None => rutas_ambulatorio_nativo(),
    })
}

pub(super) async fn censo_cirugia(estado:Estado,headers:HeaderMap,filtros:HashMap<String,String>)->Response {
    cargar(estado,headers,filtros,Pantalla::Censo(Unidad::desde("cirugia").expect("unidad de cirugía"))).await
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
    .route("/ambulatorio/seguimientos", get(|State(estado), headers, Query(filtros)| cargar(estado, headers, filtros, Pantalla::Seguimientos)))
    .route("/ambulatorio/seguimientos/{registro}", get(|State(estado), headers, Path(registro), Query(filtros)| {
        cargar(estado, headers, filtros, Pantalla::Seguimiento(registro))
    }).post(guardar_seguimiento).layer(DefaultBodyLimit::max(32 * 1024)))
    .route("/ambulatorio/pacientes/identificar", post(identificar_paciente))
    .route("/ambulatorio/sugerencias/{tipo}",get(sugerencias))
    .merge(super::antecedentes::rutas())
    .route("/ambulatorio/turnos/{turno}/contacto",put(super::filiacion::actualizar_contacto))
    .route("/ambulatorio/selectores/{campo}", get(buscar_opciones))
    .route("/ambulatorio/catalogos/opciones", get(opciones_agenda))
    .route("/configuraciones/catalogos-ambulatorio", get(pagina_catalogos).post(guardar_catalogo).layer(DefaultBodyLimit::max(16 * 1024)))
    .route("/ambulatorio/turnos", post(agendar).layer(DefaultBodyLimit::max(64 * 1024)))
    .route("/ambulatorio/turnos/{id}/reprogramar", post(reprogramar))
    .route("/ambulatorio/turnos/{id}/recepcion", post(recepcion))
    .route("/ambulatorio/turnos/{id}/atencion", post(atencion))
    .route("/ambulatorio/turnos/{id}/datos-personales", post(super::filiacion::guardar_turno)
        .layer(DefaultBodyLimit::max(16 * 1024)))
    .route("/ambulatorio/turnos/{id}/medicacion", get(|State(estado), headers, Path(turno), Query(filtros)| {
        cargar(estado, headers, filtros, Pantalla::Medicacion(turno))
    }).post(|State(estado), headers, Path(turno), Form(form)| guardar_medicacion(estado, headers, turno, None, form)).layer(DefaultBodyLimit::max(24 * 1024)))
    .route("/ambulatorio/turnos/{id}/medicacion/{medicacion}", post(|State(estado), headers, Path((turno, id)), Form(form)| {
        guardar_medicacion(estado, headers, turno, Some(id), form)
    }).layer(DefaultBodyLimit::max(24 * 1024)))
    .route("/ambulatorio/catalogos/cie10", get(buscar_cie10))
    .route("/ambulatorio/catalogos/medicamentos", get(buscar_medicamentos))
    .route("/ambulatorio/turnos/{id}/recetas/{registro}", delete(retirar_receta))
    .route("/ambulatorio/turnos/{id}/receta/imprimir", get(imprimir_receta))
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

async fn sugerencias(State(estado):State<Estado>,headers:HeaderMap,Path(tipo):Path<String>,Query(q):Query<HashMap<String,String>>)->Response{
    if !host_valido(&estado,&headers){return StatusCode::BAD_REQUEST.into_response();}
    let Some(actor)=id_sesion(&estado,&headers)else{return StatusCode::UNAUTHORIZED.into_response();};
    let personal=tipo=="favoritos";
    if !matches!(tipo.as_str(),"favoritos"|"medicinas"|"plantillas"){return StatusCode::NOT_FOUND.into_response();}
    let texto=q.get("q").map_or("",String::as_str).trim();
    if texto.chars().count()>100{return error_json(StatusCode::UNPROCESSABLE_ENTITY,"q","La búsqueda admite hasta 100 caracteres.");}
    let patron=format!("%{}%",texto.to_lowercase().replace('!',"!!").replace('%',"!%").replace('_',"!_"));
    ejecutar_mutacion(estado,actor,"ambulatorio.ficha","escribir",move|db,empresa,_|{
        let filas:Vec<(String,String)>=db.exec("SELECT nombre,detalle FROM amb_recursos_clinicos WHERE id_empresa=? AND tipo=? AND (NOT ? OR id_usuario=?) AND LOWER(nombre) LIKE ? ESCAPE '!' ORDER BY nombre,id LIMIT 20",(empresa,tipo,personal,actor,patron)).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(([(axum::http::header::CACHE_CONTROL,"private, no-store")],Json(filas.into_iter().map(|(nombre,detalle)|serde_json::json!({"nombre":nombre,"detalle":detalle})).collect::<Vec<_>>())).into_response())
    }).await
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
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "leer", move |db, empresa, cuenta| {
        let triaje_delegado = datos["tipo_registro"].as_str() == Some("triaje")
            && cuenta.permiso("ambulatorio.triaje", "escribir");
        if !triaje_delegado && !cuenta.permiso("ambulatorio.ficha", "escribir") {
            return Err(StatusCode::FORBIDDEN);
        }
        let resultado = registro::Solicitud::leer(datos).and_then(|solicitud| {
            let cifrado = cifrado.as_deref().ok_or(consulta::Error::Cifrado)?;
            let panel = solicitud.panel.clave();
            registro::guardar(db, cifrado, empresa, id, actor, cuenta.usuario.administrador, triaje_delegado, solicitud)?;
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

async fn guardar_seguimiento(
    State(estado): State<Estado>, headers: HeaderMap, Path(registro): Path<u64>, Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let cifrado = estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "actualizar", move |db, empresa, cuenta| {
        let cifrado = cifrado.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let ruta = format!("{}/{registro}", seguimiento::RUTA);
        let mut respuesta = match seguimiento::guardar(db, cifrado, empresa, cuenta, registro, &form) {
            Ok(()) => Redirect::to(&format!("{ruta}?actualizado=1")).into_response(),
            Err(error) => {
                let (mut estado, campo, mensaje) = error.respuesta();
                if campo == "revision" {
                    estado = StatusCode::CONFLICT;
                }
                let html = format!(r#"{}<section class="amb-panel"><div class="amb-panel-head"><h1>Seguimiento clínico</h1></div>
                    <div class="amb-record-list"><p role="alert">{mensaje}</p><a class="amb-btn" href="{ruta}">Volver al seguimiento</a></div>
                    </section></main></div>"#, vista::cabecera_agenda(&cuenta.nombre, cuenta.permiso("hospitalizacion.index", "leer")));
                (estado, vista::documento("Seguimiento clínico", html)).into_response()
            }
        };
        respuesta.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("private, no-store"));
        Ok(respuesta)
    }).await
}

async fn guardar_medicacion(
    estado: Estado, headers: HeaderMap, turno: u64, id: Option<u64>, form: HashMap<String, String>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let cifrado = estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado, actor, "ambulatorio.ficha", "escribir", move |db, empresa, cuenta| {
        let cifrado = cifrado.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let ruta = medicacion::ruta(turno);
        let historica = form.get("estado").is_some_and(|estado| matches!(estado.as_str(), "suspendida" | "finalizada"));
        let mut respuesta = match medicacion::guardar(db, cifrado, empresa, cuenta, turno, id, form) {
            Ok(()) => {
                let vista = if historica { "&vista=historica" } else { "" };
                Redirect::to(&format!("{ruta}?guardado=1{vista}")).into_response()
            }
            Err(error) => {
                let (mut codigo, campo, mensaje) = error.respuesta();
                if matches!(campo, "revision" | "clave") {
                    codigo = StatusCode::CONFLICT;
                }
                let html = format!(r#"{}<section class="amb-panel"><div class="amb-panel-head"><h1>Medicación del paciente</h1></div>
                    <div class="amb-record-list"><p role="alert">{mensaje}</p><a class="amb-btn" href="{ruta}">Volver a medicación</a></div>
                    </section></main></div>"#, vista::cabecera_agenda(&cuenta.nombre, cuenta.permiso("hospitalizacion.index", "leer")));
                (codigo, vista::documento("Medicación del paciente", html)).into_response()
            }
        };
        respuesta.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("private, no-store"));
        Ok(respuesta)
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

async fn buscar_medicamentos(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>) -> Response {
    if !host_valido(&estado,&headers) {return StatusCode::BAD_REQUEST.into_response();}
    let Some(actor)=id_sesion(&estado,&headers) else {return StatusCode::UNAUTHORIZED.into_response();};
    let termino=q.get("q").cloned().unwrap_or_default();
    if !(2..=80).contains(&termino.trim().chars().count()){return error_json(StatusCode::UNPROCESSABLE_ENTITY,"q","Ingresa entre 2 y 80 caracteres.");}
    let pagina=match q.get("page") {
        None=>1,
        Some(pagina)=>match pagina.parse().ok().filter(|pagina|(1..=1000).contains(pagina)){
            Some(pagina)=>pagina,
            None=>return error_json(StatusCode::UNPROCESSABLE_ENTITY,"page","Selecciona una página válida."),
        },
    };
    ejecutar_mutacion(estado,actor,"ambulatorio.ficha","escribir",move |db,empresa,_|{
        super::receta::buscar(db,empresa,&termino,pagina).map_err(|e|e.respuesta().0)
    }).await
}

async fn retirar_receta(State(estado):State<Estado>,headers:HeaderMap,Path((id,registro)):Path<(u64,u64)>) -> Response {
    if !origen_valido(&estado,&headers){return StatusCode::FORBIDDEN.into_response();}
    let Some(actor)=id_sesion(&estado,&headers)else{return StatusCode::UNAUTHORIZED.into_response();};
    let cifrado=estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado,actor,"ambulatorio.ficha","escribir",move |db,empresa,cuenta|{
        let cifrado=cifrado.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(match super::receta::retirar(db,cifrado,empresa,id,registro,actor,cuenta.usuario.administrador) {
            Ok(())=>StatusCode::NO_CONTENT.into_response(),
            Err(error)=>{let (estado,campo,mensaje)=error.respuesta();error_json(estado,campo,mensaje)}
        })
    }).await
}

async fn imprimir_receta(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>) -> Response {
    if !host_valido(&estado,&headers){return StatusCode::BAD_REQUEST.into_response();}
    let Some(actor)=id_sesion(&estado,&headers)else{return Redirect::to("/login").into_response();};
    let cifrado=estado.cifrado_clinico.clone();
    ejecutar_mutacion(estado,actor,"ambulatorio.ficha","leer",move |db,empresa,_|{
        let cifrado=cifrado.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        super::receta::imprimir(db,cifrado,empresa,id).map_err(|error|error.respuesta().0)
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
                let filas = catalogos::profesionales(db, empresa, &patron).map_err(fallo)?
                    .into_iter().skip(salto as usize).take(limite).collect();
                return Ok(selectores::respuesta_catalogo(filas, inicial));
            }
            let filas: Vec<(String, String)> = db
                .exec(
                    format!(
                        "SELECT nombre, nombre AS etiqueta FROM amb_catalogos_agenda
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

async fn opciones_agenda(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) { return StatusCode::BAD_REQUEST.into_response(); }
    let Some(actor) = id_sesion(&estado, &headers) else { return StatusCode::UNAUTHORIZED.into_response(); };
    ejecutar_mutacion(estado, actor, "ambulatorio.index", "leer", |db, empresa, cuenta| {
        let opciones = catalogos::Opciones::cargar(db, empresa, cuenta).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(opciones.json())).into_response())
    }).await
}

async fn pagina_catalogos(
    State(estado): State<Estado>, headers: HeaderMap, Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) { return StatusCode::BAD_REQUEST.into_response(); }
    let Some(actor) = id_sesion(&estado, &headers) else { return Redirect::to("/login").into_response(); };
    let campo = filtros.get("campo").cloned().unwrap_or_else(|| "consultorio".into());
    if campo != "profesional" && !catalogos::campo_valido(&campo) { return StatusCode::NOT_FOUND.into_response(); }
    let pagina = filtros.get("pagina").map_or(Some(1), |valor| valor.parse::<u32>().ok());
    let Some(pagina) = pagina.filter(|&pagina| (1..=100_000).contains(&pagina)) else { return StatusCode::BAD_REQUEST.into_response(); };
    ejecutar_mutacion(estado, actor, catalogos::PERMISO, "leer", move |db, empresa, cuenta| {
        if campo == "profesional" && !cuenta.usuario.administrador { return Err(StatusCode::FORBIDDEN); }
        let opciones = catalogos::Opciones::cargar(db, empresa, cuenta).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let quirofano = filtros.get("quirofano").is_some_and(|valor| valor == "1");
        let aviso = filtros.get("creado").filter(|valor| *valor == "1").map(|_| "Registro creado.");
        Ok(catalogos::pagina(cuenta, &campo, &opciones, pagina, quirofano, aviso, None).into_response())
    }).await
}

async fn guardar_catalogo(
    State(estado): State<Estado>, headers: HeaderMap, Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    let Some(actor) = id_sesion(&estado, &headers) else { return Redirect::to("/login").into_response(); };
    let campo = form.get("campo").cloned().unwrap_or_default();
    let asignacion = campo == "profesional_especialidad";
    if !asignacion && campo != "profesional" && !catalogos::campo_valido(&campo) { return StatusCode::NOT_FOUND.into_response(); }
    ejecutar_mutacion(estado, actor, catalogos::PERMISO, "escribir", move |db, empresa, cuenta| {
        let resultado = if asignacion || campo == "profesional" {
            if !cuenta.usuario.administrador { return Err(StatusCode::FORBIDDEN); }
            if asignacion { catalogos::actualizar_especialidad(db, empresa, &form) }
            else { catalogos::crear_profesional(db, empresa, &form) }
        } else {
            catalogos::crear_opcion(db, empresa, &campo, &form)
        };
        let campo = if asignacion { "profesional".into() } else { campo };
        match resultado {
            Ok(()) => Ok(Redirect::to(&format!("/configuraciones/catalogos-ambulatorio?campo={campo}&creado=1")).into_response()),
            Err(catalogos::Error::Campo(mensaje)) => {
                let opciones = catalogos::Opciones::cargar(db, empresa, cuenta).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
                let quirofano = form.get("es_quirofano").is_some_and(|valor| valor == "1");
                let pagina = catalogos::pagina(cuenta, &campo, &opciones, 1, quirofano, Some(mensaje), form.get("nombre").map(String::as_str));
                Ok((StatusCode::UNPROCESSABLE_ENTITY, pagina).into_response())
            }
            Err(catalogos::Error::Base) => Err(StatusCode::SERVICE_UNAVAILABLE),
        }
    }).await
}

async fn identificar_paciente(
    State(estado): State<Estado>, headers: HeaderMap, request: Request,
) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    let Some(actor) = id_sesion(&estado, &headers) else { return StatusCode::UNAUTHORIZED.into_response(); };
    let json = headers.get(axum::http::header::CONTENT_TYPE).and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.split(';').next().is_some_and(|tipo| tipo.trim() == "application/json"));
    let form = if json {
        let Json(datos) = match Json::<serde_json::Value>::from_request(request, &estado).await {
            Ok(datos) => datos,
            Err(error) => return error.into_response(),
        };
        let tipo = datos["tipo_documento"].as_str().map(str::to_owned)
            .or_else(|| datos["tipo_documento"].as_u64().map(|tipo| tipo.to_string()));
        [
            ("tipo_documento".to_owned(), tipo.unwrap_or_default()),
            ("amb_documento".to_owned(), datos["amb_documento"].as_str().unwrap_or_default().to_owned()),
        ].into_iter().collect()
    } else {
        match Form::<HashMap<String, String>>::from_request(request, &estado).await {
            Ok(Form(form)) => form,
            Err(error) => return error.into_response(),
        }
    };
    let Some((tipo, documento)) = aplicacion::documento(&form) else {
        return error_json(StatusCode::UNPROCESSABLE_ENTITY, "amb_documento", "Revisa el tipo y número de identificación.");
    };
    ejecutar_mutacion(estado, actor, "ambulatorio.index", "escribir", move |db, empresa, _| {
        let paciente = DatosClinicos(db).persona_documento(empresa, tipo, &documento).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(serde_json::json!({"paciente":paciente}))).into_response())
    }).await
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
    let json = espera_json(&headers);
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(reserva) = aplicacion::reserva(&form) else {
        if json {
            return error_json(StatusCode::UNPROCESSABLE_ENTITY, "turno", "Revisa la identificación, los datos del paciente y el horario.");
        }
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
            let profesional = Cuenta::para_agenda(db, reserva.profesional)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if !profesional.is_some_and(|cuenta| {
                catalogos::profesional(&cuenta, empresa)
            }) {
                if json {
                    return Ok(error_json(StatusCode::UNPROCESSABLE_ENTITY, "id_profesional", "Selecciona un profesional activo con permisos clínicos."));
                }
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selecciona un profesional activo con permisos clínicos.",
                )
                    .into_response());
            }
            DatosClinicos(db)
                .agendar(empresa, actor, reserva)
                .map(|resultado| {
                    if !json { return responder_turno(resultado.map(|_| ())); }
                    match resultado {
                        Ok(_) => Json(serde_json::json!({"destino":"/ambulatorio?agendado=1#turnos","message":"Turno guardado."})).into_response(),
                        Err(error) => {
                            let (estado, mensaje) = mensaje_turno(error);
                            error_json(estado, "turno", mensaje)
                        }
                    }
                })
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
            let profesional = Cuenta::para_agenda(db, horario.profesional)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if !profesional.is_some_and(|cuenta| {
                catalogos::profesional(&cuenta, empresa)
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
        if (opcion.starts_with("ambulatorio.") && !cuenta.permiso("ambulatorio.index", "leer"))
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
    match resultado {
        Ok(()) => Redirect::to("/ambulatorio").into_response(),
        Err(error) => mensaje_turno(error).into_response(),
    }
}

fn mensaje_turno(error: RechazoTurno) -> (StatusCode, &'static str) {
    match error {
        RechazoTurno::NoEncontrado => (StatusCode::NOT_FOUND, "No se encontró el turno."),
        RechazoTurno::PersonaSinNombre => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Ingresa los nombres para registrar un paciente nuevo.",
        ),
        RechazoTurno::CatalogoInvalido => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Selecciona una opción del catálogo de la empresa.",
        ),
        RechazoTurno::Cruce => (
            StatusCode::CONFLICT,
            "El paciente, el profesional o el consultorio ya tienen un turno en ese horario.",
        ),
        RechazoTurno::TransicionInvalida => (
            StatusCode::CONFLICT,
            "Cambió el estado del turno. Recarga la agenda.",
        ),
        RechazoTurno::RevisionObsoleta => (
            StatusCode::CONFLICT,
            "El turno cambió. Actualiza la agenda y vuelve a intentarlo.",
        ),
        RechazoTurno::ProfesionalNoAutorizado => (
            StatusCode::FORBIDDEN,
            "Solo el profesional responsable o un administrador puede cambiar el estado de la atención.",
        ),
        RechazoTurno::RegistroClinicoIncompleto => (
            StatusCode::CONFLICT,
            "Registra la nota de consulta o el informe del procedimiento antes de cerrar.",
        ),
        RechazoTurno::ReservaReutilizada => (StatusCode::CONFLICT, "Esta reserva ya se guardó con otros datos. Abre un nuevo turno."),
        RechazoTurno::NacimientoFuturo => (StatusCode::UNPROCESSABLE_ENTITY, "La fecha de nacimiento debe ser de hoy o anterior."),
    }
}

async fn cargar(
    estado: Estado,
    headers: HeaderMap,
    filtros: HashMap<String, String>,
    pantalla: Pantalla,
) -> Response {
    let privada = matches!(pantalla, Pantalla::Seguimientos | Pantalla::Seguimiento(_) | Pantalla::Medicacion(_) | Pantalla::Ficha(_))
        || matches!(pantalla, Pantalla::Agenda) && filtros.contains_key("control_de");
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
            Pantalla::Ficha(_) | Pantalla::Recurso(_) | Pantalla::Seguimientos | Pantalla::Seguimiento(_) | Pantalla::Medicacion(_) => ficha,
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
            Pantalla::Medicacion(id) => {
                let turno = repo.ficha(empresa.id, id).map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?;
                let cifrado = estado.cifrado_clinico.as_deref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
                medicacion::pagina(repo.0, cifrado, empresa.id, &cuenta, hospital, &turno, &filtros, pagina)
                    .map_err(|error| error.respuesta().0)?
            }
            Pantalla::Seguimientos => seguimiento::bandeja(repo.0, empresa.id, &cuenta, hospital, &hoy, &filtros, pagina)?,
            Pantalla::Seguimiento(registro) => seguimiento::detalle(
                repo.0, estado.cifrado_clinico.as_deref(), empresa.id, &cuenta, hospital, registro,
                filtros.get("actualizado").is_some_and(|valor| valor == "1"),
            ).map_err(|error| error.respuesta().0)?,
            Pantalla::Agenda => {
                let ruta = modo.consulta_paginacion();
                let laboratorio = matches!(modo, VistaAgenda::Laboratorio);
                let agenda = repo
                    .agenda(empresa.id, &hoy, modo, ficha, pagina)
                    .map_err(fallo)?;
                let escribir = cuenta.permiso("ambulatorio.index", "escribir");
                let actualizar = cuenta.permiso("ambulatorio.index", "actualizar");
                let control = if let Some(origen) = filtros.get("control_de") {
                    if !escribir || !ficha || laboratorio {
                        return Err(StatusCode::FORBIDDEN);
                    }
                    let origen = origen.parse::<u64>().ok().filter(|id| *id > 0).ok_or(StatusCode::BAD_REQUEST)?;
                    Some(repo.datos_control(empresa.id, origen).map_err(fallo)?.ok_or(StatusCode::NOT_FOUND)?)
                } else {
                    None
                };
                let opciones = catalogos::Opciones::cargar(repo.0, empresa.id, &cuenta).map_err(fallo)?;
                let filiaciones = super::filiacion::de_turnos(repo.0, empresa.id, agenda.turnos.iter().take(20).map(|t|t.id)).map_err(fallo)?;
                vista::agenda(
                    &cuenta.nombre,
                    hospital,
                    &hoy,
                    agenda,
                    ruta,
                    laboratorio,
                    ficha,
                    cuenta.permiso("ambulatorio.triaje", "escribir"),
                    escribir,
                    actualizar,
                    pagina,
                    &opciones,
                    filtros.get("agendado").is_some_and(|valor| valor == "1"),
                    control.as_ref(),
                    &filiaciones,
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
                let faltantes = super::filiacion::de_turno(repo.0, empresa.id, id).map_err(fallo)?;
                let edicion = super::filiacion::puede_turno(&cuenta,turno.id_profesional,&turno.estado)
                    .then(||format!("/ambulatorio/turnos/{id}/datos-personales"));
                let aviso_filiacion = super::filiacion::aviso_con_edicion(repo.0, faltantes, edicion.as_deref()).map_err(fallo)?;
                let mut notas = super::ficha::NotasFicha { estado: turno.estado.clone(), actor: usuario,
                    aviso_filiacion,
                    administrador: cuenta.usuario.administrador, ..Default::default() };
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
                    notas.alergias = registro::resumen_alergias(&mut repo, cifrado, empresa.id, id).ok();
                    let puede_escribir = cuenta.permiso("ambulatorio.ficha", "escribir")
                        && (cuenta.usuario.administrador || turno.id_profesional == usuario);
                    let puede_escribir_panel = puede_escribir || (principal.clave() == "triaje"
                        && cuenta.permiso("ambulatorio.triaje", "escribir"));
                    notas.escritura = puede_escribir;
                    notas.escritura_triaje = puede_escribir_panel && principal.clave() == "triaje";
                    notas.editar_consulta = puede_escribir && principal.clave() == "consulta" && consulta::Tipo::Consulta.editable(&turno.estado);
                    notas.editar_evolucion = puede_escribir && principal.clave() == "consulta" && consulta::Tipo::Evolucion.editable(&turno.estado);
                    if let (true, PanelFicha::Seccion(seccion)) = (puede_escribir_panel, principal) {
                        notas.tipos_registro = seccion.tipos.iter().copied()
                            .filter(|tipo| !matches!(*tipo, "consulta" | "evolucion")
                                && registro::permitido(tipo, &turno.estado)).collect();
                        if notas.tipos_registro.contains(&"orden_lab") {
                            notas.examenes_favoritos = repo.recursos(empresa.id, usuario, "favoritos", true, 1).map_err(fallo)?;
                        }
                        if notas.tipos_registro.contains(&"receta") {
                            notas.medicacion_activa = medicacion::resumen(repo.0, cifrado, empresa.id, id).ok();
                        }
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
                            Ok(nota) => notas.evolucion = nota.filter(|nota| nota.incompleta
                                && (turno.estado != "atendido" || nota.posterior_al_cierre())),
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
                let orden=super::hospital::orden_servicios(repo.0,empresa.id,usuario).map_err(fallo)?;
                vista::hospital(
                    &cuenta.nombre,
                    ambulatorio,
                    &hoy,
                    camas.as_deref(),
                    recepcion && cuenta.permiso("hospitalizacion.recepcion", "escribir"),
                    &orden,
                    |area| if matches!(area,"formularios"|"pendientes") { cuenta.permiso("hospitalizacion.ficha","leer") }
                        else { cuenta.permiso(&super::servicios::permiso(area), "leer") },
                )
            }
            Pantalla::Camas => {
                use super::listado;
                let invalido = |_| StatusCode::UNPROCESSABLE_ENTITY;
                let filtro = listado::Filtros::leer(&filtros).map_err(invalido)?;
                let unidad = listado::opcion(&filtros, "unidad", super::hospital::UNIDADES).map_err(invalido)?;
                let estado = listado::opcion(&filtros, "estado", listado::CAMAS_ESTADOS).map_err(invalido)?;
                let mapa = super::camas::Mapa::cargar(repo.0, empresa.id).map_err(fallo)?;
                let piso = mapa.validar_piso(&filtros).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                super::camas::vista(&cuenta.nombre, ambulatorio, &mapa, &filtro, (piso, unidad, estado),
                    super::camas::Permisos {
                        crear: cuenta.permiso("hospitalizacion.camas", "escribir"),
                        actualizar: cuenta.permiso("hospitalizacion.camas", "actualizar"),
                        consulta_estancia: cuenta.permiso("hospitalizacion.ficha", "leer"),
                    })
            }
            Pantalla::Censo(unidad) => {
                use super::listado;
                let invalido = |_| StatusCode::UNPROCESSABLE_ENTITY;
                let filtro = listado::Filtros::leer(&filtros).map_err(invalido)?;
                let censo = listado::opcion(&filtros, "censo", listado::ESTANCIAS).map_err(invalido)?;
                let egresadas = censo == "egresadas";
                let estancias = repo.censo(empresa.id, unidad, &filtro, egresadas, pagina).map_err(fallo)?;
                vista::censo(&cuenta.nombre, ambulatorio, unidad, estancias, pagina, &filtro, egresadas,
                    cuenta.permiso("hospitalizacion.ficha", "leer"))
            }
        };
        Ok(html)
    })
    .await;
    match resultado {
        Ok(Ok(pagina)) if privada => ([(axum::http::header::CACHE_CONTROL, "private, no-store")], pagina).into_response(),
        Ok(Ok(pagina)) => pagina.into_response(),
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(error)) => error.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
