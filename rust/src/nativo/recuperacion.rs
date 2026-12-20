use super::*;
use crate::credenciales::{self, Restablecimiento};
use axum::extract::{Path, Query};

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/forgot-password", get(formulario).post(solicitar))
        .route("/reset-password/{token}", get(enlace))
        .route("/reset-password", post(canjear))
}

fn privado(mut respuesta: Response) -> Response {
    respuesta
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    respuesta
        .headers_mut()
        .insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    respuesta
}

fn invitado(estado: &Estado, headers: &HeaderMap) -> Result<(), Response> {
    if !host_valido(estado, headers) {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    if usuario_sesion(estado, headers, false).is_some()
        || usuario_sesion(estado, headers, true).is_some()
    {
        return Err(Redirect::to("/").into_response());
    }
    Ok(())
}

async fn formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = invitado(&estado, &headers) {
        return r;
    }
    let lang = idioma(&estado, &headers);
    privado(if q.get("modo").is_some_and(|m| m == "codigo") {
        vista_acceso::restablecer(lang, "", "", "").into_response()
    } else {
        vista_acceso::recuperacion(lang, estado.correo.disponible(), "", "", false).into_response()
    })
}

fn codigo_valido(codigo: &str) -> bool {
    (32..=72).contains(&codigo.len()) && codigo.bytes().all(|b| b.is_ascii_alphanumeric())
}

async fn enlace(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(codigo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = invitado(&estado, &headers) {
        return r;
    }
    if !codigo_valido(&codigo) {
        return privado(Redirect::to("/forgot-password?modo=codigo").into_response());
    }
    let correo = q
        .get("email")
        .filter(|v| credenciales::correo_valido(v))
        .map_or("", String::as_str);
    privado(
        vista_acceso::restablecer(idioma(&estado, &headers), &codigo, correo, "").into_response(),
    )
}

fn admitir(estado: &Estado, clave: String) -> Option<u64> {
    let ahora = Instant::now();
    let mut memoria = estado.memoria.lock().unwrap();
    if let Some(segundos) = memoria.bloqueo(&clave, ahora) {
        return Some(segundos);
    }
    memoria.registrar_fallo(&clave, ahora)
}

async fn solicitar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    if let Err(r) = invitado(&estado, &headers) {
        return r;
    }
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let datos = match datos_web(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let correo = datos
        .get("email")
        .map_or("", String::as_str)
        .trim()
        .to_ascii_lowercase();
    let lang = idioma(&estado, &headers);
    if !credenciales::correo_valido(&correo) {
        return privado(if espera_json(&headers) {
            error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "email",
                "Ingresa un correo electrónico válido.",
            )
        } else {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                vista_acceso::recuperacion(
                    lang,
                    estado.correo.disponible(),
                    &correo,
                    "Ingresa un correo electrónico válido.",
                    true,
                ),
            )
                .into_response()
        });
    }
    if !estado.correo.disponible() {
        return privado(if espera_json(&headers) {
            error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "email",
                "El servicio de recuperación por correo aún no está disponible.",
            )
        } else {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                vista_acceso::recuperacion(
                    lang,
                    false,
                    &correo,
                    "El servicio de recuperación por correo aún no está disponible.",
                    true,
                ),
            )
                .into_response()
        });
    }
    if let Some(segundos) = admitir(&estado, format!("solicitar:{correo}")) {
        return privado(
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, segundos)],
            )
                .into_response(),
        );
    }
    let base = estado.base.clone();
    let transporte = estado.correo.clone();
    let origen = estado.origen_publico().to_owned();
    let destinatario = correo.clone();
    let permiso = match estado.verificaciones.clone().try_acquire_owned() {
        Ok(p) => p,
        Err(_) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
    };
    let resultado = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        transporte.invitar(&mut db, &destinatario, &origen)
    })
    .await;
    if !matches!(resultado, Ok(Ok(_))) {
        return privado(StatusCode::SERVICE_UNAVAILABLE.into_response());
    }
    let mensaje =
        "Si existe una cuenta con ese correo, recibirás un enlace para cambiar la contraseña.";
    privado(if espera_json(&headers) {
        Json(json!({"message":mensaje})).into_response()
    } else {
        vista_acceso::recuperacion(lang, true, &correo, mensaje, false).into_response()
    })
}

async fn canjear(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    if let Err(r) = invitado(&estado, &headers) {
        return r;
    }
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let datos = match datos_web(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let campo = |k| datos.get(k).map_or("", String::as_str);
    let correo = campo("email").trim().to_ascii_lowercase();
    let codigo = campo("token").trim();
    let nueva = campo("password");
    let lang = idioma(&estado, &headers);
    let fallar = |campo, mensaje| {
        privado(if espera_json(&headers) {
            error_json(StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje)
        } else {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                vista_acceso::restablecer(lang, "", &correo, mensaje),
            )
                .into_response()
        })
    };
    if !credenciales::correo_valido(&correo) {
        return fallar("email", "Ingresa un correo electrónico válido.");
    }
    if !codigo_valido(codigo) {
        return fallar(
            "token",
            "El código es inválido o ha vencido. Solicita uno nuevo.",
        );
    }
    if let Err((campo, mensaje)) =
        credenciales::validar_nueva(nueva, campo("password_confirmation"))
    {
        return fallar(campo, mensaje);
    }
    if let Some(segundos) = admitir(&estado, format!("restablecer:{correo}")) {
        return privado(
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, segundos)],
            )
                .into_response(),
        );
    }
    let permiso = match estado.verificaciones.clone().try_acquire_owned() {
        Ok(p) => p,
        Err(_) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
    };
    let base = estado.base.clone();
    let correo_db = correo.clone();
    let codigo = codigo.to_owned();
    let nueva = nueva.to_owned();
    let anonimo = estado.hash_anonimo.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        credenciales::canjear_recuperacion(&mut db, &correo_db, &codigo, &nueva, &anonimo)
    })
    .await;
    match resultado {
        Ok(Ok(Restablecimiento::Guardado(usuario))) => {
            let mut memoria = estado.memoria.lock().unwrap();
            memoria.sesiones.retain(|_, s| s.usuario != usuario);
            memoria.intentos.remove(&correo);
            memoria.intentos.remove(&format!("restablecer:{correo}"));
            drop(memoria);
            let mensaje = "Contraseña actualizada. Ya puedes iniciar sesión.";
            privado(if espera_json(&headers) {
                Json(json!({"message":mensaje})).into_response()
            } else {
                vista_acceso::login(lang, mensaje).into_response()
            })
        }
        Ok(Ok(Restablecimiento::Invalido)) => fallar(
            "token",
            "El código es inválido o ha vencido. Solicita uno nuevo.",
        ),
        Ok(Ok(Restablecimiento::ClaveInicial)) => {
            fallar("password", "Elige una contraseña distinta de la inicial.")
        }
        _ => privado(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}
