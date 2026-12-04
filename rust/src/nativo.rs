use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{
    credenciales::{self, CambioInicial, ErrorClave},
    modulos::configuracion,
    modulos::empresas,
    modulos::panel::{
        self,
        infraestructura::{self, Cuenta},
    },
    persistencia::{Base, Conexion, Consulta},
    vista_acceso,
};
use axum::{
    Form, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use serde_json::json;
use tokio::sync::Semaphore;

const SESION: Duration = Duration::from_secs(1800);
const BLOQUEO: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub(crate) struct Estado {
    pub(crate) base: Base,
    cartera: [bool; 2],
    pub(crate) archivos_privados: std::path::PathBuf,
    host: String,
    origen: String,
    cookie: String,
    hash_anonimo: Arc<str>,
    memoria: Arc<Mutex<Memoria>>,
    verificaciones: Arc<Semaphore>,
}

#[derive(Default)]
struct Memoria {
    intentos: HashMap<String, (u8, Instant)>,
    sesiones: HashMap<String, Sesion>,
}

struct Sesion {
    usuario: u64,
    cambio_pendiente: bool,
    fin: Instant,
    contexto: Option<(u64, u64, u16)>,
    busqueda_ambulatoria: Option<crate::modulos::clinica::dominio::FiltrosAgenda>,
}

impl Memoria {
    fn registrar_intento(&mut self, correo: &str, ahora: Instant) -> bool {
        self.intentos
            .retain(|_, (_, inicio)| ahora.duration_since(*inicio) < BLOQUEO);
        if self.intentos.len() >= 2048 && !self.intentos.contains_key(correo) {
            return false;
        }
        let (total, _) = self.intentos.entry(correo.into()).or_insert((0, ahora));
        if *total >= 3 {
            return false;
        }
        *total += 1;
        true
    }

    fn usuario(&mut self, token: &str, ahora: Instant, pendiente: bool) -> Option<u64> {
        self.sesiones.retain(|_, sesion| ahora < sesion.fin);
        self.sesiones
            .get(token)
            .filter(|sesion| sesion.cambio_pendiente == pendiente)
            .map(|sesion| sesion.usuario)
    }
}

impl Estado {
    pub(crate) fn busqueda_ambulatoria(
        &self,
        headers: &HeaderMap,
    ) -> Option<crate::modulos::clinica::dominio::FiltrosAgenda> {
        let token = token(self, headers)?;
        self.memoria
            .lock()
            .unwrap()
            .sesiones
            .get(token)
            .filter(|sesion| Instant::now() < sesion.fin)?
            .busqueda_ambulatoria
            .clone()
    }

    pub(crate) fn guardar_busqueda_ambulatoria(
        &self,
        headers: &HeaderMap,
        filtros: crate::modulos::clinica::dominio::FiltrosAgenda,
    ) -> bool {
        let Some(token) = token(self, headers) else {
            return false;
        };
        let mut memoria = self.memoria.lock().unwrap();
        let Some(sesion) = memoria
            .sesiones
            .get_mut(token)
            .filter(|sesion| Instant::now() < sesion.fin)
        else {
            return false;
        };
        sesion.busqueda_ambulatoria = Some(filtros);
        true
    }

    pub(crate) fn contexto(&self, headers: &HeaderMap) -> Option<(u64, u64, u16)> {
        let token = token(self, headers)?;
        self.memoria
            .lock()
            .unwrap()
            .sesiones
            .get(token)
            .filter(|sesion| Instant::now() < sesion.fin)
            .and_then(|sesion| sesion.contexto)
    }

    pub(crate) fn seleccionar_contexto(
        &self,
        headers: &HeaderMap,
        empresa: u64,
        sucursal: u64,
        periodo: u16,
    ) {
        if let Some(token) = token(self, headers)
            && let Some(sesion) = self.memoria.lock().unwrap().sesiones.get_mut(token)
            && Instant::now() < sesion.fin
        {
            sesion.contexto = Some((empresa, sucursal, periodo));
        }
    }
}

pub async fn rutas(proyecto: &Path, direccion: SocketAddr) -> io::Result<Router> {
    if direccion.ip() != IpAddr::V4(Ipv4Addr::LOCALHOST) || direccion.port() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "El modo nativo requiere 127.0.0.1 y un puerto fijo",
        ));
    }
    let publico =
        std::env::var("AITROL_PUBLIC_ORIGIN").unwrap_or_else(|_| format!("http://{direccion}"));
    let (host, origen) = origen_publico(&publico)?;
    let archivo = std::env::var_os("AITROL_CONFIG_NATIVA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| proyecto.join(".env"));
    let valores: HashMap<String, String> = dotenvy::from_path_iter(archivo)
        .and_then(Iterator::collect)
        .map_err(|_| io::Error::other("No se pudo leer la configuración local de la base"))?;
    let motor = valores
        .get("DB_CONNECTION")
        .map(String::as_str)
        .unwrap_or("");
    if ["DB_URL", "DB_SOCKET", "MYSQL_ATTR_SSL_CA"]
        .into_iter()
        .any(|clave| {
            valores
                .get(clave)
                .is_some_and(|valor| !valor.is_empty() && valor != "null")
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Configura la base nativa con los parámetros TCP locales individuales",
        ));
    }
    let puerto = valores
        .get("DB_PORT")
        .map_or(
            Ok(if motor == "pgsql" { 5432_u16 } else { 3306_u16 }),
            |valor| valor.parse(),
        )
        .map_err(|_| io::Error::other("DB_PORT inválido"))?;
    let clave = valores.get("DB_PASSWORD").map(String::as_str).unwrap_or("");
    let base = match motor {
        "mysql" | "mariadb" => Base::Maria(
            crate::preferencias_mysql::opciones(&json!({
            "host": valores.get("DB_HOST"), "puerto": puerto, "base": valores.get("DB_DATABASE"),
            "usuario": valores.get("DB_USERNAME"), "clave": clave,
            }))?
            .into(),
        ),
        #[cfg(any(windows, target_os = "linux"))]
        "pgsql" => {
            let obligatorio = |key| {
                valores
                    .get(key)
                    .filter(|v| !v.is_empty())
                    .cloned()
                    .ok_or_else(|| {
                        io::Error::other(format!("Falta {key} en la configuración PostgreSQL"))
                    })
            };
            let host = obligatorio("DB_HOST")?;
            if !matches!(host.as_str(), "127.0.0.1" | "::1") || puerto == 0 {
                return Err(io::Error::other(
                    "PostgreSQL nativo requiere un destino TCP local",
                ));
            }
            let biblioteca = std::env::var_os("AITROL_LIBPQ")
                .map(std::path::PathBuf::from)
                .or_else(|| valores.get("AITROL_LIBPQ").map(std::path::PathBuf::from));
            #[cfg(windows)]
            let biblioteca = biblioteca
                .ok_or_else(|| io::Error::other("Define AITROL_LIBPQ con la ruta a libpq.dll"))?;
            #[cfg(target_os = "linux")]
            let biblioteca = biblioteca.unwrap_or_else(|| "libpq.so.5".into());
            let ssl = valores.get("DB_SSLMODE").map_or("prefer", String::as_str);
            if !matches!(
                ssl,
                "disable" | "prefer" | "require" | "verify-ca" | "verify-full"
            ) {
                return Err(io::Error::other("DB_SSLMODE inválido para PostgreSQL"));
            }
            let base = Base::Postgres(crate::postgresql::Configuracion {
                biblioteca,
                host,
                puerto,
                base: obligatorio("DB_DATABASE")?,
                usuario: obligatorio("DB_USERNAME")?,
                clave: clave.into(),
                ssl: ssl.into(),
            });
            let probar = base.clone();
            tokio::task::spawn_blocking(move || -> mysql::Result<()> {
                let mut db = Conexion::abrir(probar)?;
                let existe: Option<bool> =
                    db.exec_first("SELECT to_regclass('public.users') IS NOT NULL", ())?;
                if existe != Some(true) {
                    return Err(mysql::Error::IoError(io::Error::new(
                        io::ErrorKind::NotFound,
                        "PostgreSQL está conectado. Falta el esquema de Aitrol (public.users).",
                    )));
                }
                Ok(())
            })
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)?;
            base
        }
        _ => {
            return Err(io::Error::other(
                "Motor de base sin soporte en este ejecutable",
            ));
        }
    };
    let hash_anonimo = tokio::task::spawn_blocking(|| {
        bcrypt::hash_with_result("cuenta ausente", 12)
            .map(|hash| hash.format_for_version(bcrypt::Version::TwoY))
    })
    .await
    .map_err(io::Error::other)?
    .map_err(|_| io::Error::other("No se pudo inicializar el verificador"))?;

    let estado = Estado {
        base,
        archivos_privados: proyecto.join("storage/app/private"),
        cartera: ["VICKY_CARTERA_COBRAR", "VICKY_CARTERA_PAGAR"].map(|clave| {
            std::env::var(clave)
                .ok()
                .or_else(|| valores.get(clave).cloned())
                .is_some_and(|valor| {
                    matches!(valor.to_ascii_lowercase().as_str(), "true" | "(true)" | "1")
                })
        }),
        host,
        origen,
        cookie: format!("aitrol_rust_{}", direccion.port()),
        hash_anonimo: hash_anonimo.into(),
        memoria: Arc::new(Mutex::new(Memoria::default())),
        verificaciones: Arc::new(Semaphore::new(4)),
    };
    Ok(Router::new()
        .route("/", get(pagina).post(ingresar))
        .route("/cuenta/foto", get(panel::imagenes::perfil))
        .route(
            "/inventarios/productos/{producto}/imagen/{imagen}",
            get(panel::imagenes::producto),
        )
        .route("/contexto", post(panel::http::contexto))
        .merge(crate::modulos::selectores::rutas())
        .route("/panel/preferencias", put(panel::http::preferencias))
        .route("/dashboard/preferencias", put(panel::http::preferencias))
        .route("/menu/preferencias", put(panel::http::ordenar_menu))
        .merge(crate::modulos::clientes::http::rutas())
        .route("/proveedores", get(crate::modulos::proveedores::listar))
        .route("/proveedores/{id}", get(crate::modulos::proveedores::ficha))
        .merge(crate::modulos::comercial::http::rutas())
        .merge(crate::modulos::clinica::http::rutas())
        .merge(configuracion::http::rutas())
        .merge(configuracion::importaciones::rutas())
        .route("/login", get(pagina).post(ingresar))
        .route(
            "/establecer-contrasena",
            get(mostrar_cambio_inicial).post(guardar_cambio_inicial),
        )
        .route("/empresa-inicial", post(registrar_empresa))
        .route("/idioma", post(cambiar_idioma))
        .route("/forgot-password", get(recuperacion))
        .route("/logout", post(salir))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(estado))
}

async fn pagina(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let idioma = idioma(&estado, &headers);
    let Some(token) = token(&estado, &headers) else {
        return formulario(StatusCode::OK, idioma, "");
    };
    if usuario_sesion(&estado, &headers, true).is_some() {
        return Redirect::to("/establecer-contrasena").into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return formulario(StatusCode::OK, idioma, "");
    };
    let base = estado.base.clone();
    let cartera = estado.cartera;
    let seleccion = estado.contexto(&headers);
    match tokio::task::spawn_blocking(move || {
        let mut conexion = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut conexion, id)? else {
            return Ok(None);
        };
        if cuenta.usuario.id_empresa.is_none() {
            return Ok(Some(vista_acceso::empresa_inicial(
                idioma,
                &HashMap::new(),
                None,
            )));
        }
        let (hoy, anio) = infraestructura::fecha(&mut conexion)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (cuenta.usuario.id_empresa == Some(empresa)).then_some((sucursal, periodo))
        });
        let cabecera = cuenta.cabecera(&mut conexion, seleccion, anio)?;
        if cuenta
            .empresa
            .is_some_and(|empresa| empresa.configuracion_inicial_pendiente)
        {
            let titulo = "Configuración inicial";
            let contenido =
                configuracion::http::mostrar(&mut conexion, &cuenta, &cabecera, &hoy, None)?;
            return Ok(Some(panel::presentacion::shell(
                &cabecera,
                idioma,
                titulo,
                "dashboard",
                &contenido,
            )));
        }
        let datos = cuenta.datos(&mut conexion, &cabecera, &hoy, cartera)?;
        let contenido = panel::presentacion::dashboard(&cabecera, &datos, idioma);
        Ok::<_, mysql::Error>(Some(panel::presentacion::shell(
            &cabecera,
            idioma,
            "Panel general",
            "dashboard",
            &contenido,
        )))
    })
    .await
    {
        Ok(Ok(Some(html))) => html.into_response(),
        Ok(Ok(None)) => {
            estado.memoria.lock().unwrap().sesiones.remove(token);
            con_cookie(
                formulario(
                    StatusCode::UNAUTHORIZED,
                    idioma,
                    "La sesión ya no es válida.",
                ),
                &estado,
                "",
                0,
            )
        }
        _ => formulario(
            StatusCode::SERVICE_UNAVAILABLE,
            idioma,
            "No se pudo consultar la cuenta.",
        ),
    }
}

async fn registrar_empresa(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let idioma = idioma(&estado, &headers);
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let r = match empresas::Registro::validar(&datos) {
            Ok(registro) => Conexion::abrir(base)
                .map_err(empresas::Error::from)
                .and_then(|mut db| empresas::registrar(&mut db, id, registro))
                .map_err(|error| match error {
                    empresas::Error::CuentaInvalida => {
                        (StatusCode::UNAUTHORIZED, "", "Tu sesión venció.")
                    }
                    empresas::Error::RucDuplicado => (
                        StatusCode::CONFLICT,
                        "ruc",
                        "Ya existe una empresa con ese RUC.",
                    ),
                    empresas::Error::Persistencia => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "",
                        "No se pudo registrar la empresa. Inténtalo de nuevo.",
                    ),
                }),
            Err((campo, error)) => Err((StatusCode::UNPROCESSABLE_ENTITY, campo, error)),
        };
        (r, datos)
    })
    .await;
    match resultado {
        Ok((Ok(()), _)) => emitir_sesion(&estado, &headers, id, false),
        Ok((Err((StatusCode::UNAUTHORIZED, _, _)), _)) => Redirect::to("/login").into_response(),
        Ok((Err((status, campo, texto)), datos)) => (
            status,
            vista_acceso::empresa_inicial(idioma, &datos, Some((campo, texto))),
        )
            .into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn ingresar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let idioma = idioma(&estado, &headers);
    let (Some(correo), Some(clave)) = (datos.get("email"), datos.get("password")) else {
        return credenciales_invalidas(idioma);
    };
    let correo = correo.trim().to_owned();
    if correo.is_empty()
        || correo.len() > 254
        || !correo.contains('@')
        || clave.is_empty()
        || clave.len() > 72
        || clave.as_bytes().contains(&0)
    {
        return credenciales_invalidas(idioma);
    }
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return formulario(
            StatusCode::TOO_MANY_REQUESTS,
            idioma,
            "Hay demasiados intentos. Vuelve a intentarlo.",
        );
    };
    let llave = correo.to_lowercase();
    if !estado
        .memoria
        .lock()
        .unwrap()
        .registrar_intento(&llave, Instant::now())
    {
        return formulario(
            StatusCode::TOO_MANY_REQUESTS,
            idioma,
            "Acceso bloqueado temporalmente. Intenta en cinco minutos.",
        );
    }
    let clave = clave.to_owned();
    let base = estado.base.clone();
    let hash_anonimo = estado.hash_anonimo.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        let sql = db.sql(
            "SELECT id, password, debe_cambiar_clave FROM users WHERE email = ? AND activo LIMIT 2",
            "SELECT id, password, debe_cambiar_clave FROM users WHERE lower(email) = lower(?) AND activo LIMIT 2");
        let mut filas: Vec<(u64, String, bool)> = db.exec(sql, (correo,))?;
        let cuenta = if filas.len() == 1 { filas.pop() } else { None };
        let hash = cuenta.as_ref().map_or(hash_anonimo.as_ref(), |(_, hash, _)| {
            if hash.starts_with("$2y$") { hash.as_str() } else { hash_anonimo.as_ref() }
        });
        let valida = crate::credenciales::coincide(&clave, hash);
        Ok::<_, mysql::Error>(cuenta.filter(|(_, hash, _)| valida && hash.starts_with("$2y$")))
    }).await;
    let (id, cambio_pendiente) = match resultado {
        Ok(Ok(Some((id, _, cambio_pendiente)))) => (id, cambio_pendiente),
        Ok(Ok(None)) => return credenciales_invalidas(idioma),
        _ => {
            return formulario(
                StatusCode::SERVICE_UNAVAILABLE,
                idioma,
                "No se pudo consultar la cuenta.",
            );
        }
    };
    estado.memoria.lock().unwrap().intentos.remove(&llave);
    emitir_sesion(&estado, &headers, id, cambio_pendiente)
}

async fn mostrar_cambio_inicial(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if usuario_sesion(&estado, &headers, true).is_none() {
        return Redirect::to("/").into_response();
    }
    vista_cambio(StatusCode::OK, idioma(&estado, &headers), None)
}

async fn guardar_cambio_inicial(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(mut datos): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let Some(id) = usuario_sesion(&estado, &headers, true) else {
        return Redirect::to("/").into_response();
    };
    let idioma = idioma(&estado, &headers);
    let actual = datos.remove("current_password").unwrap_or_default();
    let nueva = datos.remove("password").unwrap_or_default();
    let confirmacion = datos.remove("password_confirmation").unwrap_or_default();
    if let Err(error) = credenciales::validar_cambio(&actual, &nueva, &confirmacion) {
        return vista_cambio(StatusCode::UNPROCESSABLE_ENTITY, idioma, Some(error));
    }
    let llave = format!("cambio:{id}");
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return vista_cambio(
            StatusCode::TOO_MANY_REQUESTS,
            idioma,
            Some(("", "Hay demasiados intentos. Vuelve a intentarlo.")),
        );
    };
    if !estado
        .memoria
        .lock()
        .unwrap()
        .registrar_intento(&llave, Instant::now())
    {
        return vista_cambio(
            StatusCode::TOO_MANY_REQUESTS,
            idioma,
            Some((
                "",
                "Acceso bloqueado temporalmente. Intenta en cinco minutos.",
            )),
        );
    }
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        credenciales::cambiar_inicial(&mut Conexion::abrir(base)?, id, &actual, &nueva)
    })
    .await;
    match resultado {
        Ok(Ok(CambioInicial::Guardado)) => {
            let mut memoria = estado.memoria.lock().unwrap();
            memoria.intentos.remove(&llave);
            memoria.sesiones.retain(|_, sesion| sesion.usuario != id);
            drop(memoria);
            emitir_sesion(&estado, &headers, id, false)
        }
        Ok(Ok(CambioInicial::Incorrecta)) => vista_cambio(
            StatusCode::UNPROCESSABLE_ENTITY,
            idioma,
            Some(("current_password", "La contraseña inicial es incorrecta.")),
        ),
        Ok(Ok(CambioInicial::SesionVencida)) => {
            if let Some(token) = token(&estado, &headers) {
                estado.memoria.lock().unwrap().sesiones.remove(token);
            }
            con_cookie(Redirect::to("/login").into_response(), &estado, "", 0)
        }
        _ => vista_cambio(
            StatusCode::SERVICE_UNAVAILABLE,
            idioma,
            Some((
                "",
                "No se pudo actualizar la contraseña. Inténtalo de nuevo.",
            )),
        ),
    }
}

fn vista_cambio(estado: StatusCode, idioma: &str, error: Option<ErrorClave>) -> Response {
    (
        estado,
        [(header::CACHE_CONTROL, "no-store")],
        vista_acceso::cambio_inicial(idioma, error),
    )
        .into_response()
}

fn emitir_sesion(
    estado: &Estado,
    headers: &HeaderMap,
    id: u64,
    cambio_pendiente: bool,
) -> Response {
    let mut aleatorio = [0_u8; 32];
    if getrandom::fill(&mut aleatorio).is_err() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let nuevo_token: String = aleatorio
        .iter()
        .map(|valor| format!("{valor:02x}"))
        .collect();
    let mut memoria = estado.memoria.lock().unwrap();
    if let Some(anterior) = token(estado, headers) {
        memoria.sesiones.remove(anterior);
    }
    let ahora = Instant::now();
    memoria.sesiones.retain(|_, sesion| ahora < sesion.fin);
    if memoria.sesiones.len() >= 2048 {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    memoria.sesiones.insert(
        nuevo_token.clone(),
        Sesion {
            usuario: id,
            cambio_pendiente,
            fin: ahora + SESION,
            contexto: None,
            busqueda_ambulatoria: None,
        },
    );
    con_cookie(
        Redirect::to(if cambio_pendiente {
            "/establecer-contrasena"
        } else {
            "/"
        })
        .into_response(),
        estado,
        &nuevo_token,
        SESION.as_secs(),
    )
}

async fn salir(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    if let Some(token) = token(&estado, &headers) {
        estado.memoria.lock().unwrap().sesiones.remove(token);
    }
    con_cookie(Redirect::to("/").into_response(), &estado, "", 0)
}

fn origen_publico(texto: &str) -> io::Result<(String, String)> {
    let invalido = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "AITROL_PUBLIC_ORIGIN debe ser un origen http o https sin ruta, parámetros ni credenciales",
        )
    };
    let uri = texto.parse::<Uri>().map_err(|_| invalido())?;
    let esquema = uri
        .scheme_str()
        .filter(|s| matches!(*s, "http" | "https"))
        .ok_or_else(invalido)?;
    let autoridad = uri.authority().ok_or_else(invalido)?;
    let host = autoridad.host().to_ascii_lowercase();
    let puerto = autoridad.port_u16();
    let completo = puerto.map_or_else(|| host.clone(), |p| format!("{host}:{p}"));
    if uri.path() != "/"
        || uri.query().is_some()
        || texto.contains('#')
        || host.is_empty()
        || host.contains('@')
        || puerto == Some(0)
        || !autoridad.as_str().eq_ignore_ascii_case(&completo)
    {
        return Err(invalido());
    }
    let defecto = if esquema == "https" { 443 } else { 80 };
    let host = if puerto == Some(defecto) {
        host
    } else {
        completo
    };
    let origen = format!("{esquema}://{host}");
    Ok((host, origen))
}

pub(crate) fn host_valido(estado: &Estado, headers: &HeaderMap) -> bool {
    headers
        .get(header::HOST)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|host| host.eq_ignore_ascii_case(&estado.host))
}

pub(crate) fn origen_valido(estado: &Estado, headers: &HeaderMap) -> bool {
    host_valido(estado, headers)
        && headers
            .get(header::ORIGIN)
            .and_then(|valor| valor.to_str().ok())
            == Some(&estado.origen)
}

fn origen_rechazado(estado: &Estado, headers: &HeaderMap) -> Response {
    if !host_valido(estado, headers) {
        return StatusCode::FORBIDDEN.into_response();
    }

    formulario(
        StatusCode::FORBIDDEN,
        idioma(estado, headers),
        "No se pudo verificar el origen de la solicitud. Vuelve a enviar el formulario desde esta página.",
    )
}

fn token<'a>(estado: &Estado, headers: &'a HeaderMap) -> Option<&'a str> {
    cookie(headers, &estado.cookie)
        .filter(|valor| valor.len() == 64 && valor.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn cookie<'a>(headers: &'a HeaderMap, clave: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|valor| valor.to_str().ok())
        .flat_map(|valor| valor.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(nombre, _)| *nombre == clave)
        .map(|(_, valor)| valor)
}

fn con_cookie(mut respuesta: Response, estado: &Estado, token: &str, segundos: u64) -> Response {
    let cookie = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={segundos}{}",
        estado.cookie,
        if estado.origen.starts_with("https://") {
            "; Secure"
        } else {
            ""
        }
    );
    respuesta
        .headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    respuesta
}

fn credenciales_invalidas(idioma: &str) -> Response {
    formulario(
        StatusCode::UNAUTHORIZED,
        idioma,
        "Las credenciales son incorrectas.",
    )
}

fn formulario(estado: StatusCode, idioma: &str, mensaje: &str) -> Response {
    (estado, vista_acceso::login(idioma, mensaje)).into_response()
}

pub(crate) fn idioma(estado: &Estado, headers: &HeaderMap) -> &'static str {
    cookie(headers, &format!("{}_idioma", estado.cookie))
        .and_then(vista_acceso::idioma_valido)
        .unwrap_or("es")
}

pub(crate) fn id_sesion(estado: &Estado, headers: &HeaderMap) -> Option<u64> {
    usuario_sesion(estado, headers, false)
}

fn usuario_sesion(estado: &Estado, headers: &HeaderMap, pendiente: bool) -> Option<u64> {
    token(estado, headers).and_then(|token| {
        estado
            .memoria
            .lock()
            .unwrap()
            .usuario(token, Instant::now(), pendiente)
    })
}

async fn cambiar_idioma(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let Some(idioma) = datos
        .get("idioma")
        .and_then(|codigo| vista_acceso::idioma_valido(codigo))
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut respuesta = Redirect::to("/").into_response();
    let cookie = format!(
        "{}_idioma={idioma}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000{}",
        estado.cookie,
        if estado.origen.starts_with("https://") {
            "; Secure"
        } else {
            ""
        }
    );
    respuesta
        .headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    respuesta
}

async fn recuperacion(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    vista_acceso::recuperacion(idioma(&estado, &headers)).into_response()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn estado_prueba() -> Estado {
        Estado {
            base: Base::Maria(mysql::Opts::default()),
            cartera: [false; 2],
            archivos_privados: Default::default(),
            host: "127.0.0.1:8083".into(),
            origen: "http://127.0.0.1:8083".into(),
            cookie: "aitrol_rust_8083".into(),
            hash_anonimo: "".into(),
            memoria: Arc::new(Mutex::new(Memoria::default())),
            verificaciones: Arc::new(Semaphore::new(1)),
        }
    }

    #[tokio::test]
    async fn selectores_fijos_buscan_por_texto_y_protegen_el_periodo() {
        use std::io::{Read, Write};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let app = crate::modulos::selectores::rutas().with_state(estado_prueba());
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let respuestas = tokio::task::spawn_blocking(move || {
            ["identificacion-cliente?q=cedula", "periodos", "catalogo-inexistente"].map(|ruta| {
                let mut cliente = std::net::TcpStream::connect(direccion).unwrap();
                cliente.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                write!(cliente, "GET /selectores/{ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nConnection: close\r\n\r\n").unwrap();
                let mut respuesta = String::new();
                cliente.read_to_string(&mut respuesta).unwrap();
                respuesta
            })
        }).await.unwrap();
        servidor.abort();
        let (cabecera, datos) = respuestas[0].split_once("\r\n\r\n").unwrap();
        assert!(cabecera.starts_with("HTTP/1.1 200"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(datos).unwrap(),
            serde_json::json!({"results":[{"id":"cedula","text":"Cédula"}],"pagination":{"more":false}}));
        assert!(respuestas[1].starts_with("HTTP/1.1 401"));
        assert!(respuestas[2].starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn el_origen_publico_es_independiente_del_puerto_interno() {
        for (config, host, origen) in [
            ("http://100.109.1.57", "100.109.1.57", "http://100.109.1.57"),
            (
                "https://AITROL.example:443/",
                "aitrol.example",
                "https://aitrol.example",
            ),
            (
                "http://127.0.0.1:8086",
                "127.0.0.1:8086",
                "http://127.0.0.1:8086",
            ),
        ] {
            assert_eq!(
                origen_publico(config).unwrap(),
                (host.into(), origen.into())
            );
        }
        for config in [
            "100.109.1.57",
            "ftp://aitrol.example",
            "https://aitrol.example/login",
            "http://user@aitrol.example",
            "http://aitrol.example?puerto=80",
            "http://aitrol.example#login",
        ] {
            assert!(origen_publico(config).is_err(), "{config}");
        }
    }

    #[test]
    fn el_inicio_solo_acepta_el_origen_y_puerto_del_erp() {
        let estado = estado_prueba();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8083"));
        for origen in ["null", "http://127.0.0.1:8082", "https://otro.example"] {
            headers.insert(header::ORIGIN, HeaderValue::from_static(origen));
            assert!(!origen_valido(&estado, &headers));
        }
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8083"),
        );
        assert!(origen_valido(&estado, &headers));
    }

    #[test]
    fn bloquea_al_tercer_intento_y_libera_al_vencer_el_plazo() {
        let mut memoria = Memoria::default();
        let ahora = Instant::now();
        for _ in 0..3 {
            assert!(memoria.registrar_intento("prueba@example.invalid", ahora));
        }
        assert!(!memoria.registrar_intento("prueba@example.invalid", ahora));
        assert!(memoria.registrar_intento("prueba@example.invalid", ahora + BLOQUEO));
    }

    #[test]
    fn una_sesion_vencida_no_devuelve_usuario() {
        let mut memoria = Memoria::default();
        let ahora = Instant::now();
        memoria.sesiones.insert(
            "token".into(),
            Sesion {
                usuario: 12,
                cambio_pendiente: true,
                fin: ahora + SESION,
                contexto: None,
                busqueda_ambulatoria: None,
            },
        );
        assert_eq!(memoria.usuario("token", ahora, false), None);
        assert_eq!(memoria.usuario("token", ahora, true), Some(12));
        assert_eq!(memoria.usuario("token", ahora + SESION, true), None);
    }
}
