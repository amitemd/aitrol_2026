use std::collections::HashMap;

use aitrol::accesos::{
    AccesoDenegado, ContextoAutorizado, Credencial, Empresa, OrigenPermiso, ReglaPermiso,
    UsuarioAutenticado,
};
use axum::{
    Form, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use mysql::Conn;

use crate::{
    modulos::panel::{infraestructura as panel, presentacion as vista_panel},
    nativo::{Estado, host_valido, id_sesion, idioma, origen_valido},
    persistencia::{Conexion, Consulta as _},
};

use super::{
    aplicacion::{self, ConsultarClientes, ErrorConsulta},
    dominio::{Edicion, ErrorEscritura, EscrituraClientes, Filtros},
    infraestructura::{ClientesLectura, ClientesMysql},
    presentacion,
};

struct Cuenta {
    usuario: UsuarioAutenticado,
    contexto: ContextoAutorizado,
}

impl Cuenta {
    fn cargar(conexion: &mut Conexion, id: u64, ruta: &str) -> Result<Self, StatusCode> {
        type Fila = (Option<u64>, bool, Option<u64>, Option<bool>);
        let fila: Option<Fila> = conexion
            .exec_first(
                "SELECT u.id_empresa, u.is_admin, e.id, e.configuracion_inicial_pendiente
             FROM users u LEFT JOIN erp_empresas e ON e.id = u.id_empresa AND e.deleted_at IS NULL
             WHERE u.id = ? AND u.activo AND NOT u.debe_cambiar_clave",
                (id,),
            )
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let (id_empresa, administrador, empresa, pendiente) =
            fila.ok_or(StatusCode::UNAUTHORIZED)?;
        let usuario = UsuarioAutenticado {
            id,
            id_empresa,
            administrador,
            debe_cambiar_clave: false,
        };
        let empresa = empresa.map(|id| Empresa {
            id,
            configuracion_inicial_pendiente: pendiente.unwrap_or(true),
        });
        let contexto =
            ContextoAutorizado::validar(usuario, empresa, Credencial::SesionWeb, None, ruta)
                .map_err(|error| match error {
                    AccesoDenegado::ConfiguracionInicialPendiente => StatusCode::CONFLICT,
                    _ => StatusCode::FORBIDDEN,
                })?;
        Ok(Self { usuario, contexto })
    }

    fn cargar_reglas(
        &self,
        conexion: &mut Conexion,
    ) -> Result<Vec<(String, bool, bool)>, StatusCode> {
        if self.usuario.administrador {
            return Ok(Vec::new());
        }
        let empresa = self.contexto.id_empresa();
        let usuario = self.usuario.id;
        conexion.exec(
            "SELECT p.opcion, pu.permitido, TRUE FROM permiso_usuario pu
             JOIN permisos p ON p.id = pu.id_permiso AND p.id_empresa = pu.id_empresa
             WHERE pu.id_usuario = ? AND pu.id_empresa = ? AND p.accion = 'leer' AND p.opcion IN ('clientes.lista', 'clientes')
             UNION ALL
             SELECT DISTINCT p.opcion, TRUE, FALSE FROM rol_usuario ru
             JOIN permiso_rol pr ON pr.id_rol = ru.id_rol AND pr.id_empresa = ru.id_empresa
             JOIN permisos p ON p.id = pr.id_permiso AND p.id_empresa = pr.id_empresa
             WHERE ru.id_usuario = ? AND ru.id_empresa = ? AND p.accion = 'leer' AND p.opcion IN ('clientes.lista', 'clientes')",
            (usuario, empresa, usuario, empresa),
        ).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }

    fn reglas<'a>(&self, filas: &'a [(String, bool, bool)]) -> Vec<ReglaPermiso<'a>> {
        filas
            .iter()
            .map(|(opcion, permitido, directo)| ReglaPermiso {
                id_usuario: self.usuario.id,
                id_empresa: self.contexto.id_empresa(),
                opcion,
                accion: "leer",
                origen: if *directo {
                    OrigenPermiso::Directo
                } else {
                    OrigenPermiso::Rol
                },
                permitido: *permitido,
            })
            .collect()
    }
}

enum Consulta {
    Listado(Filtros),
    Ficha(u64),
    Editar(Option<u64>),
    EstadoCuenta(u64, HashMap<String, String>),
}

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route("/clientes", get(listar).post(crear))
        .route("/clientes/create", get(formulario_alta))
        .route(
            "/clientes/{id}",
            get(ficha).post(actualizar).put(actualizar).delete(eliminar),
        )
        .route("/clientes/{id}/edit", get(formulario_edicion))
        .route("/clientes/{id}/foto", get(super::archivos::foto))
        .route(
            "/clientes/{id}/documentos/{archivo}",
            get(super::archivos::documento),
        )
        .route("/clientes/{id}/eliminar", post(eliminar))
        .route("/clientes/{id}/estado-de-cuenta", get(estado_cuenta))
        .layer(DefaultBodyLimit::max(48 * 1024))
}

pub async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(datos): Query<HashMap<String, String>>,
) -> Response {
    let filtros = filtros(&datos);
    let Some(filtros) = filtros else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Filtros de clientes inválidos.",
        )
            .into_response();
    };
    procesar(
        estado,
        headers,
        "clientes.index",
        Consulta::Listado(filtros),
    )
    .await
}

pub async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if id.len() > 18 || id.starts_with('0') || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(id) = id.parse() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    procesar(estado, headers, "clientes.show", Consulta::Ficha(id)).await
}

async fn formulario_alta(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    procesar(estado, headers, "clientes.create", Consulta::Editar(None)).await
}

async fn formulario_edicion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    procesar(estado, headers, "clientes.edit", Consulta::Editar(Some(id))).await
}

async fn estado_cuenta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    procesar(
        estado,
        headers,
        "clientes.estado-cuenta",
        Consulta::EstadoCuenta(id, filtros),
    )
    .await
}

async fn crear(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    modificar(estado, headers, None, Some(datos)).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    modificar(estado, headers, Some(id), Some(datos)).await
}

async fn eliminar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    modificar(estado, headers, Some(id), None).await
}

async fn modificar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    datos: Option<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !estado.base.es_maria() {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(serde_json::json!({
                "message": "La escritura de clientes todavía requiere MariaDB."
            })),
        )
            .into_response();
    }
    let ajax = headers
        .get(header::ACCEPT)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.contains("application/json"));
    let (accion, mensaje) = match (id, datos.is_some()) {
        (_, false) => ("eliminar", "Cliente eliminado del listado."),
        (None, true) => ("escribir", "Cliente registrado."),
        (Some(_), true) => ("actualizar", "Cliente actualizado."),
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let disponible = |_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "",
                "No se pudo guardar el cambio.",
            )
        };
        let mut conexion = base.maria().and_then(Conn::new).map_err(disponible)?;
        let cuenta = panel::Cuenta::cargar(&mut conexion, usuario)
            .map_err(disponible)?
            .ok_or((
                StatusCode::UNAUTHORIZED,
                "",
                "Tu sesión venció. Vuelve a iniciar sesión.",
            ))?;
        let empresa = cuenta
            .empresa
            .filter(|empresa| !empresa.configuracion_inicial_pendiente)
            .filter(|_| cuenta.permiso("clientes.lista", accion))
            .ok_or((
                StatusCode::FORBIDDEN,
                "",
                "Tu cuenta no tiene permiso para realizar esta acción.",
            ))?;
        let mut repo = ClientesMysql(&mut conexion);
        let resultado = match datos {
            Some(datos) => {
                let datos = aplicacion::validar(&datos).map_err(|(campo, mensaje)| {
                    (StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje)
                })?;
                aplicacion::guardar(&mut repo, empresa.id, usuario, id, datos)
            }
            None => repo.eliminar(empresa.id, id.expect("la ruta recibe un cliente")),
        };
        resultado.map_err(|error| match error {
            ErrorEscritura::NoExiste => (StatusCode::NOT_FOUND, "", "Cliente no encontrado."),
            ErrorEscritura::Duplicado => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "identificacion",
                "Ya existe un cliente o una persona con esta identificación.",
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
        Ok(Ok(())) if !ajax => Redirect::to("/clientes").into_response(),
        Ok(Ok(())) => (
            if id.is_none() {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(serde_json::json!({"message": mensaje})),
        )
            .into_response(),
        Ok(Err((codigo, campo, mensaje))) => {
            let mut cuerpo = serde_json::json!({"message": mensaje});
            if !campo.is_empty() {
                cuerpo["errors"] = serde_json::json!({campo: [mensaje]});
            }
            (codigo, Json(cuerpo)).into_response()
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn procesar(
    estado: Estado,
    headers: HeaderMap,
    ruta: &'static str,
    consulta: Consulta,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let base = estado.base.clone();
    let seleccion = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || -> Result<_, StatusCode> {
        let maria = base.es_maria();
        if !maria && matches!(consulta, Consulta::Editar(_) | Consulta::EstadoCuenta(..)) {
            return Err(StatusCode::NOT_IMPLEMENTED);
        }
        let mut conexion = Conexion::abrir(base).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let cuenta = Cuenta::cargar(&mut conexion, id, ruta)?;
        let cuenta_panel = panel::Cuenta::cargar(&mut conexion, id)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let acciones = presentacion::Acciones {
            crear: maria && cuenta_panel.permiso("clientes.lista", "escribir"),
            editar: maria && cuenta_panel.permiso("clientes.lista", "actualizar"),
            eliminar: maria && cuenta_panel.permiso("clientes.lista", "eliminar"),
            estado_cuenta: maria
                && cuenta_panel.permiso("clientes.reportes.cuentas-por-cobrar", "leer"),
        };
        let filas = cuenta.cargar_reglas(&mut conexion)?;
        let reglas = cuenta.reglas(&filas);
        let mut clientes =
            ConsultarClientes::nuevo(ClientesLectura(&mut conexion), &cuenta.contexto, &reglas);
        let estado_error = |error| match error {
            ErrorConsulta::SinPermiso => StatusCode::FORBIDDEN,
            ErrorConsulta::Almacenamiento => StatusCode::SERVICE_UNAVAILABLE,
        };
        let (titulo, contenido) = match consulta {
            Consulta::Listado(filtros) => (
                "Clientes",
                presentacion::listado(
                    &clientes.listar(&filtros).map_err(estado_error)?,
                    &filtros,
                    acciones,
                ),
            ),
            Consulta::Ficha(id) => (
                "Detalle de cliente",
                presentacion::ficha(
                    &clientes
                        .ficha(id)
                        .map_err(estado_error)?
                        .ok_or(StatusCode::NOT_FOUND)?,
                    acciones.estado_cuenta,
                    ClientesLectura(&mut conexion)
                        .tiene_foto(cuenta.contexto.id_empresa(), id)
                        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
                ),
            ),
            Consulta::Editar(id) => {
                if (id.is_some() && !acciones.editar) || (id.is_none() && !acciones.crear) {
                    return Err(StatusCode::FORBIDDEN);
                }
                let edicion = match id {
                    Some(id) => {
                        let Conexion::Maria(db) = &mut conexion else {
                            return Err(StatusCode::NOT_IMPLEMENTED);
                        };
                        ClientesMysql(db)
                            .editar(cuenta.contexto.id_empresa(), id)
                            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                            .ok_or(StatusCode::NOT_FOUND)?
                    }
                    None => Edicion::default(),
                };
                (
                    if id.is_some() {
                        "Editar cliente"
                    } else {
                        "Nuevo cliente"
                    },
                    presentacion::formulario(id, &edicion),
                )
            }
            Consulta::EstadoCuenta(cliente, filtros) => {
                if !acciones.estado_cuenta {
                    return Err(StatusCode::FORBIDDEN);
                }
                let Conexion::Maria(db) = &mut conexion else {
                    return Err(StatusCode::NOT_IMPLEMENTED);
                };
                let contenido = super::cartera::estado(
                    db,
                    cuenta.contexto.id_empresa(),
                    seleccion,
                    cliente,
                    &filtros,
                )?;
                ("Estado de cuenta", contenido)
            }
        };
        let (_, anio) = panel::fecha(&mut conexion).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (cuenta_panel.usuario.id_empresa == Some(empresa)).then_some((sucursal, periodo))
        });
        let cabecera = cuenta_panel
            .cabecera(&mut conexion, seleccion, anio)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok((cabecera, titulo, contenido))
    })
    .await;
    match resultado {
        Ok(Ok((cabecera, titulo, contenido))) => vista_panel::shell(
            &cabecera,
            idioma(&estado, &headers),
            titulo,
            "clientes.index",
            &contenido,
        )
        .into_response(),
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(StatusCode::NOT_FOUND)) => {
            (StatusCode::NOT_FOUND, "Cliente no encontrado.").into_response()
        }
        Ok(Err(StatusCode::NOT_IMPLEMENTED)) => (
            StatusCode::NOT_IMPLEMENTED,
            "Esta operación de Clientes todavía requiere MariaDB.",
        )
            .into_response(),
        Ok(Err(StatusCode::FORBIDDEN)) => (
            StatusCode::FORBIDDEN,
            "No tienes permiso para consultar clientes.",
        )
            .into_response(),
        Ok(Err(StatusCode::CONFLICT)) => (
            StatusCode::CONFLICT,
            "Completa la configuración inicial de la empresa.",
        )
            .into_response(),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            "No se pudo consultar el directorio de clientes.",
        )
            .into_response(),
    }
}

pub(in crate::modulos) fn filtros(datos: &HashMap<String, String>) -> Option<Filtros> {
    datos
        .get("page")
        .map_or(Ok(1), |valor| valor.parse())
        .and_then(|pagina| {
            datos
                .get("per_page")
                .map_or(Ok(20), |valor| valor.parse())
                .map(|por_pagina| (pagina, por_pagina))
        })
        .ok()
        .and_then(|(pagina, por_pagina)| {
            Filtros::nuevos(
                datos.get("q").map_or("", String::as_str),
                pagina,
                por_pagina,
            )
        })
}
