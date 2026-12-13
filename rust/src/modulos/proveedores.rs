use std::collections::HashMap;

use crate::persistencia::{Conexion, Consulta as _};
use aitrol::accesos::{ContextoAutorizado, Credencial};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::nativo::{Estado, host_valido, id_sesion, idioma, origen_valido};

use super::{
    clientes::{
        aplicacion,
        archivos,
        dominio::{Cliente as Registro, DatosCliente, Edicion, ErrorEscritura, Filtros, Pagina},
        http::filtros,
        infraestructura::{
            actualizar_persona, edicion, eliminar as borrar, persona_por_identificacion, validar_ciudad,
        },
        presentacion::{
            Acciones, Directorio as Vista, formulario_directorio, render_ficha, render_listado,
        },
    },
    configuracion::persistencia::marca,
    comercial::cartera_proveedores::{COMPRAS, CUENTAS},
    directorios::{Consulta, Directorio, paginar},
    panel::{infraestructura as panel, presentacion::shell},
};

const VISTA: Vista = Vista {
    titulo: "Proveedores",
    singular: "proveedor",
    plural: "proveedores",
    ruta: "/proveedores",
    icono: "bi-truck",
};
const RUTA: &str = "proveedores.index";
const FICHA: &str = "Detalle de proveedor";

enum Peticion {
    Listado(Filtros),
    Ficha(u64),
    Editar(Option<u64>),
}

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route("/proveedores", get(listar).post(crear))
        .route("/proveedores/create", get(nuevo))
        .route(
            "/proveedores/{id}",
            get(ficha).post(actualizar).put(actualizar).delete(eliminar),
        )
        .route("/proveedores/{id}/edit", get(editar))
        .route("/proveedores/{id}/foto", get(archivos::foto_proveedor))
        .route("/proveedores/{id}/documentos/{archivo}", get(archivos::documento_proveedor))
        .route("/proveedores/{id}/eliminar", post(eliminar))
        .route("/proveedores/documentos/liquidaciones-de-compra", get(liquidaciones))
        .layer(DefaultBodyLimit::max(archivos::LIMITE_PETICION))
}

async fn liquidaciones(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    use crate::modulos::configuracion::administracion::{self, Acceso};
    const PERMISO: &str = "proveedores.documentos.liquidaciones-de-compra";
    const TITULO: &str = "Liquidaciones de compra";
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,|db,sesion| {
        sesion.pagina(db,TITULO,PERMISO,r#"<div class="app-content-header"><div class="container-fluid"><p class="text-body-secondary mb-1">Proveedores / Documentos</p>
            <h1 class="fs-3 mb-0">Liquidaciones de compra</h1></div></div><div class="app-content"><div class="container-fluid"><div class="card"><div class="card-body">
            <p class="mb-0 text-body-secondary">Esta sección aún no está conectada a una fuente de datos.</p></div></div></div></div>"#)
    }).await
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    responder(estado, headers, Peticion::Editar(None)).await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    responder(estado, headers, Peticion::Editar(Some(id))).await
}

async fn crear(
    State(estado): State<Estado>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    recibir(estado, headers, None, req).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    recibir(estado, headers, Some(id), req).await
}

async fn recibir(estado: Estado, headers: HeaderMap, id: Option<u64>, req: Request) -> Response {
    if !origen_valido(&estado, &headers) { return StatusCode::FORBIDDEN.into_response(); }
    if id_sesion(&estado, &headers).is_none() { return StatusCode::UNAUTHORIZED.into_response(); }
    match archivos::entrada(req).await {
        Ok(datos) => modificar(estado, headers, id, Some(datos)).await,
        Err(error) => error,
    }
}

async fn eliminar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    modificar(estado, headers, Some(id), None).await
}

pub async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(datos): Query<HashMap<String, String>>,
) -> Response {
    let Some(filtros) = filtros(&datos) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    responder(estado, headers, Peticion::Listado(filtros)).await
}

pub async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if id.is_empty()
        || id.len() > 18
        || id.starts_with('0')
        || !id.bytes().all(|b| b.is_ascii_digit())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    responder(estado, headers, Peticion::Ficha(id.parse().unwrap())).await
}

async fn responder(estado: Estado, headers: HeaderMap, peticion: Peticion) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let base = estado.base.clone();
    let seleccion = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let db_error = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(base).map_err(db_error)?;
        let cuenta = panel::Cuenta::cargar(&mut db, id)
            .map_err(db_error)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            cuenta.empresa,
            Credencial::SesionWeb,
            None,
            RUTA,
        )
        .map_err(|_| StatusCode::FORBIDDEN)?;
        let accion = match peticion {
            Peticion::Editar(None) => "escribir",
            Peticion::Editar(Some(_)) => "actualizar",
            _ => "leer",
        };
        if !cuenta.permiso("proveedores.lista", accion) {
            return Err(StatusCode::FORBIDDEN);
        }

        let (titulo, html) = match peticion {
            Peticion::Listado(filtros) => {
                let consulta = Consulta {
                    directorio: Directorio::Proveedores,
                    empresa: contexto.id_empresa(),
                    busqueda: Some(filtros.busqueda.as_str()).filter(|texto| !texto.is_empty()),
                    pagina: filtros.pagina,
                    por_pagina: filtros.por_pagina,
                };
                let (total, ids) = paginar(&mut db, &consulta).map_err(db_error)?;
                let proveedores =
                    registros(&mut db, contexto.id_empresa(), &ids).map_err(db_error)?;
                (
                    VISTA.titulo,
                    render_listado(
                        &Pagina {
                            clientes: proveedores,
                            total,
                        },
                        &filtros,
                        &VISTA,
                        Acciones {
                            crear: cuenta.permiso("proveedores.lista", "escribir"),
                            editar: cuenta.permiso("proveedores.lista", "actualizar"),
                            eliminar: cuenta.permiso("proveedores.lista", "eliminar"),
                            estado_cuenta: cuenta.permiso(CUENTAS, "leer"),
                            compras: cuenta.permiso(COMPRAS, "leer"),
                        },
                    ),
                )
            }
            Peticion::Ficha(id) => {
                let proveedor = registros(&mut db, contexto.id_empresa(), &[id])
                    .map_err(db_error)?
                    .pop()
                    .ok_or(StatusCode::NOT_FOUND)?;
                (FICHA, render_ficha(&proveedor, &VISTA, cuenta.permiso(CUENTAS, "leer"), cuenta.permiso(COMPRAS, "leer")))
            }
            Peticion::Editar(id) => {
                let datos = if let Some(id) = id {
                    edicion(&mut db, contexto.id_empresa(), id, true)
                        .map_err(db_error)?
                        .ok_or(StatusCode::NOT_FOUND)?
                } else {
                    Edicion::default()
                };
                let titulo = if id.is_some() {
                    "Editar proveedor"
                } else {
                    "Nuevo proveedor"
                };
                (titulo, formulario_directorio(id, &datos, &VISTA))
            }
        };
        let (_, anio) = panel::fecha(&mut db).map_err(db_error)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (empresa == contexto.id_empresa()).then_some((sucursal, periodo))
        });
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(db_error)?;
        Ok((cabecera, titulo, html))
    })
    .await;
    match resultado {
        Ok(Ok((cabecera, titulo, html))) => {
            shell(&cabecera, idioma(&estado, &headers), titulo, RUTA, &html).into_response()
        }
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn modificar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    formulario: Option<archivos::Entrada>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let ajax = headers
        .get(header::ACCEPT)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.contains("application/json"));
    let (accion, mensaje) = match (id, formulario.is_some()) {
        (_, false) => ("eliminar", "Proveedor eliminado del listado."),
        (None, true) => ("escribir", "Proveedor registrado."),
        (Some(_), true) => ("actualizar", "Proveedor actualizado."),
    };
    let base = estado.base.clone();
    let raiz = estado.archivos_privados.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let disponible = |_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "",
                "No se pudo guardar el cambio.",
            )
        };
        let mut db = Conexion::abrir(base).map_err(disponible)?;
        let cuenta = panel::Cuenta::cargar(&mut db, usuario)
            .map_err(disponible)?
            .ok_or((
                StatusCode::UNAUTHORIZED,
                "",
                "Tu sesión venció. Vuelve a iniciar sesión.",
            ))?;
        let empresa = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
            .filter(|_| cuenta.permiso("proveedores.lista", accion))
            .ok_or((
                StatusCode::FORBIDDEN,
                "",
                "Tu cuenta no tiene permiso para realizar esta acción.",
            ))?;
        let resultado = if let Some(archivos::Entrada { campos: formulario, adjuntos }) = formulario {
            let mut datos = aplicacion::validar(&formulario)
                .map_err(|(campo, mensaje)| (StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje))?;
            let mut perfil = json!({"contactos":datos.perfil["contactos"]});
            for campo in ["ciudad", "provincia"] {
                if let Some(valor) = formulario.get(campo).map(|v| v.trim()) {
                    if valor.chars().count() > 100 {
                        return Err((
                            StatusCode::UNPROCESSABLE_ENTITY,
                            campo,
                            "El valor excede la longitud permitida.",
                        ));
                    }
                    perfil[campo] = if valor.is_empty() {
                        Value::Null
                    } else {
                        json!(valor)
                    };
                }
            }
            datos.perfil = perfil;
            datos.persona.retain(|(campo, _)| {
                matches!(*campo, "nombre" | "apellido") || formulario.contains_key(*campo)
            });
            archivos::guardar(&mut db, &raiz, empresa.id, true, adjuntos, |tx|
                guardar(tx, empresa.id, usuario, id, datos))
        } else {
            borrar(
                &mut db,
                empresa.id,
                id.expect("la ruta recibe un proveedor"),
                true,
            )
        };
        resultado.map_err(|error| match error {
            ErrorEscritura::NoExiste => (StatusCode::NOT_FOUND, "", "Proveedor no encontrado."),
            ErrorEscritura::Ubicacion => (StatusCode::UNPROCESSABLE_ENTITY, "id_ciudad", "La ciudad seleccionada no existe."),
            ErrorEscritura::Duplicado => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "identificacion",
                "Ya existe un proveedor con esta identificación.",
            ),
            ErrorEscritura::Almacenamiento => (
                StatusCode::SERVICE_UNAVAILABLE,
                "",
                "No se pudo guardar el cambio.",
            ),
        })
    })
    .await;
    match resultado {
        Ok(Ok(())) if !ajax => Redirect::to("/proveedores").into_response(),
        Ok(Ok(())) => (
            if id.is_none() {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"message": mensaje})),
        )
            .into_response(),
        Ok(Err((codigo, campo, mensaje))) => {
            let mut cuerpo = json!({"message": mensaje});
            if !campo.is_empty() {
                cuerpo["errors"] = json!({campo: [mensaje]});
            }
            (codigo, Json(cuerpo)).into_response()
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn guardar(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    datos: DatosCliente,
) -> Result<(u64, u64), ErrorEscritura> {
    validar_ciudad(db, &datos)?;
    let tipo = match datos.tipo {
        1 => "cedula",
        2 => "ruc",
        _ => "pasaporte",
    };
    let marca = marca(db);
    let mut perfil = serde_json::Map::new();
    if let Some(id) = id {
        let anterior: Option<(u64, Option<String>)> = db.exec_first(
            "SELECT id,perfil FROM erp_proveedores
            WHERE id_empresa = ? AND id = ? AND deleted_at IS NULL FOR UPDATE",
            (empresa, id),
        )?;
        let (_, anterior) = anterior.ok_or(ErrorEscritura::NoExiste)?;
        if let Some(anterior) = anterior {
            let valor: Value =
                serde_json::from_str(&anterior).map_err(|_| ErrorEscritura::Almacenamiento)?;
            if let Some(campos) = valor.as_object() {
                perfil = campos.clone();
            }
        }
    }
    let campo = |clave| {
        datos
            .persona
            .iter()
            .find(|(campo, _)| *campo == clave)
            .and_then(|(_, v)| v.as_deref())
    };
    let nombres = campo("nombre").unwrap_or_default();
    let nombre = format!("{nombres} {}", campo("apellido").unwrap_or_default())
        .trim_end()
        .to_owned();
    let persona =
        persona_por_identificacion(db, datos.tipo, &datos.identificacion, nombres, usuario)?;
    let duplicado: Option<u64> = db.exec_first("SELECT id FROM erp_proveedores
        WHERE id_empresa = ? AND tipo_identificacion = ? AND identificacion = ? AND id <> ? LIMIT 1",
        (empresa,tipo,&datos.identificacion,id.unwrap_or(0)))?;
    if duplicado.is_some() {
        return Err(ErrorEscritura::Duplicado);
    }
    perfil.extend(datos.perfil.as_object().expect("perfil validado").clone());
    let perfil = Value::Object(perfil).to_string();
    let (correo, telefono, direccion) = (campo("email"), campo("telefono"), campo("direccion"));
    let id = if let Some(id) = id {
        db.exec_drop(&format!("UPDATE erp_proveedores SET id_persona = ?,tipo_identificacion = ?,identificacion = ?,
            nombre = ?,email = ?,telefono = ?,direccion = ?,activo = ?,perfil = ?,id_usuario_modificacion = ?,updated_at = {marca}
            WHERE id_empresa = ? AND id = ?"), (persona,tipo,&datos.identificacion,nombre,correo,telefono,direccion,datos.activo,perfil,usuario,empresa,id))?;
        id
    } else {
        super::empresas::insertar_id(db, &format!("INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre,
            email,telefono,direccion,activo,perfil,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            (empresa,persona,tipo,&datos.identificacion,nombre,correo,telefono,direccion,datos.activo,perfil,usuario))?
    };
    actualizar_persona(db, persona, usuario, datos.persona)?;
    Ok((id, persona))
}

fn registros(db: &mut Conexion, empresa: u64, ids: &[u64]) -> mysql::Result<Vec<Registro>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marcas = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let creado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.created_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.created_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let actualizado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.updated_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.updated_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let sql = format!(
        "SELECT d.id, COALESCE(NULLIF(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), ''), d.nombre),
            CASE d.tipo_identificacion WHEN 'cedula' THEN 1 WHEN 'ruc' THEN 2 WHEN 'pasaporte' THEN 3 ELSE 0 END,
            d.identificacion, COALESCE(p.email, d.email), COALESCE(p.telefono, d.telefono),
            COALESCE(p.direccion, d.direccion), d.activo, creador.name,
            {creado}, editor.name,
            CASE WHEN editor.id IS NULL AND d.updated_at = d.created_at THEN NULL
                ELSE {actualizado} END
         FROM erp_proveedores d
         LEFT JOIN personas p ON p.id = d.id_persona
         LEFT JOIN users creador ON creador.id = d.id_usuario_creacion AND creador.id_empresa = d.id_empresa
         LEFT JOIN users editor ON editor.id = d.id_usuario_modificacion AND editor.id_empresa = d.id_empresa
         WHERE d.id_empresa = ? AND d.deleted_at IS NULL AND d.id IN ({marcas})
         ORDER BY d.nombre, d.id"
    );
    let parametros = std::iter::once(empresa)
        .chain(ids.iter().copied())
        .map(mysql::Value::from)
        .collect();
    Ok(db
        .exec(sql, mysql::Params::Positional(parametros))?
        .into_iter()
        .map(
            |(
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            )| Registro {
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            },
        )
        .collect())
}
