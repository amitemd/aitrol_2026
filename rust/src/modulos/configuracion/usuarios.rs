use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::{
    modulos::{
        empresas::insertar_id,
        panel::{
            imagenes,
            infraestructura::{self, Cuenta},
        },
    },
    nativo::{Estado, host_valido, id_sesion},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional};

pub const RUTA_USUARIOS: &str = "/configuraciones/usuarios";
use RUTA_USUARIOS as RUTA;
const CLAVE: &str = "configuracion.usuarios.index";
const PERFILES: &[(&str, &str, &str, usize)] = &[
    ("primer_nombre", "primer_nombre", "Primer nombre", 80),
    ("segundo_nombre", "segundo_nombre", "Segundo nombre", 80),
    ("primer_apellido", "primer_apellido", "Primer apellido", 50),
    (
        "segundo_apellido",
        "segundo_apellido",
        "Segundo apellido",
        50,
    ),
    ("email_contacto", "email", "Correo de contacto", 255),
    ("telefono", "telefono", "Teléfono", 100),
    ("celular", "celular", "Celular", 100),
    ("direccion", "direccion", "Dirección", 255),
    ("urbanizacion", "urbanizacion", "Urbanización", 100),
    ("etapa", "etapa", "Etapa", 100),
    ("manzana", "manzana", "Manzana", 100),
    ("villa", "villa", "Villa", 100),
    ("referencia", "referencia", "Referencia", 1000),
    ("observacion", "observacion", "Observación", 3000),
    (
        "fecha_nacimiento",
        "fecha_nacimiento",
        "Fecha de nacimiento",
        10,
    ),
];
const TIPOS: &[(&str, u64, &str)] = &[
    ("cedula", 1, "Cédula"),
    ("ruc", 2, "RUC"),
    ("pasaporte", 3, "Pasaporte"),
];

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_USUARIOS, get(indice).post(nuevo))
        .route("/configuraciones/usuarios/crear", get(crear))
        .route(
            "/configuraciones/usuarios/{usuario}",
            get(detalle).put(modificar).post(modificar),
        )
        .route("/configuraciones/usuarios/{usuario}/editar", get(editar))
        .route("/configuraciones/usuarios/{usuario}/foto", get(foto))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

struct Usuario {
    id: u64,
    nombre: String,
    correo: String,
    administrador: bool,
    global: bool,
    activo: bool,
    pendiente: bool,
    foto: Option<String>,
    persona: Option<u64>,
}

type FilaUsuario = (
    u64,
    String,
    String,
    bool,
    bool,
    bool,
    bool,
    Option<String>,
    Option<u64>,
);
const COLUMNAS: &str =
    "id, name, email, is_admin, is_admin_global, activo, debe_cambiar_clave, foto, id_persona";

impl From<FilaUsuario> for Usuario {
    fn from(
        (id, nombre, correo, administrador, global, activo, pendiente, foto, persona): FilaUsuario,
    ) -> Self {
        Self {
            id,
            nombre,
            correo,
            administrador,
            global,
            activo,
            pendiente,
            foto,
            persona,
        }
    }
}

fn usuario(db: &mut Conexion, empresa: u64, id: u64, bloqueo: bool) -> Result<Usuario, Error> {
    let bloqueo = if bloqueo { " FOR UPDATE" } else { "" };
    db.exec_first::<FilaUsuario, _>(
        format!("SELECT {COLUMNAS} FROM users WHERE id_empresa = ? AND id = ?{bloqueo}"),
        (empresa, id),
    )?
    .map(Usuario::from)
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn perfil(db: &mut Conexion, id: Option<u64>) -> Result<Value, Error> {
    let Some(id) = id else {
        return Ok(json!({}));
    };
    let campos = PERFILES
        .iter()
        .map(|(campo, columna, _, _)| format!("'{campo}', {columna}"))
        .collect::<Vec<_>>()
        .join(", ");
    let funcion = db.sql("JSON_OBJECT", "json_build_object");
    let datos: Option<String> = db.exec_first(
        format!("SELECT {funcion}('nombres', nombre, 'apellidos', apellido, 'identificacion', identificacion,
            'id_tipo_identificacion', id_tipo_identificacion, 'id_ciudad', id_ciudad, {campos}) FROM personas WHERE id = ?"), (id,),
    )?;
    datos.map_or(Ok(json!({})), |datos| {
        serde_json::from_str(&datos).map_err(|_| Error::Base)
    })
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
            let busqueda = filtros
                .get("q")
                .map(String::as_str)
                .unwrap_or_default()
                .trim();
            if busqueda.chars().count() > 160 {
                return Err(Error::Campo("q", "Escribe hasta 160 caracteres."));
            }
            let pagina = filtros
                .get("page")
                .map_or(Some(1), |valor| valor.parse::<u64>().ok())
                .filter(|pagina| (1..=1_000_000).contains(pagina))
                .ok_or(Error::Campo("page", "La página no es válida."))?;
            let patron = format!(
                "%{}%",
                busqueda
                    .to_lowercase()
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_")
            );
            let filas: Vec<FilaUsuario> = db.exec(
                format!(
                    "SELECT {COLUMNAS} FROM users WHERE id_empresa = ? AND
                (LOWER(name) LIKE ? ESCAPE '!' OR LOWER(email) LIKE ? ESCAPE '!')
                ORDER BY name, id LIMIT 21 OFFSET ?"
                ),
                (sesion.empresa, &patron, &patron, (pagina - 1) * 20),
            )?;
            let html = lista(
                &filas,
                busqueda,
                pagina,
                filtros
                    .get("estado")
                    .is_some_and(|estado| estado == "guardado"),
            );
            sesion.pagina(db, "Usuarios", CLAVE, &html)
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, |db, sesion| {
        mostrar_formulario(db, &sesion, None, None, None)
    })
    .await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Empresa,
        false,
        move |db, sesion| mostrar_formulario(db, &sesion, Some(id), None, None),
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, move |db, sesion| {
        let cuenta = usuario(db, sesion.empresa, id, false)?;
        let perfil = perfil(db, cuenta.persona)?;
        let mut html = String::from(r#"<h1 class="h4">Detalle de usuario</h1><section class="card"><div class="card-body">"#);
        if cuenta.foto.is_some() {
            write!(html, r#"<img width="96" height="96" class="rounded mb-3 object-fit-cover" src="{RUTA}/{id}/foto" alt="Foto del usuario">"#).unwrap();
        }
        html.push_str("<dl>");
        for (etiqueta, valor) in [
            ("Nombre", cuenta.nombre.as_str()), ("Correo electrónico", cuenta.correo.as_str()),
            ("Tipo de cuenta", tipo_cuenta(&cuenta)), ("Estado", estado_cuenta(&cuenta)),
            ("Identificación", perfil["identificacion"].as_str().unwrap_or("—")),
            ("Teléfono", perfil["telefono"].as_str().unwrap_or("—")),
        ] {
            write!(html, "<dt>{etiqueta}</dt><dd>{}</dd>", e(valor)).unwrap();
        }
        write!(html, r#"</dl><a class="btn btn-outline-secondary" href="{RUTA}">Volver</a>
            <a class="btn btn-outline-primary" href="{RUTA}/{id}/editar">Editar</a></div></section>"#).unwrap();
        sesion.pagina(db, "Detalle de usuario", CLAVE, &html)
    }).await
}

async fn foto(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let cuenta =
            Cuenta::cargar(&mut db, actor)?.ok_or(Error::Estado(StatusCode::UNAUTHORIZED))?;
        let empresa = cuenta
            .empresa
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?
            .id;
        let ruta = usuario(&mut db, empresa, id, false)?.foto;
        if id != actor && !cuenta.usuario.administrador {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        ruta.and_then(|ruta| {
            imagenes::leer(&estado.archivos_privados, "usuarios/fotos", &ruta, false)
        })
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
    })
    .await;
    match resultado {
        Ok(Ok((tipo, bytes))) => (
            [
                (header::CONTENT_TYPE, tipo),
                (header::CACHE_CONTROL, "private, no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Ok(Err(error)) => error.respuesta(true),
        Err(_) => Error::Base.respuesta(true),
    }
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
    guardar(estado, headers, Some(id), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    let formulario = id.is_some() && request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if formulario && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    administracion::ejecutar(estado, headers, Acceso::Empresa, true, move |db, sesion| {
        match persistir(db, &sesion, id, &datos) {
            Ok(usuario_id) if sesion.json => {
                let mensaje = if id.is_none() {
                    "Usuario creado."
                } else {
                    "Usuario actualizado."
                };
                let codigo = if id.is_none() {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                };
                let cuenta = usuario(db, sesion.empresa, usuario_id, false)?;
                let perfil = perfil(db, cuenta.persona)?;
                let mut resultado = json!({"id":cuenta.id,"id_persona":cuenta.persona,"name":cuenta.nombre,
                    "email":cuenta.correo,"is_admin":cuenta.administrador,"activo":cuenta.activo,
                    "nombres":perfil["nombres"],"apellidos":perfil["apellidos"],"id_ciudad":perfil["id_ciudad"]});
                for (campo, _, _, _) in PERFILES {
                    resultado[*campo] = perfil[*campo].clone();
                }
                Ok((
                    codigo,
                    [(header::CACHE_CONTROL, "no-store")],
                    axum::Json(json!({"data":resultado,"message":mensaje})),
                )
                    .into_response())
            }
            Ok(_) => Ok(sesion.resultado(
                "/configuraciones/usuarios?estado=guardado",
                "Usuario guardado.",
                false,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let mut respuesta =
                    mostrar_formulario(db, &sesion, id, Some(&datos), Some(mensaje))?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        }
    })
    .await
}

pub(super) fn correo(valor: &str) -> bool {
    valor.rsplit_once('@').is_some_and(|(local, dominio)| {
        !local.is_empty()
            && !local.contains('@')
            && dominio.contains('.')
            && local
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^`{|}~_".contains(&c))
            && dominio.split('.').all(|tramo| {
                !tramo.is_empty()
                    && !tramo.starts_with('-')
                    && !tramo.ends_with('-')
                    && tramo
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
    })
}

fn documento(datos: &Value) -> Result<Option<(u64, String)>, Error> {
    let Some(numero) = opcional(&datos["identificacion"], "identificacion", 30)? else {
        return Ok(None);
    };
    let tipo = datos["tipo_identificacion"].as_str().unwrap_or_default();
    let (_, codigo, _) = TIPOS
        .iter()
        .find(|(valor, _, _)| *valor == tipo)
        .ok_or(Error::Campo(
            "tipo_identificacion",
            "Selecciona el tipo de identificación.",
        ))?;
    if !crate::identificacion::formato_valido(tipo, numero).unwrap_or(false) {
        return Err(Error::Campo(
            "identificacion",
            "La identificación no tiene el formato del tipo seleccionado.",
        ));
    }
    Ok(Some((*codigo, numero.to_ascii_uppercase())))
}

fn valores_perfil<'a>(
    db: &mut Conexion,
    datos: &'a Value,
) -> Result<HashMap<&'static str, Option<&'a str>>, Error> {
    let mut perfil = HashMap::new();
    for &(campo, columna, _, maximo) in PERFILES {
        if let Some(valor) = datos.get(campo) {
            let texto = match valor.as_str().map(str::trim) {
                Some(texto)
                    if ["observacion", "referencia"].contains(&campo)
                        && !texto.is_empty()
                        && texto.chars().count() <= maximo
                        && !texto.contains('\0') =>
                {
                    Some(texto)
                }
                _ => opcional(valor, campo, maximo)?,
            };
            if campo == "email_contacto" && texto.is_some_and(|texto| !correo(texto)) {
                return Err(Error::Campo(campo, "Ingresa un correo de contacto válido."));
            }
            if let Some(texto) = texto.filter(|_| campo == "fecha_nacimiento") {
                let (hoy, _) = infraestructura::fecha(db)?;
                if !aitrol::fiscal::fecha_iso_valida(texto) || texto > hoy.as_str() {
                    return Err(Error::Campo(campo, "La fecha de nacimiento no es válida."));
                }
            }
            perfil.insert(columna, texto);
        }
    }
    Ok(perfil)
}

fn persistir(
    db: &mut Conexion,
    sesion: &Sesion,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    let correo_cuenta = opcional(&datos["email"], "email", 255)?
        .filter(|texto| correo(texto))
        .ok_or(Error::Campo(
            "email",
            "Ingresa un correo electrónico válido.",
        ))?
        .to_lowercase();
    let mut perfil = valores_perfil(db, datos)?;
    let componentes = [
        "primer_nombre",
        "segundo_nombre",
        "primer_apellido",
        "segundo_apellido",
    ]
    .map(|campo| perfil.get(campo).copied().flatten());
    let nombres = if let Some(primero) = componentes[0] {
        [Some(primero), componentes[1]]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        if componentes[1..].iter().any(Option::is_some) {
            return Err(Error::Campo("primer_nombre", "Ingresa el primer nombre."));
        }
        opcional(&datos["nombres"], "nombres", 255)?
            .or(opcional(&datos["name"], "name", 255)?)
            .ok_or(Error::Campo("nombres", "Ingresa el nombre."))?
            .into()
    };
    let apellidos = if componentes[0].is_some() {
        let texto = componentes[2..]
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        (!texto.is_empty()).then_some(texto)
    } else {
        opcional(&datos["apellidos"], "apellidos", 100)?.map(str::to_owned)
    };
    let nombre = [Some(nombres.as_str()), apellidos.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    if nombre.chars().count() > 255
        || apellidos
            .as_ref()
            .is_some_and(|valor| valor.chars().count() > 100)
    {
        return Err(Error::Campo(
            "nombres",
            "Revisa la longitud del nombre completo y de los apellidos.",
        ));
    }
    let documento = documento(datos)?;
    let activo = datos
        .get("activo")
        .map(|valor| bandera(valor).ok_or(Error::Campo("activo", "Selecciona un estado válido.")))
        .transpose()?;
    let ciudad = datos
        .get("id_ciudad")
        .map(|valor| {
            if valor.is_null() || valor.as_str() == Some("") {
                return Ok(None);
            }
            entero(valor)
                .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                .map(Some)
                .ok_or(Error::Campo("id_ciudad", "Selecciona una ciudad válida."))
        })
        .transpose()?;
    let hash = if id.is_none() {
        let clave = datos["password"].as_str().unwrap_or_default();
        if !(12..=72).contains(&clave.len())
            || clave.contains('\0')
            || datos["password_confirmation"].as_str() != Some(clave)
        {
            return Err(Error::Campo(
                "password",
                "Usa una clave temporal de 12 a 72 bytes y repítela para confirmar.",
            ));
        }
        Some(
            bcrypt::hash_with_result(clave, 12)
                .map_err(|_| Error::Base)?
                .format_for_version(bcrypt::Version::TwoY),
        )
    } else {
        None
    };
    let actor = sesion.cuenta.usuario.id;
    let empresa = sesion.empresa;
    db.escritura(|db| {
        db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE id = ? FOR UPDATE", (empresa,))?
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        let anterior = id.map(|id| usuario(db, empresa, id, true)).transpose()?;
        let cambio_correo = anterior.as_ref().is_some_and(|cuenta| cuenta.correo != correo_cuenta);
        let global_protegido = anterior.as_ref().is_some_and(|cuenta| cuenta.global) && !sesion.cuenta.es_global();
        let activo = activo.unwrap_or_else(|| anterior.as_ref().is_none_or(|cuenta| cuenta.activo));
        if global_protegido && cambio_correo { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        if anterior.as_ref().is_some_and(|cuenta| cuenta.activo != activo) && (id == Some(actor) || global_protegido) {
            return Err(Error::Campo("activo", "No puedes cambiar el estado de esta cuenta."));
        }
        if db.exec_first::<u64, _>("SELECT id FROM users WHERE LOWER(email) = ? AND id <> ?", (&correo_cuenta, id.unwrap_or(0)))?.is_some() {
            return Err(Error::Campo("email", "Ya existe una cuenta con ese correo."));
        }
        if let Some(Some(ciudad)) = ciudad {
            if db.exec_first::<u64, _>("SELECT id FROM ciudades WHERE id = ?", (ciudad,))?.is_none() {
                return Err(Error::Campo("id_ciudad", "Selecciona una ciudad válida."));
            }
        }
        let persona_anterior = anterior.as_ref().and_then(|cuenta| cuenta.persona);
        let mut persona = persona_anterior;
        if let Some((tipo, numero)) = &documento {
            if let Some(persona_id) = persona {
                let documento_anterior: Option<(Option<u64>, Option<String>)> = db.exec_first(
                    "SELECT id_tipo_identificacion, identificacion FROM personas WHERE id = ? FOR UPDATE", (persona_id,),
                )?;
                if let Some((tipo_anterior, Some(numero_anterior))) = documento_anterior {
                    if tipo_anterior != Some(*tipo) || !numero_anterior.eq_ignore_ascii_case(numero) {
                        return Err(Error::Campo("identificacion", "La cuenta ya está vinculada a una identificación."));
                    }
                }
            }
            let existente: Option<u64> = db.exec_first(
                "SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE", (tipo, numero),
            )?;
            persona = existente.or(persona);
            if let Some(persona) = persona {
                if db.exec_first::<u64, _>("SELECT id FROM users WHERE id_empresa = ? AND id_persona = ? AND id <> ?", (empresa, persona, id.unwrap_or(0)))?.is_some() {
                    return Err(Error::Campo("identificacion", "Esta persona ya tiene una cuenta en la empresa."));
                }
            }
        }
        let vincula_existente = persona.is_some() && persona != persona_anterior;
        let persona_id = if let Some(persona) = persona {
            if !vincula_existente {
                let doc = documento.as_ref().map(|(tipo, numero)| (*tipo, numero.as_str()));
                db.exec_drop("UPDATE personas SET nombre = ?, apellido = ?, id_tipo_identificacion = COALESCE(?, id_tipo_identificacion),
                    identificacion = COALESCE(identificacion, ?), id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                    (&nombres, &apellidos, doc.map(|d| d.0), doc.map(|d| d.1), actor, persona))?;
            }
            persona
        } else {
            let (tipo, numero) = documento.as_ref().map_or((None, None), |(tipo, numero)| (Some(*tipo), Some(numero.as_str())));
            insertar_id(db, "INSERT INTO personas (nombre, apellido, id_tipo_identificacion, identificacion, email,
                id_usuario_creacion, id_usuario_modificacion, created_at, updated_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (&nombres, &apellidos, tipo, numero, &correo_cuenta, actor, actor))?
        };
        if vincula_existente {
            perfil.retain(|_, valor| valor.is_some());
        }
        for (columna, texto) in perfil {
            let asignacion = if columna == "fecha_nacimiento" { "CAST(? AS DATE)" } else { "?" };
            db.exec_drop(&format!("UPDATE personas SET {columna} = {asignacion}, id_usuario_modificacion = ?,
                updated_at = CURRENT_TIMESTAMP WHERE id = ?"), Params::Positional(vec![Sql::from(texto), actor.into(), persona_id.into()]))?;
        }
        if let Some(ciudad) = ciudad.filter(|ciudad| !vincula_existente || ciudad.is_some()) {
            db.exec_drop("UPDATE personas SET id_ciudad = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?", (ciudad, actor, persona_id))?;
        }
        if let Some(anterior) = anterior {
            db.exec_drop("UPDATE users SET name = ?, email = ?, activo = ?, id_persona = ?,
                email_verified_at = CASE WHEN ? THEN NULL ELSE email_verified_at END,
                remember_token = CASE WHEN ? THEN NULL ELSE remember_token END, updated_at = CURRENT_TIMESTAMP
                WHERE id_empresa = ? AND id = ?", (&nombre, &correo_cuenta, activo, persona_id, cambio_correo, cambio_correo || !activo, empresa, anterior.id))?;
            if cambio_correo {
                db.exec_drop("DELETE FROM password_reset_tokens WHERE email = ?", (&anterior.correo,))?;
            }
            if !activo && anterior.activo {
                db.exec_drop("DELETE FROM personal_access_tokens WHERE id_empresa = ? AND tokenable_id = ? AND tokenable_type = ?", (empresa, anterior.id, "App\\Models\\User"))?;
            }
            Ok(anterior.id)
        } else {
            Ok(insertar_id(db, "INSERT INTO users (id_empresa, id_persona, name, email, password, is_admin, is_admin_global, activo,
                debe_cambiar_clave, created_at, updated_at) VALUES (?, ?, ?, ?, ?, FALSE, FALSE, ?, TRUE, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (empresa, persona_id, &nombre, &correo_cuenta, hash, activo))?)
        }
    })
}

fn tipo_cuenta(cuenta: &Usuario) -> &'static str {
    if cuenta.administrador {
        "Administrador"
    } else {
        "Usuario"
    }
}

fn estado_cuenta(cuenta: &Usuario) -> &'static str {
    match (cuenta.activo, cuenta.pendiente) {
        (false, _) => "Inactivo",
        (true, true) => "Cambio de clave pendiente",
        (true, false) => "Activo",
    }
}

fn lista(filas: &[FilaUsuario], busqueda: &str, pagina: u64, guardado: bool) -> String {
    let mut html = String::new();
    write!(html, r#"<div class="d-flex align-items-center justify-content-between mb-3"><h1 class="h4 mb-0">Usuarios</h1>
        <a class="btn btn-primary" href="{RUTA}/crear">Nuevo usuario</a></div>"#).unwrap();
    if guardado {
        html.push_str(r#"<p class="alert alert-success" role="status">Usuario guardado.</p>"#);
    }
    write!(html, r#"<section class="card"><div class="card-body"><form method="get" class="d-flex gap-2 mb-3">
        <input type="search" class="form-control" placeholder="Buscar por nombre o correo" name="q" maxlength="160" aria-label="Buscar usuarios" value="{}">
        <button class="btn btn-outline-primary">Buscar</button></form><div class="table-responsive"><table class="table align-middle">
        <thead><tr><th>Nombre</th><th>Correo electrónico</th><th>Cuenta</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#, e(busqueda)).unwrap();
    for cuenta in filas.iter().take(20).cloned().map(Usuario::from) {
        let id = cuenta.id;
        write!(
            html,
            r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td>{}</td>
            <td><a href="{RUTA}/{id}/editar">Editar</a>"#,
            e(&cuenta.nombre),
            e(&cuenta.correo),
            tipo_cuenta(&cuenta),
            estado_cuenta(&cuenta)
        )
        .unwrap();
        if !cuenta.administrador {
            write!(html, r#" · <a href="{RUTA}/{id}/permisos">Permisos</a>"#).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="5">No se encontraron usuarios.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    if pagina > 1 || filas.len() > 20 {
        write!(html, r#"<form method="get" class="d-flex align-items-center gap-2"><input type="hidden" name="q" value="{}">"#, e(busqueda)).unwrap();
        if pagina > 1 {
            write!(html, r#"<button class="btn btn-outline-secondary" name="page" value="{}">Anterior</button>"#, pagina - 1).unwrap();
        }
        write!(html, "<span>Página {pagina}</span>").unwrap();
        if filas.len() > 20 && pagina < 1_000_000 {
            write!(html, r#"<button class="btn btn-outline-secondary" name="page" value="{}">Siguiente</button>"#, pagina + 1).unwrap();
        }
        html.push_str("</form>");
    }
    html.push_str("</div></section>");
    html
}

fn mostrar_formulario(
    db: &mut Conexion,
    sesion: &Sesion,
    id: Option<u64>,
    entrada: Option<&Value>,
    error: Option<&str>,
) -> Result<Response, Error> {
    let cuenta = id
        .map(|id| usuario(db, sesion.empresa, id, false))
        .transpose()?;
    let mut valores = perfil(db, cuenta.as_ref().and_then(|cuenta| cuenta.persona))?;
    let identificacion_vinculada = valores["identificacion"].as_str().map(str::to_owned);
    if let Some(cuenta) = &cuenta {
        if valores["nombres"].is_null() {
            valores["nombres"] = json!(cuenta.nombre);
        }
        valores["email"] = json!(cuenta.correo);
        valores["activo"] = json!(cuenta.activo);
        if let Some((tipo, _, _)) = TIPOS
            .iter()
            .find(|(_, id, _)| valores["id_tipo_identificacion"].as_u64() == Some(*id))
        {
            valores["tipo_identificacion"] = json!(tipo);
        }
    }
    if let Some(datos) = entrada.and_then(Value::as_object) {
        for (campo, valor) in datos {
            if !campo.starts_with("password") {
                valores[campo] = valor.clone();
            }
        }
    }
    let valor = |campo: &str| valores[campo].as_str().unwrap_or_default();
    let titulo = if id.is_some() {
        "Editar usuario"
    } else {
        "Nuevo usuario"
    };
    let accion = id.map_or_else(|| RUTA.to_string(), |id| format!("{RUTA}/{id}"));
    let mut html = format!(
        r#"<h1 class="h4">{titulo}</h1><form class="card" method="post" action="{accion}"><div class="card-body">"#
    );
    if id.is_some() {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    write!(html, r#"<div class="row g-3">
        <label class="col-md-6">Correo de acceso<input class="form-control" type="email" name="email" maxlength="255" required value="{}"></label>"#,
        e(valor("email"))).unwrap();
    if id.is_none() {
        html.push_str(r#"<label class="col-md-6">Clave temporal<input class="form-control" type="password" autocomplete="new-password" name="password" minlength="12" maxlength="72" required></label>
            <label class="col-md-6">Confirmar clave temporal<input class="form-control" type="password" autocomplete="new-password" name="password_confirmation" minlength="12" maxlength="72" required></label>"#);
    }
    if let Some(identificacion) = identificacion_vinculada {
        write!(html, r#"<label class="col-md-6">Identificación vinculada<input class="form-control" value="{}" readonly></label>"#, e(&identificacion)).unwrap();
    } else {
        html.push_str(r#"<label class="col-md-4">Tipo de identificación<select class="form-select" name="tipo_identificacion"><option value="">Seleccionar</option>"#);
        for (tipo, _, etiqueta) in TIPOS {
            let seleccionado = if valor("tipo_identificacion") == *tipo {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{tipo}"{seleccionado}>{etiqueta}</option>"#
            )
            .unwrap();
        }
        write!(html, r#"</select></label><label class="col-md-4">Identificación<input class="form-control" name="identificacion" maxlength="30" value="{}"></label>"#, e(valor("identificacion"))).unwrap();
    }
    let permite_estado = cuenta.as_ref().is_none_or(|cuenta| {
        cuenta.id != sesion.cuenta.usuario.id && (!cuenta.global || sesion.cuenta.es_global())
    });
    if permite_estado {
        let seleccionado = if bandera(&valores["activo"]).unwrap_or(true) {
            " checked"
        } else {
            ""
        };
        write!(html, r#"<label class="col-md-4 align-self-end pb-2"><input type="hidden" name="activo" value="0"><input class="form-check-input me-2" type="checkbox" name="activo" value="1"{seleccionado}>Activo</label>"#).unwrap();
    }
    let ciudad = entero(&valores["id_ciudad"])
        .map(|id| id.to_string())
        .unwrap_or_default();
    let ubicaciones = super::ubicaciones::OPCIONES_UBICACIONES;
    write!(html, r#"<div class="col-12" data-ubicacion data-url="{ubicaciones}" data-ciudad="{ciudad}"><div class="row g-3">
        <label class="col-md-4">País<select class="form-select" data-ubicacion-pais><option value="">Seleccionar</option></select></label>
        <label class="col-md-4">Provincia o estado<select class="form-select" data-ubicacion-provincia disabled><option value="">Seleccionar</option></select></label>
        <label class="col-md-4">Ciudad<select class="form-select" name="id_ciudad" data-ubicacion-ciudad disabled><option value="">Seleccionar</option></select></label>
        </div><p class="form-text mb-0" data-ubicacion-estado role="status"></p></div>"#).unwrap();
    write!(html, r#"<label class="col-md-6">Nombres registrados<input class="form-control" name="nombres" maxlength="255" value="{}"></label>
        <label class="col-md-6">Apellidos registrados<input class="form-control" name="apellidos" maxlength="100" value="{}"></label>"#,
        e(valor("nombres")), e(valor("apellidos"))).unwrap();
    for (campo, _, etiqueta, maximo) in PERFILES {
        let texto = e(valor(campo));
        if ["observacion", "referencia"].contains(campo) {
            write!(html, r#"<label class="col-md-6">{etiqueta}<textarea class="form-control" name="{campo}" maxlength="{maximo}">{texto}</textarea></label>"#).unwrap();
        } else {
            let tipo = match *campo {
                "fecha_nacimiento" => "date",
                "email_contacto" => "email",
                _ => "text",
            };
            write!(html, r#"<label class="col-md-6">{etiqueta}<input class="form-control" type="{tipo}" name="{campo}" maxlength="{maximo}" value="{texto}"></label>"#).unwrap();
        }
    }
    write!(html, r#"</div></div><div class="card-footer d-flex justify-content-end gap-2"><a class="btn btn-outline-secondary" href="{RUTA}">Cancelar</a>
        <button class="btn btn-primary">Guardar</button></div></form>"#).unwrap();
    sesion.pagina(db, titulo, CLAVE, &html)
}
