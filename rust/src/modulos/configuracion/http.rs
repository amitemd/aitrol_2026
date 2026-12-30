use std::collections::HashMap;

use axum::{
    Form, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};

use crate::{
    modulos::panel::{
        Cabecera,
        infraestructura::{self, Cuenta},
        presentacion,
    },
    modulos::selectores,
    nativo::{Estado, host_valido, id_sesion, idioma, origen_valido},
    persistencia::{Conexion, Consulta},
};

use super::{
    Paso, RUTA,
    persistencia::{self, Error},
    vista,
};

pub fn rutas() -> Router<Estado> {
    Router::new()
        .merge(super::sucursales::rutas())
        .merge(super::empresas::rutas())
        .merge(super::formularios::rutas())
        .merge(super::admin_menu::rutas())
        .merge(super::roles::rutas())
        .merge(super::usuarios::rutas())
        .merge(super::auditoria::rutas())
        .merge(super::ubicaciones::rutas())
        .merge(super::mantenimiento::rutas())
        .route(RUTA, get(inicio))
        .route("/configuraciones/importaciones", get(inicio))
        .route("/configuraciones/importaciones/finalizar", post(finalizar))
        .route("/configuracion/importaciones/finalizar", post(finalizar))
        .route("/configuracion/importaciones/preparar", post(preparar))
        .route("/configuracion/selectores/{catalogo}", get(buscar_opciones))
        .route(
            "/configuracion/importaciones/{paso}",
            get(editar).post(guardar),
        )
}

async fn buscar_opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let contexto = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || -> Result<Response, StatusCode> {
        let fallo = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(estado.base).map_err(fallo)?;
        let cuenta = Cuenta::cargar(&mut db, usuario)
            .map_err(fallo)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta
            .empresa
            .filter(|_| cuenta.usuario.administrador || catalogo == "sucursales")
            .ok_or(StatusCode::FORBIDDEN)?;
        let Some((patron, salto, inicial)) = selectores::consulta(&parametros) else {
            return Ok(selectores::respuesta(Vec::<(u64, String)>::new()));
        };
        let sucursal = seleccion(contexto, empresa.id).map(|(sucursal, _)| sucursal);
        let filas = persistencia::buscar_opciones(
            &mut db,
            empresa.id,
            sucursal,
            &catalogo,
            &parametros,
            &patron,
            salto,
        )
        .map_err(fallo)?
        .ok_or(StatusCode::NOT_FOUND)?;
        Ok(selectores::respuesta_catalogo(filas, inicial))
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub fn mostrar(
    db: &mut Conexion,
    cuenta: &Cuenta,
    cabecera: &Cabecera,
    hoy: &str,
    error: Option<&str>,
    idioma: &str,
) -> mysql::Result<String> {
    let Some(empresa) = cuenta.empresa else {
        return Ok(String::new());
    };
    let estado = if cuenta.usuario.administrador {
        Some(persistencia::consultar(
            db,
            empresa.id,
            cabecera.sucursal,
            cabecera.sucursales.len(),
            cabecera.sucursal_nombre(),
            hoy,
            cuenta.es_global(),
        )?)
    } else {
        None
    };
    let mut html = super::guia::pendientes(db, cuenta, cabecera, hoy, RUTA);
    html.push_str(&vista::inicio(
        estado.as_ref(),
        empresa.configuracion_inicial_pendiente,
        error,
        idioma,
    ));
    Ok(html)
}

async fn inicio(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    mostrar_pagina(&estado, &headers, None, None).await
}

async fn editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    let Some(paso) = Paso::desde(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    mostrar_pagina(&estado, &headers, Some(paso), None).await
}

async fn mostrar_pagina(
    estado: &Estado,
    headers: &HeaderMap,
    paso: Option<Paso>,
    mensaje: Option<&'static str>,
) -> Response {
    if !host_valido(estado, headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(estado, headers) else {
        return Redirect::to("/").into_response();
    };
    let base = estado.base.clone();
    let idioma = idioma(estado, headers);
    let contexto = estado.contexto(headers);
    let piloto = estado.piloto.clone();
    let nativo = estado.empresa_formularios.is_none();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, id)? else {
            return Ok(Redirect::to("/").into_response());
        };
        let Some(empresa) = cuenta.empresa else {
            return Ok(Redirect::to("/").into_response());
        };
        if paso.is_some() && !cuenta.usuario.administrador {
            return Ok(StatusCode::FORBIDDEN.into_response());
        }
        let (hoy, anio) = infraestructura::fecha(&mut db)?;
        let cabecera = cuenta.cabecera(&mut db, seleccion(contexto, empresa.id), anio)?;
        let (titulo, mut contenido) = if let Some(paso) = paso {
            let ficha = persistencia::ficha(&mut db, empresa.id, paso)?;
            (
                paso.titulo(),
                vista::editar(paso, &ficha, &cabecera, mensaje),
            )
        } else {
            (
                if empresa.configuracion_inicial_pendiente {
                    "Configuración inicial"
                } else {
                    "Importaciones"
                },
                mostrar(&mut db, &cuenta, &cabecera, &hoy, mensaje, idioma)?,
            )
        };
        if let Some(paso @ (Paso::Categorias | Paso::Plantillas)) = paso
            && nativo && piloto.permite_administracion(id, empresa.id)
        {
            vista::montar_administracion(&mut contenido, "ConfiguracionInventario", &format!("{RUTA}/{}", paso.clave()));
        }
        if paso.is_none() && nativo && piloto.permite_administracion(id, empresa.id)
            && contenido.contains("data-importaciones-titulo") {
            vista::montar_administracion(&mut contenido, "Importaciones", RUTA);
        }
        let status = if mensaje.is_some() {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::OK
        };
        Ok::<_, mysql::Error>(
            (
                status,
                presentacion::shell(
                    &cabecera,
                    idioma,
                    titulo,
                    paso.map_or("configuracion.importaciones.index", Paso::ruta_menu),
                    &contenido,
                ),
            )
                .into_response(),
        )
    })
    .await;
    resultado
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
    Form(campos): Form<Vec<(String, String)>>,
) -> Response {
    let Some(paso) = Paso::desde(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (datos, categorias) = separar_categorias(campos);
    escritura(&estado, &headers, Some(paso), false, datos, categorias).await
}

fn separar_categorias(campos: Vec<(String, String)>) -> (HashMap<String, String>, Vec<String>) {
    let mut datos = HashMap::new();
    let mut categorias = Vec::new();
    for (clave, valor) in campos {
        if clave == "id_categorias[]" {
            categorias.push(valor);
        } else {
            datos.insert(clave, valor);
        }
    }
    (datos, categorias)
}

async fn finalizar(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    escritura(&estado, &headers, None, false, HashMap::new(), Vec::new()).await
}

async fn preparar(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    escritura(&estado, &headers, None, true, HashMap::new(), Vec::new()).await
}

async fn escritura(
    estado: &Estado,
    headers: &HeaderMap,
    paso: Option<Paso>,
    preparar: bool,
    datos: HashMap<String, String>,
    categorias: Vec<String>,
) -> Response {
    if !origen_valido(estado, headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(id) = id_sesion(estado, headers) else {
        return Redirect::to("/").into_response();
    };
    let base = estado.base.clone();
    let contexto = estado.contexto(headers);
    let desde_contexto = paso == Some(Paso::Sucursales)
        && datos.get("desde_contexto").is_some_and(|valor| valor == "1");
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        db.escritura(|db| {
            let Some(cuenta) = Cuenta::cargar(db, id)? else { return Ok(StatusCode::UNAUTHORIZED); };
            let Some(empresa) = cuenta.empresa.filter(|_| cuenta.usuario.administrador) else {
                return Ok(StatusCode::FORBIDDEN);
            };
            let pendiente: Option<bool> = db.exec_first(
                "SELECT configuracion_inicial_pendiente FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
                (empresa.id,))?;
            let Some(pendiente) = pendiente else { return Ok(StatusCode::FORBIDDEN); };
            let (hoy, anio) = infraestructura::fecha(db)?;
            let cabecera = cuenta.cabecera(db, seleccion(contexto, empresa.id), anio)?;
            if let Some(paso) = paso {
                persistencia::guardar(db, empresa.id, cabecera.sucursal, id, paso, &datos, &categorias)?;
            } else if preparar && pendiente {
                persistencia::preparar_recomendada(db, empresa.id, id)?;
            } else if pendiente {
                if cabecera.sucursal.is_none() {
                    return Err(Error::Datos("Selecciona una sucursal de tu empresa para completar la configuración inicial."));
                }
                let estado = persistencia::consultar(db, empresa.id, cabecera.sucursal, cabecera.sucursales.len(),
                    cabecera.sucursal_nombre(), &hoy, false)?;
                persistencia::finalizar(db, empresa.id, &estado)?;
            }
            Ok(StatusCode::SEE_OTHER)
        })
    }).await;
    if let Some(paso @ (Paso::Categorias | Paso::Plantillas)) = paso {
        if crate::nativo::espera_json(headers) {
            let (status, mensaje) = match resultado {
                Ok(Ok(StatusCode::SEE_OTHER)) => (StatusCode::OK, "Cambios guardados."),
                Ok(Ok(status)) => return status.into_response(),
                Ok(Err(Error::Datos(mensaje))) => (StatusCode::UNPROCESSABLE_ENTITY, mensaje),
                _ => (StatusCode::INTERNAL_SERVER_ERROR, "No se pudo guardar. Revisa si el código ya existe."),
            };
            return (status, axum::Json(serde_json::json!({"message": mensaje}))).into_response();
        }
        if matches!(resultado, Ok(Ok(StatusCode::SEE_OTHER))) {
            return Redirect::to(&format!("{RUTA}/{}", paso.clave())).into_response();
        }
    }
    match resultado {
        Ok(Ok(StatusCode::SEE_OTHER)) => {
            Redirect::to(if preparar || (paso.is_some() && !desde_contexto) { RUTA } else { "/" }).into_response()
        }
        Ok(Ok(status)) => status.into_response(),
        Ok(Err(Error::Datos(mensaje))) => {
            mostrar_pagina(estado, headers, paso, Some(mensaje)).await
        }
        _ => {
            mostrar_pagina(
                estado,
                headers,
                paso,
                Some("No se pudo guardar. Revisa si el código ya existe o vuelve a intentarlo."),
            )
            .await
        }
    }
}

fn seleccion(contexto: Option<(u64, u64, u16)>, empresa: u64) -> Option<(u64, u16)> {
    contexto.and_then(|(id, sucursal, periodo)| (id == empresa).then_some((sucursal, periodo)))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::{
        body::Body,
        extract::FromRequest,
        http::{Request, header},
    };

    #[tokio::test]
    async fn conserva_todas_las_categorias_enviadas_por_el_formulario() {
        let solicitud = Request::builder()
            .method("POST")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("id_categorias%5B%5D=7&plantilla=3&id_categorias%5B%5D=12"))
            .unwrap();
        let Form(campos) = Form::<Vec<(String, String)>>::from_request(solicitud, &())
            .await
            .unwrap();

        let (datos, categorias) = separar_categorias(campos);
        assert_eq!(datos["plantilla"], "3");
        assert_eq!(categorias, ["7", "12"]);
    }
}
