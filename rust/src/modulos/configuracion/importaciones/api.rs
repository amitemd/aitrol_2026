use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Form, Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::panel::infraestructura::Cuenta,
    nativo::{Estado, host_valido, id_sesion, origen_valido},
    persistencia::{Conexion, Consulta},
};

use super::aviso;

const USUARIO: &str = r"App\Models\User";
const PERMISO: &str = "personas:leer";
type Ventanas = HashMap<(bool, u64), (Instant, u8)>;
static LIMITES: LazyLock<Mutex<Ventanas>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn autorizar_frecuencia(consulta: bool, id: u64) -> bool {
    let ahora = Instant::now();
    let mut limites = LIMITES.lock().unwrap();
    limites.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < Duration::from_secs(60));
    let llave = (consulta, id);
    if limites.len() >= 4096 && !limites.contains_key(&llave) {
        return false;
    }
    let (_, usos) = limites.entry(llave).or_insert((ahora, 0));
    if *usos >= if consulta { 60 } else { 6 } {
        return false;
    }
    *usos += 1;
    true
}

fn json_privado(estado: StatusCode, datos: Value) -> Response {
    (
        estado,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(datos),
    )
        .into_response()
}

pub async fn emitir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(mut formulario): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let nombre = formulario
        .remove("nombre")
        .unwrap_or_default()
        .trim()
        .to_owned();
    if nombre.is_empty() || nombre.chars().count() > 100 || nombre.chars().any(char::is_control) {
        return aviso(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Ingresa un nombre de integración de hasta 100 caracteres.",
        );
    }
    if !autorizar_frecuencia(false, usuario) {
        return aviso(
            StatusCode::TOO_MANY_REQUESTS,
            "Vuelve a intentarlo en un minuto.",
        );
    }
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let Some(empresa) = Cuenta::cargar(&mut db, usuario)?
            .filter(Cuenta::es_global)
            .and_then(|cuenta| cuenta.empresa)
        else {
            return Ok(None);
        };
        emitir_en(&mut db, usuario, empresa.id, &nombre).map(Some)
    })
    .await;
    match resultado {
        Ok(Ok(Some(token))) => json_privado(StatusCode::CREATED, json!({"token": token})),
        Ok(Ok(None)) => aviso(
            StatusCode::FORBIDDEN,
            "La cuenta no puede generar tokens de personas.",
        ),
        _ => aviso(
            StatusCode::SERVICE_UNAVAILABLE,
            "No se pudo generar el token.",
        ),
    }
}

pub(super) fn emitir_en(
    db: &mut Conexion,
    usuario: u64,
    empresa: u64,
    nombre: &str,
) -> mysql::Result<String> {
    let mut aleatorio = [0; 32];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| mysql::Error::IoError(std::io::Error::other("No se pudo generar el token")))?;
    let secreto: String = aleatorio.iter().map(|b| format!("{b:02x}")).collect();
    let clave = format!("{:x}", Sha256::digest(secreto.as_bytes()));
    let marca = super::super::persistencia::marca(db);
    let vence = db.sql(
        "UTC_TIMESTAMP() + INTERVAL 90 DAY",
        "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') + INTERVAL '90 days'",
    );
    let sql = format!("INSERT INTO personal_access_tokens (id_empresa,tokenable_type,tokenable_id,name,token,abilities,expires_at,created_at,updated_at)
        VALUES (?,?,?,?,?,?,{vence},{marca},{marca})");
    let parametros = (
        empresa,
        USUARIO,
        usuario,
        nombre,
        clave,
        json!([PERMISO]).to_string(),
    );
    let id = match db {
        Conexion::Maria(conexion) => {
            conexion.exec_drop(&sql, parametros)?;
            conexion.last_insert_id()
        }
        #[cfg(any(windows, target_os = "linux"))]
        Conexion::Postgres(_) => db
            .exec_first::<u64, _>(format!("{sql} RETURNING id"), parametros)?
            .ok_or_else(|| {
                mysql::Error::IoError(std::io::Error::other("No se pudo registrar el token"))
            })?,
    };
    Ok(format!("{id}|{secreto}"))
}

pub async fn consultar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Json(datos): Json<Value>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let credencial = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .and_then(|h| h.split_once('|'))
        .and_then(|(id, secreto)| Some((id.parse::<u64>().ok()?, secreto)))
        .filter(|(_, secreto)| !secreto.is_empty() && secreto.len() <= 255);
    let Some((id, secreto)) = credencial else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(cedula) = datos["identificacion"]
        .as_str()
        .filter(|c| c.len() == 10 && c.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
    else {
        return aviso(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Envía la cédula como texto con exactamente 10 dígitos.",
        );
    };
    let clave = format!("{:x}", Sha256::digest(secreto.as_bytes()));
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let marca = super::super::persistencia::marca(&db);
        let token: Option<(u64, String)> = db.exec_first(format!(
            "SELECT u.id,t.abilities FROM personal_access_tokens t JOIN users u ON u.id = t.tokenable_id AND u.id_empresa = t.id_empresa
            JOIN erp_empresas e ON e.id = u.id_empresa AND e.deleted_at IS NULL
            WHERE t.id = ? AND t.token = ? AND t.tokenable_type = ? AND (t.expires_at IS NULL OR t.expires_at > {marca})
            AND u.activo AND u.is_admin AND u.is_admin_global AND NOT u.debe_cambiar_clave"),
            (id, clave, USUARIO),
        )?;
        let Some((usuario, permisos)) = token else { return Ok(StatusCode::UNAUTHORIZED.into_response()); };
        if !serde_json::from_str::<Vec<String>>(&permisos).is_ok_and(|p| p.iter().any(|a| a == PERMISO)) {
            return Ok(StatusCode::FORBIDDEN.into_response());
        }
        if !autorizar_frecuencia(true, usuario) { return Ok(StatusCode::TOO_MANY_REQUESTS.into_response()); }
        let fecha = db.sql("CAST(fecha_nacimiento AS CHAR)", "CAST(fecha_nacimiento AS TEXT)");
        let persona: Option<(String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>,
            Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> = db.exec_first(
            format!("SELECT nombre, apellido, primer_nombre, segundo_nombre, primer_apellido, segundo_apellido,
                         direccion, {fecha}, email, telefono, celular FROM personas WHERE id_tipo_identificacion = 1 AND identificacion = ?"),
            (&cedula,),
        )?;
        db.exec_drop(&format!("UPDATE personal_access_tokens SET last_used_at = {marca} WHERE id = ?"), (id,))?;
        let Some((nombre, apellido, primer_nombre, segundo_nombre, primer_apellido, segundo_apellido, direccion,
            fecha_nacimiento, email, telefono, celular)) = persona else {
            return Ok(aviso(StatusCode::NOT_FOUND, "No se encontró una persona con esa cédula."));
        };
        Ok::<_, mysql::Error>(json_privado(StatusCode::OK, json!({"data": {
            "identificacion": cedula, "tipo_identificacion": "cedula", "nombres": nombre, "apellidos": apellido,
            "primer_nombre": primer_nombre, "segundo_nombre": segundo_nombre, "primer_apellido": primer_apellido,
            "segundo_apellido": segundo_apellido, "direccion": direccion, "fecha_nacimiento": fecha_nacimiento,
            "email": email, "telefono": telefono, "celular": celular
        }})))
    }).await;
    resultado.ok().and_then(Result::ok).unwrap_or_else(|| {
        aviso(
            StatusCode::SERVICE_UNAVAILABLE,
            "El catálogo de personas no está disponible.",
        )
    })
}
