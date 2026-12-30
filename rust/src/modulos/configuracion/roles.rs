use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;

use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, bandera, entero, opcional};

pub const RUTA_ROLES: &str = "/configuraciones/roles";
use RUTA_ROLES as RUTA;
const CLAVE: &str = "configuracion.roles.index";
const USUARIOS: &str = "/configuraciones/usuarios";

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_ROLES, get(indice).post(nuevo))
        .route(
            "/configuraciones/roles/{rol}",
            axum::routing::put(modificar)
                .delete(modificar)
                .post(modificar),
        )
        .route(
            "/configuraciones/usuarios/{usuario}/permisos",
            get(permisos_usuario)
                .put(guardar_usuario)
                .post(guardar_usuario),
        )
        .layer(DefaultBodyLimit::max(131_072))
}

type Rol = (u64, String);
type Permiso = (u64, String, String);

fn roles(db: &mut Conexion, empresa: u64) -> mysql::Result<Vec<Rol>> {
    db.exec(
        "SELECT id, nombre FROM roles WHERE id_empresa = ? ORDER BY nombre, id",
        (empresa,),
    )
}

fn permisos(db: &mut Conexion, empresa: u64) -> mysql::Result<Vec<Permiso>> {
    db.exec(
        "SELECT id, opcion, accion FROM permisos WHERE id_empresa = ? ORDER BY opcion, accion, id",
        (empresa,),
    )
}

fn seleccion(db: &mut Conexion, empresa: u64, id: u64) -> mysql::Result<Vec<u64>> {
    db.exec("SELECT id_permiso FROM permiso_rol WHERE id_empresa = ? AND id_rol = ? ORDER BY id_permiso", (empresa, id))
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Empresa,
        false,
        move |db, sesion| {
            let roles = roles(db, sesion.empresa)?;
            let permisos = permisos(db, sesion.empresa)?;
            let rol = filtros
                .get("editar")
                .map(|id| {
                    roles
                        .iter()
                        .find(|(rol, _)| id.parse::<u64>().ok() == Some(*rol))
                        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
                })
                .transpose()?;
            let asignados = rol
                .map(|(id, _)| seleccion(db, sesion.empresa, *id))
                .transpose()?
                .unwrap_or_default();
            let aviso = match filtros.get("estado").map(String::as_str) {
                Some("guardado") => Some("Rol guardado."),
                Some("eliminado") => Some("Rol eliminado."),
                _ => None,
            };
            let mut html = vista_roles(
                &roles,
                &permisos,
                rol.map(|(id, _)| *id),
                rol.map_or("", |(_, nombre)| nombre),
                &asignados,
                aviso,
                None,
            );
            if sesion.inertia_administracion {
                super::vista::montar_administracion(&mut html, "Permisos", RUTA);
            }
            sesion.pagina(db, "Roles y permisos", CLAVE, &html)
        },
    )
    .await
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}

async fn modificar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    if request.method() == Method::DELETE {
        return eliminar(estado, headers, id).await;
    }
    guardar(estado, headers, Some(id), request).await
}

async fn eliminar(estado: Estado, headers: HeaderMap, id: u64) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, true, move |db, sesion| {
        db.escritura(|db| {
            let existe = db
                .exec_first::<u64, _>(
                    "SELECT id FROM roles WHERE id_empresa = ? AND id = ? FOR UPDATE",
                    (sesion.empresa, id),
                )?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            db.exec_drop(
                "DELETE FROM roles WHERE id_empresa = ? AND id = ?",
                (sesion.empresa, existe),
            )?;
            Ok::<_, Error>(())
        })?;
        Ok(sesion.resultado(
            "/configuraciones/roles?estado=eliminado",
            "Rol eliminado.",
            false,
        ))
    })
    .await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    let por_formulario = id.is_some() && request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if por_formulario {
        match (datos["_method"].as_str(), id) {
            (Some("DELETE"), Some(id)) => return eliminar(estado, headers, id).await,
            (Some("PUT"), _) => {}
            _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
        }
    }
    administracion::ejecutar(estado, headers, Acceso::Empresa, true, move |db, sesion| {
        let resultado = persistir(db, sesion.empresa, sesion.cuenta.usuario.id, id, &datos);
        match resultado {
            Ok(()) => Ok(sesion.resultado(
                "/configuraciones/roles?estado=guardado",
                "Rol guardado.",
                false,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let datos_roles = roles(db, sesion.empresa)?;
                let permisos = permisos(db, sesion.empresa)?;
                let asignados = ids(&datos["permisos"], "permisos").unwrap_or_default();
                let html = vista_roles(
                    &datos_roles,
                    &permisos,
                    id,
                    datos["nombre"].as_str().unwrap_or_default(),
                    &asignados,
                    None,
                    Some(mensaje),
                );
                let mut respuesta = sesion.pagina(db, "Roles y permisos", CLAVE, &html)?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        }
    })
    .await
}

fn ids(datos: &Value, campo: &'static str) -> Result<Vec<u64>, Error> {
    if datos.is_null() {
        return Ok(Vec::new());
    }
    let mut vistos = HashSet::new();
    let datos = datos
        .as_array()
        .ok_or(Error::Campo(campo, "Selecciona opciones válidas."))?;
    datos
        .iter()
        .map(|valor| {
            entero(valor)
                .filter(|id| *id > 0 && *id <= i64::MAX as u64 && vistos.insert(*id))
                .ok_or(Error::Campo(
                    campo,
                    "Selecciona opciones válidas y distintas.",
                ))
        })
        .collect()
}

fn validar_permisos(disponibles: &[Permiso], ids: impl Iterator<Item = u64>) -> Result<(), Error> {
    let validos: HashSet<_> = disponibles.iter().map(|(id, _, _)| *id).collect();
    if ids.into_iter().all(|id| validos.contains(&id)) {
        Ok(())
    } else {
        Err(Error::Campo(
            "permisos",
            "Hay permisos que no pertenecen a esta empresa.",
        ))
    }
}

fn persistir(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<(), Error> {
    let nombre = opcional(&datos["nombre"], "nombre", 100)?
        .ok_or(Error::Campo("nombre", "Ingresa un nombre."))?;
    let mut ids = ids(&datos["permisos"], "permisos")?;
    ids.sort_unstable();
    db.escritura(|db| {
        // La misma empresa serializa las altas y cambios de nombre iniciados desde Rust.
        db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE id = ? FOR UPDATE", (empresa,))?
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        let nombre_actual = if let Some(id) = id {
            Some(db.exec_first::<String, _>("SELECT nombre FROM roles WHERE id_empresa = ? AND id = ? FOR UPDATE", (empresa, id))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?)
        } else { None };
        validar_permisos(&permisos(db, empresa)?, ids.iter().copied())?;
        let duplicado = Error::Campo("nombre", "Ya existe un rol con ese nombre.");
        if db.exec_first::<u64, _>("SELECT id FROM roles WHERE id_empresa = ? AND nombre = ? AND id <> ?", (empresa, nombre, id.unwrap_or(0)))?.is_some() {
            return Err(duplicado);
        }
        let id = if let Some(id) = id {
            if nombre_actual.as_deref() == Some(nombre) && seleccion(db, empresa, id)? == ids { return Ok(()); }
            db.exec_drop(
                "UPDATE roles SET nombre = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP WHERE id_empresa = ? AND id = ?",
                (nombre, actor, empresa, id),
            )?;
            id
        } else {
            let sql = "INSERT INTO roles (id_empresa, nombre, id_usuario_creacion, created_at) VALUES (?, ?, ?, CURRENT_TIMESTAMP)";
            if db.sql("", "pg") == "pg" {
                db.exec_first::<u64, _>(format!("{sql} ON CONFLICT (id_empresa, nombre) DO NOTHING RETURNING id"),
                    (empresa, nombre, actor))?.ok_or(duplicado)?
            } else {
                match crate::modulos::empresas::insertar_id(db, sql, (empresa, nombre, actor)) {
                    Ok(id) => id,
                    Err(mysql::Error::MySqlError(error)) if error.code == 1062 => return Err(duplicado),
                    Err(error) => return Err(error.into()),
                }
            }
        };
        db.exec_drop("DELETE FROM permiso_rol WHERE id_empresa = ? AND id_rol = ?", (empresa, id))?;
        for permiso in ids {
            db.exec_drop("INSERT INTO permiso_rol (id_empresa, id_rol, id_permiso) VALUES (?, ?, ?)", (empresa, id, permiso))?;
        }
        Ok(())
    })
}

fn usuario(db: &mut Conexion, empresa: u64, id: u64, bloquear: bool) -> Result<String, Error> {
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let (nombre, admin) = db
        .exec_first::<(String, bool), _>(
            format!("SELECT name, is_admin FROM users WHERE id_empresa = ? AND id = ?{bloqueo}"),
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if admin {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(nombre)
}

async fn permisos_usuario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, move |db, sesion| {
        let nombre = usuario(db, sesion.empresa, id, false)?;
        let roles = roles(db, sesion.empresa)?;
        let permisos = permisos(db, sesion.empresa)?;
        let asignados: Vec<u64> = db.exec("SELECT id_rol FROM rol_usuario WHERE id_empresa = ? AND id_usuario = ?", (sesion.empresa, id))?;
        let directos: HashMap<u64, bool> = db.exec::<(u64, bool), _>(
            "SELECT id_permiso, permitido FROM permiso_usuario WHERE id_empresa = ? AND id_usuario = ?", (sesion.empresa, id),
        )?.into_iter().collect();
        let mut html = vista_usuario(id, &nombre, &roles, &permisos, &asignados, &directos);
        if sesion.inertia_administracion {
            super::vista::montar_administracion(&mut html, "Permisos", USUARIOS);
        }
        sesion.pagina(db, "Permisos del usuario", "configuracion.usuarios.index", &html)
    }).await
}

async fn guardar_usuario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let formulario = request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if formulario && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    administracion::ejecutar(estado, headers, Acceso::Empresa, true, move |db, sesion| {
        let asignados = ids(&datos["roles"], "roles")?;
        let directos = directos(&datos["directos"])?;
        db.escritura(|db| {
            usuario(db, sesion.empresa, id, true)?;
            validar_permisos(&permisos(db, sesion.empresa)?, directos.keys().copied())?;
            let disponibles: HashSet<_> = roles(db, sesion.empresa)?.into_iter().map(|(id, _)| id).collect();
            if !asignados.iter().all(|rol| disponibles.contains(rol)) {
                return Err(Error::Campo("roles", "Selecciona roles de esta empresa."));
            }
            db.exec_drop("DELETE FROM rol_usuario WHERE id_empresa = ? AND id_usuario = ?", (sesion.empresa, id))?;
            db.exec_drop("DELETE FROM permiso_usuario WHERE id_empresa = ? AND id_usuario = ?", (sesion.empresa, id))?;
            for rol in asignados {
                db.exec_drop("INSERT INTO rol_usuario (id_empresa, id_usuario, id_rol) VALUES (?, ?, ?)", (sesion.empresa, id, rol))?;
            }
            for (permiso, permitido) in directos {
                db.exec_drop("INSERT INTO permiso_usuario (id_empresa, id_usuario, id_permiso, permitido) VALUES (?, ?, ?, ?)",
                    (sesion.empresa, id, permiso, permitido))?;
            }
            Ok::<_, Error>(())
        })?;
        Ok(sesion.resultado("/configuraciones/usuarios?estado=permisos", "Permisos actualizados.", false))
    }).await
}

fn directos(datos: &Value) -> Result<HashMap<u64, bool>, Error> {
    if datos.is_null() {
        return Ok(HashMap::new());
    }
    let datos = datos
        .as_object()
        .ok_or(Error::Campo("directos", "Revisa los permisos directos."))?;
    datos
        .iter()
        .filter(|(_, valor)| !(valor.is_null() || valor.as_str() == Some("")))
        .map(|(clave, valor)| {
            let id = clave
                .parse::<u64>()
                .ok()
                .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                .ok_or(Error::Campo("directos", "Revisa los permisos directos."))?;
            let valor = bandera(valor).ok_or(Error::Campo(
                "directos",
                "Selecciona Permitir, Denegar o Heredar.",
            ))?;
            Ok((id, valor))
        })
        .collect()
}

fn vista_roles(
    roles: &[Rol],
    permisos: &[Permiso],
    id: Option<u64>,
    nombre: &str,
    asignados: &[u64],
    aviso: Option<&str>,
    error: Option<&str>,
) -> String {
    let mut html = String::from(
        r#"<div class="d-flex align-items-center justify-content-between mb-3"><h1 class="h4 mb-0">Roles y permisos</h1>
        <a class="btn btn-primary" href="/configuraciones/roles">Nuevo rol</a></div>"#,
    );
    if let Some(aviso) = aviso {
        write!(
            html,
            r#"<p class="alert alert-success" role="status">{}</p>"#,
            e(aviso)
        )
        .unwrap();
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    html.push_str(r#"<div class="row g-3"><div class="col-lg-4"><div class="card"><div class="card-header"><h2 class="h5 mb-0">Roles</h2></div><div data-lista-roles class="list-group list-group-flush">"#);
    for (rol, etiqueta) in roles {
        let activo = if id == Some(*rol) { " active" } else { "" };
        let aria = if id == Some(*rol) {
            r#" aria-current="page""#
        } else {
            ""
        };
        write!(html, r#"<a href="{RUTA}?editar={rol}" class="list-group-item list-group-item-action{activo}"{aria}>{}</a>"#, e(etiqueta)).unwrap();
    }
    if roles.is_empty() {
        html.push_str(r#"<p class="list-group-item">Todavía no hay roles en esta empresa.</p>"#);
    }
    let titulo = if id.is_none() {
        "Nuevo rol"
    } else {
        "Editar rol"
    };
    let accion = id.map_or_else(|| RUTA.into(), |id| format!("{RUTA}/{id}"));
    write!(html, r#"</div></div></div><div class="col-lg-8"><section class="card"><div class="card-body">
        <h2 class="h5">{titulo}</h2><form method="post" data-accesos="rol" action="{accion}"><label class="form-label d-block">Nombre
        <input class="form-control" name="nombre" required maxlength="100" value="{}"></label>"#, e(nombre)).unwrap();
    if id.is_some() {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    matriz(&mut html, permisos, |html, id, accion| {
        let marcado = if asignados.contains(&id) {
            " checked"
        } else {
            ""
        };
        write!(html, r#"<label class="me-3"><input class="form-check-input me-1" type="checkbox" name="permisos[]" value="{id}"{marcado}>{accion}</label>"#).unwrap();
    });
    html.push_str(
        r#"<button class="btn btn-primary mt-3" type="submit">Guardar rol</button></form>"#,
    );
    if id.is_some() {
        write!(html, r#"<details class="mt-3"><summary>Eliminar rol</summary><p>La eliminación retira el rol de los usuarios que lo tienen asignado.</p>
            <form action="{accion}" method="post"><input type="hidden" name="_method" value="DELETE"><button type="submit" class="btn btn-outline-danger">Confirmar eliminación</button></form></details>"#).unwrap();
    }
    html.push_str("</div></section></div></div>");
    html
}

fn vista_usuario(
    id: u64,
    nombre: &str,
    roles: &[Rol],
    permisos: &[Permiso],
    asignados: &[u64],
    directos: &HashMap<u64, bool>,
) -> String {
    let mut html = format!(
        r#"<h1 class="h4">Permisos de {}</h1><form method="post" data-accesos="usuario" action="{USUARIOS}/{id}/permisos">
        <input type="hidden" name="_method" value="PUT"><section class="card mb-3"><div class="card-body"><h2 class="h5">Roles asignados</h2>"#,
        e(nombre)
    );
    for (rol, nombre) in roles {
        let marcado = if asignados.contains(rol) {
            " checked"
        } else {
            ""
        };
        write!(html, r#"<label class="me-3"><input class="form-check-input me-1" type="checkbox" name="roles[]" value="{rol}"{marcado}>{}</label>"#, e(nombre)).unwrap();
    }
    html.push_str(r#"</div></section><section class="card"><div class="card-body"><h2 class="h5">Permisos directos</h2>"#);
    matriz(&mut html, permisos, |html, id, accion| {
        write!(html, r#"<label class="me-3">{accion}<select class="form-select form-select-sm" name="directos[{id}]">"#).unwrap();
        for (valor, etiqueta, estado) in [
            ("", "Heredar", None),
            ("1", "Permitir", Some(true)),
            ("0", "Denegar", Some(false)),
        ] {
            let seleccionado = if directos.get(&id).copied() == estado {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    });
    write!(html, r#"<div class="d-flex gap-2 mt-3"><button type="submit" class="btn btn-primary">Guardar permisos</button>
        <a class="btn btn-outline-secondary" href="{USUARIOS}">Cancelar</a></div></div></section></form>"#).unwrap();
    html
}

fn matriz(
    html: &mut String,
    permisos: &[Permiso],
    mut control: impl FnMut(&mut String, u64, &str),
) {
    let mut grupos = BTreeMap::<&str, Vec<(u64, &str)>>::new();
    for (id, opcion, accion) in permisos {
        grupos.entry(opcion).or_default().push((*id, accion));
    }
    for (opcion, acciones) in grupos {
        write!(
            html,
            r#"<fieldset data-grupo-acceso class="border-bottom py-2"><legend class="fs-6 mb-1">{}</legend>"#,
            e(administracion::permiso_nombre(opcion))
        )
        .unwrap();
        for (id, accion) in acciones {
            let etiqueta = match accion {
                "leer" => "Leer",
                "escribir" => "Escribir",
                "actualizar" => "Actualizar",
                "eliminar" => "Eliminar",
                otros => otros,
            };
            control(html, id, &e(etiqueta));
        }
        html.push_str("</fieldset>");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn conserva_permisos_directos_y_separa_el_borrado_del_editor() {
        let permisos = [(3, "ventas".into(), "leer".into()), (7, "compras".into(), "escribir".into())];
        let excepciones = directos(&json!({"3":"0","7":"","9":"1"})).unwrap();
        assert_eq!(excepciones, HashMap::from([(3, false), (9, true)]));
        assert!(validar_permisos(&permisos, excepciones.keys().copied()).is_err());
        let html = vista_usuario(1, "<Ana>", &[], &permisos, &[], &excepciones);
        assert!(html.contains("&lt;Ana&gt;"));
        assert!(html.contains(r#"value="0" selected>Denegar"#));
        assert!(html.contains(r#"value="" selected>Heredar"#));
        let rol = vista_roles(&[], &permisos, Some(2), "Caja", &[3], None, None);
        assert_eq!(rol.matches("data-accesos=").count(), 1);
        assert_eq!(rol.matches("data-grupo-acceso").count(), 2);
        assert!(rol.contains(r#"value="3" checked"#));
        assert!(rol.contains(r#"value="DELETE""#));
    }

    #[test]
    #[ignore = "requiere PostgreSQL local descartable"]
    fn administracion_pg_rol_respeta_la_empresa_y_conserva_permisos_ante_error() {
        let mut db = administracion::conexion_prueba_administrativa();
        for sql in [
            "CREATE TEMP TABLE erp_empresas(id BIGINT PRIMARY KEY)",
            "CREATE TEMP TABLE roles(id BIGSERIAL PRIMARY KEY, id_empresa BIGINT, nombre TEXT, id_usuario_creacion BIGINT, created_at TIMESTAMP, id_usuario_modificacion BIGINT, updated_at TIMESTAMP, UNIQUE(id_empresa,nombre))",
            "CREATE TEMP TABLE permisos(id BIGINT, id_empresa BIGINT, opcion TEXT, accion TEXT)",
            "CREATE TEMP TABLE permiso_rol(id_empresa BIGINT, id_rol BIGINT, id_permiso BIGINT)",
            "INSERT INTO pg_temp.erp_empresas VALUES (1),(2)",
            "INSERT INTO pg_temp.permisos VALUES (4,1,'ventas','leer'),(5,2,'ventas','leer')",
        ] {
            db.exec_drop(sql, ()).unwrap();
        }
        let datos = json!({"nombre":"Caja","permisos":["4"]});
        persistir(&mut db, 1, 8, None, &datos).unwrap();
        let id = roles(&mut db, 1).unwrap()[0].0;
        assert!(matches!(persistir(&mut db, 2, 9, Some(id), &datos), Err(Error::Estado(StatusCode::NOT_FOUND))));
        let ajeno = json!({"nombre":"Otro","permisos":["5"]});
        assert!(matches!(persistir(&mut db, 1, 8, Some(id), &ajeno), Err(Error::Campo("permisos", _))));
        assert_eq!(seleccion(&mut db, 1, id).unwrap(), vec![4]);
        persistir(&mut db, 1, 8, Some(id), &json!({"nombre":"Cambio"})).unwrap();
        assert!(seleccion(&mut db, 1, id).unwrap().is_empty());
        assert_eq!(roles(&mut db, 1).unwrap()[0].1, "Cambio");
    }
}
