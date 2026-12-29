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
    Form, Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use serde_json::json;
use tokio::sync::Semaphore;

const SESION: Duration = Duration::from_secs(1800);
const BLOQUEO: Duration = Duration::from_secs(300);
pub(crate) mod formularios_web;
mod recuperacion;
mod infraestructura_http;

#[cfg(test)]
pub(crate) type SimuladorSri = dyn Fn(&str, &str) -> (u16, String) + Send + Sync;

#[derive(Clone)]
pub(crate) struct Estado {
    pub(crate) base: Base,
    pub(crate) empresa_formularios: Option<u64>,
    pub(crate) piloto: crate::modulos::configuracion::formularios::Piloto,
    cartera: [bool; 2],
    pub(crate) fiscal: crate::modulos::comercial::venta::Fiscal,
    pub(crate) sri_envio_produccion: bool,
    pub(crate) sri_envio_pruebas: bool,
    #[cfg(test)]
    pub(crate) sri_simulado: Option<Arc<SimuladorSri>>,
    pub(crate) inicio_retencion: u32,
    pub(crate) inicio_liquidacion: u32,
    pub(crate) inicio_guia_remision: u32,
    pub(crate) archivos_privados: std::path::PathBuf,
    pub(crate) raiz_proyecto: std::path::PathBuf,
    pub(crate) cifrado_clinico: Option<Arc<crate::modulos::clinica::cifrado::CifradoClinico>>,
    pub(crate) mantenimiento: crate::modulos::configuracion::mantenimiento::Configuracion,
    pub(crate) vicky: crate::modulos::vicky::Configuracion,
    pub(crate) correo: crate::correo::Configuracion,
    pub(crate) registro: crate::modulos::saas::gateway::Configuracion,
    infraestructura_http: infraestructura_http::Configuracion,
    host: String,
    origen: String,
    origenes_adicionales: Arc<HashMap<String, String>>,
    cookie: String,
    hash_anonimo: Arc<str>,
    memoria: Arc<Mutex<Memoria>>,
    pub(crate) verificaciones: Arc<Semaphore>,
}

#[derive(Default)]
struct Memoria {
    intentos: HashMap<String, (u8, Instant)>,
    consultas_vicky: HashMap<u64, (u8, Instant)>,
    sesiones: HashMap<String, Sesion>,
}

struct Sesion {
    usuario: u64,
    cambio_pendiente: bool,
    agregar_empresa: bool,
    fin: Instant,
    contexto: Option<(u64, u64, u16)>,
    busqueda_ambulatoria: Option<crate::modulos::clinica::dominio::FiltrosAgenda>,
}

impl Memoria {
    fn bloqueo(&mut self, correo: &str, ahora: Instant) -> Option<u64> {
        self.intentos.retain(|_, (_, fin)| ahora < *fin);
        self.intentos
            .get(correo)
            .filter(|(fallos, _)| *fallos >= 3)
            .map(|(_, fin)| fin.duration_since(ahora).as_secs().max(1))
    }

    fn registrar_fallo(&mut self, correo: &str, ahora: Instant) -> Option<u64> {
        if let Some(segundos) = self.bloqueo(correo, ahora) {
            return Some(segundos);
        }
        if self.intentos.len() >= 2048 && !self.intentos.contains_key(correo) {
            return Some(BLOQUEO.as_secs());
        }
        let (fallos, vence) = self
            .intentos
            .entry(correo.into())
            .or_insert((0, ahora + BLOQUEO));
        *fallos += 1;
        if *fallos == 3 {
            *vence = ahora + BLOQUEO;
            return Some(BLOQUEO.as_secs());
        }
        None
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
    pub(crate) fn admitir_consulta_vicky(&self, usuario: u64) -> bool {
        let ahora = Instant::now();
        let mut memoria = self.memoria.lock().unwrap();
        memoria.consultas_vicky.retain(|_, (_, expira)| ahora < *expira);
        let (consultas, _) = memoria.consultas_vicky.entry(usuario)
            .or_insert((0, ahora + Duration::from_secs(60)));
        if *consultas >= 12 {
            false
        } else {
            *consultas += 1;
            true
        }
    }

    pub(crate) fn busqueda_ambulatoria(
        &self,
        headers: &HeaderMap,
    ) -> Option<crate::modulos::clinica::dominio::FiltrosAgenda> {
        let token = token(self, headers)?;
        self.memoria
            .lock()
            .unwrap()
            .sesiones
            .get(&token)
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
            .get_mut(&token)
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
            .get(&token)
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
            && let Some(sesion) = self.memoria.lock().unwrap().sesiones.get_mut(&token)
            && Instant::now() < sesion.fin
        {
            sesion.contexto = Some((empresa, sucursal, periodo));
        }
    }

    fn recordar_sucursal_unica(
        &self,
        headers: &HeaderMap,
        empresa: u64,
        sucursal: u64,
        periodo: u16,
    ) {
        if let Some(token) = token(self, headers)
            && let Some(sesion) = self.memoria.lock().unwrap().sesiones.get_mut(&token)
            && Instant::now() < sesion.fin
        {
            sesion.contexto.get_or_insert((empresa, sucursal, periodo));
        }
    }
}

pub(crate) fn perfil_local(proyecto: &Path) -> std::path::PathBuf {
    std::env::var_os("AITROL_CONFIG_NATIVA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| proyecto.join(".env"))
}

pub(crate) fn leer_perfil(archivo: &Path) -> io::Result<HashMap<String, String>> {
    dotenvy::from_path_iter(archivo)
        .and_then(Iterator::collect)
        .map_err(|_| io::Error::other("No se pudo leer la configuración local de la base"))
}

pub async fn rutas(proyecto: &Path, direccion: SocketAddr) -> io::Result<Router> {
    if direccion.ip() != IpAddr::V4(Ipv4Addr::LOCALHOST) || direccion.port() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "El modo nativo requiere 127.0.0.1 y un puerto fijo",
        ));
    }
    let env_proyecto = proyecto.join(".env");
    let archivo = perfil_local(proyecto);
    let valores = leer_perfil(&archivo)?;
    let configuracion_proyecto: HashMap<_, _> = if archivo != env_proyecto {
        dotenvy::from_path_iter(&env_proyecto)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|(clave, _)| matches!(clave.as_str(), "APP_KEY" | "APP_PREVIOUS_KEYS" | "APP_ENV" | "AITROL_PUBLIC_ORIGIN" | "AITROL_ADDITIONAL_ORIGINS") || crate::correo::es_clave_configuracion(clave) || clave.starts_with("VICKY_") || clave.starts_with("AITROL_PASARELA_") || clave.starts_with("INERTIA_"))
            .collect()
    } else {
        HashMap::new()
    };
    let configuracion_clave = |clave: &str| {
        std::env::var(clave).ok().or_else(|| valores.get(clave).cloned())
            .or_else(|| configuracion_proyecto.get(clave).cloned())
            .unwrap_or_default()
    };
    let publico = configuracion_clave("AITROL_PUBLIC_ORIGIN");
    let (host, origen) = origen_publico(&if publico.is_empty() {
        format!("http://{direccion}")
    } else {
        publico
    })?;
    let adicionales = origenes_adicionales(&host, &origen, &configuracion_clave("AITROL_ADDITIONAL_ORIGINS"))?;
    let clave = configuracion_clave("APP_KEY");
    let cifrado_clinico = (!clave.is_empty()).then(|| {
        crate::modulos::clinica::cifrado::CifradoClinico::nuevo(
            &clave, &configuracion_clave("APP_PREVIOUS_KEYS"),
        ).map(Arc::new).map_err(|_| io::Error::other("La configuración de cifrado clínico es inválida"))
    }).transpose()?;
    let base = configurar_base(&valores)?;
    if !base.es_maria() {
        let probar = base.clone();
        tokio::task::spawn_blocking(move || -> mysql::Result<()> {
            let mut db = Conexion::abrir(probar)?;
            let existe: Option<bool> = db.exec_first("SELECT to_regclass('public.users') IS NOT NULL", ())?;
            if existe != Some(true) {
                return Err(mysql::Error::IoError(io::Error::new(
                    io::ErrorKind::NotFound,
                    "PostgreSQL está conectado. Falta el esquema de Aitrol (public.users).",
                )));
            }
            Ok(())
        }).await.map_err(io::Error::other)?.map_err(io::Error::other)?;
    }
    let vicky = crate::modulos::vicky::Configuracion::leer(proyecto, &configuracion_clave);
    let correo=crate::correo::Configuracion::leer(&configuracion_clave);
    let registro=crate::modulos::saas::gateway::Configuracion::leer(&configuracion_clave);
    let infraestructura_http=infraestructura_http::Configuracion::nueva(&configuracion_clave("APP_ENV"),&clave,&configuracion_clave("APP_PREVIOUS_KEYS"));
    let piloto = crate::modulos::configuracion::formularios::Piloto::leer(proyecto, &configuracion_clave);
    rutas_con_base(proyecto, direccion, host, origen, adicionales, valores, base, cifrado_clinico, vicky, correo,registro,infraestructura_http, piloto).await
}

pub(crate) fn configurar_base(valores: &HashMap<String, String>) -> io::Result<Base> {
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
    match motor {
        "mysql" | "mariadb" => Ok(Base::Maria(
            crate::preferencias_mysql::opciones(&json!({
            "host": valores.get("DB_HOST"), "puerto": puerto, "base": valores.get("DB_DATABASE"),
            "usuario": valores.get("DB_USERNAME"), "clave": clave,
            }))?
            .into(),
        )),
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
            Ok(Base::Postgres(crate::postgresql::Configuracion {
                biblioteca,
                host,
                puerto,
                base: obligatorio("DB_DATABASE")?,
                usuario: obligatorio("DB_USERNAME")?,
                clave: clave.into(),
                ssl: ssl.into(),
            }))
        }
        _ => {
            Err(io::Error::other(
                "Motor de base sin soporte en este ejecutable",
            ))
        }
    }
}

async fn rutas_con_base(
    proyecto: &Path,
    direccion: SocketAddr,
    host: String,
    origen: String,
    origenes_adicionales: HashMap<String, String>,
    valores: HashMap<String, String>,
    base: Base,
    cifrado_clinico: Option<Arc<crate::modulos::clinica::cifrado::CifradoClinico>>,
    vicky: crate::modulos::vicky::Configuracion,
    correo: crate::correo::Configuracion,
    registro: crate::modulos::saas::gateway::Configuracion,
    infraestructura_http: infraestructura_http::Configuracion,
    piloto: crate::modulos::configuracion::formularios::Piloto,
) -> io::Result<Router> {
    let hash_anonimo = tokio::task::spawn_blocking(|| {
        bcrypt::hash_with_result("cuenta ausente", 12)
            .map(|hash| hash.format_for_version(bcrypt::Version::TwoY))
    })
    .await
    .map_err(io::Error::other)?
    .map_err(|_| io::Error::other("No se pudo inicializar el verificador"))?;

    let valor_fiscal = |clave, defecto: &str| {
        std::env::var(clave).ok().or_else(|| valores.get(clave).cloned()).unwrap_or_else(|| defecto.into())
    };
    let estado = Estado {
        base,
        empresa_formularios: None,
        piloto,
        fiscal: crate::modulos::comercial::venta::Fiscal {
            ambiente: valor_fiscal("SRI_AMBIENTE", "1").parse().unwrap_or_default(),
            inicio: valor_fiscal("SRI_SECUENCIAL_INICIAL", "1").parse().unwrap_or_default(),
        },
        sri_envio_produccion: matches!(valor_fiscal("AITROL_SRI_ENVIO_PRODUCCION", "0").as_str(), "1" | "true"),
        sri_envio_pruebas: matches!(valor_fiscal("SRI_ENVIO_FACTURAS_PRUEBAS", "false").as_str(), "1" | "true"),
        #[cfg(test)]
        sri_simulado: None,
        inicio_retencion: valor_fiscal("SRI_SECUENCIAL_RETENCION", "1").parse().unwrap_or_default(),
        inicio_liquidacion: valor_fiscal("SRI_SECUENCIAL_LIQUIDACION", "1").parse().unwrap_or_default(),
        inicio_guia_remision: valor_fiscal("SRI_SECUENCIAL_GUIA_REMISION", "1").parse().unwrap_or_default(),
        archivos_privados: proyecto.join("storage/app/private"),
        raiz_proyecto: proyecto.to_path_buf(),
        cifrado_clinico,
        mantenimiento: crate::modulos::configuracion::mantenimiento::Configuracion::leer(proyecto),
        vicky,
        correo,
        registro,
        infraestructura_http,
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
        origenes_adicionales: Arc::new(origenes_adicionales),
        cookie: format!("aitrol_rust_{}", direccion.port()),
        hash_anonimo: hash_anonimo.into(),
        memoria: Arc::new(Mutex::new(Memoria::default())),
        verificaciones: Arc::new(Semaphore::new(4)),
    };
    eprintln!("Ambulatorio: atención y expediente clínico en Rust.");
    Ok(Router::new()
        .route("/", get(pagina).post(ingresar))
        .route("/cuenta/foto", get(panel::imagenes::perfil))
        .route(
            "/inventarios/productos/{producto}/imagen/{imagen}",
            get(panel::imagenes::producto),
        )
        .route("/contexto", post(panel::http::contexto))
        .route(
            "/configuraciones/contexto-operativo",
            get(panel::http::sucursal_de_trabajo).post(panel::http::contexto),
        )
        .merge(crate::modulos::selectores::rutas())
        .merge(crate::modulos::vicky::rutas())
        .route("/panel/preferencias", put(panel::http::preferencias))
        .route("/dashboard/preferencias", put(panel::http::preferencias))
        .route("/menu/preferencias", put(panel::http::ordenar_menu))
        .merge(crate::modulos::clientes::http::rutas())
        .merge(crate::modulos::proveedores::rutas())
        .merge(crate::modulos::comercial::http::rutas())
        .merge(crate::modulos::tributario::rutas())
        .merge(crate::modulos::activos_fijos::rutas())
        .merge(crate::modulos::rrhh::rutas())
        .merge(crate::modulos::personas::rutas())
        .merge(crate::modulos::contabilidad::rutas())
        .merge(crate::modulos::proyectos::rutas())
        .merge(crate::modulos::inventarios::rutas())
        .merge(crate::modulos::clinica::http::rutas())
        .merge(configuracion::http::rutas())
        .merge(configuracion::importaciones::rutas())
        .route("/login", get(mostrar_login).post(ingresar))
        .route("/panel-anterior", get(|State(estado):State<Estado>, headers:HeaderMap| async move {
            if !host_valido(&estado,&headers){return StatusCode::BAD_REQUEST.into_response();}
            Redirect::to("/").into_response()
        }))
        .route(
            "/establecer-contrasena",
            get(mostrar_cambio_inicial).post(guardar_cambio_inicial),
        )
        .route("/empresa-inicial", post(registrar_empresa))
        .route("/empresa-inicial/consultar-ruc", post(consultar_ruc_empresa))
        .merge(crate::modulos::saas::rutas())
        .route("/idioma", post(cambiar_idioma))
        .merge(recuperacion::rutas())
        .merge(infraestructura_http::rutas())
        .route("/logout", post(salir))
        .layer(DefaultBodyLimit::max(4096))
        .route_layer(axum::middleware::from_fn_with_state(
            estado.clone(), crate::modulos::saas::limitar_operacion,
        ))
        .with_state(estado))
}

async fn mostrar_login(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    redireccion_web("/")
}

pub(crate) async fn mostrar_ingreso_empresa(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if id_sesion(&estado, &headers).is_some() {
        return Redirect::to(crate::modulos::saas::RUTA_ALTA).into_response();
    }
    if usuario_sesion(&estado, &headers, true).is_some() {
        if let Some(token) = token(&estado, &headers)
            && let Some(sesion) = estado.memoria.lock().unwrap().sesiones.get_mut(&token)
        {
            sesion.agregar_empresa = true;
        }
        return Redirect::to("/establecer-contrasena").into_response();
    }
    formulario_ingreso(StatusCode::OK, idioma(&estado, &headers), "", true)
}

pub(crate) fn redireccion_web(destino: &'static str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, destino)]).into_response()
}

pub(crate) fn espera_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| {
            valor.split(',').any(|parte| {
                let tipo = parte.split(';').next().unwrap_or_default().trim();
                tipo == "application/json" || tipo.ends_with("+json")
            })
        })
}

pub(crate) fn error_json(estado: StatusCode, campo: &str, mensaje: &str) -> Response {
    (
        estado,
        Json(json!({"message": mensaje, "errors": {campo: [mensaje]}})),
    )
        .into_response()
}

pub(crate) async fn datos_web(req: Request) -> Result<HashMap<String, String>, Response> {
    if req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| {
            valor
                .split(';')
                .next()
                .is_some_and(|tipo| tipo.trim() == "application/json")
        })
    {
        let Json(datos) = Json::<serde_json::Value>::from_request(req, &())
            .await
            .map_err(IntoResponse::into_response)?;
        let campos = datos
            .as_object()
            .ok_or_else(|| StatusCode::UNPROCESSABLE_ENTITY.into_response())?;
        return Ok(campos
            .iter()
            .filter_map(|(campo, valor)| {
                let valor = match valor {
                    serde_json::Value::String(texto) => texto.clone(),
                    serde_json::Value::Number(numero) if numero.is_i64() || numero.is_u64() => {
                        numero.to_string()
                    }
                    _ => return None,
                };
                Some((campo.clone(), valor))
            })
            .collect());
    }
    Form::<HashMap<String, String>>::from_request(req, &())
        .await
        .map(|Form(datos)| datos)
        .map_err(IntoResponse::into_response)
}

pub(crate) async fn pagina(State(estado): State<Estado>, headers: HeaderMap) -> Response {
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
    let sesion = estado.clone();
    let cabeceras = headers.clone();
    match tokio::task::spawn_blocking(move || {
        let mut conexion = Conexion::abrir(base)?;
        if let Some(previsualizacion) = crate::modulos::saas::panel_previo(&mut conexion, &sesion, id, idioma)? {
            return Ok(Some(previsualizacion));
        }
        let Some(cuenta) = Cuenta::cargar(&mut conexion, id)? else {
            return Ok(None);
        };
        if cuenta.usuario.id_empresa.is_none() {
            return Ok(Some(
                vista_acceso::empresa_inicial(idioma, &HashMap::new(), None).into_response(),
            ));
        }
        let (hoy, anio) = infraestructura::fecha(&mut conexion)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (cuenta.usuario.id_empresa == Some(empresa)).then_some((sucursal, periodo))
        });
        let mut cabecera = cuenta.cabecera(&mut conexion, seleccion, anio)?;
        let prueba = if let Some(empresa) = cuenta.empresa {
            crate::modulos::saas::prueba::activa(&mut conexion, empresa.id)?
        } else { None };
        if prueba.is_some() && cuenta.plan_restringido() {
            cabecera.formularios.clear();
        }
        let aviso = prueba.map_or_else(String::new, |prueba| format!(
            r#"<aside class="alert alert-info mx-3 mt-3 mb-0" role="status"><strong>Acceso temporal hasta {} (Ecuador).</strong> Tu transferencia está en revisión. Durante la prueba, el envío de documentos al SRI usa el ambiente de pruebas.</aside>"#,
            vista_acceso::escapar(&prueba.hasta)
        ));
        if cuenta
            .empresa
            .is_some_and(|empresa| empresa.configuracion_inicial_pendiente)
        {
            let titulo = "Configuración inicial";
            let contenido =
                configuracion::http::mostrar(&mut conexion, &cuenta, &cabecera, &hoy, None, idioma)?;
            return Ok(Some(
                panel::presentacion::shell(&cabecera, idioma, titulo, "dashboard", &format!("{aviso}{contenido}"))
                    .into_response(),
            ));
        }
        if cabecera.sucursal.is_none() {
            return Ok(Some(redireccion_web(panel::http::RUTA_CONTEXTO)));
        }
        if seleccion.is_none()
            && let (Some(empresa), Some(sucursal)) = (cuenta.empresa, cabecera.sucursal)
        {
            sesion.recordar_sucursal_unica(&cabeceras, empresa.id, sucursal, cabecera.periodo);
        }
        let datos = cuenta.datos(&mut conexion, &cabecera, &hoy, cartera)?;
        let pendientes = configuracion::guia::pendientes(&mut conexion, &cuenta, &cabecera, &hoy, "/");
        let contenido = format!("{aviso}{pendientes}{}", panel::presentacion::dashboard(&cabecera, &datos, idioma));
        Ok::<_, mysql::Error>(Some(
            panel::presentacion::shell(&cabecera, idioma, "Panel general", "dashboard", &contenido)
                .into_response(),
        ))
    })
    .await
    {
        Ok(Ok(Some(html))) => html.into_response(),
        Ok(Ok(None)) => {
            estado.memoria.lock().unwrap().sesiones.remove(&token);
            con_cookie(
                formulario(
                    StatusCode::UNAUTHORIZED,
                    idioma,
                    "La sesión ya no es válida.",
                ),
                &estado,
                &headers,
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

async fn consultar_ruc_empresa(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(datos): Form<HashMap<String, String>>,
) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(ruc) = datos.get("ruc").and_then(|ruc| crate::catastro_sri::ruc_consulta(ruc)) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"estado":"invalido"}))).into_response();
    };
    let dir = crate::catastro_sri::directorio(&estado.raiz_proyecto);
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || -> Result<Response, StatusCode> {
        let mut db = Conexion::abrir(base).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let habilitado: Option<bool> = db.exec_first(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave AND id_empresa IS NULL)", (id,),
        ).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        if habilitado != Some(true) { return Err(StatusCode::FORBIDDEN); }
        let respuesta = crate::catastro_sri::consultar_alta(&mut db, &dir, &ruc)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(Json(respuesta).into_response())
    }).await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(status)) => status.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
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

async fn ingresar(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    procesar_ingreso(estado, headers, req, false).await
}

pub(crate) async fn ingresar_empresa(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    procesar_ingreso(estado, headers, req, true).await
}

async fn procesar_ingreso(estado: Estado, headers: HeaderMap, req: Request, agregar_empresa: bool) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    let idioma = idioma(&estado, &headers);
    let json = espera_json(&headers);
    let datos = match datos_web(req).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    let (Some(correo), Some(clave)) = (datos.get("email"), datos.get("password")) else {
        return credenciales_invalidas(idioma, json, agregar_empresa);
    };
    let correo = correo.trim().to_owned();
    if correo.is_empty()
        || correo.len() > 254
        || !correo.contains('@')
        || clave.is_empty()
        || clave.len() > 72
        || clave.as_bytes().contains(&0)
    {
        return credenciales_invalidas(idioma, json, agregar_empresa);
    }
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return formulario_ingreso(
            StatusCode::TOO_MANY_REQUESTS,
            idioma,
            "Hay demasiados intentos. Vuelve a intentarlo.",
            agregar_empresa,
        );
    };
    let llave = correo.to_lowercase();
    let bloqueo = estado
        .memoria
        .lock()
        .unwrap()
        .bloqueo(&llave, Instant::now());
    if let Some(segundos) = bloqueo {
        return acceso_bloqueado(idioma, json, segundos, agregar_empresa);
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
        let cuenta=cuenta.filter(|(_, hash, _)| valida && hash.starts_with("$2y$"));
        if let Some((id,_,_))=&cuenta {
            if crate::modulos::saas::datos::es_secundaria(&mut db,*id)? {return Ok::<_,mysql::Error>(None);}
            crate::modulos::saas::datos::registrar_credencial_definida(&mut db, *id)?;
        }
        Ok::<_, mysql::Error>(cuenta)
    }).await;
    let (id, cambio_pendiente) = match resultado {
        Ok(Ok(Some((id, _, cambio_pendiente)))) => (id, cambio_pendiente),
        Ok(Ok(None)) => {
            let bloqueo = estado
                .memoria
                .lock()
                .unwrap()
                .registrar_fallo(&llave, Instant::now());
            return bloqueo.map_or_else(
                || credenciales_invalidas(idioma, json, agregar_empresa),
                |segundos| acceso_bloqueado(idioma, json, segundos, agregar_empresa),
            );
        }
        _ => {
            return formulario_ingreso(
                StatusCode::SERVICE_UNAVAILABLE,
                idioma,
                "No se pudo consultar la cuenta.",
                agregar_empresa,
            );
        }
    };
    estado.memoria.lock().unwrap().intentos.remove(&llave);
    emitir_sesion_con_destino(&estado, &headers, id, cambio_pendiente, agregar_empresa)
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
    if estado
        .memoria
        .lock()
        .unwrap()
        .bloqueo(&llave, Instant::now())
        .is_some()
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
            let token = token(&estado, &headers);
            let mut memoria = estado.memoria.lock().unwrap();
            let agregar_empresa = token.as_ref().and_then(|token| memoria.sesiones.get(token))
                .is_some_and(|sesion| sesion.agregar_empresa);
            memoria.intentos.remove(&llave);
            memoria.sesiones.retain(|_, sesion| sesion.usuario != id);
            drop(memoria);
            emitir_sesion_con_destino(&estado, &headers, id, false, agregar_empresa)
        }
        Ok(Ok(CambioInicial::Incorrecta)) => {
            estado
                .memoria
                .lock()
                .unwrap()
                .registrar_fallo(&llave, Instant::now());
            vista_cambio(
                StatusCode::UNPROCESSABLE_ENTITY,
                idioma,
                Some(("current_password", "La contraseña inicial es incorrecta.")),
            )
        }
        Ok(Ok(CambioInicial::SesionVencida)) => {
            if let Some(token) = token(&estado, &headers) {
                estado.memoria.lock().unwrap().sesiones.remove(&token);
            }
            con_cookie(Redirect::to("/login").into_response(), &estado, &headers, "", 0)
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

pub(crate) fn emitir_sesion(
    estado: &Estado,
    headers: &HeaderMap,
    id: u64,
    cambio_pendiente: bool,
) -> Response {
    emitir_sesion_con_destino(estado, headers, id, cambio_pendiente, false)
}

fn emitir_sesion_con_destino(
    estado: &Estado,
    headers: &HeaderMap,
    id: u64,
    cambio_pendiente: bool,
    agregar_empresa: bool,
) -> Response {
    let origen = if headers.contains_key(header::HOST) {
        let Some(origen) = origen_peticion(estado, headers) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        origen
    } else {
        estado.origen_publico()
    };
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
        memoria.sesiones.remove(&anterior);
    }
    let ahora = Instant::now();
    memoria.sesiones.retain(|_, sesion| ahora < sesion.fin);
    if memoria.sesiones.len() >= 2048 {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    memoria.sesiones.insert(
        clave_sesion(origen, &nuevo_token),
        Sesion {
            usuario: id,
            cambio_pendiente,
            agregar_empresa,
            fin: ahora + SESION,
            contexto: None,
            busqueda_ambulatoria: None,
        },
    );
    con_cookie(
        Redirect::to(if cambio_pendiente {
            "/establecer-contrasena"
        } else if agregar_empresa {
            crate::modulos::saas::RUTA_ALTA
        } else {
            "/"
        })
        .into_response(),
        estado,
        headers,
        &nuevo_token,
        SESION.as_secs(),
    )
}

async fn salir(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    if !origen_valido(&estado, &headers) {
        return origen_rechazado(&estado, &headers);
    }
    if let Some(token) = token(&estado, &headers) {
        estado.memoria.lock().unwrap().sesiones.remove(&token);
    }
    con_cookie(Redirect::to("/").into_response(), &estado, &headers, "", 0)
}

pub(crate) fn origen_publico(texto: &str) -> io::Result<(String, String)> {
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

fn origenes_adicionales(
    host_principal: &str,
    origen_principal: &str,
    lista: &str,
) -> io::Result<HashMap<String, String>> {
    let mut origenes = HashMap::new();
    for configurado in lista.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (host, origen) = origen_publico(configurado).map_err(|_| {
            io::Error::other("AITROL_ADDITIONAL_ORIGINS debe contener orígenes HTTP o HTTPS separados por comas.")
        })?;
        if host == host_principal {
            if origen != origen_principal {
                return Err(io::Error::other("Un host de Aitrol no puede tener dos orígenes distintos."));
            }
            continue;
        }
        if origenes.insert(host, origen.clone()).is_some_and(|anterior| anterior != origen) {
            return Err(io::Error::other("Un host de Aitrol no puede tener dos orígenes distintos."));
        }
    }
    Ok(origenes)
}

pub(crate) fn origen_peticion<'a>(estado: &'a Estado, headers: &HeaderMap) -> Option<&'a str> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    if host.eq_ignore_ascii_case(&estado.host) {
        return Some(&estado.origen);
    }
    estado.origenes_adicionales.get(&host.to_ascii_lowercase()).map(String::as_str)
}

pub(crate) fn host_valido(estado: &Estado, headers: &HeaderMap) -> bool {
    origen_peticion(estado, headers).is_some()
}

impl Estado {
    pub(crate) fn origen_publico(&self) -> &str {
        &self.origen
    }
}

pub(crate) fn origen_valido(estado: &Estado, headers: &HeaderMap) -> bool {
    origen_peticion(estado, headers).is_some_and(|origen| {
        headers
            .get(header::ORIGIN)
            .and_then(|valor| valor.to_str().ok())
            == Some(origen)
    })
        && headers.get("x-xsrf-token").is_none_or(|valor|valor.to_str().ok().is_some_and(|valor|valor.len()==64&&valor.bytes().all(|b|b.is_ascii_hexdigit())&&cookie(headers,"XSRF-TOKEN")==Some(valor)))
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

fn clave_sesion(origen: &str, token: &str) -> String {
    format!("{origen}|{token}")
}

fn token(estado: &Estado, headers: &HeaderMap) -> Option<String> {
    let origen = origen_peticion(estado, headers)?;
    let token = cookie(headers, &estado.cookie)
        .filter(|valor| valor.len() == 64 && valor.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some(clave_sesion(origen, token))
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

fn con_cookie(mut respuesta: Response, estado: &Estado, headers: &HeaderMap, token: &str, segundos: u64) -> Response {
    let cookie = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={segundos}{}",
        estado.cookie,
        if origen_peticion(estado, headers).unwrap_or(estado.origen_publico()).starts_with("https://") {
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

fn credenciales_invalidas(idioma: &str, json: bool, agregar_empresa: bool) -> Response {
    let mensaje = "Las credenciales son incorrectas.";
    if json {
        return error_json(StatusCode::UNPROCESSABLE_ENTITY, "email", mensaje);
    }
    formulario_ingreso(StatusCode::UNAUTHORIZED, idioma, mensaje, agregar_empresa)
}

fn acceso_bloqueado(idioma: &str, json: bool, segundos: u64, agregar_empresa: bool) -> Response {
    let minutos = segundos.div_ceil(60);
    let unidad = if minutos == 1 { "minuto" } else { "minutos" };
    let mensaje =
        format!("Acceso bloqueado temporalmente. Intenta de nuevo en {minutos} {unidad}.");
    let mut respuesta = if json {
        error_json(StatusCode::TOO_MANY_REQUESTS, "email", &mensaje)
    } else {
        formulario_ingreso(StatusCode::TOO_MANY_REQUESTS, idioma, &mensaje, agregar_empresa)
    };
    respuesta
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(segundos));
    respuesta
}

fn formulario(estado: StatusCode, idioma: &str, mensaje: &str) -> Response {
    (estado, vista_acceso::login(idioma, mensaje)).into_response()
}

fn formulario_ingreso(estado: StatusCode, idioma: &str, mensaje: &str, agregar_empresa: bool) -> Response {
    (estado, vista_acceso::login_con_destino(idioma, mensaje, agregar_empresa)).into_response()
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
            .usuario(&token, Instant::now(), pendiente)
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
        if origen_peticion(&estado, &headers).is_some_and(|origen| origen.starts_with("https://")) {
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

#[cfg(all(test, any(windows, target_os = "linux")))]
mod administracion_pruebas;

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    pub(crate) fn estado_prueba() -> Estado {
        Estado {
            base: Base::Maria(mysql::Opts::default()),
            empresa_formularios: None,
            piloto: Default::default(),
            cartera: [false; 2],
            fiscal: crate::modulos::comercial::venta::Fiscal { ambiente: 1, inicio: 1 },
            sri_envio_produccion: false,
            sri_envio_pruebas: false,
            sri_simulado: None,
            inicio_guia_remision: 1,
            inicio_retencion: 1,
            inicio_liquidacion: 1,
            archivos_privados: Default::default(),
            raiz_proyecto: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
            cifrado_clinico: None,
            mantenimiento: Default::default(),
            vicky: Default::default(),
            correo: Default::default(),
            registro: Default::default(),
            infraestructura_http: Default::default(),
            host: "127.0.0.1:8083".into(),
            origen: "http://127.0.0.1:8083".into(),
            origenes_adicionales: Default::default(),
            cookie: "aitrol_rust_8083".into(),
            hash_anonimo: "".into(),
            memoria: Arc::new(Mutex::new(Memoria::default())),
            verificaciones: Arc::new(Semaphore::new(1)),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere el PostgreSQL local descartable aitrol_pruebas"]
    async fn consulta_catastro_de_empresa_inicial_exige_sesion_y_no_modifica_la_empresa() {
        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = configurar_base(&valores).unwrap();
        let mut db = Conexion::abrir(base.clone()).unwrap();
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let nonce = u64::from_le_bytes(nonce);
        let correo = format!("catastro-{nonce:x}@example.test");
        let usuario = empresas::insertar_id(&mut db,
            "INSERT INTO users (name,email,password,activo,debe_cambiar_clave) VALUES ('Prueba catastro',?,'sin uso',TRUE,FALSE)", (&correo,)).unwrap();
        let raiz = std::env::temp_dir().join(format!("aitrol-catastro-http-{nonce:x}"));
        let dir = crate::catastro_sri::directorio(&raiz);
        std::fs::create_dir_all(&dir).unwrap();
        let origen = raiz.join("prueba.txt");
        std::fs::write(&origen, "NUMERO_RUC|RAZON_SOCIAL|ESTADO_CONTRIBUYENTE\n0912345678001|EMPRESA DE PRUEBA|ACTIVO\n").unwrap();
        crate::catastro_sri::cargar(&dir, "Guayas", &origen).unwrap();
        std::fs::write(dir.join("azuay.ruc"), b"indice danado").unwrap();
        let mut estado = estado_prueba();
        estado.base = base;
        estado.raiz_proyecto = raiz.clone();
        let token = "a".repeat(64);
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8083"));
        headers.insert(header::ORIGIN, HeaderValue::from_static("http://127.0.0.1:8083"));
        let form = || Form(HashMap::from([("ruc".into(), "0912345678".into())]));
        assert_eq!(consultar_ruc_empresa(State(estado.clone()), headers.clone(), form()).await.status(), StatusCode::UNAUTHORIZED);
        estado.memoria.lock().unwrap().sesiones.insert(clave_sesion(estado.origen_publico(), &token), Sesion {
            usuario, cambio_pendiente: false, agregar_empresa: false, fin: Instant::now() + SESION, contexto: None, busqueda_ambulatoria: None,
        });
        headers.insert(header::COOKIE, HeaderValue::from_str(&format!("{}={token}",estado.cookie)).unwrap());
        let mut ajeno = headers.clone();
        ajeno.insert(header::ORIGIN, HeaderValue::from_static("https://otro.example.test"));
        assert_eq!(consultar_ruc_empresa(State(estado.clone()), ajeno, form()).await.status(), StatusCode::FORBIDDEN);
        let invalido = Form(HashMap::from([("ruc".into(), "123".into())]));
        assert_eq!(consultar_ruc_empresa(State(estado.clone()), headers.clone(), invalido).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let respuesta = consultar_ruc_empresa(State(estado.clone()), headers.clone(), form()).await;
        assert_eq!(respuesta.status(), StatusCode::OK);
        let cuerpo = axum::body::to_bytes(respuesta.into_body(), 32_768).await.unwrap();
        let datos: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
        assert_eq!(datos["datos"]["ruc"], "0912345678001");
        assert_eq!(datos["datos"]["campos"]["razon_social"], "EMPRESA DE PRUEBA");
        assert_eq!(datos["provincias_con_error"], json!(["Azuay"]));
        let inexistente = Form(HashMap::from([("ruc".into(), "9999999999999".into())]));
        let respuesta = consultar_ruc_empresa(State(estado.clone()), headers.clone(), inexistente).await;
        assert_eq!(respuesta.status(), StatusCode::OK);
        let cuerpo = axum::body::to_bytes(respuesta.into_body(), 32_768).await.unwrap();
        let datos: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
        assert_eq!(datos["estado"], "catastro_incompleto");
        assert_eq!(datos["provincias_con_error"], json!(["Azuay"]));
        assert_eq!(db.exec_first::<bool,_>("SELECT id_empresa IS NULL FROM users WHERE id=?", (usuario,)).unwrap(), Some(true));
        db.exec_drop("UPDATE users SET activo=FALSE WHERE id=?", (usuario,)).unwrap();
        assert_eq!(consultar_ruc_empresa(State(estado), headers, form()).await.status(), StatusCode::FORBIDDEN);
        db.exec_drop("DELETE FROM users WHERE id=?", (usuario,)).unwrap();
        std::fs::remove_file(origen).unwrap();
        std::fs::remove_file(dir.join("guayas.ruc")).unwrap();
        std::fs::remove_file(dir.join("azuay.ruc")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        std::fs::remove_dir(dir.parent().unwrap()).unwrap();
        std::fs::remove_dir(dir.parent().unwrap().parent().unwrap()).unwrap();
        std::fs::remove_dir(raiz.join("storage")).unwrap();
        std::fs::remove_dir(raiz).unwrap();
    }

    #[tokio::test]
    async fn ambulatorio_y_hospital_utilizan_la_sesion_nativa() {
        use std::io::{Read, Write};

        let app = crate::modulos::clinica::http::rutas()
            .with_state(estado_prueba());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let peticion = |metodo: &str, ruta: &str, origen: &str, cuerpo: &str| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: {origen}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = String::new();
                tcp.read_to_string(&mut respuesta).unwrap();
                respuesta
            };

            let origen = "http://127.0.0.1:8083";
            for ruta in ["/ambulatorio", "/ambulatorio/turnos/7?panel=consulta&vista=dividida", "/ambulatorio/turnos/7/receta/imprimir", "/configuraciones/catalogos-ambulatorio", "/hospital"] {
                let respuesta = peticion("GET", ruta, origen, "");
                assert!(respuesta.starts_with("HTTP/1.1 303 "), "{respuesta}");
                assert!(respuesta.contains("location: /login\r\n"));
                assert!(!respuesta.contains("set-cookie:"));
            }
            let sin_sesion = peticion("POST", "/ambulatorio/turnos/7/atencion", origen, "estado=atencion");
            assert!(sin_sesion.starts_with("HTTP/1.1 303 "));
            assert!(sin_sesion.contains("location: /login\r\n"));
            let otro_origen = peticion("POST", "/ambulatorio/turnos/7/atencion", "https://clinica.example.invalid", "estado=atencion");
            assert!(otro_origen.starts_with("HTTP/1.1 403 "));
        }).await.unwrap();
        servidor.abort();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere la base PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn crm_funciona_en_postgresql() {
        use std::io::{Read, Write};
        use crate::modulos::empresas::insertar_id;
        let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"],"127.0.0.1");
        assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
        let base=configurar_base(&valores).unwrap();
        let mut estado=estado_prueba();
        estado.base=base.clone();
        let mut db=Conexion::abrir(base.clone()).unwrap();
        let (propio,ajeno,lector,segunda)=crate::modulos::rrhh::pruebas::datos(&mut db);
        let empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(propio,)).unwrap().unwrap();
        let sucursal:u64=db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='PRINCIPAL'",(empresa,)).unwrap().unwrap();
        let persona=insertar_id(&mut db,"INSERT INTO personas (nombre) VALUES ('Cliente CRM de prueba')",()).unwrap();
        let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes (id_empresa,id_persona) VALUES (?,?)",(empresa,persona)).unwrap();
        let otra_empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(ajeno,)).unwrap().unwrap();
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'CRM-01','Capacitación','unidad')",(empresa,)).unwrap();
        let producto_ajeno=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'CRM-02','Producto externo','unidad')",(otra_empresa,)).unwrap();
        drop(db);
        let sesion=|a| emitir_sesion(&estado,&HeaderMap::new(),a,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
        let (propia,externa,limitada)=(sesion(propio),sesion(ajeno),sesion(lector));
        let router=Router::new().merge(crate::modulos::clientes::http::rutas()).merge(crate::modulos::comercial::http::rutas()).route("/configuraciones/contexto-operativo",post(panel::http::contexto)).with_state(estado);
        let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion=socket.local_addr().unwrap();
        let servidor=tokio::spawn(async move{axum::serve(socket,router).await.unwrap()});
        tokio::task::spawn_blocking(move||{
            let mut db=Conexion::abrir(base).unwrap();
            let pedir=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&str,codigo:u16,json:bool|{
                let mut tcp=std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let tipo=if cuerpo.starts_with('{'){"application/json"}else{"application/x-www-form-urlencoded"};
                let aceptar=if json{"application/json"}else{"text/html"};
                write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: {aceptar}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
                let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}: {respuesta:.600}");
                respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
            };
            pedir("POST","/configuraciones/contexto-operativo",&propia,&format!("id_sucursal={sucursal}"),302,false);
            let ruta="/clientes/crm";
            let datos=serde_json::json!({"titulo":"Venta equipos","prospecto":"Prospecto CRM","importe":"1000.00","fecha_prevista":"2026-12-31"});
            let alta=pedir("POST",ruta,&propia,&datos.to_string(),201,true);
            let id=serde_json::from_str::<serde_json::Value>(&alta).unwrap()["data"]["id"].as_u64().unwrap();
            let ficha=format!("{ruta}/{id}");
            assert!(pedir("GET",ruta,&propia,"",200,false).contains("Pipeline por etapa"));
            let lista=serde_json::from_str::<serde_json::Value>(&pedir("GET",ruta,&propia,"",200,true)).unwrap();
            assert_eq!(lista["resumen"][0]["ponderado"],10000);
            pedir("POST",&format!("{ficha}/etapa"),&propia,r#"{"etapa":"ganada","etapa_anterior":"prospecto"}"#,422,true);
            pedir("POST",&format!("{ficha}/etapa"),&propia,r#"{"etapa":"propuesta","etapa_anterior":"prospecto"}"#,200,true);
            pedir("POST",&format!("{ficha}/etapa"),&propia,r#"{"etapa":"negociacion","etapa_anterior":"prospecto"}"#,409,true);
            pedir("POST",&format!("{ficha}/actividades"),&propia,r#"{"tipo":"llamada","fecha":"2026-12-17","descripcion":"Seguimiento"}"#,201,true);
            let agenda=serde_json::from_str::<serde_json::Value>(&pedir("GET",&format!("{ruta}/agenda?estado=vencidas"),&propia,"",200,true)).unwrap();
            assert_eq!(agenda["total"],1);
            assert_eq!(agenda["data"][0]["vencida"],true);
            let actividad:u64=db.exec_first("SELECT id FROM crm_actividades WHERE id_oportunidad=? AND tipo='llamada'",(id,)).unwrap().unwrap();
            pedir("POST",&format!("{ficha}/actividades/{actividad}/completar"),&propia,r#"{"resultado":"Aceptada"}"#,200,true);
            pedir("POST",&format!("{ficha}/actividades/{actividad}/completar"),&propia,r#"{"resultado":"Duplicada"}"#,409,true);
            let agenda=serde_json::from_str::<serde_json::Value>(&pedir("GET",&format!("{ruta}/agenda?estado=completadas"),&propia,"",200,true)).unwrap();
            assert_eq!(agenda["total"],1);
            let mut vinculo=datos;vinculo["id_cliente"]=serde_json::json!(cliente);
            pedir("POST",&ficha,&propia,&vinculo.to_string(),200,true);
            let cotizar=format!("{ficha}/cotizaciones");
            assert!(pedir("GET",&format!("{cotizar}/crear"),&propia,"",200,false).contains("Nueva cotización comercial"));
            let catalogo=serde_json::from_str::<serde_json::Value>(&pedir("GET","/ventas/cotizaciones/opciones/productos?q=CRM",&propia,"",200,true)).unwrap();
            assert_eq!(catalogo["results"].as_array().unwrap().len(),1);
            assert_eq!(catalogo["results"][0]["id"],producto);
            let cotizacion=serde_json::json!({"clave_operacion":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","fecha":"2026-12-18","valida_hasta":"2027-01-02","lineas":[{"descripcion":"Instalación","cantidad":"2","precio":"125","tasa":"15"},{"id_producto":producto,"cantidad":"1","precio":"50","tasa":"0"}]});
            let mut vencida=cotizacion.clone();vencida["valida_hasta"]=serde_json::json!("2026-12-17");
            pedir("POST",&cotizar,&propia,&vencida.to_string(),422,true);
            let mut ajena=cotizacion.clone();ajena["lineas"][1]["id_producto"]=serde_json::json!(producto_ajeno);
            pedir("POST",&cotizar,&propia,&ajena.to_string(),422,true);
            let guardada=serde_json::from_str::<serde_json::Value>(&pedir("POST",&cotizar,&propia,&cotizacion.to_string(),201,true)).unwrap();
            let documento=guardada["data"]["id"].as_u64().unwrap();
            let repetida=serde_json::from_str::<serde_json::Value>(&pedir("POST",&cotizar,&propia,&cotizacion.to_string(),200,true)).unwrap();
            assert_eq!(repetida["data"]["id"],documento);
            assert_eq!(db.exec_first::<(u64,u64,u64),_>("SELECT subtotal,impuesto,total FROM com_documentos WHERE id_empresa=? AND id=? AND tipo='cotizaciones'",(empresa,documento)).unwrap(),Some((30000,3750,33750)));
            assert_eq!(db.exec_first::<(String,u64),_>("SELECT descripcion,total FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_producto=?",(empresa,documento,producto)).unwrap(),Some(("Capacitación".to_string(),5000)));
            let ficha_json=serde_json::from_str::<serde_json::Value>(&pedir("GET",&ficha,&propia,"",200,true)).unwrap();
            assert_eq!(ficha_json["cotizaciones"][0]["total"],33750);
            assert!(pedir("GET",&ficha,&propia,"",200,false).contains("Cotizaciones vinculadas"));
            // La campaña usa la misma agenda y vuelve a validar la selección al confirmar.
            let campanas="/clientes/crm/campanas";
            let leer=|url:&str|serde_json::from_str::<serde_json::Value>(&pedir("GET",url,&propia,"",200,true)).unwrap();
            assert!(pedir("GET",campanas,&propia,"",200,false).contains("Programar seguimiento (1)"));
            let filtros=format!("{campanas}?etapa=propuesta&origen=otro&id_responsable={propio}");
            let seleccion=leer(&filtros);
            assert_eq!(seleccion["destinos"][0]["id"],id);
            let hoy=crate::modulos::panel::infraestructura::fecha(&mut db).unwrap().0;
            let mut campana=serde_json::json!({"clave_operacion":seleccion["clave_operacion"],"vista_previa":seleccion["vista_previa"],
                "nombre":"Seguimiento <prueba>","etapa":"propuesta","origen":"otro","id_responsable":propio,
                "fecha":hoy,"tipo":"llamada","descripcion":"Confirmar oferta"});
            let mut obsoleta=campana.clone();
            obsoleta["origen"]=serde_json::json!("web");
            pedir("POST",campanas,&propia,&obsoleta.to_string(),409,true);
            assert_eq!(leer(campanas)["data"].as_array().unwrap().len(),0);
            pedir("POST",campanas,&propia,&campana.to_string(),201,true);
            pedir("POST",campanas,&propia,&campana.to_string(),200,true);
            let enlace=format!("{campanas}/{}",seleccion["clave_operacion"].as_str().unwrap());
            campana["nombre"]=serde_json::json!("Otra campaña");
            pedir("POST",campanas,&propia,&campana.to_string(),409,true);
            assert!(leer(&filtros)["destinos"].as_array().unwrap().is_empty());
            assert_eq!(leer(&enlace)["data"].as_array().unwrap().len(),1);
            assert!(pedir("GET",&enlace,&propia,"",200,false).contains("&lt;prueba&gt;"));
            let actividad_campana:u64=db.exec_first("SELECT id FROM crm_actividades WHERE id_oportunidad=? AND clave_campana IS NOT NULL",(id,)).unwrap().unwrap();
            pedir("POST",&format!("{ficha}/actividades/{actividad_campana}/completar"),&propia,r#"{"resultado":"Confirmado"}"#,200,true);
            assert_eq!(leer(campanas)["data"][0]["completadas"],1);
            assert_eq!(leer(&enlace)["data"][0]["resultado"],"Confirmado");
            assert!(pedir("GET",&format!("/ventas/cotizaciones/{documento}"),&propia,"",200,false).contains("Oportunidad de origen"));
            let mut revision=cotizacion.clone();revision["clave_operacion"]=serde_json::json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
            pedir("POST",&cotizar,&propia,"clave_operacion=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&fecha=2026-12-18&valida_hasta=2027-01-02&lineas%5B0%5D%5Bdescripcion%5D=Servicio&lineas%5B0%5D%5Bcantidad%5D=1&lineas%5B0%5D%5Bprecio%5D=50&lineas%5B0%5D%5Btasa%5D=0",303,false);
            let mut otro_cliente=vinculo;otro_cliente["id_cliente"]=serde_json::Value::Null;
            pedir("POST",&ficha,&propia,&otro_cliente.to_string(),422,true);
            pedir("POST",&format!("{ficha}/etapa"),&propia,r#"{"etapa":"ganada","etapa_anterior":"propuesta"}"#,200,true);
            revision["clave_operacion"]=serde_json::json!("cccccccccccccccccccccccccccccccc");
            pedir("POST",&cotizar,&propia,&revision.to_string(),409,true);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM crm_cotizaciones WHERE id_empresa=? AND id_oportunidad=?",(empresa,id)).unwrap(),Some(2));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),Some(0));
            assert!(pedir("GET",&ficha,&propia,"",200,false).contains("Ganada"));
            assert_eq!(leer(campanas)["data"][0]["ganadas"],1);
            assert!(leer(campanas)["destinos"].as_array().unwrap().is_empty());
            pedir("GET",&enlace,&externa,"",404,true);
            for n in 1..=2 {
                let oportunidad=serde_json::json!({"titulo":format!("Prospecto {n}"),"prospecto":format!("Empresa {n}"),"importe":"100.00"});
                pedir("POST",ruta,&propia,&oportunidad.to_string(),201,true);
            }
            let lote=leer(campanas);
            assert_eq!(lote["destinos"].as_array().unwrap().len(),2);
            let formulario=format!("clave_operacion={}&vista_previa={}&etapa=&origen=&hasta=&id_responsable=&nombre=Renovaciones&tipo=llamada&fecha={hoy}&descripcion=Seguimiento",
                lote["clave_operacion"].as_str().unwrap(),lote["vista_previa"].as_str().unwrap());
            pedir("POST",campanas,&propia,&formulario,303,false);
            pedir("POST",campanas,&propia,&formulario,303,false);
            let detalle=leer(&format!("{campanas}/{}",lote["clave_operacion"].as_str().unwrap()));
            assert_eq!(detalle["data"].as_array().unwrap().len(),2);
            assert!(leer(campanas)["destinos"].as_array().unwrap().is_empty());
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(empresa,)).unwrap(),Some(0));
            pedir("POST","/configuraciones/contexto-operativo",&propia,&format!("id_sucursal={segunda}"),302,false);
            pedir("GET",&ficha,&propia,"",404,true);
            pedir("GET",&enlace,&propia,"",404,true);
            let agenda=serde_json::from_str::<serde_json::Value>(&pedir("GET",&format!("{ruta}/agenda?estado=todas"),&propia,"",200,true)).unwrap();
            assert_eq!(agenda["total"],0);
            pedir("GET",&ficha,&externa,"",404,true);
            pedir("POST",&cotizar,&externa,&cotizacion.to_string(),404,true);
            pedir("POST","/configuraciones/contexto-operativo",&limitada,&format!("id_sucursal={sucursal}"),302,false);
            pedir("GET",ruta,&limitada,"",403,true);
            pedir("GET",campanas,&limitada,"",403,true);
            pedir("POST",campanas,&limitada,&campana.to_string(),403,true);
        }).await.unwrap();
        servidor.abort();
    }

    #[tokio::test]
    #[ignore = "requiere la base PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn reposicion_planificada_funciona_en_postgresql() {
        use std::io::{Read, Write};
        use crate::modulos::empresas::insertar_id;
        let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"],"127.0.0.1");assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
        let base=configurar_base(&valores).unwrap();let mut estado=estado_prueba();estado.base=base.clone();let mut db=Conexion::abrir(base.clone()).unwrap();
        let (creador,ajeno,lector,segunda)=crate::modulos::rrhh::pruebas::datos(&mut db);
        let empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(creador,)).unwrap().unwrap();
        let otra_empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(ajeno,)).unwrap().unwrap();
        let sucursal:u64=db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='PRINCIPAL'",(empresa,)).unwrap().unwrap();
        let revisor=insertar_id(&mut db,"INSERT INTO users (id_empresa,name,email,is_admin,password) VALUES (?,'Revisor reposición',?,TRUE,'sesion sintetica')",(empresa,format!("revisor-reposicion-{empresa}@example.invalid"))).unwrap();
        let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre) VALUES (?,?,'RP-B','Bodega')",(empresa,sucursal)).unwrap();
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'RP-01','Material de prueba','UN')",(empresa,)).unwrap();
        let producto_ajeno=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'RP-02','Material ajeno','UN')",(otra_empresa,)).unwrap();
        let persona=insertar_id(&mut db,"INSERT INTO personas (nombre) VALUES ('Proveedor reposición')",()).unwrap();
        let proveedor=insertar_id(&mut db,"INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,?,'ruc',?,'Proveedor reposición')",(empresa,persona,format!("6{empresa:012}"))).unwrap();
        db.exec_drop("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad) VALUES (?,?,?,6000)",(empresa,producto,bodega)).unwrap();
        let (hoy,_)=panel::infraestructura::fecha(&mut db).unwrap();
        let (reciente,antigua,fecha_anulada):(String,String,String)=db.exec_first("SELECT CAST(CAST(? AS DATE)-8 AS TEXT),CAST(CAST(? AS DATE)-60 AS TEXT),CAST(CAST(? AS DATE)-7 AS TEXT)",(&hoy,&hoy,&hoy)).unwrap().unwrap();
        for (i,(tipo,cantidad,fecha)) in [("salida",60000_u64,&reciente),("ajuste_salida",200000,&reciente),("salida",90000,&antigua),("salida",10000,&hoy)].into_iter().enumerate(){
            let fecha=format!("{fecha} 10:00:00");
            db.exec_drop("INSERT INTO inv_operaciones (id_empresa,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,huella,created_at) VALUES (?,?,?,?,?,10000,'Historial de prueba',?,?)",(empresa,producto,bodega,tipo,cantidad,format!("reposicion-{empresa}-{i}"),fecha)).unwrap();
        }
        let anulada=insertar_id(&mut db,"INSERT INTO inv_operaciones (id_empresa,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,huella,created_at) VALUES (?,?,?,'salida',30000,10000,'Venta anulada','reposicion-anulada',?)",(empresa,producto,bodega,format!("{fecha_anulada} 10:00:00"))).unwrap();
        let venta=insertar_id(&mut db,"INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,anulado_at) VALUES (?,?,'ventas','documentos','VENTA-ANULADA','Cliente de prueba',?,3000,0,3000,?)",(empresa,sucursal,&fecha_anulada,format!("{fecha_anulada} 12:00:00"))).unwrap();
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_operacion,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,'Material',30000,10000,0,3000,0,3000)",(empresa,venta,producto,anulada)).unwrap();
        let otra_bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre) VALUES (?,?,'RP-B2','Otra bodega')",(empresa,segunda)).unwrap();
        db.exec_drop("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad) VALUES (?,?,?,900000)",(empresa,producto,otra_bodega)).unwrap();
        let documento=|db:&mut Conexion,numero:&str,cantidad:u64,estado:Option<&str>,tipo:&str,origen:Option<u64>|{
            let total=cantidad/10;
            let d=insertar_id(db,"INSERT INTO com_documentos (id_empresa,id_sucursal,id_proveedor,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,estado_aprobacion) VALUES (?,?,?,'compras',?,?,'Proveedor de prueba',?,?,0,?,?)",(empresa,sucursal,proveedor,tipo,numero,&reciente,total,total,estado)).unwrap();
            insertar_id(db,"INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_linea_orden,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,'Material',?,10000,0,?,0,?)",(empresa,d,producto,origen,cantidad,total,total)).unwrap()
        };
        let partida=documento(&mut db,"OC-APROBADA",5000,Some("aprobada"),"ordenes-compra",None);
        documento(&mut db,"REC-01",2000,None,"recepciones",Some(partida));
        documento(&mut db,"OC-PENDIENTE",4000,Some("pendiente"),"ordenes-compra",None);
        documento(&mut db,"OC-RECHAZADA",100000,Some("rechazada"),"ordenes-compra",None);
        drop(db);
        let sesion=|a|emitir_sesion(&estado,&HeaderMap::new(),a,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
        let (propia,revision,externa,limitada)=(sesion(creador),sesion(revisor),sesion(ajeno),sesion(lector));
        let router=Router::new().merge(crate::modulos::inventarios::rutas()).merge(crate::modulos::comercial::http::rutas()).route("/configuraciones/contexto-operativo",post(panel::http::contexto)).with_state(estado);
        let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();let servidor=tokio::spawn(async move{axum::serve(socket,router).await.unwrap()});
        tokio::task::spawn_blocking(move||{
            let mut db=Conexion::abrir(base).unwrap();
            let pedir=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&str,codigo:u16,json:bool|{
                let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let tipo=if cuerpo.starts_with('{'){"application/json"}else{"application/x-www-form-urlencoded"};let aceptar=if json{"application/json"}else{"text/html"};
                write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: {aceptar}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
                let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}: {respuesta:.700}");respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
            };
            for cookie in [&propia,&revision,&limitada]{pedir("POST","/configuraciones/contexto-operativo",cookie,&format!("id_sucursal={sucursal}"),302,false);}
            let ruta="/inventarios/reposicion";let reglas=format!("{ruta}/reglas");let ficha=format!("{ruta}/{producto}/orden");
            assert!(pedir("GET",&format!("{reglas}/crear"),&propia,"",200,false).contains("Nueva regla de reposición"));
            let mut datos=serde_json::json!({"id_producto":producto,"id_proveedor":proveedor,"minimo":"10","maximo":"30","seguridad":"5","plazo_dias":5,"multiplo":"5","activa":true});
            let mut ajena=datos.clone();ajena["id_producto"]=serde_json::json!(producto_ajeno);pedir("POST",&reglas,&propia,&ajena.to_string(),404,true);
            let id=serde_json::from_str::<serde_json::Value>(&pedir("POST",&reglas,&propia,&datos.to_string(),200,true)).unwrap()["data"]["id"].as_u64().unwrap();
            let plan=|cookie:&str|serde_json::from_str::<serde_json::Value>(&pedir("GET",ruta,cookie,"",200,true)).unwrap();
            let anterior=plan(&propia);let fila=&anterior["data"][0];assert_eq!(fila["consumo"],60000);assert_eq!(fila["demanda_plazo"],10000);assert_eq!(fila["punto_pedido"],15000);assert_eq!(fila["confirmadas"],3000);assert_eq!(fila["por_aprobar"],4000);assert_eq!(fila["proyectada"],-1000);assert_eq!(fila["sugerida"],20000);
            assert!(pedir("GET",ruta,&propia,"",200,false).contains("20.000"));assert!(pedir("GET",&ficha,&propia,"",200,false).contains("Nueva orden de reposición"));
            let mut pedido=serde_json::json!({"clave_operacion":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","dias_historial":30,"fecha":hoy,"cantidad":"11","precio":"1.25","tasa":"15"});
            pedir("POST",&ficha,&propia,&pedido.to_string(),422,true);pedido["cantidad"]=serde_json::json!("10");
            db.exec_drop("INSERT INTO com_politicas_aprobacion_compra (id_empresa,activa,monto_minimo) VALUES (?,TRUE,1)",(empresa,)).unwrap();
            let orden=serde_json::from_str::<serde_json::Value>(&pedir("POST",&ficha,&propia,&pedido.to_string(),201,true)).unwrap()["data"]["id"].as_u64().unwrap();
            let reintento=serde_json::from_str::<serde_json::Value>(&pedir("POST",&ficha,&propia,&pedido.to_string(),200,true)).unwrap();assert_eq!(reintento["data"]["id"],orden);
            assert_eq!(db.exec_first::<(u64,u64,u64,String),_>("SELECT subtotal,impuesto,total,estado_aprobacion FROM com_documentos WHERE id=?",(orden,)).unwrap(),Some((1250,188,1438,"pendiente".into())));
            assert!(pedir("GET",&format!("/compras/ordenes-compra/{orden}"),&propia,"",200,false).contains("Reposición planificada de origen"));
            assert_eq!(plan(&propia)["data"][0]["sugerida"],10000);
            pedir("POST",&format!("/compras/ordenes-compra/{orden}/aprobacion"),&revision,r#"{"decision":"rechazada","motivo":"Cambio de requerimiento"}"#,200,true);assert_eq!(plan(&propia)["data"][0]["sugerida"],20000);
            datos["activa"]=serde_json::json!(false);pedir("POST",&reglas,&propia,&datos.to_string(),200,true);assert_eq!(plan(&propia)["total"],0);
            let inactiva=serde_json::from_str::<serde_json::Value>(&pedir("GET",&format!("{ruta}?estado=inactivas"),&propia,"",200,true)).unwrap();assert_eq!(inactiva["total"],1);assert_eq!(inactiva["data"][0]["sugerida"],0);
            datos["activa"]=serde_json::json!(true);pedir("POST",&reglas,&propia,&datos.to_string(),200,true);
            pedir("POST",&ficha,&propia,&format!("clave_operacion=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&dias_historial=30&fecha={hoy}&cantidad=20&precio=1.25&tasa=15"),303,false);
            assert_eq!(plan(&propia)["data"][0]["sugerida"],0);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_ordenes_reposicion WHERE id_empresa=? AND id_regla=?",(empresa,id)).unwrap(),Some(2));assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(empresa,)).unwrap(),Some(0));assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),Some(5));
            pedir("POST","/configuraciones/contexto-operativo",&propia,&format!("id_sucursal={segunda}"),302,false);assert_eq!(plan(&propia)["total"],0);assert_eq!(plan(&externa)["total"],0);pedir("GET",ruta,&limitada,"",403,true);
        }).await.unwrap();servidor.abort();
    }

    #[tokio::test]
    #[ignore = "requiere la base PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn acuerdos_compra_funcionan_en_postgresql() {
        use std::io::{Read, Write};
        use crate::modulos::empresas::insertar_id;
        let perfil=std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores:HashMap<_,_>=dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"],"127.0.0.1");
        assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
        let base=configurar_base(&valores).unwrap();let mut estado=estado_prueba();estado.base=base.clone();
        let mut db=Conexion::abrir(base.clone()).unwrap();
        let (creador,ajeno,lector,segunda)=crate::modulos::rrhh::pruebas::datos(&mut db);
        let empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(creador,)).unwrap().unwrap();
        let otra_empresa:u64=db.exec_first("SELECT id_empresa FROM users WHERE id=?",(ajeno,)).unwrap().unwrap();
        let sucursal:u64=db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='PRINCIPAL'",(empresa,)).unwrap().unwrap();
        let revisor=insertar_id(&mut db,"INSERT INTO users (id_empresa,name,email,is_admin,password) VALUES (?,'Revisor',?,TRUE,'sesion sintetica')",(empresa,format!("revisor-acuerdos-{empresa}@example.invalid"))).unwrap();
        let crear_proveedor=|db:&mut Conexion,empresa:u64|{
            let persona=insertar_id(db,"INSERT INTO personas (nombre) VALUES ('Proveedor de prueba')",()).unwrap();
            insertar_id(db,"INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,?,'ruc',?,'Proveedor de prueba')",(empresa,persona,format!("7{empresa:012}"))).unwrap()
        };
        let proveedor=crear_proveedor(&mut db,empresa);let proveedor_ajeno=crear_proveedor(&mut db,otra_empresa);
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'AC-01','Material de prueba','UN')",(empresa,)).unwrap();
        let producto_ajeno=insertar_id(&mut db,"INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad) VALUES (?,'AC-02','Material ajeno','UN')",(otra_empresa,)).unwrap();
        drop(db);
        let sesion=|a|emitir_sesion(&estado,&HeaderMap::new(),a,false).headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
        let (propia,revision,externa,limitada)=(sesion(creador),sesion(revisor),sesion(ajeno),sesion(lector));
        let router=Router::new().merge(crate::modulos::comercial::http::rutas()).route("/configuraciones/contexto-operativo",post(panel::http::contexto)).with_state(estado);
        let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let direccion=socket.local_addr().unwrap();
        let servidor=tokio::spawn(async move{axum::serve(socket,router).await.unwrap()});
        tokio::task::spawn_blocking(move||{
            let mut db=Conexion::abrir(base).unwrap();
            let pedir=|metodo:&str,ruta:&str,cookie:&str,cuerpo:&str,codigo:u16,json:bool|{
                let mut tcp=std::net::TcpStream::connect(direccion).unwrap();tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let tipo=if cuerpo.starts_with('{'){"application/json"}else{"application/x-www-form-urlencoded"};let aceptar=if json{"application/json"}else{"text/html"};
                write!(tcp,"{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nAccept: {aceptar}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",cuerpo.len()).unwrap();
                let mut respuesta=String::new();tcp.read_to_string(&mut respuesta).unwrap();assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")),"{metodo} {ruta}: {respuesta:.700}");respuesta.split_once("\r\n\r\n").unwrap().1.to_owned()
            };
            for cookie in [&propia,&revision,&limitada]{pedir("POST","/configuraciones/contexto-operativo",cookie,&format!("id_sucursal={sucursal}"),302,false);}
            let ruta="/compras/acuerdos";
            assert!(pedir("GET",&format!("{ruta}/crear"),&propia,"",200,false).contains("Nuevo acuerdo marco"));
            let datos=serde_json::json!({"numero":"MARCO-01","id_proveedor":proveedor,"vigente_desde":"2026-12-01","vigente_hasta":"2026-12-31","lineas":[{"id_producto":producto,"cantidad":"10","precio":"12.50","tasa":"15"}]});
            let mut ajenos=datos.clone();ajenos["id_proveedor"]=serde_json::json!(proveedor_ajeno);pedir("POST",ruta,&propia,&ajenos.to_string(),422,true);
            ajenos=datos.clone();ajenos["lineas"][0]["id_producto"]=serde_json::json!(producto_ajeno);pedir("POST",ruta,&propia,&ajenos.to_string(),422,true);
            let id=serde_json::from_str::<serde_json::Value>(&pedir("POST",ruta,&propia,&datos.to_string(),201,true)).unwrap()["data"]["id"].as_u64().unwrap();
            let ficha=format!("{ruta}/{id}");let liberar=format!("{ficha}/liberar");
            pedir("POST",ruta,&propia,&datos.to_string(),422,true);
            let linea:u64=db.exec_first("SELECT id FROM com_lineas_acuerdo_compra WHERE id_acuerdo=?",(id,)).unwrap().unwrap();
            assert!(pedir("GET",&ficha,&propia,"",200,false).contains("Cantidades contratadas y utilizadas"));
            let mut pedido=serde_json::json!({"clave_operacion":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","fecha":"2026-12-18","cantidades":{(linea.to_string()):"4"}});
            pedir("POST",&liberar,&propia,&pedido.to_string(),409,true);
            pedir("POST",&format!("{ficha}/activar"),&propia,"",200,true);
            let mut vencido=pedido.clone();vencido["fecha"]=serde_json::json!("2027-01-01");pedir("POST",&liberar,&propia,&vencido.to_string(),422,true);
            db.exec_drop("INSERT INTO com_politicas_aprobacion_compra (id_empresa,activa,monto_minimo) VALUES (?,TRUE,1)",(empresa,)).unwrap();
            let orden=serde_json::from_str::<serde_json::Value>(&pedir("POST",&liberar,&propia,&pedido.to_string(),201,true)).unwrap()["data"]["id"].as_u64().unwrap();
            let reintento=serde_json::from_str::<serde_json::Value>(&pedir("POST",&liberar,&propia,&pedido.to_string(),200,true)).unwrap();assert_eq!(reintento["data"]["id"],orden);
            assert_eq!(db.exec_first::<(u64,String),_>("SELECT total,estado_aprobacion FROM com_documentos WHERE id=?",(orden,)).unwrap(),Some((5750,"pendiente".into())));
            assert!(pedir("GET",&format!("/compras/ordenes-compra/{orden}"),&propia,"",200,false).contains("Acuerdo marco de origen"));
            let disponible=|cookie:&str|serde_json::from_str::<serde_json::Value>(&pedir("GET",&ficha,cookie,"",200,true)).unwrap()["data"]["lineas"][0]["disponible"].as_u64().unwrap();
            assert_eq!(disponible(&propia),6000);
            pedido["clave_operacion"]=serde_json::json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");pedido["cantidades"][linea.to_string()]=serde_json::json!("7");pedir("POST",&liberar,&propia,&pedido.to_string(),422,true);
            pedir("POST",&format!("/compras/ordenes-compra/{orden}/aprobacion"),&revision,r#"{"decision":"rechazada","motivo":"Cambio de requerimiento"}"#,200,true);
            assert_eq!(disponible(&propia),10000);
            pedir("POST",&liberar,&propia,&format!("clave_operacion=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&fecha=2026-12-18&cantidades%5B{linea}%5D=7"),303,false);
            let segunda_orden:u64=db.exec_first("SELECT id_orden FROM com_ordenes_acuerdo_compra WHERE id_empresa=? AND id_acuerdo=? AND secuencia=2",(empresa,id)).unwrap().unwrap();
            pedir("POST",&format!("/compras/ordenes-compra/{segunda_orden}/aprobacion"),&revision,r#"{"decision":"aprobada"}"#,200,true);
            assert_eq!(disponible(&propia),3000);
            pedir("POST",&format!("/compras/ordenes-compra/{segunda_orden}/anular"),&propia,r#"{"motivo":"Cancelación del pedido"}"#,200,true);
            assert_eq!(disponible(&propia),10000);
            pedir("POST",&format!("{ficha}/cerrar"),&propia,r#"{"motivo":"Fin del contrato"}"#,200,true);
            pedido["clave_operacion"]=serde_json::json!("cccccccccccccccccccccccccccccccc");pedir("POST",&liberar,&propia,&pedido.to_string(),409,true);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_ordenes_acuerdo_compra WHERE id_empresa=?",(empresa,)).unwrap(),Some(2));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(empresa,)).unwrap(),Some(0));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),Some(0));
            pedir("POST","/configuraciones/contexto-operativo",&propia,&format!("id_sucursal={segunda}"),302,false);pedir("GET",&ficha,&propia,"",404,true);pedir("GET",&ficha,&externa,"",404,true);pedir("GET",ruta,&limitada,"",403,true);
        }).await.unwrap();servidor.abort();
    }

    #[tokio::test]
    #[ignore = "requiere la base PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn rrhh_funciona_en_postgresql() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, Ordering};
        use base64::{Engine, engine::general_purpose::STANDARD};
        use sha2::{Digest, Sha256};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let archivos = std::path::Path::new(&perfil).parent().unwrap().join("archivos-privados");
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = configurar_base(&valores).unwrap();
        let mut estado = estado_prueba();
        estado.base = base.clone();
        let servicios_sri = Arc::new(Mutex::new(Vec::new()));
        let recibir_xml = Arc::new(AtomicBool::new(false));
        let autorizar_xml = Arc::new(AtomicBool::new(false));
        estado.sri_envio_pruebas = true;
        estado.sri_simulado = Some(Arc::new({
            let servicios = Arc::clone(&servicios_sri);
            let recibir = Arc::clone(&recibir_xml);
            let autorizar = Arc::clone(&autorizar_xml);
            move |url, solicitud| {
                assert!(url.starts_with("https://celcer.sri.gob.ec/"));
                let etiqueta = |xml: &str, prefijo: &str, sufijo: &str| {
                    xml.split_once(prefijo).unwrap().1.split_once(sufijo).unwrap().0.to_owned()
                };
                let mut servicios = servicios.lock().unwrap();
                if url.ends_with("/RecepcionComprobantesOffline") {
                    let xml = etiqueta(solicitud, "<xml>", "</xml>");
                    let xml = String::from_utf8(STANDARD.decode(xml).unwrap()).unwrap();
                    servicios.push(("recepción", xml));
                    if !recibir.load(Ordering::Relaxed) {
                        return (503,"Servicio no disponible".into());
                    }
                    return (200,"<Envelope><Body><validarComprobanteResponse><RespuestaRecepcionComprobante><estado>RECIBIDA</estado><comprobantes/></RespuestaRecepcionComprobante></validarComprobanteResponse></Body></Envelope>".into());
                }
                if url.ends_with("/ConsultaComprobante") {
                    let clave=etiqueta(solicitud,"<claveAcceso>","</claveAcceso>");
                    let vigente=servicios.iter().any(|(tipo,xml)|*tipo=="sustento" && xml.contains(&format!("<claveAcceso>{clave}</claveAcceso>")));
                    servicios.push(("vigencia",clave.clone()));
                    let estado=if vigente{"AUTORIZADO"}else{"ANULADO"};
                    return (200,format!("<Envelope><Body><consultarEstadoAutorizacionComprobanteResponse><EstadoAutorizacionComprobante><claveAcceso>{clave}</claveAcceso><estadoAutorizacion>{estado}</estadoAutorizacion></EstadoAutorizacionComprobante></consultarEstadoAutorizacionComprobanteResponse></Body></Envelope>"));
                }
                assert!(url.ends_with("/AutorizacionComprobantesOffline"));
                let clave = etiqueta(solicitud,"<claveAccesoComprobante>","</claveAccesoComprobante>");
                servicios.push(("autorización", clave.clone()));
                let autorizaciones = if autorizar.load(Ordering::Relaxed) {
                    let (_, xml) = servicios.iter().find(|(tipo,xml)| *tipo=="sustento" && xml.contains(&format!("<claveAcceso>{clave}</claveAcceso>")))
                        .or_else(||servicios.iter().rev().find(|(tipo,_)| *tipo == "recepción")).unwrap();
                    format!("<numeroComprobantes>1</numeroComprobantes><autorizaciones><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>2026-12-12T21:45:00-05:00</fechaAutorizacion><ambiente>PRUEBAS</ambiente><comprobante><![CDATA[{xml}]]></comprobante></autorizacion></autorizaciones>")
                } else {
                    "<numeroComprobantes>0</numeroComprobantes><autorizaciones/>".into()
                };
                (200,format!("<Envelope><Body><autorizacionComprobanteResponse><RespuestaAutorizacionComprobante><claveAccesoConsultada>{clave}</claveAccesoConsultada>{autorizaciones}</RespuestaAutorizacionComprobante></autorizacionComprobanteResponse></Body></Envelope>"))
            }
        }));
        estado.archivos_privados = archivos.clone();
        estado.cifrado_clinico = Some(Arc::new(
            crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"P".repeat(32), "").unwrap(),
        ));
        let mut db = Conexion::abrir(base.clone()).unwrap();
        let id = |a| {
            emitir_sesion(&estado, &HeaderMap::new(), a, false).headers()[header::SET_COOKIE]
                .to_str().unwrap().split(';').next().unwrap().to_owned()
        };
        let (propio, ajeno, lector, segunda) = crate::modulos::rrhh::pruebas::datos(&mut db);
        drop(db);
        let (sesion, sesion_ajena, solo_lectura) = (id(propio), id(ajeno), id(lector));
        let servidor = Router::new()
            .merge(crate::modulos::rrhh::rutas())
        .merge(crate::modulos::personas::rutas())
            .merge(crate::modulos::contabilidad::rutas())
            .merge(crate::modulos::inventarios::rutas())
            .merge(crate::modulos::configuracion::http::rutas())
            .merge(crate::modulos::configuracion::importaciones::rutas())
            .merge(crate::modulos::comercial::http::rutas())
            .merge(crate::modulos::clientes::http::rutas())
            .merge(crate::modulos::proveedores::rutas())
            .merge(crate::modulos::tributario::rutas())
            .route("/configuraciones/contexto-operativo", post(panel::http::contexto))
            .route("/cuenta/foto", get(panel::imagenes::perfil))
            .with_state(estado);
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = socket.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(socket, servidor).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let mut db = Conexion::abrir(base).unwrap();
            let pedir = |metodo: &str, ruta: &str, cookie: &str, cuerpo: &str, codigo: u16| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let (tipo, acepta) = if cuerpo.starts_with("--prueba-inventario\r\n") {
                    ("multipart/form-data; boundary=prueba-inventario", "application/json")
                } else if cuerpo.starts_with('{') {
                    ("application/json", "application/json")
                } else {
                    ("application/x-www-form-urlencoded", "text/html")
                };
                let autenticar = if cookie.starts_with("Bearer ") { format!("Authorization: {cookie}") } else { format!("Cookie: {cookie}") };
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{autenticar}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = Vec::new();
                tcp.read_to_end(&mut respuesta).unwrap();
                let respuesta = String::from_utf8_lossy(&respuesta).into_owned();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {codigo} ")), "{metodo} {ruta}, esperado {codigo}: {respuesta:.750}");
                respuesta
            };
            crate::modulos::rrhh::pruebas::flujo(&mut db, &pedir, propio, segunda, &sesion, &sesion_ajena, &solo_lectura);
            crate::modulos::inventarios::pruebas::catalogos_web(&mut db, &pedir, propio, segunda, &sesion, &sesion_ajena);
            crate::modulos::inventarios::pruebas::productos_web(&mut db, &pedir, propio, &sesion, &sesion_ajena);
            for usuario in [propio, ajeno] {
                let empresa: u64 = db.exec_first("SELECT id_empresa FROM users WHERE id=?", (usuario,)).unwrap().unwrap();
                let rol = crate::modulos::empresas::insertar_id(&mut db,
                    "INSERT INTO roles (id_empresa,nombre) VALUES (?, 'Sistemas')", (empresa,)).unwrap();
                db.exec_drop("INSERT INTO rol_usuario (id_empresa,id_usuario,id_rol) VALUES (?,?,?)", (empresa, usuario, rol)).unwrap();
            }
            let diseno = "/configuraciones/formularios-dinamicos";
            let datos_diseno = json!({"titulo":"Borrador con especialidad pendiente", "lienzo": {
                "operacion":"asignar_especialidad", "elementos":[{"tipo":"texto","etiqueta":"Nombre"}]
            }});
            assert!(pedir("POST", diseno, &sesion, &datos_diseno.to_string(), 200).contains("Borrador guardado"));
            let formulario: u64 = db.exec_first("SELECT id FROM formularios_dinamicos WHERE titulo=? ORDER BY id DESC LIMIT 1", ("Borrador con especialidad pendiente",)).unwrap().unwrap();
            let predeterminados = pedir("GET", &format!("{diseno}?q=retencion&tipo=predeterminado&estado=original"), &sesion, "", 200);
            assert!(predeterminados.contains("/predeterminados/retencion-compra?") && predeterminados.contains("/predeterminados/retencion-venta?"));
            assert!(!predeterminados.contains("/predeterminados/compra?"));
            let filtros_borrador = "q=especialidad&tipo=personalizado&estado=borrador";
            let busqueda = format!("{diseno}?{filtros_borrador}");
            let encontrado = pedir("GET", &busqueda, &sesion, "", 200);
            assert!(encontrado.contains("Borrador con especialidad pendiente") && encontrado.contains(&format!("{diseno}/{formulario}/editar?")));
            assert!(pedir("GET", &busqueda, &sesion_ajena, "", 200).contains("No hay formularios que coincidan"));
            pedir("GET", &busqueda, &solo_lectura, "", 403);
            assert!(pedir("GET", &format!("{diseno}?q=%25"), &sesion, "", 200).contains("No hay formularios que coincidan"));
            let prueba = pedir("POST", &format!("{diseno}/{formulario}/sandbox"), &sesion, r#"{"revision":1,"respuestas":{}}"#, 422);
            assert!(prueba.contains("Profesional a modificar") && prueba.contains("Especialidad asignada"));
            pedir("POST", &format!("{diseno}/{formulario}/publicar"), &sesion, r#"{"revision":1}"#, 422);
            let objetos = pedir("GET", &format!("{diseno}/objetos"), &sesion, "", 200);
            assert!(objetos.contains("Especialidad asignada") && objetos.contains(r#""tabla":"catalogos_agenda""#));
            let consulta = format!("{diseno}/consulta");
            let sql = r#"{"sql":"SELECT id, nombre, codigo FROM productos ORDER BY nombre LIMIT 50"}"#;
            let resultado = pedir("POST", &consulta, &sesion, sql, 200);
            assert!(resultado.contains("Producto editado"));
            let resultado_ajeno = pedir("POST", &consulta, &sesion_ajena, sql, 200);
            assert!(!resultado_ajeno.contains("Producto editado"));
            pedir("POST", &consulta, &sesion, r#"{"sql":"SELECT id_empresa FROM productos"}"#, 422);

            let empresa: u64 = db.exec_first("SELECT id_empresa FROM users WHERE id=?", (propio,)).unwrap().unwrap();
            let id_producto: u64 = db.exec_first("SELECT id FROM inv_productos WHERE id_empresa=? AND nombre='Producto editado'", (empresa,)).unwrap().unwrap();
            let otra_empresa: u64 = db.exec_first("SELECT id_empresa FROM users WHERE id=?", (ajeno,)).unwrap().unwrap();
            let id_relacion = 1_000_000_000 + empresa;
            db.exec_drop("INSERT INTO inv_categorias (id,id_empresa,codigo,nombre,activo)
                VALUES (?,?,'CAT-SQL','Categoría de consulta',TRUE)", (id_relacion,empresa)).unwrap();
            db.exec_drop("INSERT INTO inv_unidades (id,id_empresa,codigo,nombre,activo)
                VALUES (?,?,'UNI-OTRA','Unidad de otra empresa',TRUE)", (id_relacion,otra_empresa)).unwrap();
            db.exec_drop("UPDATE inv_productos SET id_categoria=? WHERE id_empresa=? AND id=?",
                (id_relacion,empresa,id_producto)).unwrap();
            let cruzada = r#"{"sql":"SELECT p.id, p.nombre, u.nombre AS unidad FROM productos p LEFT JOIN unidades u ON p.id_categoria=u.id ORDER BY p.nombre"}"#;
            let resultado = pedir("POST", &consulta, &sesion, cruzada, 200);
            assert!(resultado.contains("Producto editado") && !resultado.contains("Unidad de otra empresa"));
            let union = r#"{"sql":"SELECT p.id, p.nombre, c.nombre AS categoria FROM productos p LEFT JOIN categorias c ON p.id_categoria=c.id ORDER BY p.nombre"}"#;
            assert!(pedir("POST", &consulta, &sesion, union, 200).contains("Categoría de consulta"));
            assert!(!pedir("POST", &consulta, &sesion_ajena, union, 200).contains("Categoría de consulta"));
            let compra_base = format!("{diseno}/predeterminados/compra");
            let vista_base = pedir("GET", &compra_base, &sesion, "", 200);
            for control in ["Orden de compra del cliente", "Formulario original", "Datos del comprobante", "Precio unitario"] {
                assert!(vista_base.contains(control), "{control}");
            }
            assert!(pedir("GET", &format!("{diseno}/predeterminados/orden-compra"), &sesion, "", 200).contains("Guardar orden"));
            let alta = "/compras/documentos/crear";
            let inicial = pedir("GET", alta, &sesion, "", 200);
            for script in ["/usuarios-form.js", "/producto-galeria.js"] {
                assert_eq!(inicial.matches(script).count(), 1, "{script}");
            }
            assert_eq!(inicial.matches(r#"href="/inventarios/productos/crear""#).count(), 2);
            let original = vista_base.split_once("srcdoc=\"").unwrap().1.split_once('"').unwrap().0;
            assert!(original.contains("bootstrap-icons.min.css"));
            assert!(original.contains("bi-file-earmark-code"));
            assert!(inicial.contains("bi-file-earmark-code"));
            let factura = pedir("GET", "/ventas/documentos/crear", &sesion, "", 200);
            for control in ["factura-distribucion", "Resumen de factura", "Bodega de salida",
                "Agregar dato", "Propina (10 %)", "data-formulario-extension", "data-venta-abrir-cliente"] {
                assert!(factura.contains(control), "{control}");
            }
            let alta_cliente = "/ventas/documentos/clientes/vincular";
            let ficha_cliente = pedir("GET", alta_cliente, &sesion, "", 200);
            for seccion in ["Datos generales", "Distribución", "Contactos", "Documentos", "Primer nombre", "Foto del cliente"] {
                assert!(ficha_cliente.contains(seccion), "{seccion}");
            }
            let identificacion = format!("FAC-PRUEBA-{empresa}");
            let mut cliente = json!({"tipo_identificacion":"pasaporte", "identificacion":identificacion,
                "nombres":"Cliente de factura", "apellidos":"Prueba", "email":"factura@example.invalid",
                "telefono":"0990000010", "direccion":"Dirección original", "zona":"Norte",
                "observacion":"Ficha administrativa", "contactos[0][nombre]":"Contacto adicional",
                "id_empresa":otra_empresa.to_string()});
            let permiso_ventas = crate::modulos::empresas::insertar_id(&mut db,
                "INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'ventas.documentos.index','escribir')", (empresa,)).unwrap();
            db.exec_drop("INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",
                (empresa,lector,permiso_ventas)).unwrap();
            assert!(!pedir("GET", "/ventas/documentos/crear", &solo_lectura, "", 200).contains("data-venta-abrir-cliente"));
            pedir("GET", alta_cliente, &solo_lectura, "", 403);
            pedir("POST", alta_cliente, &solo_lectura, &cliente.to_string(), 403);
            assert!(pedir("POST", alta_cliente, &sesion, r#"{"tipo_identificacion":"cedula","identificacion":"123"}"#, 422)
                .contains("La cédula debe tener 10 dígitos"));
            let solo_identificacion = json!({"tipo_identificacion":"pasaporte","identificacion":identificacion});
            assert!(pedir("POST", alta_cliente, &sesion, &solo_identificacion.to_string(), 422)
                .contains("El nombre completo es obligatorio"));
            assert_eq!(db.exec_first::<u64,_>(
                "SELECT COUNT(*) FROM personas WHERE id_tipo_identificacion=3 AND identificacion=?", (&identificacion,)
            ).unwrap(), Some(0));
            let respuesta = pedir("POST", alta_cliente, &sesion, &cliente.to_string(), 200);
            let (id_cliente, persona, nombre, correo): (u64, u64, String, String) = db.exec_first(
                "SELECT c.id,p.id,p.nombre,p.email FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
                 WHERE c.id_empresa=? AND c.activo AND p.identificacion=?", (empresa, &identificacion)).unwrap().unwrap();
            assert!(respuesta.contains(&format!(r#""id":"{id_cliente}""#)) && respuesta.contains("Cliente de factura Prueba"));
            assert_eq!((nombre.as_str(), correo.as_str()), ("Cliente de factura", "factura@example.invalid"));
            let (observacion, perfil): (String, String) = db.exec_first(
                "SELECT p.observacion,CAST(c.perfil AS TEXT) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id=?",
                (id_cliente,)).unwrap().unwrap();
            assert_eq!(observacion, "Ficha administrativa");
            let perfil: serde_json::Value = serde_json::from_str(&perfil).unwrap();
            assert_eq!(perfil["zona"], "Norte");
            assert_eq!(perfil["contactos"][0]["nombre"], "Contacto adicional");
            let buscar_cliente = format!("/ventas/documentos/opciones/terceros?q={identificacion}");
            assert!(pedir("GET", &buscar_cliente, &sesion, "", 200).contains("Cliente de factura Prueba"));
            assert!(!pedir("GET", &buscar_cliente, &sesion_ajena, "", 200).contains(&identificacion));
            cliente["nombres"] = json!("Cambio que debe ignorarse");
            assert!(pedir("POST", alta_cliente, &sesion, &cliente.to_string(), 200).contains(&format!(r#""id":"{id_cliente}""#)));
            assert!(pedir("POST", alta_cliente, &sesion, &solo_identificacion.to_string(), 200)
                .contains(&format!(r#""id":"{id_cliente}""#)));
            assert!(pedir("POST", alta_cliente, &sesion_ajena, &solo_identificacion.to_string(), 200)
                .contains("Cliente de factura Prueba"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_clientes WHERE id_persona=?", (persona,)).unwrap(), Some(2));
            assert_eq!(db.exec_first::<String,_>("SELECT nombre FROM personas WHERE id=?", (persona,)).unwrap().as_deref(),
                Some("Cliente de factura"));
            db.exec_drop("UPDATE erp_clientes SET activo=FALSE WHERE id_empresa=? AND id=?", (empresa,id_cliente)).unwrap();
            pedir("POST", alta_cliente, &sesion, &solo_identificacion.to_string(), 409);
            for (directorio, tabla, prefijo) in [("clientes", "erp_clientes", "CLI"), ("proveedores", "erp_proveedores", "PRO")] {
                let url = format!("/{directorio}");
                let html = pedir("GET", &format!("{url}/create"), &sesion, "", 200);
                assert!(html.contains("Adjuntar documentos") && html.contains("data-ubicacion-ciudad"));
                let numero = format!("{prefijo}-FICHA-{empresa}");
                let datos = json!({"tipo_identificacion":"pasaporte","identificacion":numero,"primer_nombre":"Ficha de prueba","activo":"1",
                    "foto":{"nombre":"prueba.png","base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII="},
                    "adjuntos":[{"nombre":"anexo.pdf","base64":"JVBERi0xLjQKJSVFT0YK"}]});
                let mut invalido = datos.clone();
                invalido["id_ciudad"] = json!("999999999999");
                pedir("POST", &url, &sesion, &invalido.to_string(), 422);
                pedir("POST", &url, &sesion, &datos.to_string(), 201);
                let (id, documentos): (u64,String) = db.exec_first(format!(
                    "SELECT c.id,CAST(c.documentos AS TEXT) FROM {tabla} c JOIN personas p ON p.id=c.id_persona
                     WHERE c.id_empresa=? AND p.identificacion=?"), (empresa, &numero)).unwrap().unwrap();
                let documentos: serde_json::Value = serde_json::from_str(&documentos).unwrap();
                let archivo = documentos[0]["id"].as_str().unwrap();
                for ruta in [format!("{url}/{id}/foto"), format!("{url}/{id}/documentos/{archivo}")] {
                    pedir("GET", &ruta, &sesion, "", 200);
                    pedir("GET", &ruta, &sesion_ajena, "", 404);
                }
                assert!(pedir("GET", &format!("{url}/{id}/edit"), &sesion, "", 200).contains("anexo.pdf"));
            }
            let fecha_factura = crate::modulos::panel::infraestructura::fecha(&mut db).unwrap().0;
            let tarifas = format!("/ventas/documentos/opciones/tarifas?fecha={fecha_factura}");
            assert!(pedir("GET", &tarifas, &sesion, "", 200).contains(r#""0":0"#));
            let iva_invalido = "/ventas/documentos/opciones/tarifas?fecha=9999-12-31";
            pedir("GET", iva_invalido, &sesion, "", 422);
            let retencion = pedir("GET", "/ventas/retenciones/crear", &sesion, "", 200);
            assert!(retencion.contains("Total retenido") && retencion.contains("Detalle de retenciones"));
            for control in ["Importar XML", "Consultar SRI", "Resumen de compra", "Bodega de recepción"] {
                assert!(inicial.contains(control), "{control}");
            }
            let plantilla_xml = inicial.split_once("<template data-xml-fila>").unwrap().1.split_once("</template>").unwrap().0;
            assert!(plantilla_xml.contains("data-compra-crear-producto") && plantilla_xml.contains("data-xml-destino"));
            db.exec_drop("UPDATE inv_productos SET iva_codigo=4 WHERE id_empresa=? AND id=?",
                (empresa,id_producto)).unwrap();
            let catalogo_compra = "/compras/documentos/opciones/productos?q=Producto%20editado";
            let opciones = pedir("GET", catalogo_compra, &sesion, "", 200);
            assert!(opciones.contains("Producto editado") && opciones.contains(r#""tasa":15"#));
            assert!(!pedir("GET", catalogo_compra, &sesion_ajena, "", 200).contains("Producto editado"));
            pedir("POST", "/compras/documentos/importar-xml", &sesion, r#"{"clave_compra":"123"}"#, 422);
            let formulario_normal = inicial.split_once("data-compra-nativa").unwrap().1;
            let comprobante = formulario_normal.split_once("Proveedor y comprobante recibido").unwrap().1.split_once("</section>").unwrap().0;
            assert!(comprobante.contains("campos_personalizados[orden_cliente]"));
            assert!(comprobante.contains(r#"data-formulario-zona="cabecera""#));
            let formulario_compra = json!({"titulo":"Ampliación de compras", "lienzo":{"base":"compra","elementos":[
                {"tipo":"texto","etiqueta":"Orden del cliente","clave_dato":"orden_cliente","zona":"cabecera",
                 "ancho":4,"alto":80,"posicion":{"x":24,"y":10}},
                {"tipo":"opciones","etiqueta":"Artículo de referencia","clave_dato":"articulo","zona":"lineas", "consulta_sql":{
                    "sql":"SELECT id, nombre, codigo FROM productos ORDER BY nombre LIMIT 50", "valor":"id", "etiqueta":["nombre","codigo"], "buscar":true,
                    "completar":{"codigo_ref":"codigo"}}},
                {"tipo":"texto","etiqueta":"Código de referencia","clave_dato":"codigo_ref"}
            ]}});
            let mut ubicacion_invalida = formulario_compra.clone();
            ubicacion_invalida["lienzo"]["elementos"][0]["zona"] = json!("otra");
            pedir("POST", diseno, &sesion, &ubicacion_invalida.to_string(), 422);
            pedir("POST", diseno, &sesion, &formulario_compra.to_string(), 200);
            let plantilla_compra: u64 = db.exec_first("SELECT id FROM formularios_dinamicos WHERE titulo=? ORDER BY id DESC LIMIT 1", ("Ampliación de compras",)).unwrap().unwrap();
            pedir("GET", &compra_base, &sesion, "", 303);
            let borrador = format!("{diseno}/{plantilla_compra}");
            let listado_compras = pedir("GET", &format!("{diseno}?q=nueva+compra&tipo=predeterminado"), &sesion, "", 200);
            assert!(listado_compras.contains("Ampliación de compras") && !listado_compras.contains("/predeterminados/compra?"));
            assert_eq!(listado_compras.matches(&format!("{borrador}/editar?")).count(), 1);
            let filtros_compra = "q=nueva+compra&tipo=predeterminado";
            let vista_edicion = pedir("GET", &format!("{borrador}/editar?{filtros_compra}"), &sesion, "", 200);
            let q = "%6E%75%65%76%61%20%63%6F%6D%70%72%61";
            assert!(vista_edicion.contains(&format!("{diseno}?q={q}&amp;tipo=predeterminado")));
            assert!(vista_edicion.contains("Ampliación de compras") && vista_edicion.contains("Revisión 1"));
            pedir("GET", &format!("{borrador}/editar"), &sesion_ajena, "", 404);
            let buscar = format!("{borrador}/opciones/1?q=Producto%20editado");
            assert!(pedir("GET", &buscar, &sesion, "", 200).contains("Producto editado"));
            pedir("GET", &buscar, &sesion_ajena, "", 404);
            let probar = |id: String| json!({"revision":1,"respuestas":["OC-DEMO",id,"Código enviado por el navegador"]}).to_string();
            pedir("POST", &format!("{borrador}/sandbox"), &sesion, &probar("99999999".into()), 422);
            pedir("POST", &format!("{borrador}/sandbox"), &sesion, &probar(id_producto.to_string()), 200);
            let sandbox_listo = pedir("GET", &format!("{borrador}/sandbox?{filtros_compra}"), &sesion, "", 200);
            assert!(sandbox_listo.contains(&format!("{borrador}/publicar?q={q}&amp;tipo=predeterminado")));
            assert!(pedir("GET", &format!("{diseno}?estado=listo&tipo=predeterminado"), &sesion, "", 200).contains("Ampliación de compras"));
            assert!(!pedir("GET", alta, &sesion, "", 200).contains("Artículo de referencia"));
            let publicada = pedir("POST", &format!("{borrador}/publicar?{filtros_compra}"), &sesion, "revision=1", 303);
            assert!(publicada.contains(&format!("{diseno}?q={q}&tipo=predeterminado&publicado=1")));
            let publicada = pedir("GET", alta, &sesion, "", 200);
            let formulario_normal = publicada.split_once("data-compra-nativa").unwrap().1;
            let comprobante = formulario_normal.split_once("Proveedor y comprobante recibido").unwrap().1.split_once("</section>").unwrap().0;
            assert!(comprobante.contains("--fd-columnas:4;--fd-alto-objeto:80px;min-height:80px;--fd-pos-x:24px;--fd-pos-y:10px"));
            assert!(formulario_normal.split_once("Productos y servicios").unwrap().1.contains("Artículo de referencia"));
            assert_eq!(formulario_normal.matches(r#"name="revision_campos""#).count(), 1);
            assert!(!pedir("GET", alta, &sesion_ajena, "", 200).contains("Artículo de referencia"));
            let revision: u64 = db.exec_first("SELECT id FROM formularios_versiones WHERE id_formulario=?", (plantilla_compra,)).unwrap().unwrap();
            let buscar = format!("{compra_base}/opciones/1?revision={revision}&q=Producto%20editado");
            let opciones = pedir("GET", &buscar, &sesion, "", 200);
            assert!(opciones.contains("Producto editado | PRODUCTO-PRUEBA-"));
            pedir("GET", &buscar, &sesion_ajena, "", 409);
            pedir("GET", &format!("/formularios-dinamicos/{plantilla_compra}"), &sesion, "", 404);
            let lienzo: String = formulario_compra["lienzo"].to_string()
                .bytes().map(|byte| format!("%{byte:02X}")).collect();
            let cambio = format!("revision=1&titulo=Compra+con+referencia&lienzo={lienzo}");
            let guardado = pedir("POST", &format!("{borrador}?{filtros_compra}"), &sesion, &cambio, 303);
            assert!(guardado.contains(&format!("{borrador}/editar?q={q}&tipo=predeterminado&guardado=1")));
            let guardado: (u64, Option<u64>) = db.exec_first("SELECT f.revision, MAX(v.revision)
                FROM formularios_dinamicos f JOIN formularios_versiones v ON v.id_formulario=f.id
                WHERE f.id=? AND f.id_empresa=? GROUP BY f.revision", (plantilla_compra, empresa)).unwrap().unwrap();
            assert_eq!(guardado, (2, Some(1)));
            let titulo_anterior = pedir("GET", &format!("{diseno}?q=ampliacion&estado=borrador"), &sesion, "", 200);
            assert!(titulo_anterior.contains("Compra con referencia") && titulo_anterior.contains("Revisión 2"));
            let sin_campos = json!({"revision":2,"titulo":"Compra con referencia",
                "lienzo":{"base":"compra","elementos":[]}});
            pedir("POST", &borrador, &sesion, &sin_campos.to_string(), 200);
            assert!(pedir("GET", &format!("{borrador}/sandbox"), &sesion, "", 200)
                .contains("Esta revisión no incluye componentes adicionales"));
            assert!(pedir("GET", alta, &sesion, "", 200).contains("Artículo de referencia"));
            pedir("POST", &format!("{borrador}/sandbox"), &sesion, "revision=3", 303);
            pedir("POST", &format!("{borrador}/publicar"), &sesion, "revision=3", 303);
            let compra_sin_extension = pedir("GET", alta, &sesion, "", 200);
            assert!(!compra_sin_extension.contains("campos_personalizados[") && !compra_sin_extension.contains("Artículo de referencia"));
            assert!(compra_sin_extension.contains("Registrar compra") && compra_sin_extension.contains(r#"name="revision_campos""#));
            pedir("POST", diseno, &sesion, r#"{"titulo":"Formulario sin campos","lienzo":{"elementos":[]}}"#, 422);
            db.exec_drop("INSERT INTO formularios_dinamicos (id_empresa,titulo,campos)
                SELECT ?, CONCAT('Listado de prueba ', LPAD(n::text, 2, '0')), '[]'::json FROM generate_series(1,22) n", (empresa,)).unwrap();
            let pagina = format!("{diseno}?q=listado+de+prueba&tipo=personalizado");
            let primera = pedir("GET", &pagina, &sesion, "", 200);
            let segunda_pagina = pedir("GET", &format!("{pagina}&pagina=1"), &sesion, "", 200);
            assert!(primera.contains("Listado de prueba 20") && !primera.contains("Listado de prueba 21"));
            assert!(segunda_pagina.contains("Listado de prueba 21") && !segunda_pagina.contains("Listado de prueba 20"));
            let unidad = crate::modulos::empresas::insertar_id(&mut db,
                "INSERT INTO inv_unidades (id_empresa,codigo,nombre,activo) VALUES (?,'UNI-DIS','Unidad de prueba del diseñador',TRUE)", (empresa,)).unwrap();
            let esquema_producto = json!({"titulo":"Producto desde diseñador", "lienzo":{
                "operacion":"crear_producto", "elementos":[
                    {"tipo":"texto","etiqueta":"Código","vinculo":"productos.codigo"},
                    {"tipo":"texto","etiqueta":"Producto","vinculo":"productos.nombre"},
                    {"tipo":"opciones","etiqueta":"Unidad","vinculo":"productos.unidad"}
                ]
            }});
            pedir("POST", diseno, &sesion, &esquema_producto.to_string(), 200);
            let registro: u64 = db.exec_first("SELECT id FROM formularios_dinamicos WHERE titulo=? ORDER BY id DESC LIMIT 1",
                ("Producto desde diseñador",)).unwrap().unwrap();
            let ficha_diseno = format!("{diseno}/{registro}");
            let codigo_diseno = format!("DISENO-{empresa}");
            let respuestas = json!({"revision":1, "clave":"abcdef1234567890".repeat(4),
                "respuestas":[codigo_diseno,"Producto guardado por el diseñador",unidad.to_string()]});
            assert!(pedir("GET", &format!("{ficha_diseno}/sandbox"), &sesion, "", 200).contains("Unidad de prueba del diseñador"));
            pedir("POST", &format!("{ficha_diseno}/sandbox"), &sesion, &respuestas.to_string(), 200);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_productos WHERE id_empresa=? AND codigo=?", (empresa, &codigo_diseno)).unwrap(), Some(0));
            pedir("POST", &format!("{ficha_diseno}/publicar"), &sesion, r#"{"revision":1}"#, 200);
            pedir("POST", &format!("/formularios-dinamicos/{registro}"), &sesion, &respuestas.to_string(), 200);
            assert_eq!(db.exec_first::<u64,_>("SELECT id_unidad FROM inv_productos WHERE id_empresa=? AND codigo=?", (empresa, &codigo_diseno)).unwrap(), Some(unidad));
            let emitir = |db: &mut Conexion, valor: &str, habilidad| {
                let hash = format!("{:x}", Sha256::digest(valor));
                let id = crate::modulos::empresas::insertar_id(db, "INSERT INTO personal_access_tokens
                    (tokenable_type,tokenable_id,name,token,abilities,id_empresa) VALUES (?,?,?,?,?,?)",
                    (r"App\Models\User", propio, "Prueba de productos", hash, habilidad, empresa)).unwrap();
                format!("Bearer {id}|{valor}")
            };
            let sufijo = format!("{}-{}", std::process::id(), empresa);
            let solo_lectura_api = emitir(&mut db, &format!("lectura-{sufijo}"), r#"["inventarios:leer"]"#);
            let escribir_api = emitir(&mut db, &format!("escritura-{sufijo}"), r#"["inventarios:escribir"]"#);
            let api = "/api/v1/inventarios/productos";
            assert!(pedir("GET", &format!("{api}?q=Producto%20editado"), &solo_lectura_api, "", 200).contains("Producto editado"));
            pedir("GET", api, &escribir_api, "", 403);
            let producto = json!({"codigo":format!("API-{empresa}"),"nombre":"Producto API", "unidad":"Unidad"});
            pedir("POST", api, &solo_lectura_api, &producto.to_string(), 403);
            assert!(pedir("POST", api, &escribir_api, &producto.to_string(), 201).contains("Producto API"));
            let importaciones = format!("{api}/importaciones");
            let carga = format!("--prueba-inventario\r\nContent-Disposition: form-data; name=\"archivo\"; filename=\"productos.csv\"\r\nContent-Type: text/csv\r\n\r\ncodigo;nombre;unidad;IVA\r\nIMPORTADO-{empresa};Producto desde CSV;Unidad;No\r\n\r\n--prueba-inventario--\r\n");
            pedir("POST", &importaciones, &solo_lectura_api, &carga, 403);
            let recibida = pedir("POST", &importaciones, &escribir_api, &carga, 202);
            let (_, json) = recibida.split_once("\r\n\r\n").unwrap();
            let id = serde_json::from_str::<serde_json::Value>(json).unwrap()["data"]["id"].as_str().unwrap().to_owned();
            let ruta_importacion = format!("{importaciones}/{id}");
            for _ in 0..30 {
                let (estado, error): (String, Option<String>) = db.exec_first("SELECT estado,error FROM inv_importaciones WHERE id=? AND id_empresa=?", (&id, empresa)).unwrap().unwrap();
                if estado == "por_confirmar" { break; }
                assert_ne!(estado, "fallida", "{error:?}");
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(pedir("GET", &ruta_importacion, &solo_lectura_api, "", 200).contains("por_confirmar"));
            pedir("POST", &format!("{ruta_importacion}/confirmar"), &escribir_api, "{}", 202);
            for _ in 0..40 {
                let (estado, error): (String, Option<String>) = db.exec_first("SELECT estado,error FROM inv_importaciones WHERE id=? AND id_empresa=?", (&id, empresa)).unwrap().unwrap();
                if estado == "completada" { break; }
                assert_ne!(estado, "fallida", "{error:?}");
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(pedir("GET", &ruta_importacion, &solo_lectura_api, "", 200).contains("completada"));
            let usuarios = "/configuraciones/usuarios";
            let correo = |db: &mut Conexion, id| db.exec_first::<String,_>("SELECT email FROM users WHERE id = ?", (id,))
                .unwrap().unwrap().replace('@', "%40");
            let lector_ficha = format!("{usuarios}/{lector}");
            let lector_email = correo(&mut db, lector);
            pedir("PUT", &lector_ficha, &sesion, &format!("name=Lector&email={lector_email}&activo=0"), 303);
            assert_eq!(db.exec_first::<bool,_>("SELECT activo FROM users WHERE id = ?", (lector,)).unwrap(), Some(false));
            let editar = format!("{lector_ficha}/editar");
            let inactivo = pedir("GET", &editar, &sesion, "", 200);
            assert!(inactivo.contains(r#"name="activo" value="1">"#));
            pedir("PUT", &lector_ficha, &sesion, &format!("name=Lector&email={lector_email}&activo=0&activo=1"), 303);
            assert_eq!(db.exec_first::<bool,_>("SELECT activo FROM users WHERE id = ?", (lector,)).unwrap(), Some(true));
            assert!(pedir("GET", &editar, &sesion, "", 200).contains(r#"name="activo" value="1" checked"#));
            let propia = format!("{usuarios}/{propio}");
            let estado_propio = pedir("GET", &format!("{propia}/editar"), &sesion, "", 200);
            assert!(estado_propio.contains(r#"role="switch" aria-label="Activo" disabled"#));
            let propio_email = correo(&mut db, propio);
            pedir("PUT", &propia, &sesion, &format!("name=Admin&email={propio_email}&activo=0"), 422);
            assert_eq!(db.exec_first::<bool,_>("SELECT activo FROM users WHERE id = ?", (propio,)).unwrap(), Some(true));

            let foto = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jrXkAAAAASUVORK5CYII=";
            let formulario_foto = |imagen| json!({"_method":"PUT", "name":"Admin",
                "email":propio_email.replace("%40","@"),"foto":{"nombre":"foto.png","base64":imagen}}).to_string();
            assert!(pedir("GET", &format!("{propia}/editar"), &sesion, "", 200).contains("Foto del usuario"));
            pedir("POST", &propia, &sesion, &formulario_foto("YXJjaGl2byBpbnZhbGlkbw=="), 422);
            let ruta_archivo = |db: &mut Conexion| db.exec_first::<String,_>("SELECT foto FROM users WHERE id = ?",(propio,)).unwrap().unwrap();
            let respuesta = pedir("POST", &propia, &sesion, &formulario_foto(foto), 200);
            assert!(respuesta.contains("avatarActualizado") && respuesta.contains("/cuenta/foto?v="));
            let primera = ruta_archivo(&mut db);
            assert!(archivos.join(&primera).is_file());
            let foto_url = format!("{propia}/foto");
            assert!(pedir("GET", &foto_url, &sesion, "", 200).contains("content-type: image/png"));
            pedir("GET", &foto_url, &sesion_ajena, "", 404);
            assert!(pedir("GET", "/cuenta/foto", &sesion, "", 200).contains("content-type: image/png"));
            assert!(pedir("GET", &format!("{propia}/editar"), &sesion, "", 200).contains("Cambiar fotografía"));
            pedir("POST", &propia, &sesion, &formulario_foto(foto), 200);
            let segunda = ruta_archivo(&mut db);
            assert_ne!(primera, segunda);
            assert!(!archivos.join(primera).exists() && archivos.join(segunda).is_file());
            let sucursal: u64 = db.exec_first("SELECT id FROM erp_sucursales WHERE id_empresa=? AND codigo='PRINCIPAL'", (empresa,)).unwrap().unwrap();
            let bodega: u64 = db.exec_first("INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre,activo)
                VALUES (?,?,'PRINCIPAL','Bodega principal de prueba',TRUE) RETURNING id", (empresa,sucursal)).unwrap().unwrap();
            for seccion in ["existencias", "kardex", "reportes", "ajustes", "movimientos"] {
                let ruta = format!("/inventarios/{seccion}");
                let lista = pedir("GET",&format!("{ruta}?id_producto={id_producto}"),&sesion,"",200);
                assert!(lista.contains(&format!("{ruta}/opciones/productos")) && lista.contains("Producto editado"));
                let buscar = format!("{ruta}/opciones/productos?q=Producto%20editado");
                assert!(pedir("GET",&buscar,&sesion,"",200).contains("Producto editado"));
                assert!(!pedir("GET",&buscar,&sesion_ajena,"",200).contains("Producto editado"));
                assert!(pedir("GET",&format!("{ruta}/opciones/bodegas?q=PRINCIPAL"),&sesion,"",200).contains("PRINCIPAL"));
            }
            let proveedor: u64 = db.exec_first("SELECT id FROM erp_proveedores WHERE id_empresa=? AND identificacion=?",
                (empresa,format!("PRO-FICHA-{empresa}"))).unwrap().unwrap();
            let (antigua,corte): (String,String) = db.exec_first("SELECT CAST(CAST(? AS DATE)-40 AS TEXT),CAST(CAST(? AS DATE)-1 AS TEXT)",
                (&fecha_factura,&fecha_factura)).unwrap().unwrap();
            let insertar = |db: &mut Conexion, codigo, clase, efectivo| db.exec_first::<u64,_>(
                "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar,efectivo) VALUES (?,?,?,?,TRUE,?) RETURNING id",
                (empresa,codigo,codigo,clase,efectivo)).unwrap().unwrap();
            let por_pagar = insertar(&mut db,"PRO-POR-PAGAR","pasivo",false);
            let efectivo = insertar(&mut db,"PRO-EFECTIVO","activo",true);
            let gasto = insertar(&mut db,"PRO-GASTO","gasto",false);
            let periodo: u64 = db.exec_first("INSERT INTO co_periodos (id_empresa,nombre,desde,hasta)
                VALUES (?,'Cartera de prueba','2001-01-01','2099-12-31') RETURNING id",(empresa,)).unwrap().unwrap();
            let compra: u64 = db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,
                fecha,subtotal,impuesto,total,datos_factura) VALUES (?,?,'compras','documentos','PRO-CARTERA',?,'Proveedor sintético',?,10000,0,10000,?) RETURNING id",
                (empresa,sucursal,proveedor,&antigua,r#"{"plazo_dias":0}"#)).unwrap().unwrap();
            let compra_actual: u64 = db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,
                fecha,subtotal,impuesto,total) VALUES (?,?,'compras','documentos','PRO-DETALLE',?,'Proveedor sintético',?,10000,0,10000) RETURNING id",
                (empresa,sucursal,proveedor,&fecha_factura)).unwrap().unwrap();
            let entrada: u64 = db.exec_first("INSERT INTO inv_operaciones (id_empresa,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,huella,created_at)
                VALUES (?,?,?,'entrada',1000,500000,'Compra de prueba','prueba',CURRENT_TIMESTAMP) RETURNING id",
                (empresa,id_producto,bodega)).unwrap().unwrap();
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_operacion,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (?,?,?,?,'Línea de inventario',1000,500000,0,5000,0,5000),
                (?,?,NULL,NULL,'Línea de gasto',1000,500000,0,5000,0,5000)",
                (empresa,compra_actual,id_producto,entrada,empresa,compra_actual)).unwrap();
            let asiento: u64 = db.exec_first("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen)
                VALUES (?,?,1001,?,'Compra de prueba',10000,'comercial.documento',?) RETURNING id",
                (empresa,periodo,&antigua,compra)).unwrap().unwrap();
            db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,10000,0),(?,?,?,0,10000)",
                (empresa,asiento,gasto,empresa,asiento,por_pagar)).unwrap();
            let banco: u64 = db.exec_first("INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo)
                VALUES (?,?,'PRO-BANCO','Banco de proveedores','banco','USD',12000) RETURNING id",(empresa,sucursal)).unwrap().unwrap();
            db.exec_drop("INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,?,?)
                ON CONFLICT (id_empresa) DO UPDATE SET activa=TRUE,fecha_inicio=EXCLUDED.fecha_inicio,reglas=EXCLUDED.reglas,tesoreria=EXCLUDED.tesoreria",
                (empresa,&antigua,json!({"proveedores":por_pagar}).to_string(),json!({banco.to_string():efectivo}).to_string())).unwrap();
            let cartera = "/proveedores/reportes/cuentas-por-pagar?q=PRO-CARTERA";
            let pago = format!("/proveedores/pagos/{compra}");
            let estado_proveedor = format!("/proveedores/{proveedor}/estado-de-cuenta");
            let compras_proveedor = format!("/proveedores/{proveedor}/compras");
            for ruta in ["/proveedores", &format!("/proveedores/{proveedor}")] {
                let directorio = pedir("GET",ruta,&sesion,"",200);
                assert!(directorio.contains(&estado_proveedor) && directorio.contains(&compras_proveedor));
            }
            let estado = pedir("GET",&estado_proveedor,&sesion,"",200);
            assert!(estado.contains("PRO-CARTERA") && estado.contains("USD 100.00"));
            assert!(estado.contains("Solo con deuda") && estado.contains("Pendiente") && estado.contains("Vencida"));
            assert!(estado.contains("Compras sin contabilizar al corte: 1 por USD 100.00"));
            assert!(!estado.contains("PRO-DETALLE"));
            let lista = pedir("GET","/compras/documentos?q=PRO-DETALLE",&sesion,"",200);
            assert!(lista.contains(&estado_proveedor) && lista.contains("Sin contabilizar"));
            assert!(!lista.contains(&format!("/proveedores/pagos/{compra_actual}/crear")));
            let ruta_detalle = format!("/compras/documentos/{compra_actual}");
            let historial = pedir("GET",&compras_proveedor,&sesion,"",200);
            assert!(historial.contains("PRO-DETALLE") && historial.contains(&ruta_detalle));
            assert!(historial.contains("Estado de pago") && historial.contains("Sin contabilizar"));
            let detalle = pedir("GET",&ruta_detalle,&sesion,"",200);
            assert!(detalle.contains("Estado de pago") && detalle.contains("Sin contabilizar"));
            for texto in ["Inventario · Entrada registrada", "Bodega principal de prueba", "Gasto · Sin producto vinculado", "Ver Kárdex"] {
                assert!(detalle.contains(texto), "{texto}");
            }
            for ruta in [&estado_proveedor, &compras_proveedor, &ruta_detalle] {
                pedir("GET",ruta,&sesion_ajena,"",404);
                pedir("GET",ruta,&solo_lectura,"",403);
            }
            assert!(pedir("GET",cartera,&sesion,"",200).contains("USD 100.00"));
            assert!(pedir("GET",cartera,&sesion,"",200).contains(&estado_proveedor));
            assert!(pedir("GET","/proveedores/reportes/saldos-por-proveedor?q=PRO-CARTERA",&sesion,"",200).contains(&estado_proveedor));
            assert!(pedir("GET","/proveedores/reportes/pagos-vencidos?q=PRO-CARTERA",&sesion,"",200).contains("PRO-CARTERA"));
            assert!(pedir("GET","/proveedores/reportes/saldos-por-proveedor?q=PRO-CARTERA",&sesion,"",200).contains("Ficha de prueba"));
            assert!(pedir("GET","/proveedores/reportes/antiguedad-de-saldos?q=PRO-CARTERA",&sesion,"",200).contains("31–60 días"));
            assert!(!pedir("GET",cartera,&sesion_ajena,"",200).contains("<td>PRO-CARTERA</td>"));
            pedir("GET",cartera,&solo_lectura,"",403);
            assert!(pedir("GET",&format!("{pago}/crear"),&sesion,"",200).contains("Confirmar pago"));
            pedir("GET",&format!("{pago}/crear"),&sesion_ajena,"",404);
            let datos_pago = |importe| json!({"id_cuenta":banco,"fecha":fecha_factura,"referencia":"Pago de prueba","importe":importe,
                "clave_operacion":"f6e932df-7ca1-4c36-9aa3-11a35108b53a"}).to_string();
            pedir("POST",&pago,&sesion,&datos_pago("125.00"),422);
            pedir("POST",&pago,&sesion,&datos_pago("35.00"),201);
            pedir("POST",&pago,&sesion,&datos_pago("35.00"),200);
            pedir("POST",&pago,&sesion,&datos_pago("34.00"),409);
            assert!(pedir("GET",cartera,&sesion,"",200).contains("USD 65.00"));
            let estado = pedir("GET",&estado_proveedor,&sesion,"",200);
            assert!(estado.contains("USD 65.00") && estado.contains("USD 35.00"));
            let deuda = pedir("GET",&format!("{estado_proveedor}?pendientes=1"),&sesion,"",200);
            assert!(deuda.contains("Pago parcial") && deuda.contains("Vencida") && deuda.contains("PRO-CARTERA"));
            assert!(deuda.contains("Ver pagos (1)") && deuda.contains("Pago de prueba") && deuda.contains("/contabilidad/asientos/"));
            let historico = pedir("GET",&format!("{estado_proveedor}?corte={corte}"),&sesion,"",200);
            assert!(!historico.contains("Pago parcial") && !historico.contains(&format!("{pago}/crear")));
            assert!(pedir("GET",&format!("{cartera}&corte={corte}"),&sesion,"",200).contains("USD 100.00"));
            let (operacion,saldo): (u64,u64) = db.exec_first("SELECT o.id,c.saldo FROM cb_operaciones o JOIN cb_cuentas c
                ON c.id_empresa=o.id_empresa AND c.codigo='PRO-BANCO' WHERE o.id_empresa=? AND o.id_factura_compra=?",
                (empresa,compra)).unwrap().unwrap();
            assert_eq!(saldo,8500);
            let lineas: Vec<(u64,u64,u64)> = db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id=l.id_asiento
                WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND a.id_origen=? ORDER BY l.debe DESC",(empresa,operacion)).unwrap();
            assert_eq!(lineas,vec![(por_pagar,3500,0),(efectivo,0,3500)]);
            let comprobantes = "/proveedores/documentos/comprobantes-de-pago";
            let recibo = pedir("GET",comprobantes,&sesion,"",200);
            assert!(recibo.contains("PRO-CARTERA") && recibo.contains("Registrado"));
            // Simula un egreso anterior sin vínculo contable en la base de pruebas.
            let asiento_pago: u64 = db.exec_first("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='tesoreria.operacion' AND id_origen=?",
                (empresa,operacion)).unwrap().unwrap();
            db.exec_drop("UPDATE co_asientos SET id_origen=NULL WHERE id_empresa=? AND id=?",(empresa,asiento_pago)).unwrap();
            pedir("POST",&format!("/caja-bancos/movimientos/{operacion}/revertir"),&sesion,r#"{"motivo":"Prueba sin asiento"}"#,409);
            assert_eq!(db.exec_first::<u64,_>("SELECT saldo FROM cb_cuentas WHERE id_empresa=? AND id=?",(empresa,banco)).unwrap(),Some(saldo));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_operaciones WHERE id_empresa=? AND id_reversa_de=?",(empresa,operacion)).unwrap(),Some(0));
            db.exec_drop("UPDATE co_asientos SET id_origen=? WHERE id_empresa=? AND id=?",(operacion,empresa,asiento_pago)).unwrap();
            pedir("POST",&format!("/caja-bancos/movimientos/{operacion}/revertir"),&sesion,r#"{"motivo":"Comprobación de reversión"}"#,200);
            assert!(pedir("GET",comprobantes,&sesion,"",200).contains("Revertido"));
            assert!(pedir("GET",cartera,&sesion,"",200).contains("USD 100.00"));
            let tras_reversion = pedir("GET",&estado_proveedor,&sesion,"",200);
            assert!(tras_reversion.contains("Reversión #") && tras_reversion.contains("Comprobación de reversión"));
            let inversas: Vec<(u64,u64,u64)> = db.exec(
                "SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_asientos r ON r.id_reversa_de=a.id AND r.id_empresa=a.id_empresa
                 JOIN co_lineas l ON l.id_asiento=r.id AND l.id_empresa=r.id_empresa WHERE a.id_empresa=? AND a.origen='tesoreria.operacion'
                 AND a.id_origen=? ORDER BY l.debe DESC",(empresa,operacion)).unwrap();
            assert_eq!(inversas,vec![(efectivo,3500,0),(por_pagar,0,3500)]);

            let impuesto_compras = insertar(&mut db, "PRO-IVA-COMP", "activo", false);
            let inventario_compra = insertar(&mut db, "PRO-INV-COMP", "activo", false);
            db.exec_drop("UPDATE co_integraciones SET activa=FALSE,reglas=? WHERE id_empresa=?",
                (json!({"proveedores":por_pagar,"compras":gasto,"impuesto_compras":impuesto_compras,"inventario":inventario_compra}).to_string(),empresa)).unwrap();
            let generar = format!("{ruta_detalle}/contabilizar");
            pedir("POST",&generar,&sesion,"{}",422);
            pedir("POST",&generar,&sesion_ajena,"{}",404);
            pedir("POST",&generar,&solo_lectura,"{}",403);
            let manual = json!({"numero":"PRO-ASIENTO-MANUAL","fecha":fecha_factura,"id_tercero":proveedor,"forma_pago":"20",
                "lineas":[{"descripcion":"Compra de prueba","cantidad":"1","precio":"10.00","tasa":"15"}]}).to_string();
            let ruc: String = db.exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (empresa,)).unwrap().unwrap();
            let identidad = aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision {
                fecha: &fecha_factura, tipo: aitrol::fiscal::TipoDocumento::Factura, ruc: "1792049504001",
                ambiente: 1, establecimiento: "001", punto_emision: "002", secuencial: 77, codigo_numerico: 12345678,
            }).unwrap();
            let fecha_xml = format!("{}/{}/{}", &fecha_factura[8..10], &fecha_factura[5..7], &fecha_factura[..4]);
            let xml = crate::modulos::comercial::comprobante_xml_prueba()
                .replace("1501202601179204950400110010020000000771234567817", &identidad.clave_acceso)
                .replace("15/01/2026",&fecha_xml).replace("1000000000001",&ruc);
            let importada = json!({"xml_compra":xml,"productos":[null]}).to_string();
            let compras = "/compras/documentos";
            assert!(pedir("POST","/compras/documentos/importar-xml",&sesion,&importada,200).contains("26.88"));
            let excedida = importada.replace("12.500000", "100001.123456");
            let vista = pedir("POST","/compras/documentos/importar-xml",&sesion,&excedida,200);
            let datos: serde_json::Value = serde_json::from_str(vista.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(datos["data"]["solo_consulta"], true);
            assert_eq!(datos["data"]["lineas"][0]["precio"], "100001.123456");
            assert_eq!(datos["data"]["total"], "26.88");
            pedir("POST","/compras/documentos/importar-xml",&sesion_ajena,&excedida,422);
            pedir("POST","/compras/documentos/importar-xml",&solo_lectura,&excedida,403);
            assert!(pedir("POST",compras,&sesion,&excedida,422).contains("precio unitario"));
            for datos in [&manual,&importada] {
                assert!(pedir("POST",compras,&sesion,datos,422).contains("Activa la contabilización automática"));
            }
            let numeros = (empresa, "PRO-ASIENTO-MANUAL", identidad.numero.as_str());
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND numero IN (?,?)",numeros).unwrap(),Some(0));
            db.exec_drop("UPDATE co_integraciones SET activa=TRUE WHERE id_empresa=?", (empresa,)).unwrap();
            for _ in 0..2 { pedir("POST",&generar,&sesion,"{}",200); }
            let partidas: Vec<(u64,u64,u64)> = db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id=l.id_asiento
                WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id_cuenta",(empresa,compra_actual)).unwrap();
            assert_eq!(partidas.len(),3);
            assert!(partidas.contains(&(inventario_compra,5000,0)) && partidas.contains(&(gasto,5000,0)) && partidas.contains(&(por_pagar,0,10000)));
            let lista = "/compras/documentos?q=PRO-DETALLE";
            let pago_actual = format!("/proveedores/pagos/{compra_actual}");
            assert!(pedir("GET",lista,&sesion,"",200).contains(&format!("{pago_actual}/crear")));
            let liquidar = json!({"id_cuenta":banco,"fecha":fecha_factura,"importe":"100.00","referencia":"Pago completo de prueba",
                "clave_operacion":"e7b55d39-dcb7-44ca-9f67-f1fb9fbe4b6d"}).to_string();
            pedir("POST",&pago_actual,&sesion,&liquidar,201);
            pedir("POST",&pago_actual,&sesion,&liquidar,200);
            let pagada = pedir("GET",lista,&sesion,"",200);
            assert!(pagada.contains("Pagada") && !pagada.contains(&format!("{pago_actual}/crear")));
            let traza = pedir("GET",&format!("{ruta_detalle}/trazabilidad"),&sesion,"",200);
            for dato in ["Pagos y reversiones","Pago completo de prueba","Pagada","Ver movimiento","Asiento N.º"] {
                assert!(traza.contains(dato),"{dato}");
            }
            assert!(!pedir("GET",&format!("{estado_proveedor}?pendientes=1"),&sesion,"",200).contains("PRO-DETALLE"));
            for datos in [&manual,&importada] {
                let respuesta = pedir("POST",compras,&sesion,datos,201);
                let (_, cuerpo) = respuesta.split_once("\r\n\r\n").unwrap();
                let datos: serde_json::Value = serde_json::from_str(cuerpo).unwrap();
                let id = datos["data"]["id"].as_u64().unwrap();
                let asientos: Vec<u64> = db.exec("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?", (empresa,id)).unwrap();
                assert_eq!(asientos, vec![datos["data"]["id_asiento"].as_u64().unwrap()]);
            }

            let cert_prueba = r#"
                $config = tempnam(sys_get_temp_dir(), 'aitrol-sri-');
                $estado_aleatorio = tempnam(sys_get_temp_dir(), 'aitrol-rand-');
                file_put_contents($config, 'RANDFILE = "'.str_replace(chr(92), '/', $estado_aleatorio).'"'."\n[req]\ndistinguished_name = dn\n[dn]\n");
                try {
                    $opciones = ['config' => $config, 'private_key_type' => OPENSSL_KEYTYPE_RSA, 'private_key_bits' => 2048];
                    $llave = openssl_pkey_new($opciones);
                    $csr = openssl_csr_new(['commonName' => 'Certificado de prueba'], $llave, $opciones);
                    $cert = openssl_csr_sign($csr, null, $llave, 2, $opciones, 42);
                    if (! openssl_pkcs12_export($cert, $p12, $llave, 'prueba-fiscal')) { exit(1); }
                    echo base64_encode($p12);
                } finally { unlink($config); unlink($estado_aleatorio); }
            "#;
            let php = std::env::var_os("AITROL_PHP").unwrap_or_else(|| "php".into());
            let p12 = std::process::Command::new(php).args(["-d","display_errors=stderr","-r",cert_prueba]).output().unwrap();
            assert!(p12.status.success(), "No se pudo crear el certificado de prueba");
            let p12 = String::from_utf8(p12.stdout).unwrap();
            let empresa_url = format!("/configuraciones/empresas/{empresa}");
            let razon: String = db.exec_first("SELECT razon_social FROM erp_empresas WHERE id=?", (empresa,)).unwrap().unwrap();
            let ruc = format!("{empresa:010}001");
            let datos_cert = |clave| json!({"ruc":ruc,"razon_social":razon,"clave_firma":clave,
                "firma":{"nombre":"prueba.p12","base64":p12}}).to_string();
            pedir("PUT",&empresa_url,&sesion,&datos_cert("incorrecta"),422);
            pedir("PUT",&empresa_url,&sesion,&datos_cert("prueba-fiscal"),200);
            let cifrado: String = db.exec_first("SELECT certificado_cifrado FROM erp_identidad_empresas WHERE id_empresa=?",(empresa,)).unwrap().unwrap();
            assert!(!cifrado.contains("prueba-fiscal") && cifrado != p12);
            let identidad = aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision {
                fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::Factura,ruc:&ruc,
                ambiente:1,establecimiento:"001",punto_emision:"002",secuencial:78,codigo_numerico:12345678,
            }).unwrap();
            let fiscal = json!({"clave_acceso":identidad.clave_acceso,"ambiente":"1","tipo_emision":"1",
                "emisor":{"ruc":ruc,"razon_social":razon,"direccion":"Matriz"},
                "cliente":{"nombre":"Comprador","identificacion":"0912345678","tipo_sri":"05"},"forma_pago":"20",
                "lineas":[{"iva_codigo":4,"descuento":0,"codigo_producto":"PRUEBA"}]}).to_string();
            let factura: u64 = db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura)
                VALUES (?,?,'ventas','documentos',?,'Comprador',?,1000,150,1150,?) RETURNING id",
                (empresa,sucursal,&identidad.numero,&fecha_factura,&fiscal)).unwrap().unwrap();
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (?,?,'Servicio de prueba',1000,100000,1500,1000,150,1150)",(empresa,factura)).unwrap();
            let bandeja = "/tributario/comprobantes-electronicos";
            let documento = format!("{bandeja}/facturas/{factura}");
            assert!(pedir("GET",bandeja,&sesion,"",200).contains(&identidad.numero));
            pedir("GET",&documento,&sesion_ajena,"",404);
            let detalle = pedir("GET",&documento,&sesion,"",200);
            assert!(detalle.contains("Firmar XML") && detalle.contains("data-ajax-action"));
            assert!(!detalle.contains("Descargar PDF") && !detalle.contains("Descargar XML"));
            pedir("GET",&format!("/ventas/documentos/{factura}/sri/pdf"),&sesion,"",404);
            let firmar = format!("{documento}/accion/firmar");
            db.exec_drop("UPDATE erp_identidad_empresas SET certificado_cifrado=NULL WHERE id_empresa=?", (empresa,)).unwrap();
            let error = pedir("POST",&firmar,&sesion,"",422);
            assert!(error.contains("Historial SRI") && error.contains(r#"role="alert""#));
            assert!(error.contains("Sube el certificado PKCS#12 vigente") && error.contains(&identidad.numero));
            let error_json = pedir("POST",&firmar,&sesion,"{}",422);
            assert!(error_json.contains(r#""firma""#) && error_json.contains("Sube el certificado PKCS#12 vigente"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",(empresa,factura)).unwrap(),Some(0));
            db.exec_drop("UPDATE erp_identidad_empresas SET certificado_cifrado=? WHERE id_empresa=?", (&cifrado,empresa)).unwrap();
            let invalido = fiscal.replace(r#""tipo_sri":"05""#, r#""tipo_sri":"99""#);
            db.exec_drop("UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?", (&invalido,empresa,factura)).unwrap();
            let error = pedir("POST",&firmar,&sesion,"{}",422);
            assert!(error.contains("factura_V2.1.0.xsd") && error.contains("tipoIdentificacionComprador"), "{error}");
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",(empresa,factura)).unwrap(),Some(0));
            db.exec_drop("UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?", (&fiscal,empresa,factura)).unwrap();
            let borrador = pedir("GET",&format!("{documento}/xml/generado"),&sesion,"",200);
            assert!(borrador.contains(r#"version="2.1.0""#) && !borrador.contains("<ds:Signature"));
            for _ in 0..2 { pedir("POST",&firmar,&sesion,"{}",200); }
            let xml = pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200);
            assert!(xml.contains("<ds:Signature") && xml.contains("<importeTotal>11.50</importeTotal>"));
            assert!(xml.contains("<etsi:Description>compel</etsi:Description>") && xml.contains(r#"version="2.1.0""#));
            let (_, firmado) = xml.split_once("\r\n\r\n").unwrap();
            let anterior = firmado.replace(r#" version="2.1.0""#, r#" version="1.1.0""#);
            db.exec_drop("UPDATE com_firmas_facturas SET xml_firmado=? WHERE id_empresa=? AND id_documento=?", (&anterior,empresa,factura)).unwrap();
            assert!(pedir("GET",&documento,&sesion,"",200).contains("Volver a firmar"));
            pedir("POST",&firmar,&sesion,"{}",200);
            let renovado = pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200);
            assert!(renovado.contains(r#"version="2.1.0""#) && renovado.contains(&identidad.clave_acceso));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",(empresa,factura)).unwrap(),Some(1));

            let registrar_estado = |db: &mut Conexion, estado: &str| {
                db.exec_drop("INSERT INTO com_sri_consultas (id_empresa,id_documento,estado,mensajes,created_at)
                    VALUES (?,?,?,'[]',CURRENT_TIMESTAMP)",(empresa,factura,estado)).unwrap();
            };
            let url = "https://celcer.sri.gob.ec/comprobantes-electronicos-ws/AutorizacionComprobantesOffline";
            let soap = "<Envelope><Body><numeroComprobantes>0</numeroComprobantes></Body></Envelope>";
            let respuestas = json!([{
                "servicio":"AutorizacionComprobantesOffline", "ambiente":"Pruebas", "url":url,
                "http":200, "cuerpo":soap, "error":null
            }]).to_string();
            let evento: u64 = db.exec_first("INSERT INTO com_sri_consultas
                (id_empresa,id_documento,estado,mensajes,created_at,respuestas_sri)
                VALUES (?,?,'SIN_RESPUESTA','[]','2026-12-13 02:34:56',?) RETURNING id",(empresa,factura,&respuestas)).unwrap().unwrap();
            let respuesta_sri = format!("{documento}/respuesta-sri/{evento}");
            let regenerar = format!("{documento}/accion/regenerar");
            let procesar = format!("{documento}/accion/reprocesar");
            let ficha = pedir("GET",&documento,&sesion,"",200);
            assert!(ficha.contains("Regenerar XML") && ficha.contains("Hora de Guayaquil"));
            assert!(ficha.contains(r#"Sin registro en el SRI</h3><small class="text-body-secondary">12/12/2026 21:34:56</small>"#));
            assert!(ficha.contains("Consultar por clave de acceso") && ficha.contains("Verificar clave"));
            assert!(ficha.contains(&respuesta_sri) && !ficha.contains(soap));
            let original = pedir("GET",&respuesta_sri,&sesion,"",200);
            assert!(original.contains("content-type: text/plain; charset=utf-8"));
            assert!(original.contains("cache-control: private, no-store"));
            assert!(original.contains("AutorizacionComprobantesOffline · Pruebas · HTTP 200"));
            assert!(original.contains(url) && original.contains(soap));
            pedir("GET",&respuesta_sri,&sesion_ajena,"",404);
            pedir("GET",&format!("{documento}/respuesta-sri/0"),&sesion,"",404);
            let clave_invalida = pedir("POST",&documento,&sesion,"clave_acceso=123",422);
            assert!(clave_invalida.contains("clave de acceso SRI válida de 49 dígitos"));
            pedir("POST",&documento,&sesion_ajena,"clave_acceso=123",404);
            let historial_venta = pedir("GET",&format!("/ventas/documentos/{factura}/sri"),&sesion,"",200);
            assert!(historial_venta.contains("12/12/2026 21:34:56") && historial_venta.contains("Hora de Guayaquil"));
            assert!(historial_venta.contains(&respuesta_sri));
            pedir("POST",&regenerar,&sesion_ajena,"{}",404);
            db.exec_drop("UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?", (&invalido,empresa,factura)).unwrap();
            assert!(pedir("POST",&regenerar,&sesion,"{}",422).contains("tipoIdentificacionComprador"));
            let xml_anterior = renovado.split_once("\r\n\r\n").unwrap().1;
            assert_eq!(pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200).split_once("\r\n\r\n").unwrap().1,xml_anterior);
            db.exec_drop("UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?", (&fiscal,empresa,factura)).unwrap();

            for _ in 0..2 { pedir("POST",&regenerar,&sesion,"{}",200); }
            let ficha = pedir("GET",&documento,&sesion,"",200);
            assert!(ficha.contains("Volver a firmar") && !ficha.contains("Enviar al SRI (Pruebas)"));
            pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",404);
            pedir("POST",&procesar,&sesion,"{}",409);
            let borrador = pedir("GET",&format!("{documento}/xml/generado"),&sesion,"",200);
            let borrador = borrador.split_once("\r\n\r\n").unwrap().1;
            let snapshot: String = db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?", (empresa,factura)).unwrap().unwrap();
            let guardado: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
            assert_eq!(guardado["xml_regenerado"],borrador);
            assert_eq!(guardado["xml_firmado_anterior"],xml_anterior);
            assert!(borrador.contains(&identidad.clave_acceso) && !borrador.contains("<ds:Signature"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='PENDIENTE_FIRMA'",(empresa,factura)).unwrap(),Some(1));

            pedir("POST",&firmar,&sesion,"{}",200);
            let nuevo = pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200);
            let nuevo = nuevo.split_once("\r\n\r\n").unwrap().1;
            assert!(nuevo.contains(&identidad.clave_acceso) && nuevo.contains("<ds:Signature"));
            assert_ne!(nuevo,xml_anterior);

            let formulario = format!("{empresa_url}/editar");
            let edicion = pedir("GET",&formulario,&sesion,"",200);
            assert!(edicion.contains(r#"name="ambiente_sri""#) && edicion.contains("Usar el ambiente del servidor (Pruebas)"));
            let datos_ambiente = |ambiente: serde_json::Value| json!({
                "ruc":ruc,"razon_social":razon,"ambiente_sri":ambiente
            }).to_string();
            let invalido = pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("3")),422);
            assert!(invalido.contains("ambiente_sri"));
            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("2")),200);
            assert!(pedir("POST",&regenerar,&sesion,"{}",200).contains("clave del ambiente actual"));
            let (numero, snapshot): (String, String) = db.exec_first(
                "SELECT numero,datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,factura)
            ).unwrap().unwrap();
            let fiscal_produccion: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
            let clave_produccion = fiscal_produccion["clave_acceso"].as_str().unwrap();
            assert_eq!(numero,identidad.numero);
            assert_eq!(fiscal_produccion["ambiente"],"2");
            assert_eq!(&clave_produccion[..23],&identidad.clave_acceso[..23]);
            assert_eq!(&clave_produccion[23..24],"2");
            assert_eq!(&clave_produccion[24..48],&identidad.clave_acceso[24..48]);
            assert_eq!(aitrol::fiscal::verificador(&clave_produccion[..48]),Some(clave_produccion.as_bytes()[48]-b'0'));
            assert_eq!(fiscal_produccion["xml_firmado_anterior"],nuevo);
            let xml = pedir("GET",&format!("{documento}/xml/generado"),&sesion,"",200);
            assert!(xml.contains("<ambiente>2</ambiente>") && xml.contains(clave_produccion));
            assert!(xml.contains("<importeTotal>11.50</importeTotal>") && !xml.contains("<ds:Signature"));
            let ficha = pedir("GET",&documento,&sesion,"",200);
            assert!(ficha.contains("Clave anterior") && ficha.contains("Volver a firmar"));
            pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",404);
            pedir("POST",&procesar,&sesion,"{}",409);
            assert!(pedir("POST",&regenerar,&sesion,"{}",200).contains("XML regenerado y validado"));
            assert_eq!(db.exec_first::<String,_>("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",
                (empresa,factura)).unwrap().as_deref(),Some(snapshot.as_str()));
            pedir("POST",&firmar,&sesion,"{}",200);
            let firmado_produccion = pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200);
            assert!(firmado_produccion.contains(clave_produccion) && firmado_produccion.contains("<ds:Signature"));

            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("")),200);
            assert!(pedir("POST",&regenerar,&sesion,"{}",200).contains("clave del ambiente actual"));
            registrar_estado(&mut db,"RECEPCION_RECHAZADA");
            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("2")),200);
            assert!(pedir("POST",&regenerar,&sesion,"{}",200).contains("clave original por el historial de envío"));
            let regenerado = pedir("GET",&format!("{documento}/xml/generado"),&sesion,"",200);
            assert!(regenerado.contains(&identidad.clave_acceso) && regenerado.contains("<ambiente>1</ambiente>"));
            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("")),200);
            pedir("POST",&firmar,&sesion,"{}",200);
            let nuevo = pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200);
            let nuevo = nuevo.split_once("\r\n\r\n").unwrap().1;
            assert!(nuevo.contains(&identidad.clave_acceso) && nuevo.contains("<ambiente>1</ambiente>"));
            let consultar = format!("{documento}/accion/consultar");
            assert!(pedir("GET",&documento,&sesion,"",200).contains("Enviar al SRI (Pruebas)"));
            pedir("POST",&procesar,&sesion_ajena,"{}",404);
            db.exec_drop("UPDATE com_firmas_facturas SET xml_firmado=? WHERE id_empresa=? AND id_documento=?",
                (STANDARD.encode(nuevo),empresa,factura)).unwrap();
            assert!(pedir("POST",&procesar,&sesion,"{}",422).contains("El XML no coincide"));
            assert!(servicios_sri.lock().unwrap().is_empty());
            db.exec_drop("UPDATE com_firmas_facturas SET xml_firmado=? WHERE id_empresa=? AND id_documento=?",
                (nuevo,empresa,factura)).unwrap();
            assert!(pedir("POST",&procesar,&sesion,"{}",200).contains("Recepción incierta"));
            assert_eq!(*servicios_sri.lock().unwrap(), vec![("recepción", nuevo.to_owned())]);
            let intento: u64 = db.exec_first("SELECT id FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='RECEPCION_INCIERTA' ORDER BY id DESC LIMIT 1",
                (empresa,factura)).unwrap().unwrap();
            let respuesta = pedir("GET",&format!("{documento}/respuesta-sri/{intento}"),&sesion,"",200);
            assert!(respuesta.contains("RecepcionComprobantesOffline · Pruebas · HTTP 503"));
            assert!(respuesta.contains(&format!("SHA-256 {:x}",Sha256::digest(nuevo.as_bytes()))));
            registrar_estado(&mut db,"SIN_RESPUESTA");
            let ficha = pedir("GET",&documento,&sesion,"",200);
            assert!(ficha.contains("Reintentar envío al SRI") && !ficha.contains("Regenerar XML"));
            pedir("POST",&regenerar,&sesion,"{}",409);

            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("2")),200);
            let edicion = pedir("GET",&formulario,&sesion,"",200);
            assert!(edicion.contains(r#"<option value="2" selected>Producción</option>"#));
            assert!(edicion.contains("tiene deshabilitado el envío a producción"));
            recibir_xml.store(true,Ordering::Relaxed);
            assert!(pedir("POST",&procesar,&sesion,"{}",200).contains("Recepción confirmada"));
            assert_eq!(*servicios_sri.lock().unwrap(), vec![
                ("recepción", nuevo.to_owned()), ("autorización", identidad.clave_acceso.clone()), ("recepción", nuevo.to_owned()),
            ]);
            pedir("POST",&consultar,&sesion,"{}",200);
            let en_espera = pedir("GET",&documento,&sesion,"",200);
            assert!(en_espera.contains("Recepción confirmada") && !en_espera.contains("Reintentar envío al SRI"));
            autorizar_xml.store(true,Ordering::Relaxed);
            let consulta_compatible=format!("/ventas/documentos/{factura}/sri/consultar");
            pedir("POST",&consulta_compatible,&sesion_ajena,"{}",404);
            assert!(pedir("POST",&consulta_compatible,&sesion,"{}",200).contains("Autorizado"));
            let autorizado = pedir("GET",&format!("{documento}/xml/autorizado"),&sesion,"",200);
            let comprobante_autorizado = autorizado.split_once("<comprobante><![CDATA[").unwrap().1
                .split_once("]]></comprobante>").unwrap().0;
            assert_eq!(comprobante_autorizado, nuevo.trim());
            let archivo_compatible=format!("/ventas/documentos/{factura}/sri/xml");
            assert!(pedir("GET",&archivo_compatible,&sesion,"",200).contains(&identidad.clave_acceso));
            pedir("GET",&archivo_compatible,&sesion_ajena,"",404);
            pedir("GET",&format!("/ventas/documentos/{factura}/sri/otro"),&sesion,"",404);
            pedir("POST",&regenerar,&sesion,"{}",409);
            pedir("POST",&procesar,&sesion,"{}",200);
            assert_eq!(servicios_sri.lock().unwrap().len(),5);
            let clave_original: String = db.exec_first(
                "SELECT datos_factura->>'clave_acceso' FROM com_documentos WHERE id_empresa=? AND id=?",
                (empresa,factura)
            ).unwrap().unwrap();
            assert_eq!(clave_original,identidad.clave_acceso);

            let produccion = aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision {
                fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::Factura,ruc:&ruc,
                ambiente:2,establecimiento:"001",punto_emision:"002",secuencial:79,codigo_numerico:12345678,
            }).unwrap();
            let fiscal_produccion = json!({"clave_acceso":produccion.clave_acceso}).to_string();
            let factura_produccion: u64 = db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura)
                VALUES (?,?,'ventas','documentos',?,'Comprador',?,1000,150,1150,?) RETURNING id",
                (empresa,sucursal,&produccion.numero,&fecha_factura,&fiscal_produccion)).unwrap().unwrap();
            let procesar_produccion = format!("{bandeja}/facturas/{factura_produccion}/accion/reprocesar");
            let ficha_produccion = pedir("GET",&format!("{bandeja}/facturas/{factura_produccion}"),&sesion,"",200);
            assert!(ficha_produccion.contains("AITROL_SRI_ENVIO_PRODUCCION=1") && !ficha_produccion.contains("Enviar al SRI (Producción)"));
            assert!(pedir("POST",&procesar_produccion,&sesion,"{}",409)
                .contains("tiene deshabilitado el envío al SRI en producción"));
            pedir("PUT",&empresa_url,&sesion,&datos_ambiente(json!("")),200);
            assert!(pedir("POST",&procesar_produccion,&sesion,"{}",409).contains("ambiente guardado en la clave"));
            assert!(pedir("GET",&formulario,&sesion,"",200).contains(r#"<option value="" selected>Usar el ambiente del servidor (Pruebas)</option>"#));

            registrar_estado(&mut db,"AUTORIZADO");
            registrar_estado(&mut db,"SIN_RESPUESTA");
            pedir("POST",&regenerar,&sesion,"{}",409);
            assert_eq!(pedir("GET",&format!("{documento}/xml/firmado"),&sesion,"",200).split_once("\r\n\r\n").unwrap().1,nuevo);

            let ride = pedir("GET",&format!("/ventas/documentos/{factura}/sri/pdf"),&sesion,"",200);
            assert!(ride.contains("application/pdf") && ride.contains("%PDF-1.4") && ride.contains(&identidad.clave_acceso));
            pedir("GET",&format!("/ventas/documentos/{factura}/sri/pdf"),&sesion_ajena,"",404);
            let clientes = insertar(&mut db,"NC-CLIENTES","activo",false);
            let ventas = insertar(&mut db,"NC-VENTAS","ingreso",false);
            let iva = insertar(&mut db,"NC-IVA","pasivo",false);
            let costo = insertar(&mut db,"NC-COSTO","gasto",false);
            let inventario = insertar(&mut db,"NC-INVENTARIO","activo",false);
            db.exec_drop("UPDATE inv_productos SET cuentas=? WHERE id_empresa=? AND id=?",
                (json!({"costo_ventas":costo,"inventario":inventario}).to_string(),empresa,id_producto)).unwrap();
            db.exec_drop("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,0,0)",(empresa,id_producto,bodega)).unwrap();
            let salida: u64 = db.exec_first("INSERT INTO inv_operaciones (id_empresa,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,huella,created_at)
                VALUES (?,?,?,'salida',1000,45050,'Venta de prueba','nc-venta',CURRENT_TIMESTAMP) RETURNING id",(empresa,id_producto,bodega)).unwrap().unwrap();
            db.exec_drop("UPDATE com_lineas SET id_producto=?,id_bodega=?,id_operacion=? WHERE id_empresa=? AND id_documento=?",
                (id_producto,bodega,salida,empresa,factura)).unwrap();
            let asiento_venta: u64 = db.exec_first("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen)
                VALUES (?,?,9001,?,'Venta fiscal de prueba',1601,'comercial.documento',?) RETURNING id",(empresa,periodo,&fecha_factura,factura)).unwrap().unwrap();
            db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber)
                VALUES (?,?,?,1150,0),(?,?,?,0,1000),(?,?,?,0,150),(?,?,?,451,0),(?,?,?,0,451)",
                mysql::Params::Positional([clientes,ventas,iva,costo,inventario].into_iter()
                    .flat_map(|cuenta| [empresa,asiento_venta,cuenta]).map(mysql::Value::from).collect())).unwrap();
            db.exec_drop("UPDATE com_documentos SET id_cliente=? WHERE id_empresa=? AND id=?",(id_cliente,empresa,factura)).unwrap();
            db.exec_drop("UPDATE erp_sucursales SET establecimiento_sri='001',punto_emision_sri='002' WHERE id_empresa=? AND id=?",(empresa,sucursal)).unwrap();
            db.exec_drop("UPDATE erp_empresas SET direccion='Matriz de prueba' WHERE id=?",(empresa,)).unwrap();
            assert!(pedir("GET","/ventas/notas-credito",&sesion,"",200).contains("Nueva nota de crédito"));
            assert!(pedir("GET","/ventas/notas-credito/crear",&sesion,"",200).contains("Selecciona la factura autorizada"));
            assert!(pedir("GET",&format!("/ventas/notas-credito/opciones/origenes?q={}",identidad.numero),&sesion,"{}",200).contains(&identidad.numero));
            assert!(!pedir("GET",&format!("/ventas/notas-credito/opciones/origenes?q={}",identidad.numero),&sesion_ajena,"{}",200).contains(&identidad.numero));
            pedir("GET",&format!("/ventas/notas-credito/crear?origen={factura}"),&sesion,"",303);

            let guia_venta=format!("/ventas/documentos/{factura}/guia-remision");
            let guia=format!("/inventarios/movimientos/{salida}/guia-remision");
            assert!(pedir("GET",&guia_venta,&sesion,"",200).contains("Generar XML"));
            pedir("GET",&guia_venta,&sesion_ajena,"",404);
            let traslado=json!({"id_bodega":bodega,"direccion_origen":"Salida & Norte","direccion_destino":"Llegada",
                "transportista":"Transportista prueba","identificacion_transportista":"TEST123","tipo_transportista":"06",
                "placa":"abc-1234","fecha_inicio":fecha_factura,"fecha_fin":fecha_factura,"ruta":"Ruta de prueba"});
            let conteos=|db:&mut Conexion| db.exec_first::<(u64,u64),_>(
                "SELECT (SELECT count(*) FROM inv_operaciones WHERE id_empresa=?),(SELECT count(*) FROM co_asientos WHERE id_empresa=?)",(empresa,empresa)).unwrap().unwrap();
            let antes_guia=conteos(&mut db);
            pedir("POST",&guia_venta,&sesion,&traslado.to_string(),200);
            pedir("POST",&guia_venta,&sesion,&traslado.to_string(),200);
            let ficha_guia=pedir("GET",&guia,&sesion,"",200);
            assert!(ficha_guia.contains("Despacho de venta")&&ficha_guia.contains("Mercadería")&&ficha_guia.contains(&identidad.numero));
            let xml=pedir("GET",&format!("{guia}/archivo/xml"),&sesion,"",200);
            assert!(xml.contains("<codDoc>06</codDoc>")&&xml.contains("<identificacionDestinatario>0912345678</identificacionDestinatario>")
                &&xml.contains(&format!("<numDocSustento>{}</numDocSustento>",identidad.numero)));
            assert!(pedir("GET",&format!("{guia}/estado"),&sesion,"",200).contains("Firmar XML"));
            pedir("POST",&format!("{guia}/sri/firmar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{guia}/archivo/firmado"),&sesion,"",200).contains("<ds:Signature"));
            autorizar_xml.store(false,Ordering::Relaxed);
            recibir_xml.store(false,Ordering::Relaxed);
            pedir("POST",&format!("{guia}/sri/enviar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{guia}/estado"),&sesion,"{}",200).contains("RECEPCION_INCIERTA"));
            recibir_xml.store(true,Ordering::Relaxed);
            pedir("POST",&format!("{guia}/sri/enviar"),&sesion,"{}",200);
            autorizar_xml.store(true,Ordering::Relaxed);
            pedir("POST",&format!("{guia}/sri/consultar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{guia}/archivo/autorizado"),&sesion,"",200).contains("AUTORIZADO"));
            assert!(pedir("GET",&format!("{guia}/archivo/pdf"),&sesion,"",200).contains("%PDF-1.4"));
            assert!(pedir("GET",&format!("{guia}/estado"),&sesion,"{}",200).contains("XML preparado y guardado"));
            let respuestas=pedir("GET",&format!("{bandeja}/guias/{salida}/respuesta-sri/0"),&sesion,"",200);
            assert!(respuestas.contains("Servicio no disponible")&&respuestas.contains("AUTORIZADO"));
            pedir("GET",&format!("{guia}/archivo/xml"),&sesion_ajena,"",404);
            let llamadas=servicios_sri.lock().unwrap().len();
            pedir("POST",&format!("{guia}/sri/enviar"),&sesion,"{}",200);
            assert_eq!(servicios_sri.lock().unwrap().len(),llamadas);
            assert_eq!(conteos(&mut db),antes_guia);

            let origen = format!("/ventas/documentos/{factura}/nota-credito");
            let proceso = format!("/ventas/documentos/{factura}/trazabilidad");
            assert!(pedir("GET",&origen,&sesion,"",200).contains("Parcial por cantidad"));
            pedir("GET",&origen,&sesion_ajena,"",404);
            let linea: u64 = db.exec_first("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=?",(empresa,factura)).unwrap().unwrap();
            let parcial = json!({"alcance":"parcial","motivo":"Devolución de parte de la línea","reponer":true,"clave_operacion":"0a969f51-da26-4f1d-a658-a965460b5704",(format!("cantidad_{linea}")):"0.500"});
            for datos in [parcial,json!({"alcance":"total","motivo":"Devolución del saldo","reponer":true})] {
                let respuesta = pedir("POST",&origen,&sesion,&datos.to_string(),201);
                let resultado: serde_json::Value = serde_json::from_str(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap();
                let nota = resultado["data"]["id"].as_u64().unwrap();
                let ruta = resultado["data"]["url"].as_str().unwrap();
                if datos["alcance"]=="parcial" {
                    assert_eq!(pedir("POST",&origen,&sesion,&datos.to_string(),201).split_once("\r\n\r\n").unwrap().1,respuesta.split_once("\r\n\r\n").unwrap().1);
                }
                pedir("GET",&format!("{ruta}/xml/pdf"),&sesion,"",404);
                let xml = pedir("GET",&format!("{ruta}/xml/generado"),&sesion,"",200);
                assert!(xml.contains("<codDoc>04</codDoc>") && xml.contains("<valorModificacion>5.75</valorModificacion>"));
                assert!(xml.contains(&format!("<numDocModificado>{}</numDocModificado>",identidad.numero)));
                assert_eq!(db.exec_first::<u64,_>("SELECT count(*) FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",(empresa,nota)).unwrap(),Some(0));
                let parcial = datos["alcance"]=="parcial";
                let saldo_anterior = if parcial { "11,50" } else { "5,75" };
                let lista = format!("/ventas/documentos?q={}", identidad.numero);
                let antes = pedir("GET",&lista,&sesion,"",200);
                assert!(antes.contains(if parcial { "Por cobrar · USD 11.50" } else { "Por cobrar · USD 5.75" }));
                let trazabilidad = pedir("GET",&proceso,&sesion,"",200);
                assert!(trazabilidad.contains(&format!("Saldo por cobrar</dt><dd class=\"col-sm-8\">USD {saldo_anterior}</dd>")));
                assert!(!trazabilidad.contains("Reverso por nota de crédito") || !parcial);
                pedir("POST",&format!("{ruta}/accion/firmar"),&sesion,"{}",200);
                if parcial {
                    autorizar_xml.store(false,Ordering::Relaxed);
                    assert!(pedir("POST",&format!("{ruta}/accion/reprocesar"),&sesion,"{}",200).contains("Recepción confirmada"));
                    assert!(pedir("GET",ruta,&sesion,"",200).contains("Devolución de mercadería pendiente"));
                    autorizar_xml.store(true,Ordering::Relaxed);
                    assert!(pedir("POST",&format!("{ruta}/accion/consultar"),&sesion,"{}",200).contains("Nota autorizada y aplicada"));
                } else {
                    assert!(pedir("POST",&format!("{ruta}/accion/reprocesar"),&sesion,"{}",200).contains("Nota autorizada y aplicada"));
                }
                pedir("POST",&format!("{ruta}/accion/aplicar"),&sesion,"{}",200);
                let asiento: Vec<(u64,u64,u64)> = db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",(empresa,nota)).unwrap();
                let costo_devuelto = if parcial { 225 } else { 226 };
                assert_eq!(asiento,vec![(clientes,0,575),(ventas,500,0),(iva,75,0),(inventario,costo_devuelto,0),(costo,0,costo_devuelto)]);
                assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=?",
                    (empresa,id_producto,bodega)).unwrap(),Some(if parcial { 500 } else { 1000 }));
                assert!(db.exec_first::<u64,_>("SELECT id_operacion FROM com_lineas WHERE id_empresa=? AND id_documento=?",(empresa,nota)).unwrap().is_some());
                assert!(pedir("GET",&format!("{ruta}/xml/pdf"),&sesion,"",200).contains("%PDF-1.4"));
                if parcial {
                    assert!(pedir("GET",&proceso,&sesion,"",200).contains("Saldo por cobrar</dt><dd class=\"col-sm-8\">USD 5,75</dd>"));
                    let lista = pedir("GET",&lista,&sesion,"",200);
                    assert!(lista.contains("Nota de crédito parcial") && lista.contains("Acreditado · USD 5.75"));
                }
            }
            assert!(pedir("GET",&proceso,&sesion,"",200).contains("Anulada por nota de crédito"));
            let lista = pedir("GET",&format!("/ventas/documentos?q={}",identidad.numero),&sesion,"",200);
            for etiqueta in ["Anulada por nota de crédito", "Sin saldo pendiente", "Acreditado · USD 11.50"] {
                assert!(lista.contains(etiqueta), "{etiqueta}");
            }
            assert!(!lista.contains("Cobrado · USD"));
            pedir("POST",&origen,&sesion,r#"{"alcance":"total","motivo":"Duplicada"}"#,409);
            // Una segunda factura mantiene independiente la prueba de débitos y las devoluciones anteriores.
            let identidad_debito=aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision{fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::Factura,ruc:&ruc,ambiente:1,establecimiento:"001",punto_emision:"002",secuencial:87,codigo_numerico:11111111}).unwrap();
            let factura_debito:u64=db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'ventas','documentos',?,0,?,'Comprador',?,1000,150,1150) RETURNING id",(empresa,sucursal,&identidad_debito.numero,id_cliente,&fecha_factura)).unwrap().unwrap();
            let autorizado:String=db.exec_first("SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND xml_autorizado IS NOT NULL AND estado='AUTORIZADO' ORDER BY id DESC LIMIT 1",(empresa,factura)).unwrap().unwrap();
            let autorizado=autorizado.replace(&identidad.clave_acceso,&identidad_debito.clave_acceso).replace(&format!("<secuencial>{}</secuencial>",&identidad.clave_acceso[30..39]),"<secuencial>000000087</secuencial>");
            db.exec_drop("INSERT INTO com_sri_consultas (id_empresa,id_documento,id_usuario,estado,mensajes,xml_autorizado,created_at) VALUES (?,?,?,'AUTORIZADO','[]',?,CURRENT_TIMESTAMP)",(empresa,factura_debito,propio,&autorizado)).unwrap();
            let reglas:String=db.exec_first("SELECT reglas FROM co_integraciones WHERE id_empresa=?",(empresa,)).unwrap().unwrap();
            let mut reglas:serde_json::Value=serde_json::from_str(&reglas).unwrap();reglas["clientes"]=json!(clientes);reglas["ventas"]=json!(ventas);reglas["impuesto_ventas"]=json!(iva);
            let retencion_ventas=insertar(&mut db,"ND-RET-VENTA","activo",false);reglas["retencion_ventas"]=json!(retencion_ventas);
            db.exec_drop("UPDATE co_integraciones SET reglas=? WHERE id_empresa=?",(reglas.to_string(),empresa)).unwrap();
            db.exec_drop("INSERT INTO erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo) VALUES (?,'iva','4','IVA 15%','porcentaje',15,?,TRUE) ON CONFLICT (id_empresa,concepto,codigo,vigente_desde) DO UPDATE SET valor=15,activo=TRUE",(empresa,&fecha_factura)).unwrap();
            let alta="/ventas/notas-debito";
            assert!(pedir("GET",&format!("{alta}/crear?origen={factura_debito}"),&sesion,"",200).contains("factura-resumen"));
            assert!(pedir("GET",&format!("{alta}/opciones/origenes?q={}",identidad_debito.numero),&sesion,"{}",200).contains(&identidad_debito.numero));
            let datos=json!({"id_documento_origen":factura_debito,"motivo":"Intereses de prueba","importe":"10.00","codigo_iva":4,"clave_operacion":"0a969f51-da26-4f1d-a658-a965460b5710"}).to_string();
            pedir("POST",alta,&sesion_ajena,&datos,404);
            let respuesta=pedir("POST",alta,&sesion,&datos,201);let respuesta:serde_json::Value=serde_json::from_str(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap();let nota=respuesta["data"]["id"].as_u64().unwrap();
            let repetida=pedir("POST",alta,&sesion,&datos,201);assert!(repetida.contains(&format!(r#""id":{nota}"#)));
            let ruta=format!("{bandeja}/notas-debito/{nota}");
            assert!(pedir("GET",&format!("{ruta}/xml/generado"),&sesion,"",200).contains("<notaDebito"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.documento'",(empresa,nota)).unwrap(),Some(0));
            let lista_debito=format!("/ventas/documentos?q={}",identidad_debito.numero);
            assert!(pedir("GET",&lista_debito,&sesion,"",200).contains("Por cobrar · USD 11.50"));
            pedir("POST",&format!("{ruta}/accion/firmar"),&sesion,"{}",200);
            pedir("POST",&format!("{ruta}/accion/reprocesar"),&sesion,"{}",200);
            assert!(pedir("POST",&format!("{ruta}/accion/consultar"),&sesion,"{}",200).contains("Nota autorizada y aplicada"));
            assert!(pedir("GET",&format!("{ruta}/xml/pdf"),&sesion,"",200).contains("%PDF-1.4"));
            pedir("POST",&format!("{ruta}/accion/aplicar"),&sesion,"{}",200);
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",(empresa,nota)).unwrap();
            assert_eq!(partidas,vec![(clientes,1150,0),(ventas,0,1000),(iva,0,150)]);
            assert!(pedir("GET",&lista_debito,&sesion,"",200).contains("Por cobrar · USD 23.00"));

            // El simulador devuelve ahora una nota recibida, firmada con el certificado sintético de prueba.
            let (proveedor_ruc,ruc_proveedor,nombre_proveedor):(u64,String,String)=db.exec_first("SELECT id,identificacion,nombre FROM erp_proveedores WHERE id_empresa=? AND identificacion='1792049504001'",(empresa,)).unwrap().unwrap();
            let (compra_ruc,numero_compra):(u64,String)=db.exec_first("SELECT id,numero FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras' AND tipo='documentos' AND id_proveedor=? ORDER BY id DESC LIMIT 1",(empresa,sucursal,proveedor_ruc)).unwrap().unwrap();
            let identidad_proveedor=aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision{fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::NotaDebito,ruc:&ruc_proveedor,ambiente:1,establecimiento:"001",punto_emision:"002",secuencial:89,codigo_numerico:23456789}).unwrap();
            let (clave,xml): (String,String)=db.exec_first("SELECT datos_factura->>'clave_acceso',datos_factura->>'xml_generado' FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,nota)).unwrap().unwrap();
            let xml=xml.replace(&clave,&identidad_proveedor.clave_acceso).replace(&format!("<ruc>{ruc}</ruc>"),&format!("<ruc>{ruc_proveedor}</ruc>"))
                .replace(&format!("<razonSocial>{}</razonSocial>",crate::vista_acceso::escapar(&razon)),&format!("<razonSocial>{}</razonSocial>",crate::vista_acceso::escapar(&nombre_proveedor)))
                .replace(&format!("<secuencial>{}</secuencial>",&clave[30..39]),"<secuencial>000000089</secuencial>")
                .replace(&identidad_debito.numero,&numero_compra).replace("<tipoIdentificacionComprador>05</tipoIdentificacionComprador>","<tipoIdentificacionComprador>04</tipoIdentificacionComprador>")
                .replace("<razonSocialComprador>Comprador</razonSocialComprador>",&format!("<razonSocialComprador>{}</razonSocialComprador>",crate::vista_acceso::escapar(&razon)))
                .replace("<identificacionComprador>0912345678</identificacionComprador>",&format!("<identificacionComprador>{ruc}</identificacionComprador>"));
            let xml=crate::modulos::comercial::firmar_nota_debito_prueba(&cifrado,&xml);
            servicios_sri.lock().unwrap().push(("recepción",xml));
            let alta="/compras/notas-debito";let datos=json!({"id_documento_origen":compra_ruc,"clave_acceso":identidad_proveedor.clave_acceso}).to_string();
            pedir("POST",alta,&sesion_ajena,&datos,404);
            let recibida=pedir("POST",alta,&sesion,&datos,201);let recibida:serde_json::Value=serde_json::from_str(recibida.split_once("\r\n\r\n").unwrap().1).unwrap();let recibida=recibida["data"]["id"].as_u64().unwrap();
            assert!(pedir("GET",&format!("{alta}/{recibida}/xml"),&sesion,"",200).contains("AUTORIZADO"));
            pedir("GET",&format!("{alta}/{recibida}/xml"),&sesion_ajena,"",404);
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",(empresa,recibida)).unwrap();
            assert_eq!(partidas,vec![(por_pagar,0,1150),(gasto,1000,0),(impuesto_compras,150,0)]);
            let repetida=pedir("POST",alta,&sesion,&datos,201);assert!(repetida.contains(&format!(r#""id":{recibida}"#)));

            pedir("POST",&format!("/ventas/documentos/{factura_debito}/contabilizar"),&sesion,"{}",200);
            let retener_api=emitir(&mut db,&format!("retenciones-{sufijo}"),r#"["ventas:leer","ventas:escribir"]"#);
            let retencion=json!({"id_sucursal":sucursal,"id_documento_origen":factura_debito,"numero":"RET-API-ND","fecha":fecha_factura,"lineas":[{"descripcion":"Retención recibida de prueba","tipo_retencion":"renta","codigo_retencion":"303","porcentaje_retencion":"10.00"}]}).to_string();
            pedir("POST","/api/v1/ventas/retenciones",&solo_lectura_api,&retencion,403);
            let respuesta=pedir("POST","/api/v1/ventas/retenciones",&retener_api,&retencion,201);let respuesta:serde_json::Value=serde_json::from_str(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap();let retencion=respuesta["data"]["id"].as_u64().unwrap();
            assert_eq!(db.exec_first::<u64,_>("SELECT total FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,retencion)).unwrap(),Some(100));
            pedir("POST",&format!("/api/v1/ventas/retenciones/{retencion}/anular?id_sucursal={sucursal}"),&retener_api,r#"{"motivo":"Anulación de prueba API"}"#,200);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.anulacion'",(empresa,retencion)).unwrap(),Some(1));

            let archivo="/proveedores/documentos/liquidaciones-de-compra";
            let liquidacion:u64=db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,id_proveedor,tercero,fecha,subtotal,impuesto,total) VALUES (?,?,'compras','liquidaciones','LIQ-SINTETICA',?,'Proveedor de prueba',?,1000,150,1150) RETURNING id",(empresa,sucursal,proveedor,&fecha_factura)).unwrap().unwrap();
            assert!(pedir("GET",archivo,&sesion,"",200).contains("LIQ-SINTETICA"));
            assert!(pedir("GET",&format!("{archivo}/{liquidacion}"),&sesion,"",200).contains("factura-resumen"));
            pedir("GET",&format!("{archivo}/{liquidacion}"),&sesion_ajena,"",404);

            let identidad_local=aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision{
                fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::Factura,ruc:&ruc,ambiente:1,
                establecimiento:"001",punto_emision:"002",secuencial:99,codigo_numerico:12345678,
            }).unwrap();
            let mut fiscal_local:serde_json::Value=serde_json::from_str(&fiscal).unwrap();
            fiscal_local["clave_acceso"]=json!(identidad_local.clave_acceso);
            let factura_local:u64=db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,tercero,fecha,subtotal,impuesto,total,datos_factura)
                VALUES (?,?,'ventas','documentos',?,'Comprador',?,1000,150,1150,?) RETURNING id",
                (empresa,sucursal,&identidad_local.numero,&fecha_factura,fiscal_local.to_string())).unwrap().unwrap();
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (?,?,'Servicio de certificación',1000,100000,1500,1000,150,1150)",(empresa,factura_local)).unwrap();
            let local_web=format!("/ventas/documentos/{factura_local}/firma-local");
            let local_api=format!("/api/v1/ventas/documentos/{factura_local}/firma-local");
            let local_token=emitir(&mut db,&format!("firma-{sufijo}"),r#"["ventas:leer","ventas:escribir"]"#);
            let local_lectura=emitir(&mut db,&format!("firma-lectura-{sufijo}"),r#"["ventas:leer"]"#);
            let con_sucursal=|ruta:&str|format!("{ruta}?id_sucursal={sucursal}");
            let cuerpo_local=|respuesta:String| -> serde_json::Value {
                serde_json::from_str(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap()
            };
            assert_eq!(cuerpo_local(pedir("GET",&con_sucursal(&local_api),&local_lectura,"",200))["data"]["estado"],"pendiente_firma");
            pedir("POST",&con_sucursal(&local_api),&local_lectura,"{}",403);
            pedir("POST",&local_web,&solo_lectura,"{}",403);
            pedir("POST",&local_web,&sesion_ajena,"{}",404);
            pedir("GET",&format!("{local_web}/xml"),&sesion,"",404);
            pedir("POST",&format!("{local_web}/enviar"),&sesion,"{}",409);
            let firmada=cuerpo_local(pedir("POST",&con_sucursal(&local_api),&local_token,"{}",200));
            assert_eq!(firmada["data"]["estado"],"firmada_pendiente_envio");
            assert!(firmada["data"]["firmado_at"].is_string());
            pedir("POST",&local_web,&sesion,"",303);
            let firma_web=pedir("GET",&format!("{local_web}/xml"),&sesion,"",200);
            let firma_api=pedir("GET",&con_sucursal(&format!("{local_api}/xml")),&local_lectura,"",200);
            assert!(firma_web.contains(&format!("factura-pruebas-{factura_local}-firmada.xml")) && firma_web.contains("private, no-store"));
            assert_eq!(firma_web.split_once("\r\n\r\n").unwrap().1,firma_api.split_once("\r\n\r\n").unwrap().1);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",(empresa,factura_local)).unwrap(),Some(1));
            let antes=servicios_sri.lock().unwrap().len();
            autorizar_xml.store(false,Ordering::Relaxed);
            recibir_xml.store(false,Ordering::Relaxed);
            let ruta_envio_api=con_sucursal(&format!("{local_api}/enviar"));
            let envio=cuerpo_local(pedir("POST",&ruta_envio_api,&local_token,"{}",200));
            assert_eq!(envio["data"]["estado"],"recepcion_por_confirmar");
            assert_eq!(servicios_sri.lock().unwrap().len(),antes+1);
            recibir_xml.store(true,Ordering::Relaxed);
            let envio=cuerpo_local(pedir("POST",&format!("{local_web}/enviar"),&sesion,"{}",200));
            assert_eq!(envio["data"]["estado"],"enviada_pendiente_autorizacion");
            assert_eq!(envio["data"]["resultado_consulta"],"SIN_RESPUESTA");
            assert_eq!(servicios_sri.lock().unwrap().len(),antes+4);
            autorizar_xml.store(true,Ordering::Relaxed);
            let envio=cuerpo_local(pedir("POST",&ruta_envio_api,&local_token,"{}",200));
            assert_eq!(envio["data"]["estado"],"autorizada");
            assert_eq!(envio["data"]["resultado_consulta"],"AUTORIZADO");
            assert_eq!(servicios_sri.lock().unwrap().len(),antes+5);
            let envio=cuerpo_local(pedir("POST",&ruta_envio_api,&local_token,"{}",200));
            assert_eq!(envio["data"]["estado"],"autorizada");
            assert_eq!(servicios_sri.lock().unwrap().len(),antes+5);
            let fiscal_produccion=json!({"clave_acceso":produccion.clave_acceso,"ambiente":"2"}).to_string();
            db.exec_drop("UPDATE com_documentos SET datos_factura=? WHERE id_empresa=? AND id=?",(fiscal_produccion,empresa,factura_produccion)).unwrap();
            pedir("POST",&format!("/ventas/documentos/{factura_produccion}/firma-local"),&sesion,"{}",409);
            pedir("POST",&format!("/ventas/documentos/{factura_produccion}/firma-local/enviar"),&sesion,"{}",409);
            assert_eq!(servicios_sri.lock().unwrap().len(),antes+5);

            let formulario_liq=pedir("GET",&format!("{archivo}/crear"),&sesion,"",200);
            assert!(formulario_liq.contains("Nueva liquidación de compra")&&formulario_liq.contains("liquidacion-compra.js"));
            assert!(pedir("GET",&format!("{archivo}/opciones/tarifas?fecha={fecha_factura}"),&sesion,"{}",200).contains(r#""4":15"#));
            db.exec_drop("UPDATE erp_empresas SET direccion='Matriz de prueba' WHERE id=?",(empresa,)).unwrap();
            let retencion_compras=insertar(&mut db,"LC-RET-COMPRAS","pasivo",false);
            reglas["retencion_compras"]=json!(retencion_compras);
            db.exec_drop("UPDATE co_integraciones SET reglas=? WHERE id_empresa=?",(reglas.to_string(),empresa)).unwrap();
            let alta_liq=json!({"id_sucursal":sucursal,"id_tercero":proveedor_ruc,"fecha":fecha_factura,"forma_pago":"20","plazo_dias":0,
                "clave_operacion":"95e4b757-dabe-41e3-ba2f-af276c6f224f","lineas":[
                {"descripcion":"Servicio liquidado","cantidad":"1","precio":"10.00","iva_codigo":4,"descuento":"0"},
                {"id_producto":id_producto,"descripcion":"Bien liquidado","cantidad":"1","precio":"4.00","iva_codigo":4,"descuento":"0"}]});
            let mut incorrecta=alta_liq.clone();incorrecta["lineas"][0]["iva_codigo"]=json!(99);
            pedir("POST",archivo,&sesion,&incorrecta.to_string(),422);
            let bodega_liq:u64=db.exec_first("SELECT id FROM inv_bodegas WHERE id_empresa=? AND activo AND es_principal LIMIT 1",(empresa,)).unwrap().unwrap();
            let stock_antes:u64=db.exec_first("SELECT COALESCE((SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?),0)",(empresa,bodega_liq,id_producto)).unwrap().unwrap();
            let alta=cuerpo_local(pedir("POST",archivo,&sesion,&alta_liq.to_string(),201));
            let nueva_liq=alta["data"]["id"].as_u64().unwrap();
            let asiento_liq=alta["data"]["id_asiento"].as_u64().unwrap();
            assert_eq!(db.exec_first::<(u64,u64,u64),_>("SELECT subtotal,impuesto,total FROM com_documentos WHERE id_empresa=? AND id=? AND tipo='liquidaciones' AND emisor=0",(empresa,nueva_liq)).unwrap(),Some((1400,210,1610)));
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,asiento_liq)).unwrap();
            assert!(partidas.contains(&(gasto,1000,0))&&partidas.contains(&(inventario_compra,400,0))&&partidas.contains(&(impuesto_compras,210,0))&&partidas.contains(&(por_pagar,0,1610)));
            assert_eq!(db.exec_first::<u64,_>("SELECT id_bodega FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,nueva_liq)).unwrap(),Some(bodega_liq));
            assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,bodega_liq,id_producto)).unwrap(),Some(stock_antes+1000));
            let api_liq=emitir(&mut db,&format!("liquidacion-{sufijo}"),r#"["proveedores:escribir"]"#);
            assert_eq!(cuerpo_local(pedir("POST","/api/v1/proveedores/documentos/liquidaciones-de-compra",&api_liq,&alta_liq.to_string(),201)),alta);
            let mut diferente=alta_liq.clone();diferente["lineas"][0]["precio"]=json!("11");
            pedir("POST",archivo,&sesion,&diferente.to_string(),409);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.documento'",(empresa,nueva_liq)).unwrap(),Some(1));
            assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,bodega_liq,id_producto)).unwrap(),Some(stock_antes+1000));
            let ruta_liq=format!("{bandeja}/liquidaciones/{nueva_liq}");
            let xml_liq=pedir("GET",&format!("{ruta_liq}/xml/generado"),&sesion,"",200);
            assert!(xml_liq.contains("<liquidacionCompra")&&xml_liq.contains("<codDoc>03</codDoc>")&&xml_liq.contains("<importeTotal>16.10</importeTotal>"));
            pedir("GET",&format!("{ruta_liq}/xml/generado"),&sesion_ajena,"",404);
            pedir("POST",&format!("{ruta_liq}/accion/firmar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{ruta_liq}/xml/firmado"),&sesion,"",200).contains("<ds:Signature"));
            pedir("POST",&format!("{ruta_liq}/accion/reprocesar"),&sesion,"{}",200);
            pedir("POST",&format!("{ruta_liq}/accion/consultar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{ruta_liq}/xml/autorizado"),&sesion,"",200).contains("AUTORIZADO"));
            assert!(pedir("GET",&format!("{ruta_liq}/xml/pdf"),&sesion,"",200).contains("%PDF-1.4"));
            let pago_liq=format!("/proveedores/pagos/{nueva_liq}");
            let pago=json!({"id_cuenta":banco,"fecha":fecha_factura,"importe":"14.00","referencia":"Pago liquidación de prueba","clave_operacion":"9c844a3b-aedc-4552-b276-984fe2aa766e"});
            assert!(pedir("GET",&format!("/proveedores/{proveedor_ruc}/estado-de-cuenta"),&sesion,"",200).contains(alta["data"]["numero"].as_str().unwrap()));
            assert!(pedir("POST",&pago_liq,&sesion,&pago.to_string(),409).contains("retención de IVA"));
            let origen_ret=format!("/compras/retenciones/crear?origen={nueva_liq}");
            assert!(pedir("GET",&origen_ret,&sesion,"",200).contains(alta["data"]["numero"].as_str().unwrap()));
            let ret_liq=json!({"id_documento_origen":nueva_liq,"fecha":fecha_factura,"codigo_sustento":"01","parte_relacionada":"NO","lineas":[{"tipo_retencion":"iva","codigo_retencion":"3","porcentaje_retencion":"100.00"}]});
            let ret=cuerpo_local(pedir("POST","/compras/retenciones",&sesion,&ret_liq.to_string(),200));
            let id_ret=ret["data"]["id"].as_u64().unwrap();
            let xml_ret=pedir("GET",&format!("{bandeja}/retenciones/{id_ret}/xml/generado"),&sesion,"",200);
            assert!(xml_ret.contains("<codDocSustento>03</codDocSustento>")&&xml_ret.contains("<valorRetenido>2.10</valorRetenido>"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.documento'",(empresa,id_ret)).unwrap(),Some(1));
            pedir("POST",&pago_liq,&sesion,&pago.to_string(),201);
            let motivo_liq=r#"{"motivo":"Corrección de liquidación de prueba"}"#;
            pedir("POST",&format!("{archivo}/{nueva_liq}/anular"),&sesion,motivo_liq,409);
            let ajuste_liq=insertar(&mut db,"LC-AJUSTE","gasto",false);
            reglas["ajustes_inventario"]=json!(ajuste_liq);
            db.exec_drop("UPDATE co_integraciones SET reglas=? WHERE id_empresa=?",(reglas.to_string(),empresa)).unwrap();
            let stock_previo:u64=db.exec_first("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,bodega_liq,id_producto)).unwrap().unwrap();
            let borrador_liq=json!({"id_tercero":proveedor_ruc,"fecha":fecha_factura,"forma_pago":"20","clave_operacion":"317f5b53-f554-4d11-ad76-e7b7fa7aec32",
                "lineas":[{"id_producto":id_producto,"descripcion":"Prueba de reversión","cantidad":"1","precio":"4.00","iva_codigo":0}]});
            let borrador=cuerpo_local(pedir("POST",archivo,&sesion,&borrador_liq.to_string(),201))["data"]["id"].as_u64().unwrap();
            assert!(pedir("GET",&format!("{archivo}/{borrador}/anular"),&sesion,"",200).contains("Confirmar anulación"));
            pedir("POST",&format!("{archivo}/{borrador}/anular"),&sesion_ajena,motivo_liq,404);
            pedir("POST",&format!("{archivo}/{borrador}/anular"),&sesion,motivo_liq,200);
            assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,bodega_liq,id_producto)).unwrap(),Some(stock_previo));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.anulacion'",(empresa,borrador)).unwrap(),Some(1));
            pedir("POST",&format!("{archivo}/{borrador}/anular"),&sesion,motivo_liq,409);

            // La guía del traslado utiliza la misma firma y autorización sin volver a contabilizarlo.
            let bodega_destino:u64=db.exec_first("INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre,activo)
                VALUES (?,?,'GUIA-DESTINO','Bodega destino de certificación',TRUE) RETURNING id",(empresa,sucursal)).unwrap().unwrap();
            let cuenta_destino=insertar(&mut db,"GUIA-DESTINO","activo",false);
            let movimiento=json!({"tipo":"transferencia","id_producto":id_producto,"id_bodega":bodega,"id_bodega_destino":bodega_destino,
                "cantidad":"0.500","motivo":"Traslado de prueba fiscal","cuenta_origen":inventario_compra,"cuenta_destino":cuenta_destino,
                "clave_operacion":"86a5efb3-97b2-4902-97ae-ca6b300c852b"});
            let id_traslado=cuerpo_local(pedir("POST","/inventarios/movimientos",&sesion,&movimiento.to_string(),201))["data"]["id"].as_u64().unwrap();
            let guia_traslado=format!("/inventarios/movimientos/{id_traslado}/guia-remision");
            let antes_traslado=conteos(&mut db);
            pedir("POST",&guia_traslado,&sesion,&traslado.to_string(),200);
            assert!(pedir("GET",&format!("{guia_traslado}/archivo/xml"),&sesion,"",200).contains("<codEstabDestino>001</codEstabDestino>"));
            pedir("POST",&format!("{guia_traslado}/sri/firmar"),&sesion,"{}",200);
            pedir("POST",&format!("{guia_traslado}/sri/enviar"),&sesion,"{}",200);
            pedir("POST",&format!("{guia_traslado}/sri/consultar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{guia_traslado}/archivo/autorizado"),&sesion,"",200).contains("AUTORIZADO"));
            assert!(pedir("GET",&format!("{guia_traslado}/archivo/pdf"),&sesion,"",200).contains("%PDF-1.4"));
            assert_eq!(conteos(&mut db),antes_traslado);

            // Reembolso a un empleado: autorización de las facturas de origen, firma de la liquidación, pago y reversión.
            let cedula=format!("09{:08}",u64::from(std::process::id())%100_000_000);
            let persona=empresas::insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (1,?,'Empleado de reembolso')",(&cedula,)).unwrap();
            let empleado=empresas::insertar_id(&mut db,"INSERT INTO rh_empleados(id_empresa,id_sucursal,id_persona,codigo,nombre,ingreso) VALUES (?,?,?,'REEMBOLSO-01','Empleado de reembolso',?)",
                (empresa,sucursal,persona,&fecha_factura)).unwrap();
            let proveedor_empleado=empresas::insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,direccion,activo) VALUES (?,?,'cedula',?,'Empleado de reembolso','Dirección de prueba',TRUE)",
                (empresa,persona,&cedula)).unwrap();
            let pasivo_empleado=insertar(&mut db,"REEMBOLSO-PERSONAL","pasivo",false);
            let fecha_xml=format!("{}/{}/{}",&fecha_factura[8..],&fecha_factura[5..7],&fecha_factura[..4]);
            let ruc_sustento="1792049504001";
            let crear_sustento=|secuencial,comprador:&str,base:&str,iva:&str,total:&str,codigo:&str,tarifa:&str|{
                let identidad=aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision{fecha:&fecha_factura,tipo:aitrol::fiscal::TipoDocumento::Factura,ruc:ruc_sustento,ambiente:1,
                    establecimiento:"001",punto_emision:"003",secuencial,codigo_numerico:12345678}).unwrap();
                let clave=&identidad.clave_acceso;
                let xml=format!(r#"<factura id="comprobante" version="1.1.0"><infoTributaria><ambiente>1</ambiente><tipoEmision>1</tipoEmision><razonSocial>Proveedor original</razonSocial><ruc>{ruc_sustento}</ruc><claveAcceso>{clave}</claveAcceso><codDoc>01</codDoc><estab>001</estab><ptoEmi>003</ptoEmi><secuencial>{secuencial:09}</secuencial><dirMatriz>Matriz de prueba</dirMatriz></infoTributaria><infoFactura><fechaEmision>{fecha_xml}</fechaEmision><tipoIdentificacionComprador>05</tipoIdentificacionComprador><razonSocialComprador>Empleado de reembolso</razonSocialComprador><identificacionComprador>{comprador}</identificacionComprador><totalSinImpuestos>{base}</totalSinImpuestos><totalDescuento>0.00</totalDescuento><totalConImpuestos><totalImpuesto><codigo>2</codigo><codigoPorcentaje>{codigo}</codigoPorcentaje><baseImponible>{base}</baseImponible><valor>{iva}</valor></totalImpuesto></totalConImpuestos><propina>0.00</propina><importeTotal>{total}</importeTotal><moneda>DOLAR</moneda><pagos><pago><formaPago>01</formaPago><total>{total}</total></pago></pagos></infoFactura><detalles><detalle><codigoPrincipal>01</codigoPrincipal><descripcion>Gasto pagado por empleado</descripcion><cantidad>1.000</cantidad><precioUnitario>{base}</precioUnitario><descuento>0.00</descuento><precioTotalSinImpuesto>{base}</precioTotalSinImpuesto><impuestos><impuesto><codigo>2</codigo><codigoPorcentaje>{codigo}</codigoPorcentaje><tarifa>{tarifa}</tarifa><baseImponible>{base}</baseImponible><valor>{iva}</valor></impuesto></impuestos></detalle></detalles></factura>"#);
                servicios_sri.lock().unwrap().push(("sustento",xml));
                identidad.clave_acceso
            };
            let uno=crear_sustento(81,&cedula,"1.00","0.15","1.15","4","15.00");
            let dos=crear_sustento(82,&cedula,"2.00","0.00","2.00","0","0.00");
            let ajeno=crear_sustento(83,"0999999999","1.00","0.15","1.15","4","15.00");
            let tres=crear_sustento(84,&cedula,"1.00","0.15","1.15","4","15.00");
            let anulado=crear_sustento(85,&cedula,"1.00","0.15","1.15","4","15.00");
            servicios_sri.lock().unwrap().last_mut().unwrap().0="sustento-anulado";
            let formulario=pedir("GET",&format!("{archivo}/crear?modo=reembolso"),&sesion,"",200);
            assert!(formulario.contains("Reembolso de gastos a empleado")&&formulario.contains("data-liquidacion-reembolso"));
            let datos=json!({"modo":"reembolso","id_sucursal":sucursal,"id_tercero":proveedor_empleado,"fecha":fecha_factura,"forma_pago":"20","plazo_dias":0,
                "clave_operacion":"4d0617e8-52a1-4446-b28e-31f5ffe26b7a","claves_reembolso":[uno,dos],"id_cuenta_gasto":gasto,"id_cuenta_pasivo":pasivo_empleado,
                "iva_credito":true,"confirmar_gastos":true});
            let revisar=format!("{archivo}/reembolsos/revisar");
            let mut incorrecta=datos.clone();incorrecta["claves_reembolso"]=json!([ajeno]);
            pedir("POST",&revisar,&sesion,&incorrecta.to_string(),422);
            incorrecta["claves_reembolso"]=json!([anulado]);
            assert!(pedir("POST",&revisar,&sesion,&incorrecta.to_string(),422).contains("no confirmó la vigencia"));
            pedir("POST",&revisar,&sesion_ajena,&datos.to_string(),422);
            let previo=cuerpo_local(pedir("POST",&revisar,&sesion,&datos.to_string(),200));
            assert_eq!(previo["data"]["total"],315);
            assert_eq!(previo["data"]["comprobantes"].as_array().unwrap().len(),2);
            let mut incorrecta=datos.clone();incorrecta["id_cuenta_pasivo"]=json!(gasto);
            pedir("POST",archivo,&sesion,&incorrecta.to_string(),422);
            let inventario_antes=db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap();
            let alta=cuerpo_local(pedir("POST",archivo,&sesion,&datos.to_string(),201));
            let id=alta["data"]["id"].as_u64().unwrap();let asiento=alta["data"]["id_asiento"].as_u64().unwrap();
            let llamadas=servicios_sri.lock().unwrap().len();
            assert_eq!(cuerpo_local(pedir("POST","/api/v1/proveedores/documentos/liquidaciones-de-compra",&api_liq,&datos.to_string(),201)),alta);
            assert_eq!(servicios_sri.lock().unwrap().len(),llamadas);
            let mut diferente=datos.clone();diferente["clave_operacion"]=json!("4d0617e8-52a1-4446-b28e-31f5ffe26b7b");
            pedir("POST",archivo,&sesion,&diferente.to_string(),409);
            let proveedor_original:u64=match db.exec_first("SELECT id FROM erp_proveedores WHERE id_empresa=? AND identificacion=?",(empresa,ruc_sustento)).unwrap(){
                Some(id)=>id,None=>empresas::insertar_id(&mut db,"INSERT INTO erp_proveedores(id_empresa,tipo_identificacion,identificacion,nombre,activo) VALUES (?,'ruc',?,'Proveedor original',TRUE)",(empresa,ruc_sustento)).unwrap()};
            let compra_duplicada=json!({"id_tercero":proveedor_original,"numero":"001-003-000000081","fecha":fecha_factura,"forma_pago":"20","lineas":[{"descripcion":"Duplicado de sustento","cantidad":"1","precio":"1.00","tasa":"15.00"} ]});
            assert!(pedir("POST","/compras/documentos",&sesion,&compra_duplicada.to_string(),409).contains("ya sustenta una liquidación"));
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,asiento)).unwrap();
            assert_eq!(partidas.len(),3);assert!(partidas.contains(&(gasto,300,0))&&partidas.contains(&(impuesto_compras,15,0))&&partidas.contains(&(pasivo_empleado,0,315)));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),inventario_antes);
            let fiscal:String=db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?",(empresa,id)).unwrap().unwrap();
            let fiscal:serde_json::Value=serde_json::from_str(&fiscal).unwrap();assert_eq!(fiscal["reembolso"]["id_empleado"],empleado);
            let ruta=format!("{bandeja}/liquidaciones/{id}");
            let xml=pedir("GET",&format!("{ruta}/xml/generado"),&sesion,"",200);
            assert!(xml.contains("<codDocReembolso>41</codDocReembolso>")&&xml.contains("<totalComprobantesReembolso>3.15</totalComprobantesReembolso>"));
            assert_eq!(xml.matches("<reembolsoDetalle>").count(),2);
            let detalle=pedir("GET",&format!("{archivo}/{id}"),&sesion,"",200);
            assert!(detalle.contains("Reembolso de gastos al empleado")&&!detalle.contains("Registrar retención"));
            let respaldo=format!("{archivo}/{id}/sustentos/0/xml");
            assert!(pedir("GET",&respaldo,&sesion,"",200).contains(uno.as_str()));
            pedir("GET",&respaldo,&sesion_ajena,"",404);
            pedir("GET",&format!("/compras/retenciones/crear?origen={id}"),&sesion,"",404);
            let ret=json!({"id_documento_origen":id,"fecha":fecha_factura,"codigo_sustento":"01","parte_relacionada":"NO","lineas":[{"tipo_retencion":"iva","codigo_retencion":"3","porcentaje_retencion":"100.00"}]});
            assert!(pedir("POST","/compras/retenciones",&sesion,&ret.to_string(),422).contains("no genera retención"));
            let pago=json!({"id_cuenta":banco,"fecha":fecha_factura,"importe":"3.15","referencia":"Reembolso de prueba","clave_operacion":"4d0617e8-52a1-4446-b28e-31f5ffe26b7c"});
            let ruta_pago=format!("/proveedores/pagos/{id}");
            pedir("POST",&ruta_pago,&sesion,&pago.to_string(),409);
            pedir("POST",&format!("{ruta}/accion/firmar"),&sesion,"{}",200);
            pedir("POST",&format!("{ruta}/accion/reprocesar"),&sesion,"{}",200);
            pedir("POST",&format!("{ruta}/accion/consultar"),&sesion,"{}",200);
            assert!(pedir("GET",&format!("{ruta}/xml/autorizado"),&sesion,"",200).contains("<totalComprobantesReembolso>3.15</totalComprobantesReembolso>"));
            assert!(pedir("GET",&format!("{ruta}/xml/pdf"),&sesion,"",200).contains("%PDF-1.4"));
            let pago_id=cuerpo_local(pedir("POST",&ruta_pago,&sesion,&pago.to_string(),201))["data"]["id"].as_u64().unwrap();
            let saldo_pasivo=|db:&mut Conexion|db.exec_first::<i64,_>("SELECT CAST(COALESCE(SUM(debe-haber),0) AS BIGINT) FROM co_lineas WHERE id_empresa=? AND id_cuenta=?",(empresa,pasivo_empleado)).unwrap().unwrap();
            assert_eq!(saldo_pasivo(&mut db),0);
            assert_eq!(cuerpo_local(pedir("POST",&ruta_pago,&sesion,&pago.to_string(),200))["data"]["id"],pago_id);
            pedir("POST",&format!("/caja-bancos/movimientos/{pago_id}/revertir"),&sesion,r#"{"motivo":"Reversión del reembolso de prueba"}"#,200);
            assert_eq!(saldo_pasivo(&mut db),-315);
            let mes=fecha_factura[5..7].parse::<u8>().unwrap();let ejercicio=fecha_factura[..4].parse::<u16>().unwrap();
            pedir("POST","/tributario/ats",&sesion,&json!({"empresa":empresa,"ejercicio":ejercicio,"mes":mes}).to_string(),200);
            let ats:String=db.exec_first("SELECT detalle::text FROM tr_declaraciones WHERE id_empresa=? AND formato='ats'",(empresa,)).unwrap().unwrap();
            let ats:serde_json::Value=serde_json::from_str(&ats).unwrap();
            assert!(ats.as_array().unwrap().iter().any(|d|d["numero"]==alta["data"]["numero"]&&d["codigo_reembolso"]=="41"&&d["detalle_reembolso"].as_array().is_some_and(|v|v.len()==2)));
            let mut otro=datos.clone();otro["clave_operacion"]=json!("4d0617e8-52a1-4446-b28e-31f5ffe26b7d");otro["claves_reembolso"]=json!([tres]);otro["iva_credito"]=json!(false);
            let alta2=cuerpo_local(pedir("POST",archivo,&sesion,&otro.to_string(),201));
            let id2=alta2["data"]["id"].as_u64().unwrap();let asiento2=alta2["data"]["id_asiento"].as_u64().unwrap();
            let partidas:Vec<(u64,u64,u64)>=db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_empresa=? AND id_asiento=?",(empresa,asiento2)).unwrap();
            assert_eq!(partidas,vec![(gasto,115,0),(pasivo_empleado,0,115)]);
            let papel_iva=json!({"empresa":empresa,"ejercicio":ejercicio,"mes":mes}).to_string();
            pedir("POST","/tributario/formulario-104",&sesion,&papel_iva,200);
            let iva_sin_credito=|db:&mut Conexion| {
                let resumen:String=db.exec_first("SELECT resumen::text FROM tr_declaraciones WHERE id_empresa=? AND formato='formulario-104'",(empresa,)).unwrap().unwrap();
                serde_json::from_str::<serde_json::Value>(&resumen).unwrap()["iva_reembolsos_sin_credito"].as_u64().unwrap()
            };
            assert_eq!(iva_sin_credito(&mut db),15);
            pedir("POST",&format!("{archivo}/{id2}/anular"),&sesion,r#"{"motivo":"Anulación del borrador de reembolso"}"#,200);
            pedir("POST","/tributario/formulario-104",&sesion,&papel_iva,200);
            assert_eq!(iva_sin_credito(&mut db),0);
            assert_eq!(saldo_pasivo(&mut db),-315);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),inventario_antes);
        }).await.unwrap();
        servidor.abort();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn seguimientos_ambulatorios_respetan_atencion_y_empresa_en_postgresql() {
        use std::io::{Read, Write};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = configurar_base(&valores).unwrap();
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()", ()).unwrap().as_deref(), Some("aitrol_pruebas"));
        let sufijo = u64::from(std::process::id());
        let mut crear_empresa = |orden| db.exec_first::<u64,_>("INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente)
            VALUES (?,'Seguimiento sintético',FALSE) RETURNING id", (format!("9{:012}", sufijo * 10 + orden),)).unwrap().unwrap();
        let propia = crear_empresa(0u64);
        let externa = crear_empresa(1u64);
        let crear_actor = |db: &mut Conexion, empresa, nombre| db.exec_first::<u64,_>("INSERT INTO users (id_empresa,name,email,is_admin,password)
            VALUES (?,?,?,TRUE,'sesión sintética') RETURNING id", (empresa, nombre, format!("{nombre}-{empresa}@example.invalid"))).unwrap().unwrap();
        let profesional = crear_actor(&mut db, propia, "Profesional");
        let revisor = crear_actor(&mut db, propia, "Revisor");
        let ajeno = crear_actor(&mut db, externa, "Ajeno");
        let persona = db.exec_first::<u64,_>("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre)
            VALUES (3,?,'Paciente de seguimiento') RETURNING id", (format!("SEG-{sufijo}"),)).unwrap().unwrap();
        let paciente = db.exec_first::<u64,_>("INSERT INTO amb_pacientes (id_empresa,id_persona) VALUES (?,?) RETURNING id", (propia,persona)).unwrap().unwrap();
        let turno = db.exec_first::<u64,_>("INSERT INTO amb_turnos (id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado)
            VALUES (?,?,?,?,NOW(),NOW(),'consulta','atendido') RETURNING id", (propia,paciente,profesional,profesional)).unwrap().unwrap();
        let nuevo_turno = db.exec_first::<u64,_>("INSERT INTO amb_turnos (id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado)
            VALUES (?,?,?,?,NOW(),NOW(),'consulta','atencion') RETURNING id", (propia,paciente,profesional,profesional)).unwrap().unwrap();
        let otra_persona = db.exec_first::<u64,_>("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre)
            VALUES (3,?,'Otra persona de seguimiento') RETURNING id", (format!("SEG-OTRA-{sufijo}"),)).unwrap().unwrap();
        let otro_paciente = db.exec_first::<u64,_>("INSERT INTO amb_pacientes (id_empresa,id_persona) VALUES (?,?) RETURNING id", (propia,otra_persona)).unwrap().unwrap();
        let otro_turno = db.exec_first::<u64,_>("INSERT INTO amb_turnos (id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado)
            VALUES (?,?,?,?,NOW(),NOW(),'consulta','atencion') RETURNING id", (propia,otro_paciente,profesional,profesional)).unwrap().unwrap();
        let cifrado = Arc::new(crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"S".repeat(32), "").unwrap());
        let mut alta = |tipo, clave, titulo| db.exec_first::<u64,_>("INSERT INTO amb_registros (id_turno,id_usuario,tipo,clave,contenido,created_at)
            VALUES (?,?,?,CAST(? AS UUID),?,NOW()) RETURNING id",
            (turno,profesional,tipo,clave,cifrado.sellar_valor(&json!({"amb_titulo": titulo})).unwrap())).unwrap().unwrap();
        let resultado = alta("biopsia", "55555555-5555-4555-a555-555555555555", "Informe de biopsia de prueba");
        let referencia = alta("interconsulta", "66666666-6666-4666-a666-666666666666", "Interconsulta de prueba");
        drop(db);

        let mut estado = estado_prueba();
        estado.base = base.clone();
        estado.cifrado_clinico = Some(cifrado);
        let cookie = |id| emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
            .to_str().unwrap().split(';').next().unwrap().to_owned();
        let (sesion, delegada, otra) = (cookie(profesional), cookie(revisor), cookie(ajeno));
        let app = crate::modulos::clinica::http::rutas().with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let pedir = |verbo: &str, ruta: &str, cookie: &str, datos: &str, estado: u16| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                write!(tcp, "{verbo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{datos}", datos.len()).unwrap();
                let mut bytes = Vec::new();
                tcp.read_to_end(&mut bytes).unwrap();
                let respuesta = String::from_utf8_lossy(&bytes).into_owned();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {estado} ")), "{verbo} {ruta}: {respuesta:.300}");
                respuesta
            };
            let bandeja = "/ambulatorio/seguimientos";
            let ruta = format!("{bandeja}/{resultado}");
            let listado = pedir("GET", bandeja, &sesion, "", 200);
            assert!(listado.contains(&ruta) && listado.contains("cache-control: private, no-store"));
            assert!(listado.contains("Faltan 6 datos personales") && listado.contains("fecha de nacimiento"));
            let por_paciente = format!("{bandeja}?turno={turno}");
            assert!(pedir("GET", &por_paciente, &sesion, "", 200).contains(&ruta));
            pedir("GET", &por_paciente, &otra, "", 404);
            assert!(pedir("GET", &ruta, &sesion, "", 200).contains("Informe de biopsia de prueba"));
            assert!(pedir("GET", &ruta, &sesion, "", 200).contains(&format!("/ambulatorio?control_de={turno}#nuevo-turno")));
            let control = format!("/ambulatorio?control_de={turno}");
            let formulario = pedir("GET", &control, &sesion, "", 200);
            assert!(formulario.contains("Agendar control") && formulario.contains(&format!(r#"value="SEG-{sufijo}""#)));
            pedir("GET", &control, &otra, "", 404);
            let ficha = pedir("GET", &format!("/ambulatorio/turnos/{turno}?panel=biopsias"), &sesion, "", 200);
            assert!(ficha.contains(&ruta) && ficha.contains("Datos personales incompletos") && ficha.contains("Completar datos personales"));
            assert!(ficha.contains("data-clinica-selector") && ficha.contains("Navegación rápida de la historia clínica"));
            if let Some(destino)=std::env::var_os("AITROL_PRUEBA_VISTA_MOVIL") {
                let destino=std::path::PathBuf::from(destino);
                assert!(destino.starts_with(std::path::PathBuf::from(&perfil).parent().unwrap()));
                std::fs::write(destino.join("vista-ambulatorio-movil.html"),ficha.split_once("\r\n\r\n").map_or(ficha.as_str(),|(_,html)|html)).unwrap();
            }
            let datos_personales = format!("/ambulatorio/turnos/{turno}/datos-personales");
            pedir("POST", &datos_personales, &otra, "hosp_celular=0990123456", 404);
            pedir("POST", &datos_personales, &sesion, "hosp_celular=0990123456", 303);
            pedir("GET", &ruta, &otra, "", 404);
            let ajeno_form = format!("revision=0&responsable={ajeno}&prioridad=critica&estado=pendiente");
            pedir("POST", &ruta, &otra, &ajeno_form, 404);
            pedir("POST", &ruta, &sesion, &ajeno_form, 422);
            let asignacion = format!("revision=0&responsable={revisor}&prioridad=critica&estado=pendiente&vencimiento=2000-01-01");
            pedir("POST", &ruta, &sesion, &asignacion, 303);
            pedir("POST", &ruta, &sesion, &asignacion, 409);
            assert!(pedir("GET", &format!("{bandeja}?alcance=mios"), &delegada, "", 200).contains("Plazo vencido"));
            let mut db = Conexion::abrir(base).unwrap();
            assert_eq!(db.exec_first::<String,_>("SELECT celular FROM personas WHERE id=?",(persona,)).unwrap().as_deref(),Some("0990123456"));
            let fecha_control = db.exec_first::<String,_>("SELECT TO_CHAR(CURRENT_DATE + 2, 'YYYY-MM-DD')", ()).unwrap().unwrap();
            let reservar = format!("tipo_documento=3&amb_documento=SEG-{sufijo}&tipo=consulta&id_profesional={profesional}&inicio={fecha_control}T10%3A00&duracion=30");
            pedir("POST", "/ambulatorio/turnos", &sesion, &reservar, 303);
            assert!(db.exec_first::<u64,_>("SELECT id FROM amb_turnos WHERE id_paciente=? AND id_empresa=? AND estado='agendado'", (paciente, propia)).unwrap().is_some());
            let revision = db.exec_first::<u64,_>("SELECT MAX(id) FROM amb_seguimientos WHERE id_registro = ?", (resultado,)).unwrap().unwrap();
            let confirmar = format!("revision={revision}&responsable={revisor}&prioridad=critica&estado=revisado&nota=Control+acordado");
            pedir("POST", &ruta, &delegada, &confirmar, 303);
            assert!(!pedir("GET", bandeja, &sesion, "", 200).contains(&ruta));
            assert!(pedir("GET", &format!("{bandeja}?estado=gestionados"), &sesion, "", 200).contains(&ruta));
            assert!(pedir("GET", &ruta, &sesion, "", 200).contains("Control acordado"));
            let nota = db.exec_first::<String,_>("SELECT contenido FROM amb_seguimientos WHERE id_registro = ? ORDER BY id DESC LIMIT 1", (resultado,)).unwrap().unwrap();
            assert!(!nota.contains("Control acordado"));
            let ruta_referencia = format!("{bandeja}/{referencia}");
            let referencias = format!("{bandeja}?tipo=interconsultas");
            assert!(pedir("GET", &referencias, &sesion, "", 200).contains(&ruta_referencia));
            let avanzar = |revision, estado| format!("revision={revision}&responsable={profesional}&prioridad=normal&estado={estado}&nota=Nota+de+prueba");
            pedir("POST", &ruta_referencia, &sesion, &avanzar(0, "cerrada"), 422);
            let mut revision = 0;
            for estado in ["enviada", "respondida", "cerrada"] {
                pedir("POST", &ruta_referencia, &sesion, &avanzar(revision, estado), 303);
                revision = db.exec_first::<u64,_>("SELECT MAX(id) FROM amb_seguimientos WHERE id_registro = ?", (referencia,)).unwrap().unwrap();
            }
            assert!(!pedir("GET", &referencias, &sesion, "", 200).contains(&ruta_referencia));

            let medicacion = format!("/ambulatorio/turnos/{turno}/medicacion");
            let medicacion_nueva = format!("/ambulatorio/turnos/{nuevo_turno}/medicacion");
            let medicacion_ajena = format!("/ambulatorio/turnos/{otro_turno}/medicacion");
            assert!(pedir("GET", &medicacion, &sesion, "", 200).contains("Registrar medicamento"));
            pedir("GET", &medicacion, &otra, "", 404);
            let datos = "nombre=Medicamento+ficticio&dosis=10+unidades&via=V%C3%ADa+de+prueba&frecuencia=Frecuencia+de+prueba&fuente=paciente";
            let alta = format!("{datos}&clave=77777777-7777-4777-a777-777777777777");
            pedir("POST", &medicacion, &sesion, &alta, 303);
            pedir("POST", &medicacion, &sesion, &alta, 303);
            let (id, revision, contenido) = db.exec_first::<(u64,u64,String),_>("SELECT m.id,c.id,c.contenido FROM amb_medicaciones m
                JOIN amb_medicacion_cambios c ON c.id_medicacion=m.id WHERE m.id_paciente=?", (paciente,)).unwrap().unwrap();
            assert!(!contenido.contains("Medicamento ficticio"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM amb_medicacion_cambios WHERE id_medicacion=?", (id,)).unwrap(), Some(1));
            assert!(pedir("GET", &medicacion_nueva, &sesion, "", 200).contains("Medicamento ficticio"));
            let receta = format!("/ambulatorio/turnos/{nuevo_turno}?panel=recetas");
            assert!(pedir("GET", &receta, &sesion, "", 200).contains("Medicamento ficticio"));
            let actualizar = format!("{medicacion_nueva}/{id}");
            let suspension = format!("{datos}&revision={revision}&estado=suspendida");
            pedir("POST", &format!("{medicacion_ajena}/{id}"), &sesion, &suspension, 404);
            pedir("POST", &actualizar, &otra, &suspension, 404);
            pedir("POST", &actualizar, &sesion, &suspension, 422);
            let suspender = format!("{suspension}&motivo=Motivo+de+prueba");
            pedir("POST", &actualizar, &sesion, &suspender, 303);
            pedir("POST", &actualizar, &sesion, &suspender, 409);
            assert!(!pedir("GET", &receta, &sesion, "", 200).contains("Medicamento ficticio"));
            let antecedentes = pedir("GET", &format!("{medicacion_nueva}?historial={id}"), &sesion, "", 200);
            assert!(antecedentes.contains("Suspendida") && antecedentes.contains("Motivo de prueba") && antecedentes.contains("Activa"));
            pedir("GET", &format!("{medicacion_ajena}?historial={id}"), &sesion, "", 404);
        }).await.unwrap();
        servidor.abort();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere la base PostgreSQL descartable aitrol_pruebas con las migraciones de Laravel"]
    async fn accesos_clinicos_y_turnos_funcionan_en_postgresql() {
        use std::io::{Read, Write};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let archivos_pruebas = std::path::Path::new(&perfil).parent().unwrap().join("archivos-privados");
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = Base::Postgres(crate::postgresql::Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        });
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(db.exec_first::<String, _>("SELECT current_database()", ()).unwrap().as_deref(), Some("aitrol_pruebas"));
        let sufijo = u64::from(std::process::id()) * 2;
        let mut empresa = |numero, pendiente| -> (u64, u64) {
            let empresa = db.exec_first::<u64, _>("INSERT INTO erp_empresas (ruc, razon_social, configuracion_inicial_pendiente)
                VALUES (?, 'Clínica de prueba', ?) RETURNING id", (format!("{:010}001", 8_000_000_000 + sufijo + numero), pendiente)).unwrap().unwrap();
            let usuario = db.exec_first::<u64, _>("INSERT INTO users (id_empresa,name,email,is_admin,password)
                VALUES (?, 'Profesional de prueba', ?, TRUE, 'sesión sintética') RETURNING id",
                (empresa, format!("clinica-{empresa}@example.invalid"))).unwrap().unwrap();
            (empresa, usuario)
        };
        let (propia, profesional) = empresa(0_u64, false);
        let (ajena, otro_profesional) = empresa(1_u64, false);
        let revisor = db.exec_first::<u64,_>("INSERT INTO users (id_empresa,name,email,is_admin,password)
            VALUES (?,'Revisor de prueba',?,TRUE,'sesión sintética') RETURNING id",
            (propia,format!("revisor-{propia}@example.invalid"))).unwrap().unwrap();
        let fecha = db.exec_first::<String, _>("SELECT CAST(CURRENT_DATE AS TEXT)", ()).unwrap().unwrap();
        db.exec_drop("INSERT INTO hosp_camas (id_empresa,unidad,habitacion,codigo,estado) VALUES
            (?,'uci','Sala propia','CAMA-PROPIA','disponible'),(?,'uci','Sala ajena','CAMA-AJENA','disponible')", (propia, ajena)).unwrap();

        let mut estado = estado_prueba();
        estado.base = base.clone();
        estado.archivos_privados = archivos_pruebas;
        estado.cifrado_clinico = Some(Arc::new(
            crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"A".repeat(32), "").unwrap(),
        ));
        let cookie = |id| {
            emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
                .to_str().unwrap().split(';').next().unwrap().to_owned()
        };
        let sesion_propia = cookie(profesional);
        let sesion_ajena = cookie(otro_profesional);
        let sesion_revisor = cookie(revisor);
        let app = Router::new()
            .merge(crate::modulos::clinica::http::rutas())
            .merge(crate::modulos::configuracion::http::rutas())
            .merge(crate::modulos::contabilidad::rutas())
            .merge(crate::modulos::inventarios::rutas())
            .merge(crate::modulos::comercial::http::rutas())
            .merge(crate::modulos::clientes::http::rutas())
            .merge(crate::modulos::proveedores::rutas())
            .route("/configuraciones/contexto-operativo", post(panel::http::contexto))
            .with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let mut db = Conexion::abrir(base).unwrap();
            let peticion = |metodo: &str, ruta: &str, cookie: &str, cuerpo: &str, estado: u16| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let tipo = if cuerpo.starts_with('{') { "application/json" } else { "application/x-www-form-urlencoded" };
                let acepta = if cuerpo.starts_with('{') && (ruta.starts_with("/configuraciones/usuarios") || ruta.starts_with("/contabilidad/asientos") || ruta.starts_with("/inventarios/") || ruta.starts_with("/compras/ordenes-compra") || ruta.starts_with("/ventas/retenciones") || ruta.ends_with("/respaldo") || ruta.ends_with("/cobro") || ruta.ends_with("/contabilizar") || ruta.starts_with("/hospital/")) { "application/json" } else { "*/*" };
                let credencial = if ruta.starts_with("/api/v1/contabilidad/") {
                    format!("Authorization: Bearer {cookie}")
                } else {
                    format!("Cookie: {cookie}")
                };
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{credencial}\r\nAccept: {acepta}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = Vec::new();
                tcp.read_to_end(&mut respuesta).unwrap();
                let respuesta = String::from_utf8_lossy(&respuesta).into_owned();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {estado} ")), "{metodo} {ruta}, esperado {estado}: {respuesta:.380}");
                respuesta
            };
            crate::modulos::contabilidad::pruebas::catalogos_web(
                &mut db, &peticion, (propia, profesional, &sesion_propia), (ajena, &sesion_ajena),
            );
            let usuarios = "/configuraciones/usuarios";
            let roles = "/configuraciones/roles";
            let menu = "/configuraciones/menu";
            let bitacora = "/auditoria/bitacora";
            let ubicaciones = "/configuraciones/ubicaciones";
            let opciones = "/configuraciones/ubicaciones/opciones";
            peticion("GET", usuarios, "", "", 303);
            peticion("GET", menu, &sesion_propia, "", 403);
            peticion("GET", ubicaciones, &sesion_propia, "", 403);
            let paises = peticion("GET", &format!("{opciones}?nivel=pais&q=ecu"), &sesion_propia, "", 200);
            assert!(paises.contains(r#""text":"Ecuador""#));
            let sin_padre = peticion("GET", &format!("{opciones}?nivel=ciudad"), &sesion_propia, "", 200);
            assert!(sin_padre.contains(r#""results":[]"#));
            peticion("GET", &format!("{usuarios}/{otro_profesional}"), &sesion_propia, "", 404);
            let alta_cuenta = format!("primer_nombre=Usuario&primer_apellido=Sintetico&email=usuario-{sufijo}%40example.invalid&password=TemporalPruebaSolo02&password_confirmation=TemporalPruebaSolo02&tipo_identificacion=pasaporte&identificacion=TEST-{sufijo}&telefono=0999999999");
            assert!(peticion("GET", &format!("{usuarios}/crear"), &sesion_propia, "", 200).contains("Clave temporal"));
            peticion("POST", usuarios, &sesion_propia, &alta_cuenta, 303);
            peticion("POST", usuarios, &sesion_propia, &alta_cuenta, 422);
            let (cuenta, persona, clave) = db.exec_first::<(u64, u64, String), _>(
                "SELECT id, id_persona, password FROM users WHERE email = ? AND debe_cambiar_clave = TRUE AND is_admin = FALSE",
                (format!("usuario-{sufijo}@example.invalid"),),
            ).unwrap().unwrap();
            assert!(bcrypt::verify("TemporalPruebaSolo02", &clave).unwrap());
            assert!(peticion("GET", &format!("{usuarios}/{cuenta}"), &sesion_propia, "", 200).contains("0999999999"));
            peticion("GET", &format!("{usuarios}/{cuenta}/editar"), &sesion_propia, "", 200);
            peticion("GET", &format!("{usuarios}/{cuenta}/foto"), &sesion_propia, "", 404);
            assert!(peticion("GET", &format!("{usuarios}?q=Usuario"), &sesion_propia, "", 200).contains("Usuario Sintetico"));
            peticion("GET", &format!("{usuarios}/{cuenta}/editar"), &sesion_ajena, "", 404);
            peticion("PUT", &format!("{usuarios}/{cuenta}"), &sesion_propia,
                &format!("name=Usuario+Actualizado&email=usuario-{sufijo}%40example.invalid&activo=0"), 303);
            assert_eq!(db.exec_first::<(bool, Option<u64>), _>("SELECT activo, id_persona FROM users WHERE id = ?", (cuenta,)).unwrap(), Some((false, Some(persona))));
            let respuesta = peticion("PUT", &format!("{usuarios}/{cuenta}"), &sesion_propia,
                &json!({"name":"Usuario actualizado","email":format!("usuario-{sufijo}@example.invalid"),"activo":false}).to_string(), 200);
            let data: serde_json::Value = serde_json::from_str(respuesta.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(data["data"]["id_persona"], persona);
            assert_eq!(data["data"]["telefono"], "0999999999");
            let permiso = |db: &mut Conexion, empresa| db.exec_first::<u64, _>(
                "INSERT INTO permisos (id_empresa, opcion, accion) VALUES (?, 'clientes.index', 'leer') RETURNING id",
                (empresa,),
            ).unwrap().unwrap();
            let permiso_propio = permiso(&mut db, propia);
            let permiso_ajeno = permiso(&mut db, ajena);
            peticion("GET", roles, &sesion_propia, "", 200);
            peticion("POST", roles, &sesion_propia, &format!("nombre=Ventas&permisos%5B%5D={permiso_ajeno}"), 422);
            peticion("POST", roles, &sesion_propia, &format!("nombre=Ventas&permisos%5B%5D={permiso_propio}"), 303);
            let rol = db.exec_first::<u64, _>("SELECT id FROM roles WHERE id_empresa = ? AND nombre = 'Ventas'", (propia,)).unwrap().unwrap();
            peticion("PUT", &format!("{roles}/{rol}"), &sesion_ajena, "nombre=Ajeno", 404);
            peticion("PUT", &format!("{roles}/{rol}"), &sesion_propia, &format!("nombre=Facturacion&permisos%5B%5D={permiso_propio}"), 303);
            let accesos = format!("{usuarios}/{cuenta}/permisos");
            peticion("GET", &accesos, &sesion_propia, "", 200);
            peticion("PUT", &accesos, &sesion_propia, &format!("roles%5B%5D={rol}&directos%5B{permiso_propio}%5D=0"), 303);
            assert_eq!(db.exec_first::<bool, _>("SELECT permitido FROM permiso_usuario WHERE id_empresa = ? AND id_usuario = ? AND id_permiso = ?", (propia, cuenta, permiso_propio)).unwrap(), Some(false));
            let borrado = format!("{roles}/{rol}");
            peticion("DELETE", &borrado, &sesion_propia, "", 303);
            assert!(db.exec_first::<u64, _>("SELECT id_rol FROM rol_usuario WHERE id_rol = ?", (rol,)).unwrap().is_none());
            db.exec_drop("INSERT INTO auditoria_eventos (id_empresa,nivel,origen,evento,solicitud,metodo,estado_http,created_at,modulo,usuario_nombre) VALUES
                (?,'info','http','Evento propio', gen_random_uuid(), 'GET', 200, TIMESTAMP '2026-11-27 05:00:00', 'ventas','Operador Uno'),
                (?,'warning','http','Evento ajeno', gen_random_uuid(), 'GET', 422, TIMESTAMP '2026-11-27 05:00:00', 'ventas','Operador Dos'),
                (NULL,'error','aplicacion','Evento sistema', gen_random_uuid(), 'GET', 500, TIMESTAMP '2026-11-27 04:59:59', 'otros',NULL)",
                (propia, ajena)).unwrap();
            let propios = peticion("GET", &format!("{bitacora}?ambito=todas"), &sesion_propia, "", 200);
            assert!(propios.contains("Evento propio") && !propios.contains("Evento ajeno") && !propios.contains("Evento sistema"));
            db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente = TRUE WHERE id = ?", (propia,)).unwrap();
            peticion("GET", bitacora, &sesion_propia, "", 302);
            peticion("GET", usuarios, &sesion_propia, "", 200);
            db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente = FALSE WHERE id = ?", (propia,)).unwrap();
            db.exec_drop("UPDATE users SET is_admin_global = TRUE WHERE id = ?", (profesional,)).unwrap();
            assert!(peticion("GET", ubicaciones, &sesion_propia, "", 200).contains("Explorar catálogo"));
            let codigos = db.exec::<String, _>("SELECT codigo FROM paises", ()).unwrap();
            let codigo = (b'A'..=b'Z').rev().map(|letra| format!("X{}", char::from(letra)))
                .find(|codigo| !codigos.contains(codigo)).expect("Código sintético disponible");
            peticion("POST", ubicaciones, &sesion_propia, &format!("tipo=pais&nombre=Pueblo+de+prueba+{sufijo}&codigo={}", codigo.to_ascii_lowercase()), 303);
            peticion("POST", ubicaciones, &sesion_propia, &format!("tipo=pais&nombre=Duplicado&codigo={codigo}"), 422);
            let pais = db.exec_first::<u64, _>("SELECT id FROM paises WHERE codigo = ?", (&codigo,)).unwrap().unwrap();
            peticion("POST", ubicaciones, &sesion_propia, &format!("tipo=provincia&nombre=Provincia+de+prueba&id_pais={pais}"), 303);
            let provincia = db.exec_first::<u64, _>("SELECT id FROM provincias WHERE id_pais = ?", (pais,)).unwrap().unwrap();
            peticion("POST", ubicaciones, &sesion_propia, &format!("tipo=ciudad&nombre=Ciudad+de+prueba&id_provincia={provincia}"), 303);
            peticion("POST", ubicaciones, &sesion_propia, "tipo=ciudad&nombre=Sin+padre&id_provincia=999999999", 422);
            let ciudad = db.exec_first::<u64, _>("SELECT id FROM ciudades WHERE id_provincia = ?", (provincia,)).unwrap().unwrap();
            let jerarquia = peticion("GET", &format!("{opciones}?seleccion=1&ciudad={ciudad}"), &sesion_ajena, "", 200);
            for etiqueta in ["Ciudad de prueba", "Provincia de prueba", "Pueblo de prueba"] {
                assert!(jerarquia.contains(etiqueta));
            }
            db.exec_drop("DELETE FROM ciudades WHERE id = ?", (ciudad,)).unwrap();
            db.exec_drop("DELETE FROM provincias WHERE id = ?", (provincia,)).unwrap();
            db.exec_drop("DELETE FROM paises WHERE id = ?", (pais,)).unwrap();
            let todos = peticion("GET", &format!("{bitacora}?ambito=todas&nivel=warning&modulo=ventas&usuario=operador&desde=2026-11-27&hasta=2026-11-27"), &sesion_propia, "", 200);
            assert!(todos.contains("Evento ajeno") && !todos.contains("Evento propio") && !todos.contains("Evento sistema"));
            let sistema = peticion("GET", &format!("{bitacora}?ambito=sistema"), &sesion_propia, "", 200);
            assert!(sistema.contains("Evento sistema") && sistema.contains("26/11/2026 23:59:59") && !sistema.contains("Evento propio"));
            let alta_grupo = |nombre| format!("nombre={nombre}&icono=bi-folder&orden=32000&activo=1&solo_administrador=0");
            peticion("GET", &format!("{menu}?crear=1"), &sesion_propia, "", 200);
            peticion("POST", menu, &sesion_propia, &alta_grupo("FueraDeRango").replace("32000", "65432"), 422);
            let nombre_grupo = format!("GrupoSintetico{sufijo}");
            let nombre_enlace = format!("EnlaceSintetico{sufijo}");
            peticion("POST", menu, &sesion_propia, &alta_grupo(&nombre_grupo), 303);
            let grupo = db.exec_first::<u64, _>("SELECT id FROM menu WHERE nombre = ?", (&nombre_grupo,)).unwrap().unwrap();
            let alta_enlace = format!("{}&padre_id={grupo}&ruta=configuracion.roles.index", alta_grupo(&nombre_enlace));
            peticion("POST", menu, &sesion_propia, &alta_enlace, 303);
            let enlace = db.exec_first::<u64, _>("SELECT id FROM menu WHERE nombre = ?", (&nombre_enlace,)).unwrap().unwrap();
            peticion("PUT", &format!("{menu}/{grupo}"), &sesion_propia, &format!("{}&padre_id={grupo}", alta_grupo(&nombre_grupo)), 422);
            peticion("DELETE", &format!("{menu}/{grupo}"), &sesion_propia, "", 422);
            peticion("DELETE", &format!("{menu}/{enlace}"), &sesion_propia, "", 303);
            peticion("DELETE", &format!("{menu}/{grupo}"), &sesion_propia, "", 303);
            db.exec_drop("UPDATE users SET is_admin_global = FALSE WHERE id = ?", (profesional,)).unwrap();
            peticion("GET", "/hospital", "", "", 303);
            let portada = peticion("GET", "/hospital", &sesion_propia, "", 200);
            for enlace in ["Área médica y hospitalización", "/hospital/servicios/resultados", "/hospital/servicios/radioterapia", "/hospital/servicios/quimioterapia", "/hospital/servicios/alta"] {
                assert!(portada.contains(enlace));
            }
            let camas = peticion("GET", "/hospital/recepcion", &sesion_propia, "", 200);
            assert!(camas.contains("CAMA-PROPIA") && !camas.contains("CAMA-AJENA"));
            peticion("GET", "/hospital/servicios/uci", &sesion_propia, "", 200);
            peticion("GET", "/ambulatorio?vista=semana", &sesion_propia, "", 200);
            let profesionales = peticion("GET", "/ambulatorio/selectores/profesionales?q=&page=1", &sesion_propia, "", 200);
            assert!(profesionales.contains("Profesional de prueba"));
            for campo in ["consultorio", "especialidad", "seguro"] {
                let opciones = peticion("GET", &format!("/ambulatorio/selectores/{campo}?q=&page=1"), &sesion_propia, "", 200);
                assert!(opciones.contains(r#""results":[]"#));
            }
            let agenda = peticion("GET", "/ambulatorio", &sesion_propia, "", 200);
            assert!(agenda.contains("Crear consultorio") && agenda.contains("Crear especialidad") && agenda.contains("Crear profesional"));
            assert!(agenda.contains("Fecha de nacimiento") && agenda.contains("Más datos del domicilio") && agenda.contains("Cortesía"));
            assert!(agenda.contains(r#"<option value="procedimiento">Procedimiento</option>"#));
            let catalogos = "/configuraciones/catalogos-ambulatorio";
            peticion("GET", &format!("{catalogos}?campo=consultorio&quirofano=1"), &sesion_propia, "", 200);
            for opcion in [
                "campo=consultorio&nombre=Sala+de+prueba&es_quirofano=0",
                "campo=consultorio&nombre=Sala+quirurgica&es_quirofano=1",
                "campo=especialidad&nombre=Especialidad+de+prueba",
                "campo=seguro&nombre=Convenio+de+prueba",
            ] {
                peticion("POST", catalogos, &sesion_propia, opcion, 303);
            }
            peticion("POST", catalogos, &sesion_propia, "campo=consultorio&nombre=SALA+de+prueba", 422);
            let correo_profesional = format!("profesional-{sufijo}%40example.invalid");
            let alta = format!("campo=profesional&nombre=Profesional+creado&correo={correo_profesional}&password=TemporalPruebaSolo01&password_confirmation=TemporalPruebaSolo01");
            peticion("POST", catalogos, &sesion_propia, &alta, 303);
            peticion("POST", catalogos, &sesion_propia, &alta, 422);
            let (id_nuevo, debe_cambiar, es_admin) = db.exec_first::<(u64, bool, bool), _>(
                "SELECT id, debe_cambiar_clave, is_admin FROM users WHERE email = ?", (correo_profesional.replace("%40", "@"),),
            ).unwrap().unwrap();
            assert!(debe_cambiar && !es_admin);
            let opciones = peticion("GET", "/ambulatorio/catalogos/opciones", &sesion_propia, "", 200);
            assert!(opciones.contains(&format!(r#""id":"{id_nuevo}","nombre":"Profesional creado""#)));
            assert!(opciones.contains(r#""es_quirofano":true,"nombre":"Sala quirurgica""#));
            let opciones_ajenas = peticion("GET", "/ambulatorio/catalogos/opciones", &sesion_ajena, "", 200);
            assert!(!opciones_ajenas.contains("Profesional creado") && !opciones_ajenas.contains("Especialidad de prueba"));
            let agenda = peticion("GET", "/ambulatorio", &sesion_propia, "", 200);
            assert!(agenda.contains(r#"<optgroup label="Quirófanos">"#) && agenda.contains("Sala de prueba"));
            let reserva = "aaaa1111-0000-4000-a000-000000000001";
            let datos = format!("tipo_documento=3&amb_documento=PRUEBA{sufijo}&amb_nombre=PacienteFicticio&amb_apellido=Prueba&amb_email=persona%40example.invalid&amb_nacimiento=1985-04-10&amb_urbanizacion=Urb+ficticia&amb_direccion=Domicilio+ficticio&tipo=consulta&id_profesional={profesional}&inicio={fecha}T09%3A00&duracion=30&consultorio=SALA+DE+PRUEBA&especialidad=Especialidad+de+prueba&seguro=Convenio+de+prueba&cortesia=1&clave_reserva={reserva}");
            peticion("POST", "/ambulatorio/turnos", &sesion_propia, &datos, 303);
            peticion("POST", "/ambulatorio/turnos", &sesion_propia, &datos, 303);
            peticion("POST", "/ambulatorio/turnos", &sesion_propia, &datos.replace("duracion=30", "duracion=35"), 409);
            peticion("POST", "/ambulatorio/turnos", &sesion_propia, &datos.replace(reserva, "aaaa1111-0000-4000-a000-000000000002"), 409);
            let buscada = peticion("POST", "/ambulatorio/pacientes/identificar", &sesion_propia, &format!("tipo_documento=3&amb_documento=prueba{sufijo}"), 200);
            assert!(buscada.contains(r#""nombre":"PacienteFicticio""#) && buscada.contains(r#""fecha_nacimiento":"1985-04-10""#) && buscada.contains("Domicilio ficticio"));
            let documento = json!({"tipo_documento":3,"amb_documento":format!("PRUEBA{sufijo}")});
            assert!(peticion("POST", "/ambulatorio/pacientes/identificar", &sesion_propia, &documento.to_string(), 200).contains("Urb ficticia"));
            let guardado = db.exec_first::<(u64, bool), _>("SELECT id, cortesia FROM amb_turnos WHERE id_empresa = ?", (propia,)).unwrap().unwrap();
            assert!(guardado.1);
            let turno = db.exec_first::<u64, _>("SELECT id FROM amb_turnos WHERE id_empresa = ?", (propia,)).unwrap().unwrap();
            let ruta = format!("/ambulatorio/turnos/{turno}");
            peticion("GET", &ruta, &sesion_ajena, "", 404);
            let datos = format!("revision=1&id_profesional={profesional}&inicio={fecha}T11%3A00&duracion=45");
            peticion("POST", &format!("{ruta}/reprogramar"), &sesion_propia, &datos, 303);
            peticion("POST", &format!("{ruta}/recepcion"), &sesion_propia, "estado=espera", 303);
            let vista_triaje = peticion("GET", &format!("{ruta}?panel=triaje&vista=dividida&principal=triaje"), &sesion_propia, "", 200);
            let (izquierda, derecha) = vista_triaje.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(izquierda.contains("Guardar triaje") && izquierda.contains(r#"name="amb_saturacion""#));
            assert!(!derecha.contains("data-registro-clinico"));
            let registros = format!("{ruta}/registros");
            let mut toma = json!({"tipo_registro":"triaje","clave":"aaaa0000-0000-4000-a000-000000000001",
                "amb_presion_sistolica":"110","amb_presion_diastolica":"70","amb_saturacion":"101"});
            peticion("POST", &registros, &sesion_propia, &toma.to_string(), 422);
            toma["amb_saturacion"] = json!("98");
            peticion("POST", &registros, &sesion_ajena, &toma.to_string(), 404);
            peticion("POST", &registros, &sesion_propia, &toma.to_string(), 200);
            peticion("POST", &registros, &sesion_propia, &toma.to_string(), 200);
            let conteo = db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM amb_registros WHERE id_turno = ? AND tipo = 'triaje'", (turno,),
            ).unwrap();
            assert_eq!(conteo, Some(1));
            peticion("POST", &format!("{ruta}/atencion"), &sesion_propia, "estado=atencion", 303);
            let orden = json!({"tipo_registro":"orden_lab","clave":"aaaa0000-0000-4000-a000-000000000002",
                "amb_titulo":"Orden ficticia","amb_detalle":"Detalle ficticio"});
            peticion("POST", &registros, &sesion_propia, &orden.to_string(), 200);
            let orden_id = db.exec_first::<u64, _>(
                "SELECT id FROM amb_registros WHERE id_turno = ? AND tipo = 'orden_lab'", (turno,),
            ).unwrap().unwrap();
            peticion("POST", &format!("{ruta}/atencion"), &sesion_propia, "estado=atendido", 409);
            let php = |codigo, argumentos: &[&str]| {
                let programa = std::env::var_os("AITROL_PRUEBA_PHP").unwrap_or_else(|| "php".into());
                let proceso = std::process::Command::new(programa)
                    .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())
                    .args(["-r", codigo, "--"]).args(argumentos).output().unwrap();
                assert!(proceso.status.success(), "{}", String::from_utf8_lossy(&proceso.stderr));
                String::from_utf8(proceso.stdout).unwrap()
            };
            let medicamento: u64 = db.exec_first("INSERT INTO amb_vademecum (fuente,referencia,nombre,generico,composicion,
                presentacion,concentracion,vigente) VALUES ('IECED',?,'MEDICAMENTO SINTÉTICO','PRUEBA','PRUEBA','FICTICIA','1 MG',TRUE) RETURNING id",
                (format!("PRUEBA-{sufijo}"),)).unwrap().unwrap();
            let opciones = peticion("GET","/ambulatorio/catalogos/medicamentos?q=medicamento+sint%C3%A9tico",&sesion_propia,"",200);
            assert!(opciones.contains(&format!("vademecum:{medicamento}")));
            let vista_recetas=peticion("GET",&format!("{ruta}?panel=recetas"),&sesion_propia,"",200);
            assert!(vista_recetas.contains("amb_unidad_dosis") && vista_recetas.contains("data-pauta-receta"));
            let mut receta = json!({"tipo_registro":"receta","clave":"aaaa0000-0000-4000-a000-000000000091",
                "amb_medicamento":format!("vademecum:{medicamento}"),"amb_dosis":"1","amb_unidad_dosis":"mililitros",
                "amb_via":"Registrada en prueba","amb_frecuencia_tipo":"horas","amb_intervalo_horas":"5","amb_duracion_dias":"15",
                "amb_detalle":"Indicación ficticia"});
            receta["amb_duracion_dias"]=json!("1");
            peticion("POST",&registros,&sesion_propia,&receta.to_string(),422);
            receta["amb_duracion_dias"]=json!("15");
            receta["amb_intervalo_horas"]=json!("8");
            peticion("POST",&registros,&sesion_propia,&receta.to_string(),200);
            peticion("POST",&registros,&sesion_propia,&receta.to_string(),200);
            let (registro_receta,contenido)=db.exec_first::<(u64,String),_>(
                "SELECT id,contenido FROM amb_registros WHERE id_turno=? AND tipo='receta'",(turno,)).unwrap().unwrap();
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_productos WHERE id_empresa=? AND id_vademecum=?",
                (propia,medicamento)).unwrap(),Some(1));
            assert_eq!(php(r#"require 'vendor/autoload.php';
                $cifrado = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                $receta = $cifrado->decrypt($argv[1]); echo $receta['amb_cantidad'].'|'.$receta['amb_cantidad_letras'];"#,
                &[&contenido]),"45|CUARENTA Y CINCO");
            let imprimir=format!("{ruta}/receta/imprimir");
            let vista=peticion("GET",&imprimir,&sesion_propia,"",200);
            assert!(vista.contains("CUARENTA Y CINCO") && vista.contains("private, no-store")
                && vista.contains("/receta-impresion.css") && vista.contains("Vista previa")
                && vista.contains("Firma y sello del prescriptor"));
            peticion("GET",&imprimir,&sesion_ajena,"",404);
            let retirar=format!("{ruta}/recetas/{registro_receta}");
            peticion("DELETE",&retirar,&sesion_ajena,"",404);
            peticion("DELETE",&retirar,&sesion_propia,"",204);
            peticion("DELETE",&retirar,&sesion_propia,"",204);
            peticion("GET",&imprimir,&sesion_propia,"",404);
            assert_eq!(db.exec_first::<(String,bool),_>("SELECT tipo,incompleto FROM amb_registros WHERE id=?",(registro_receta,)).unwrap(),
                Some(("receta_eliminada".into(),true)));
            let legado = php(r#"require 'vendor/autoload.php';
                $cifrado = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo $cifrado->encrypt(['amb_motivo' => 'MOTIVO DE LARAVEL', 'amb_cie10' => ['A00']]);"#, &[]);
            let clave_nota = "11111111-1111-4111-a111-111111111111";
            db.exec_drop("INSERT INTO amb_registros (id_turno, id_usuario, tipo, clave, contenido, created_at, incompleto, revision_nota)
                VALUES (?, ?, 'consulta', CAST(? AS UUID), ?, CURRENT_TIMESTAMP, TRUE, 1)",
                (turno, profesional, clave_nota, legado)).unwrap();
            let editor = peticion("GET", &format!("{ruta}?panel=consulta"), &sesion_propia, "", 200);
            assert!(editor.contains("MOTIVO DE LARAVEL") && editor.contains("A00 · COLERA"));
            assert!(editor.contains(r#"name="amb_tipo_diagnostico""#) && editor.contains("Borrador guardado."));
            let cie10 = peticion("GET", "/ambulatorio/catalogos/cie10?q=A00", &sesion_propia, "", 200);
            assert!(cie10.contains(r#""id":"A00""#));
            let destino = format!("{ruta}/notas");
            let mut nota = json!({
                "tipo_registro": "consulta", "clave": clave_nota, "revision": 1,
                "amb_motivo": "Consulta de prueba <b>", "amb_diagnostico": "Diagnóstico de prueba",
                "amb_plan": "Plan de prueba", "amb_cie10": ["A00"], "amb_tipo_diagnostico": "presuntivo",
            });
            peticion("POST", &destino, &sesion_ajena, &nota.to_string(), 404);
            nota["amb_cie10"] = json!(["Z99.XX"]);
            peticion("POST", &destino, &sesion_propia, &nota.to_string(), 422);
            nota["amb_cie10"] = json!(["A00"]);
            let guardada = peticion("POST", &destino, &sesion_propia, &nota.to_string(), 200);
            assert!(guardada.contains(r#""incompleto":false,"revision":2"#));
            assert!(peticion("POST", &destino, &sesion_propia, &nota.to_string(), 200).contains(r#""revision":2"#));
            nota["amb_tipo_diagnostico"] = json!("definitivo");
            peticion("POST", &destino, &sesion_propia, &nota.to_string(), 422);
            let contenido = db.exec_first::<String, _>(
                "SELECT contenido FROM amb_registros WHERE id_turno = ? AND tipo = 'consulta'", (turno,),
            ).unwrap().unwrap();
            let texto = php(r#"require 'vendor/autoload.php';
                $cifrado = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo json_encode($cifrado->decrypt($argv[1]), JSON_UNESCAPED_UNICODE);"#, &[&contenido]);
            let contenido: serde_json::Value = serde_json::from_str(&texto).unwrap();
            assert_eq!(contenido["amb_motivo"], "CONSULTA DE PRUEBA <B>");
            assert_eq!(contenido["amb_tipo_diagnostico"], "presuntivo");
            let cifrar = |datos: serde_json::Value| php(r#"require 'vendor/autoload.php';
                $cifrado = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo $cifrado->encrypt(json_decode($argv[1], true, flags: JSON_THROW_ON_ERROR));"#, &[&datos.to_string()]);
            let triaje = cifrar(json!({"amb_presion_sistolica":"117","amb_presion_diastolica":"69","amb_saturacion":"98"}));
            db.exec_drop("INSERT INTO amb_registros (id_turno, id_usuario, tipo, clave, contenido, created_at, incompleto)
                VALUES (?, ?, 'triaje', '22222222-2222-4222-a222-222222222222', ?, CURRENT_TIMESTAMP, FALSE)",
                (turno, profesional, triaje)).unwrap();
            db.exec_drop("INSERT INTO amb_registros (id_turno, id_usuario, tipo, clave, contenido, created_at, incompleto)
                VALUES (?, ?, 'triaje', '33333333-3333-4333-a333-333333333333', 'contenido-ficticio', CURRENT_TIMESTAMP, TRUE)",
                (turno, profesional)).unwrap();
            let antecedente = cifrar(json!({"amb_categoria":"familiares","amb_titulo":"Familiares",
                "amb_detalle":"Antecedente ficticio\nOBSERVACIÓN ANTERIOR", "amb_observacion":"OBSERVACIÓN ANTERIOR",
                "amb_seleccion":{"Ejemplo ficticio":{"parentescos":["Padre"],"detalle":"Preservar"}}}));
            db.exec_drop("INSERT INTO amb_registros (id_turno, id_usuario, tipo, clave, contenido, created_at, categoria_antecedente)
                VALUES (?, ?, 'antecedentes', '55555555-5555-4555-a555-555555555555', ?, CURRENT_TIMESTAMP, 'familiares')",
                (turno, profesional, antecedente)).unwrap();
            let perfil = cifrar(json!({"sexo":"masculino","sangre":"A+"}));
            db.exec_drop("INSERT INTO persona_perfiles_clinicos (id_empresa, id_persona, id_usuario, contenido, revision)
                SELECT t.id_empresa, p.id_persona, ?, ?, 1 FROM amb_turnos t JOIN amb_pacientes p ON p.id = t.id_paciente
                WHERE t.id = ?",
                (profesional, perfil, turno)).unwrap();
            let abierta = peticion("GET", &format!("{ruta}?panel=consulta"), &sesion_propia, "", 200);
            assert!(abierta.contains("Antecedente ficticio") && abierta.contains("PA 117/69 mmHg") && abierta.contains("<dd>A+</dd>"));
            let abierta_paralela = peticion("GET", &format!("{ruta}?panel=triaje&vista=dividida&principal=consulta"), &sesion_propia, "", 200);
            let (izquierda, derecha) = abierta_paralela.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(izquierda.contains("data-nota-nativa") && derecha.contains("PA 117/69 mmHg"));
            db.exec_drop("UPDATE personas SET telefono='0990000000' WHERE identificacion=?", (format!("PRUEBA{sufijo}"),)).unwrap();
            db.exec_drop("INSERT INTO amb_turnos (id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado,consultorio)
                SELECT id_empresa,id_paciente,id_profesional,id_creador, inicio + INTERVAL '2 days', fin + INTERVAL '2 days',tipo,'agendado','Sala futura'
                  FROM amb_turnos WHERE id_empresa=? AND id=?", (propia, turno)).unwrap();
            peticion("POST", &format!("{ruta}/atencion"), &sesion_propia, "estado=atendido", 303);
            nota["revision"] = json!(2);
            peticion("POST", &destino, &sesion_propia, &nota.to_string(), 422);
            toma["clave"] = json!("aaaa0000-0000-4000-a000-000000000003");
            peticion("POST", &registros, &sesion_propia, &toma.to_string(), 422);
            let cerrada = peticion("GET", &format!("{ruta}?panel=triaje&vista=dividida&principal=triaje"), &sesion_propia, "", 200);
            assert!(cerrada.contains("La atención está cerrada.") && !cerrada.contains("Guardar triaje"));
            let perfil = peticion("GET", &format!("{ruta}?panel=antecedentes&vista=dividida&principal=antecedentes"), &sesion_propia, "", 200);
            let (izquierda, derecha) = perfil.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(izquierda.contains("Actualizar sexo y grupo sanguíneo") && !derecha.contains("data-registro-clinico"));
            let perfil = json!({"tipo_registro":"datos_clinicos","clave":"aaaa0000-0000-4000-a000-000000000009",
                "amb_revision_datos_clinicos":1,"amb_sexo_registrado":"femenino","amb_grupo_sanguineo":"O+",
                "amb_fuente_sangre":"documento"});
            peticion("POST", &registros, &sesion_propia, &perfil.to_string(), 200);
            peticion("POST", &registros, &sesion_propia, &perfil.to_string(), 200);
            let mut desactualizado = perfil.clone();
            desactualizado["clave"] = json!("aaaa0000-0000-4000-a000-000000000010");
            peticion("POST", &registros, &sesion_propia, &desactualizado.to_string(), 422);
            let id_antecedente = db.exec_first::<u64, _>(
                "SELECT id FROM amb_registros WHERE id_turno = ? AND categoria_antecedente = 'familiares'", (turno,),
            ).unwrap().unwrap();
            let antecedente = json!({"tipo_registro":"antecedentes","clave":"aaaa0000-0000-4000-a000-000000000011",
                "revision":id_antecedente,"categoria":"familiares","amb_detalle":"Nueva observación"});
            peticion("POST", &registros, &sesion_propia, &antecedente.to_string(), 200);
            peticion("POST", &registros, &sesion_propia, &antecedente.to_string(), 200);
            let antecedente_guardado = peticion("GET", &format!("{ruta}?panel=antecedentes"), &sesion_propia, "", 200);
            assert!(antecedente_guardado.contains("NUEVA OBSERVACIÓN") && antecedente_guardado.contains("Antecedente ficticio"));
            assert!(antecedente_guardado.contains("<dd>O+</dd>") && antecedente_guardado.contains("<dd>Femenino</dd>"));
            let cobertura = json!({"tipo_registro":"cobertura","clave":"aaaa0000-0000-4000-a000-000000000012",
                "amb_revision_cobertura":0,"amb_entidad_derivadora":"Entidad ficticia","amb_referencia_derivacion":"Referencia de prueba"});
            peticion("POST", &registros, &sesion_propia, &cobertura.to_string(), 200);
            let cobertura = peticion("GET", &format!("{ruta}?panel=cobertura"), &sesion_propia, "", 200);
            assert!(cobertura.contains(r#"name="amb_entidad_derivadora" maxlength="120" value="Entidad ficticia""#));
            let mut evolucion = json!({"tipo_registro":"evolucion","clave":"44444444-4444-4444-a444-444444444444",
                "revision":0,"amb_titulo":"Evolución de prueba","amb_detalle":"Seguimiento de prueba",
                "amb_enfermedad_actual":"Historia actualizada","amb_revision_sistemas":"Revisión detallada",
                "amb_examen":"Hallazgos observados","amb_signos":"Signos ficticios",
                "amb_diagnostico":"Diagnóstico de seguimiento","amb_tipo_diagnostico":"definitivo",
                "amb_cie10":["A00"],"amb_plan":"Seguimiento acordado","amb_control":"Control posterior",
                "amb_signos_alarma":"Indicaciones inventadas"});
            let completa = peticion("POST", &destino, &sesion_propia, &evolucion.to_string(), 200);
            assert!(completa.contains(r#""incompleto":false,"revision":1"#));
            evolucion["revision"] = json!(1);
            evolucion.as_object_mut().unwrap().remove("amb_cie10");
            evolucion.as_object_mut().unwrap().remove("amb_diagnostico");
            evolucion["amb_detalle"] = json!("Seguimiento guardado");
            peticion("POST", &destino, &sesion_propia, &evolucion.to_string(), 200);
            let resultado = json!({"tipo_registro":"resultado_lab","clave":"aaaa0000-0000-4000-a000-000000000004",
                "amb_titulo":"Resultado ficticio","amb_detalle":"Detalle de resultado","id_orden":orden_id,
                "archivo_clinico":"JVBERi0xLjQKJSVFT0YK"});
            peticion("POST", &registros, &sesion_ajena, &resultado.to_string(), 404);
            let mut invalido = resultado.clone();
            invalido["archivo_clinico"] = json!("YWJj");
            peticion("POST", &registros, &sesion_propia, &invalido.to_string(), 422);
            peticion("POST", &registros, &sesion_propia, &resultado.to_string(), 200);
            let mut duplicado = resultado.clone();
            duplicado["clave"] = json!("aaaa0000-0000-4000-a000-000000000005");
            peticion("POST", &registros, &sesion_propia, &duplicado.to_string(), 422);
            let id_adjunto = db.exec_first::<u64, _>(
                "SELECT id FROM amb_registros WHERE id_turno = ? AND id_orden = ?", (turno, orden_id),
            ).unwrap().unwrap();
            let ruta_adjunto = format!("{ruta}/adjuntos/{id_adjunto}");
            peticion("GET", &ruta_adjunto, &sesion_ajena, "", 404);
            assert!(peticion("GET", &ruta_adjunto, &sesion_propia, "", 200).ends_with("%PDF-1.4\n%%EOF\n"));
            let cifrado_adjunto = db.exec_first::<String, _>(
                "SELECT contenido FROM amb_adjuntos WHERE id_registro = ?", (id_adjunto,),
            ).unwrap().unwrap();
            assert_eq!(php(r#"require 'vendor/autoload.php';
                $cifrado = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo $cifrado->decryptString($argv[1]);"#, &[&cifrado_adjunto]), "JVBERi0xLjQKJSVFT0YK");
            let habitual = peticion("GET", &format!("{ruta}?panel=consulta"), &sesion_propia, "", 200);
            assert!(habitual.contains(r#"data-ficha-vista="habitual" data-panel-activo="consulta""#));
            assert!(habitual.contains("0990000000") && habitual.contains("Próximo turno programado"));
            assert!(habitual.contains("amb-card-plus") && habitual.contains("Consultar Triaje en el panel derecho"));
            assert!(habitual.contains("CONSULTA DE PRUEBA &lt;B&gt;") && habitual.contains("Presuntivo"));
            assert!(!habitual.contains(r#"name="amb_motivo""#));
            assert!(habitual.contains(r#"name="amb_diagnostico""#) && habitual.contains("DIAGNÓSTICO DE SEGUIMIENTO"));
            assert!(habitual.contains("SEGUIMIENTO ACORDADO") && habitual.contains("Definitivo") && habitual.contains("CIE-10"));
            let vista_nota = peticion("GET", &format!("{ruta}?panel=consulta&vista=dividida&principal=consulta"), &sesion_propia, "", 200);
            let (_, derecha) = vista_nota.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(derecha.contains("DIAGNÓSTICO DE PRUEBA") && !derecha.contains("data-nota-nativa"));
            let en_paralelo = format!("{ruta}?panel=triaje&vista=dividida&principal=consulta");
            let vista = peticion("GET", &en_paralelo, &sesion_propia, "", 200);
            assert!(vista.contains(r#"data-ficha-vista="dividida" data-panel-activo="consulta""#));
            assert!(vista.contains(r#"class="amb-selector-resumen" data-selector-ficha>"#));
            assert!(vista.contains(r#"class="amb-selector-secciones" data-selector-ficha data-clinica-selector>"#));
            assert!(vista.contains("data-clinica-buscar") && vista.contains("amb-movil-accesos"));
            let (trabajo, consulta) = vista.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(trabajo.contains("<h2>Consultas y evoluciones</h2>") && consulta.contains("<h2>Triaje</h2>"));
            assert_eq!(consulta.matches("PA 117/69 mmHg").count(), 1);
            assert!(!vista.contains("contenido-ficticio"));
            peticion("GET", &en_paralelo, &sesion_ajena, "", 404);
            let historial = peticion("GET", &format!("{ruta}?panel=bitacora"), &sesion_propia, "", 200);
            assert!(historial.contains("PacienteFicticio") && historial.contains("Reprogramado"));
            assert!(peticion("GET", "/ambulatorio", &sesion_propia, "", 200).contains("PacienteFicticio"));
            let recursos = "/ambulatorio/recursos/favoritos";
            peticion("POST", recursos, &sesion_propia, "nombre=RecursoFicticio&detalle=Prueba", 303);
            let recurso = db.exec_first::<u64, _>("SELECT id FROM amb_recursos_clinicos WHERE id_empresa=?", (propia,)).unwrap().unwrap();
            let editar = format!("{recursos}/{recurso}");
            peticion("PUT", &editar, &sesion_ajena, "revision=1&nombre=Ajeno&detalle=Prueba", 404);
            peticion("PUT", &editar, &sesion_propia, "revision=1&nombre=RecursoEditado&detalle=Prueba", 303);
            assert!(peticion("GET", recursos, &sesion_propia, "", 200).contains("RecursoEditado"));
            let seguimiento = format!("tipo_documento=3&amb_documento=PRUEBA{sufijo}&amb_nombre=PacienteEditado&amb_telefono=0900000001&editar_persona=1&tipo=consulta&id_profesional={id_nuevo}&inicio={fecha}T19%3A00&duracion=30");
            peticion("POST", "/ambulatorio/turnos", &sesion_propia, &seguimiento, 303);
            let ficha_persona = peticion("POST", "/ambulatorio/pacientes/identificar", &sesion_propia, &documento.to_string(), 200);
            assert!(ficha_persona.contains("PacienteEditado") && ficha_persona.contains("0900000001") && ficha_persona.contains("Domicilio ficticio"));
            crate::modulos::inventarios::pruebas::transferencias_web(
                &mut db, &peticion, propia, &sesion_propia, &sesion_ajena,
            );
            crate::modulos::comercial::recepcion::pruebas::recepciones_web(
                &mut db, &peticion, propia, &sesion_propia,
            );
            let ordenes="/compras/ordenes-compra";
            let sucursal=db.exec_first::<u64,_>("SELECT id_sucursal FROM inv_bodegas WHERE id_empresa=? AND codigo='ORIGEN PRUEBA'",(propia,)).unwrap().unwrap();
            let proveedor=db.exec_first::<u64,_>("SELECT id FROM erp_proveedores WHERE id_empresa=? AND nombre='Proveedor sintético'",(propia,)).unwrap().unwrap();
            let producto=db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND codigo='REC-TEST'",(propia,)).unwrap().unwrap();
            peticion("POST","/configuraciones/contexto-operativo",&sesion_revisor,&format!("id_sucursal={sucursal}"),302);
            assert!(peticion("GET",&format!("{ordenes}/crear"),&sesion_propia,"",200).contains("data-orden-compra"));
            assert!(peticion("GET",&format!("{ordenes}/opciones/productos?q=producto"),&sesion_propia,"",200).contains("Producto por recibir"));
            let politica=format!("{ordenes}/politica-aprobacion");
            peticion("PUT",&politica,&sesion_propia,"activa=1&monto_minimo=10",303);
            let (hoy,_) = crate::modulos::panel::infraestructura::fecha(&mut db).unwrap();
            let orden = |numero| json!({"numero":numero,"fecha":hoy,"id_tercero":proveedor,
                "lineas":[{"id_producto":producto,"cantidad":"2","precio":"5","tasa":"15"}]});
            peticion("POST",ordenes,&sesion_propia,&orden("OC-RUST-NUEVA").to_string(),201);
            peticion("POST",ordenes,&sesion_propia,&orden("OC-RUST-NUEVA").to_string(),409);
            let id_orden=db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND numero='OC-RUST-NUEVA' AND estado_aprobacion='pendiente'",
                (propia,)).unwrap().unwrap();
            assert!(peticion("GET",&format!("{ordenes}/aprobaciones"),&sesion_revisor,"",200).contains("OC-RUST-NUEVA"));
            let decision=format!("{ordenes}/{id_orden}/aprobacion");
            peticion("POST",&decision,&sesion_propia,"decision=aprobada",403);
            peticion("POST",&decision,&sesion_revisor,"decision=aprobada",303);
            peticion("POST",&decision,&sesion_revisor,"decision=aprobada",409);
            assert_eq!(db.exec::<String,_>("SELECT estado FROM com_decisiones_orden_compra WHERE id_empresa=? AND id_orden=? ORDER BY id",
                (propia,id_orden)).unwrap(),["pendiente","aprobada"]);
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL",
                (propia,id_orden)).unwrap(),Some(0));
            peticion("POST",ordenes,&sesion_propia,&orden("OC-RUST-RECHAZADA").to_string(),201);
            let rechazada=db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND numero='OC-RUST-RECHAZADA'",
                (propia,)).unwrap().unwrap();
            let cancelar=format!("{ordenes}/{rechazada}/aprobacion");
            peticion("POST",&cancelar,&sesion_revisor,"decision=rechazada",422);
            peticion("POST",&cancelar,&sesion_revisor,"decision=rechazada&motivo=Presupuesto+revisado",303);
            let contacto = format!("tipo_identificacion=pasaporte&identificacion=COM{sufijo}&nombres=Contacto+de+prueba&activo=1");
            peticion("GET","/clientes/create",&sesion_propia,"",200);
            peticion("POST","/clientes",&sesion_propia,&contacto,303);
            peticion("POST","/clientes",&sesion_propia,&contacto,422);
            peticion("GET","/proveedores/create",&sesion_propia,"",200);
            peticion("POST","/proveedores",&sesion_propia,&format!("{contacto}&ciudad=Guayaquil"),303);
            let (cliente, proveedor_ficha) = db.exec_first::<(u64,u64),_>(
                "SELECT c.id,p.id FROM erp_clientes c JOIN erp_proveedores p ON p.id_persona=c.id_persona AND p.id_empresa=c.id_empresa
                WHERE c.id_empresa=? AND p.identificacion=?", (propia,format!("COM{sufijo}")),
            ).unwrap().unwrap();
            let cliente_url=format!("/clientes/{cliente}");
            let proveedor_url=format!("/proveedores/{proveedor_ficha}");
            let clientes=peticion("GET","/clientes",&sesion_propia,"",200);
            assert!(clientes.contains(&format!("{cliente_url}/edit")) && clientes.contains(&format!("{cliente_url}/estado-de-cuenta")));
            let proveedores=peticion("GET","/proveedores",&sesion_propia,"",200);
            assert!(proveedores.contains(&format!("{proveedor_url}/edit")) && proveedores.contains(&format!("{proveedor_url}/eliminar")));
            assert!(peticion("GET",&format!("{cliente_url}/edit"),&sesion_propia,"",200).contains("Contacto de prueba"));
            assert!(peticion("GET",&format!("{proveedor_url}/edit"),&sesion_propia,"",200).contains("Guayaquil"));
            peticion("GET",&format!("{proveedor_url}/edit"),&sesion_ajena,"",404);
            peticion("POST",&proveedor_url,&sesion_ajena,&contacto,404);
            peticion("POST",&proveedor_url,&sesion_propia,&format!("{contacto}&ciudad=Duran"),303);
            assert!(peticion("GET",&format!("{proveedor_url}/edit"),&sesion_propia,"",200).contains("Duran"));

            let venta = db.exec_first::<u64,_>("INSERT INTO com_documentos
                (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,subtotal,impuesto,total)
                VALUES (?,?,'ventas','documentos','VENTA-CTX',0,?,'Contacto de prueba',?,10000,1500,11500) RETURNING id",
                (propia,sucursal,cliente,&hoy)).unwrap().unwrap();
            crate::modulos::comercial::comprobantes_web(
                &mut db,&peticion,(propia,sucursal,venta),&hoy,(&sesion_propia,&sesion_ajena),
            );
            let cartera=peticion("GET",&format!("{cliente_url}/estado-de-cuenta"),&sesion_propia,"",200);
            assert!(cartera.contains("VENTA-CTX") && cartera.contains("USD 99.50"));
            peticion("POST",&format!("{proveedor_url}/eliminar"),&sesion_propia,"",303);
            peticion("GET",&proveedor_url,&sesion_propia,"",404);
            peticion("POST",&format!("{cliente_url}/eliminar"),&sesion_propia,"",303);
            let cama = db.exec_first::<u64,_>("SELECT id FROM hosp_camas WHERE id_empresa=? AND codigo='CAMA-PROPIA'",(propia,)).unwrap().unwrap();
            let ajena_cama = db.exec_first::<u64,_>("SELECT id FROM hosp_camas WHERE id_empresa=? AND codigo='CAMA-AJENA'",(ajena,)).unwrap().unwrap();
            let mapa = "/hospital/recepcion";
            let pisos = "/hospital/configuracion/pisos";
            let habitaciones = "/hospital/configuracion/habitaciones";
            peticion("GET","/hospital/configuracion/camas",&sesion_propia,"",303);
            assert!(peticion("GET",mapa,&sesion_propia,"",200).contains("Sin piso asignado"));
            peticion("POST",pisos,&sesion_propia,"nombre_piso=Segundo+nivel&orden=2",303);
            peticion("POST",pisos,&sesion_propia,"nombre_piso=segundo+nivel&orden=2",422);
            let piso = db.exec_first::<u64,_>("SELECT id FROM hosp_pisos WHERE id_empresa=? AND nombre='SEGUNDO NIVEL'",(propia,)).unwrap().unwrap();
            let sala = format!("unidad_habitacion=hospitalizacion&tipo_habitacion=sala&nombre_habitacion=Sala+de+prueba&id_piso={piso}");
            peticion("POST",habitaciones,&sesion_ajena,&sala,422);
            peticion("POST",habitaciones,&sesion_propia,&sala,303);
            peticion("POST",habitaciones,&sesion_propia,&sala,422);
            let habitacion = db.exec_first::<u64,_>("SELECT id FROM hosp_habitaciones WHERE id_empresa=? AND nombre='SALA DE PRUEBA'",(propia,)).unwrap().unwrap();
            let color_habitacion = format!("{habitaciones}/{habitacion}/color");
            peticion("POST",&color_habitacion,&sesion_ajena,"color=dorado",404);
            peticion("POST",&color_habitacion,&sesion_propia,"color=otro",422);
            peticion("POST",&color_habitacion,&sesion_propia,"color=dorado",303);
            let mapa_dorado = peticion("GET",&format!("{mapa}?piso={piso}"),&sesion_propia,"",200);
            assert!(mapa_dorado.contains(r#"data-hosp-espacio="hospitalizacion" data-hosp-color="dorado""#));
            peticion("POST",&color_habitacion,&sesion_propia,"color=automatico",303);
            assert_eq!(db.exec_first::<bool,_>(
                "SELECT color IS NULL FROM hosp_habitaciones WHERE id_empresa=? AND id=?",(propia,habitacion)).unwrap(),Some(true));
            peticion("POST",&format!("{habitaciones}/{habitacion}"),&sesion_ajena,&format!("id_piso={piso}"),404);
            let nueva_cama = format!("id_habitacion={habitacion}&codigo=DESTINO&estado_inicial=bloqueada");
            peticion("POST","/hospital/recepcion/camas",&sesion_ajena,&nueva_cama,422);
            peticion("POST","/hospital/recepcion/camas",&sesion_propia,&nueva_cama,303);
            peticion("POST","/hospital/recepcion/camas",&sesion_propia,&nueva_cama,422);
            let destino = db.exec_first::<u64,_>("SELECT id FROM hosp_camas WHERE id_empresa=? AND habitacion='SALA DE PRUEBA' AND codigo='DESTINO'",(propia,)).unwrap().unwrap();
            let estado_destino = format!("{mapa}/camas/{destino}");
            peticion("POST",&estado_destino,&sesion_propia,"estado=disponible&estado_anterior=limpieza",422);
            peticion("POST",&estado_destino,&sesion_propia,"estado=limpieza&estado_anterior=bloqueada",303);
            assert!(peticion("GET",&format!("{mapa}?estado=limpieza"),&sesion_propia,"",200).contains("Confirmar limpieza y liberar"));
            peticion("POST",&estado_destino,&sesion_propia,"estado=disponible&estado_anterior=limpieza",303);
            let vista = peticion("GET",&format!("{mapa}?piso={piso}&estado=disponible"),&sesion_propia,"",200);
            assert!(vista.contains("SEGUNDO NIVEL") && vista.contains("DESTINO") && !vista.contains("CAMA-PROPIA"));
            assert!(!vista.contains("/hospital/estancias/nueva"));
            peticion("GET",&format!("{mapa}?piso={piso}"),&sesion_ajena,"",422);
            let mover = format!("{mapa}/camas/{cama}/mover");
            let cambio = format!("id_habitacion={habitacion}&unidad_origen=uci&habitacion_origen=Sala+propia");
            peticion("POST",&mover,&sesion_ajena,&cambio,404);
            peticion("POST",&mover,&sesion_propia,&cambio.replace("Sala+propia","Origen+incorrecto"),409);
            peticion("POST",&mover,&sesion_propia,&cambio,303);
            peticion("POST",&mover,&sesion_propia,&cambio,303);
            assert_eq!(db.exec_first::<(String,String,String),_>(
                "SELECT unidad,habitacion,estado FROM hosp_camas WHERE id_empresa=? AND id=?",(propia,cama)).unwrap(),
                Some(("hospitalizacion".into(),"SALA DE PRUEBA".into(),"disponible".into())));
            peticion("POST",habitaciones,&sesion_propia,&format!("unidad_habitacion=uci&tipo_habitacion=sala&nombre_habitacion=Sala+propia&id_piso={piso}"),303);
            let origen = db.exec_first::<u64,_>("SELECT id FROM hosp_habitaciones WHERE id_empresa=? AND nombre='SALA PROPIA'",(propia,)).unwrap().unwrap();
            peticion("POST",&mover,&sesion_propia,&format!("id_habitacion={origen}&unidad_origen=hospitalizacion&habitacion_origen=SALA+DE+PRUEBA"),303);
            let detalle_cama = format!("{mapa}/camas/{cama}/detalle");
            let detalle_libre = peticion("GET",&detalle_cama,&sesion_propia,"",200);
            assert!(detalle_libre.contains(r#""habitacion":"SALA PROPIA""#) && detalle_libre.contains(r#""estancia":null"#));
            peticion("GET",&detalle_cama,&sesion_ajena,"",404);
            assert!(peticion("GET","/hospital/estancias/nueva",&sesion_propia,"",200).contains("CAMA-PROPIA"));
            let documento_hospital = format!("INGRESO-{sufijo}");
            let identificar = json!({"tipo_documento":3,"hosp_documento":documento_hospital}).to_string();
            assert!(peticion("POST","/hospital/recepcion/identificar",&sesion_propia,&identificar,200).contains(r#""persona":null"#));
            let ingreso = format!("tipo_documento=3&hosp_documento={documento_hospital}&hosp_nombre=PacienteIngreso&unidad=uci&procedencia=emergencia&hosp_nacimiento=2000-01-01&hosp_motivo=MotivoHospitalario&hosp_sexo=F&hosp_sangre=A%2B&hosp_sangre_fuente=InformeClinico");
            peticion("POST","/hospital/estancias",&sesion_propia,&format!("{ingreso}&id_cama={ajena_cama}"),404);
            peticion("POST","/hospital/estancias",&sesion_propia,&format!("{ingreso}&id_cama={cama}"),303);
            let detalle_ocupado = peticion("GET",&detalle_cama,&sesion_propia,"",200);
            assert!(detalle_ocupado.contains(r#""estado":"ocupada""#) && detalle_ocupado.contains("PACIENTEINGRESO"));
            assert!(!peticion("GET",mapa,&sesion_propia,"",200).contains("PACIENTEINGRESO"));
            assert!(peticion("POST","/hospital/recepcion/identificar",&sesion_propia,&identificar,200).contains("PACIENTEINGRESO"));
            let (estancia, motivo, sangre, perfil_hospital) = db.exec_first::<(u64,String,String,String),_>(
                "SELECT e.id,e.motivo,e.grupo_sanguineo,p.contenido FROM hosp_estancias e JOIN persona_perfiles_clinicos p
                ON p.id_empresa=e.id_empresa AND p.id_persona=e.id_persona WHERE e.id_empresa=? AND e.id_cama=?",(propia,cama)).unwrap().unwrap();
            let ficha = format!("/hospital/estancias/{estancia}");
            let vista = peticion("GET",&ficha,&sesion_propia,"",200);
            assert!(vista.contains("MOTIVOHOSPITALARIO") && vista.contains("Femenino") && vista.contains("INFORMECLINICO"));
            assert!(!motivo.contains("MOTIVOHOSPITALARIO"));
            assert_eq!(php(r#"require 'vendor/autoload.php';
                $c = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo $c->decryptString($argv[1]).'|'.implode(',', $c->decrypt($argv[2])).'|'.$c->decrypt($argv[3])['sexo'];"#,
                &[&motivo,&sangre,&perfil_hospital]), "MOTIVOHOSPITALARIO|A+,INFORMECLINICO|femenino");
            peticion("GET",&ficha,&sesion_ajena,"",404);
            peticion("GET",&ficha,"","",303);
            peticion("POST","/hospital/estancias",&sesion_propia,&format!("{ingreso}&unidad=hospitalizacion&id_cama={destino}").replace("unidad=uci&",""),422);
            peticion("POST",&format!("/hospital/recepcion/camas/{cama}"),&sesion_propia,"estado=bloqueada",422);
            peticion("POST",&mover,&sesion_propia,&cambio,409);
            peticion("POST",&format!("{ficha}/traslado"),&sesion_propia,&format!("id_cama={destino}&entrega_resumen=Resumen+de+prueba&entrega_pendientes=Sin+pendientes"),303);
            if let Some(movimiento)=db.exec_first::<u64,_>("SELECT m.id FROM hosp_movimientos m JOIN hosp_entregas_traslado t ON t.id_movimiento=m.id WHERE m.id_estancia=?",(estancia,)).unwrap() {
                peticion("POST",&format!("{ficha}/traslados/{movimiento}/recibir"),&sesion_propia,"confirmacion=Recepcion+de+prueba",303);
            }
            let lab="/hospital/servicios/laboratorio";
            assert!(peticion("GET",&format!("{lab}?estancia={estancia}"),&sesion_propia,"",200).contains("Tipo de muestra"));
            let tarea = format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000092&prioridad=urgente&hosp_titulo=Analisis+de+prueba&hosp_detalle=Datos+ficticios&hosp_campos%5Bmuestra%5D=Sintetica");
            peticion("POST","/hospital/servicios/uci/solicitudes",&sesion_propia,&tarea,422);
            peticion("POST",&format!("{lab}/solicitudes"),&sesion_ajena,&tarea,404);
            peticion("POST",&format!("{lab}/solicitudes"),&sesion_propia,&tarea,303);
            peticion("POST",&format!("{lab}/solicitudes"),&sesion_propia,&tarea,303);
            let (solicitud,contenido)=db.exec_first::<(u64,String),_>(
                "SELECT id,contenido FROM hosp_solicitudes WHERE id_estancia=? AND area='laboratorio'",(estancia,)).unwrap().unwrap();
            assert_eq!(php(r#"require 'vendor/autoload.php';
                $c = new Illuminate\Encryption\Encrypter(str_repeat('A', 32), 'AES-256-CBC');
                echo $c->decrypt($argv[1])['campos']['muestra'];"#,&[&contenido]),"SINTETICA");
            let detalle_lab=format!("{lab}/solicitudes/{solicitud}");
            peticion("GET",&detalle_lab,&sesion_ajena,"",404);
            peticion("GET",&format!("/hospital/servicios/farmacia/solicitudes/{solicitud}"),&sesion_propia,"",404);
            peticion("POST",&detalle_lab,&sesion_propia,"estado=completada&hosp_resultado=resultado",422);
            peticion("POST",&detalle_lab,&sesion_propia,"estado=en_atencion",303);
            peticion("POST",&detalle_lab,&sesion_propia,"estado=completada&hosp_resultado=Resultado+de+prueba",303);
            assert!(peticion("GET",&detalle_lab,&sesion_propia,"",200).contains("RESULTADO DE PRUEBA"));
            assert!(peticion("GET","/hospital/servicios/ordenes?estado=completada",&sesion_propia,"",200).contains("ANALISIS DE PRUEBA"));
            assert_eq!(db.exec::<String,_>("SELECT estado FROM hosp_solicitud_eventos WHERE id_solicitud=? ORDER BY id",(solicitud,)).unwrap(),
                ["pendiente","en_atencion","completada"]);
            peticion("POST",&format!("{ficha}/egreso"),&sesion_propia,"egreso=alta&hosp_resumen=ResumenHospitalario",303);
            assert!(peticion("GET",&ficha,&sesion_propia,"",200).contains("RESUMENHOSPITALARIO"));
            peticion("POST",&format!("{ficha}/egreso"),&sesion_propia,"egreso=alta&hosp_resumen=ResumenDuplicado",409);
            let estados = db.exec::<String,_>("SELECT estado FROM hosp_camas WHERE id_empresa = ? AND id IN (?,?) ORDER BY id", (propia,cama,destino)).unwrap();
            assert_eq!(estados, ["limpieza","limpieza"]);
            let movimientos = db.exec::<(String,Option<u64>,Option<u64>),_>("SELECT tipo,cama_anterior,cama_destino FROM hosp_movimientos WHERE id_estancia=? ORDER BY id",(estancia,)).unwrap();
            assert_eq!(movimientos,[("ingreso".into(),None,Some(cama)),("traslado".into(),Some(cama),Some(destino)),("egreso".into(),Some(destino),None)]);
            peticion("POST",&format!("/hospital/recepcion/camas/{cama}"),&sesion_propia,"estado=disponible",303);
            let ingreso_urgente=format!("tipo_documento=3&hosp_documento=EMER-{sufijo}&hosp_nombre=UrgenciaFicticia&unidad=emergencia&procedencia=emergencia&hosp_motivo=PruebaClinica");
            peticion("POST","/hospital/estancias",&sesion_propia,&ingreso_urgente,303);
            let (urgente,movimiento)=db.exec_first::<(u64,u64),_>(
                "SELECT e.id,m.id FROM hosp_estancias e JOIN hosp_movimientos m ON m.id_estancia=e.id
                 WHERE e.id_empresa=? AND e.unidad='emergencia' AND m.tipo='ingreso'",(propia,)).unwrap().unwrap();
            let emergencia="/hospital/servicios/emergencia";
            assert!(peticion("GET",emergencia,&sesion_propia,"",200).contains("URGENCIAFICTICIA"));
            let ficha_emergencia=format!("{emergencia}?estancia={urgente}");
            assert!(peticion("GET",&ficha_emergencia,&sesion_propia,"",200).contains("data-seccion-hospitalaria=\"ed-triaje\""));
            assert!(peticion("GET",&format!("{ficha_emergencia}&trabajo=ed-triaje"),&sesion_propia,"",200).contains("Apertura ocular"));
            peticion("GET",&ficha_emergencia,&sesion_ajena,"",404);
            let ruta_evento=format!("{emergencia}/{urgente}/eventos");
            let triaje=format!("accion=triaje&movimiento={movimiento}&anterior=0&clave=aaaa0000-0000-4000-a000-000000000093&nivel=3&hosp_clasificacion%5Bhallazgo%5D=2");
            peticion("POST",&ruta_evento,&sesion_propia,&triaje,422);
            let triaje=format!("{triaje}&hosp_clasificacion%5Bjustificacion%5D=Justificacion+ficticia");
            peticion("POST",&ruta_evento,&sesion_propia,&triaje,303);
            peticion("POST",&ruta_evento,&sesion_propia,&triaje,303);
            let anterior=db.exec_first::<u64,_>("SELECT id FROM hosp_emergencia_eventos WHERE id_movimiento=? AND tipo='triaje'",(movimiento,)).unwrap().unwrap();
            let valorar=format!("accion=valoracion&movimiento={movimiento}&anterior={anterior}&clave=aaaa0000-0000-4000-a000-000000000094&hosp_campos%5Bdiagnostico%5D=Registro+ficticio");
            peticion("POST",&ruta_evento,&sesion_propia,&valorar,303);
            let control=format!("accion=observacion&movimiento={movimiento}&anterior={anterior}&clave=aaaa0000-0000-4000-a000-000000000095&hosp_campos%5Bplan%5D=Control+ficticio");
            peticion("POST",&ruta_evento,&sesion_propia,&control,422);
            let ultimo=db.exec_first::<u64,_>("SELECT id FROM hosp_emergencia_eventos WHERE id_movimiento=? AND tipo='valoracion'",(movimiento,)).unwrap().unwrap();
            peticion("POST",&ruta_evento,&sesion_propia,&control.replace(&format!("anterior={anterior}&"),&format!("anterior={ultimo}&")),303);
            assert!(peticion("GET",&format!("{ficha_emergencia}&consulta=ed-observacion"),&sesion_propia,"",200).contains("CONTROL FICTICIO"));
            assert_eq!(db.exec::<String,_>("SELECT fase FROM hosp_emergencia_eventos WHERE id_movimiento=? ORDER BY id",(movimiento,)).unwrap(),
                ["espera","atencion","observacion"]);
            db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente=TRUE WHERE id=?", (propia,)).unwrap();
            peticion("GET", "/ambulatorio", &sesion_propia, "", 403);
        }).await.unwrap();
        servidor.abort();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    async fn comunicacion_de_resultados_criticos_permanece_hasta_confirmar_en_postgresql() {
        use std::io::{Read, Write};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_,_> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = configurar_base(&valores).unwrap();
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));

        let mut empresa = |indice| {
            let ruc = format!("6{:012}", 10 * std::process::id() + indice);
            db.exec_first::<u64,_>("INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente)
                VALUES (?,'Comunicación clínica de prueba',FALSE) RETURNING id",(ruc,)).unwrap().unwrap()
        };
        let propia = empresa(1);
        let externa = empresa(2);
        let mut usuario = |empresa, nombre, admin| {
            db.exec_first::<u64,_>("INSERT INTO users (id_empresa,name,email,is_admin,password)
                VALUES (?,?,?,?,'sesión sintética') RETURNING id",
                (empresa,nombre,format!("comunicacion-{nombre}-{empresa}@example.invalid"),admin)).unwrap().unwrap()
        };
        let revisor = usuario(propia,"Revisor",true);
        let cobertura = usuario(propia,"Cobertura",true);
        let ajeno = usuario(externa,"Externo",true);
        let restringido = usuario(propia,"Restringido",false);
        let persona = db.exec_first::<u64,_>("INSERT INTO personas (nombre,apellido)
            VALUES ('Paciente','Ficticio') RETURNING id",()).unwrap().unwrap();
        let cifrado = Arc::new(crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"C".repeat(32),"").unwrap());
        let motivo = cifrado.cifrar(b"Motivo ficticio".to_vec()).unwrap();
        let estancia = db.exec_first::<u64,_>("INSERT INTO hosp_estancias
            (id_empresa,id_persona,id_persona_activa,id_ingreso,unidad,procedencia,motivo,ingreso_at)
            VALUES (?,?,?,?,'hospitalizacion','emergencia',?,CURRENT_TIMESTAMP AT TIME ZONE 'UTC') RETURNING id",
            (propia,persona,persona,revisor,motivo)).unwrap().unwrap();
        let contenido = cifrado.sellar_valor(&json!({"titulo":"Informe ficticio"})).unwrap();
        let orden = db.exec_first::<u64,_>("INSERT INTO hosp_solicitudes
            (id_estancia,id_usuario,clave,area,estado,prioridad,contenido,created_at,updated_at)
            VALUES (?,?,'aba00000-0000-4000-8000-000000000001','laboratorio','completada','normal',?,
                    CURRENT_TIMESTAMP AT TIME ZONE 'UTC',CURRENT_TIMESTAMP AT TIME ZONE 'UTC') RETURNING id",
            (estancia,revisor,contenido)).unwrap().unwrap();
        let informe = db.exec_first::<u64,_>("INSERT INTO hosp_solicitud_eventos
            (id_solicitud,id_usuario,estado,detalle,created_at)
            VALUES (?,?,'completada',?,(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '2 minutes') RETURNING id",
            (orden,revisor,cifrado.cifrar(b"Informe ficticio".to_vec()).unwrap())).unwrap().unwrap();
        db.exec_drop("INSERT INTO hosp_solicitud_eventos (id_solicitud,id_usuario,estado,created_at)
            VALUES (?,?,'informe_critico',CURRENT_TIMESTAMP AT TIME ZONE 'UTC')",(orden,revisor)).unwrap();
        let (momento, plazo, nuevo_plazo): (String,String,String) = db.exec_first(r#"SELECT
            TO_CHAR(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil','YYYY-MM-DD"T"HH24:MI'),
            TO_CHAR((CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil')+INTERVAL '2 hours','YYYY-MM-DD"T"HH24:MI'),
            TO_CHAR((CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil')+INTERVAL '3 hours','YYYY-MM-DD"T"HH24:MI')"#,()).unwrap().unwrap();

        let mut estado = estado_prueba();
        estado.base = base.clone();
        estado.cifrado_clinico = Some(cifrado);
        let cookie = |id| emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
            .to_str().unwrap().split(';').next().unwrap().to_owned();
        let (sesion, suplente, externa, sin_permiso) = (cookie(revisor),cookie(cobertura),cookie(ajeno),cookie(restringido));
        let app = crate::modulos::clinica::http::rutas().with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let resultado = tokio::task::spawn_blocking(move || {
            let peticion = |metodo: &str, ruta: &str, cookie: &str, cuerpo: &str, esperado: u16| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\nCookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = String::new();
                tcp.read_to_string(&mut respuesta).unwrap();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {esperado} ")), "{metodo} {ruta}: {respuesta:.300}");
                respuesta
            };
            let ficha = format!("/hospital/servicios/laboratorio/solicitudes/{orden}");
            let comunicacion = format!("{ficha}/comunicacion");
            let por_comunicar = "/hospital/pendientes?tarea=comunicacion";
            let vencidas = format!("{por_comunicar}&vencidas=1");
            let mis_pendientes = format!("{por_comunicar}&mis=1");
            let mis_vencidas = format!("{por_comunicar}&mis=1&vencidas=1");
            let contacto = format!("informe={informe}&canal=telefonico&momento={momento}");
            let intento_sin_plazo = format!("{contacto}&destino=paciente&resultado=pendiente&nota=Reintentar+el+contacto");
            let intento = format!("{intento_sin_plazo}&proximo_contacto={plazo}");

            peticion("POST",&comunicacion,&sesion,&intento,409);
            assert!(!peticion("GET",por_comunicar,&sesion,"",200).contains(&ficha));
            peticion("POST",&format!("{ficha}/revision"),&sesion,"seguimiento=Seguimiento+ficticio",303);
            let pendientes = peticion("GET",por_comunicar,&sesion,"",200);
            assert!(pendientes.contains(&ficha) && pendientes.contains("Responsable: Revisor"));
            assert!(pendientes.contains("Sin próximo contacto"));
            assert!(peticion("GET",&mis_pendientes,&sesion,"",200).contains(&ficha));
            assert!(!peticion("GET",&mis_pendientes,&suplente,"",200).contains(&ficha));
            assert!(!peticion("GET",&vencidas,&sesion,"",200).contains(&ficha));
            assert!(!peticion("GET",por_comunicar,&externa,"",200).contains(&ficha));
            peticion("POST",&comunicacion,&externa,&intento,404);
            peticion("POST",&comunicacion,&sin_permiso,&intento,403);
            peticion("POST",&comunicacion,&suplente,&intento,422);
            peticion("POST",&comunicacion,&sesion,&intento.replace(&momento,"2000-01-01T00%3A00"),422);
            peticion("POST",&comunicacion,&sesion,&intento_sin_plazo,422);
            peticion("POST",&comunicacion,&sesion,&format!("{intento_sin_plazo}&proximo_contacto={momento}"),422);

            let intento_cubierto = format!("{intento}&cobertura=Relevo+de+turno");
            peticion("POST",&comunicacion,&suplente,&intento_cubierto,303);
            peticion("POST",&comunicacion,&suplente,&intento_cubierto,303);
            let entrega = format!("{contacto}&destino=equipo&receptor=Equipo+receptor&resultado=confirmada&nota=Continua+seguimiento&proximo_contacto={nuevo_plazo}");
            peticion("POST",&comunicacion,&sesion,&entrega,303);
            let programado = peticion("GET",por_comunicar,&sesion,"",200);
            assert!(programado.contains("Contacto programado") && programado.contains(&nuevo_plazo[11..]));
            assert!(!peticion("GET",&vencidas,&sesion,"",200).contains(&ficha));
            let historial = peticion("GET",&ficha,&sesion,"",200);
            assert!(historial.contains("Intento de contacto pendiente de confirmación") && historial.contains("Reintentar el contacto"));
            assert!(historial.contains("Informe entregado al profesional") && historial.contains("Continua seguimiento"));
            assert!(historial.contains("Comunicación pendiente con el paciente o su representante"));
            assert!(historial.contains("Próximo contacto (Guayaquil)"));

            let mut db = Conexion::abrir(base).unwrap();
            let guardado: String = db.exec_first(r#"SELECT TO_CHAR(proximo_contacto_at-INTERVAL '5 hours','YYYY-MM-DD"T"HH24:MI')
                FROM hosp_solicitud_eventos WHERE id_solicitud=? AND estado='informe_entrega'"#,(orden,)).unwrap().unwrap();
            assert_eq!(guardado,nuevo_plazo);
            db.exec_drop("UPDATE hosp_solicitud_eventos SET proximo_contacto_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '1 minute'
                WHERE id_solicitud=? AND estado='informe_entrega'",(orden,)).unwrap();
            let vencido = peticion("GET",&mis_vencidas,&sesion,"",200);
            assert!(vencido.contains(&ficha) && vencido.contains("Contacto vencido"));
            assert!(!peticion("GET",&mis_vencidas,&suplente,"",200).contains(&ficha));
            assert!(peticion("GET",&vencidas,&suplente,"",200).contains(&ficha));
            db.exec_drop("UPDATE hosp_estancias SET id_persona_activa=NULL,egreso='alta',id_egreso=?,
                egreso_at=CURRENT_TIMESTAMP AT TIME ZONE 'UTC' WHERE id=?",(revisor,estancia)).unwrap();
            let egresada = peticion("GET",por_comunicar,&sesion,"",200);
            assert!(egresada.contains(&ficha) && egresada.contains("Egresada"));
            let confirmado = format!("{contacto}&destino=representante&receptor=Representante+de+prueba&resultado=confirmada&nota=Confirmacion+de+contacto");
            peticion("POST",&comunicacion,&sesion,&confirmado,303);
            peticion("POST",&comunicacion,&sesion,&confirmado,303);
            peticion("POST",&comunicacion,&sesion,&confirmado.replace("Confirmacion+de+contacto","Otro+contacto"),409);
            assert!(!peticion("GET",por_comunicar,&sesion,"",200).contains(&ficha));
            assert!(!peticion("GET",&vencidas,&sesion,"",200).contains(&ficha));
            let comunicada = peticion("GET",&ficha,&sesion,"",200);
            assert!(comunicada.contains("Comunicación con el paciente o su representante confirmada")
                && comunicada.contains("Representante de prueba") && !comunicada.contains("Registrar contacto"));
            let contactos: Vec<(String,String)> = db.exec("SELECT estado,detalle FROM hosp_solicitud_eventos
                WHERE id_solicitud=? AND estado IN ('informe_intento','informe_entrega','informe_avisado') ORDER BY id",
                (orden,)).unwrap();
            assert_eq!(contactos.iter().map(|(estado,_)|estado.as_str()).collect::<Vec<_>>(),
                ["informe_intento","informe_entrega","informe_avisado"]);
            assert!(!contactos[2].1.contains("Representante de prueba"));
        }).await;
        servidor.abort();
        resultado.unwrap();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    async fn servicios_hospitalarios_comparten_la_estancia_en_postgresql() {
        probar_estancia_hospitalaria(false).await;
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    async fn antecedentes_de_emergencia_en_el_008_respetan_empresa_y_permisos() {
        probar_estancia_hospitalaria(true).await;
    }

    #[cfg(any(windows, target_os = "linux"))]
    async fn probar_estancia_hospitalaria(solo_antecedentes: bool) {
        use std::io::{Read, Write};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(&perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = Base::Postgres(crate::postgresql::Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        });
        let mut db = Conexion::abrir(base.clone()).unwrap();
        let mut empresa = |indice| {
            let ruc = format!("7{:012}", 100 * std::process::id() + 10 * u32::from(solo_antecedentes) + indice);
            db.exec_first::<u64,_>("INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente)
                VALUES (?,'Hospital de prueba',FALSE) RETURNING id", (ruc,)).unwrap().unwrap()
        };
        let propia = empresa(1);
        let ajena = empresa(2);
        let mut usuario = |empresa, administrador| {
            db.exec_first::<u64,_>("INSERT INTO users (id_empresa,name,email,is_admin,password)
                VALUES (?,'Profesional ficticio',?,?,'sesión sintética') RETURNING id",
                (empresa, format!("hosp-{empresa}-{administrador}@example.invalid"), administrador)).unwrap().unwrap()
        };
        let propia_admin = usuario(propia, true);
        let ajena_admin = usuario(ajena, true);
        let restringida = usuario(propia, false);
        let respaldo: u64 = db.exec_first("INSERT INTO users (id_empresa,name,email,is_admin,password)
            VALUES (?,'Respaldo ficticio',?,TRUE,'sesión sintética') RETURNING id",
            (propia,format!("hosp-respaldo-{propia}@example.invalid"))).unwrap().unwrap();
        let mut estado = estado_prueba();
        estado.base = base.clone();
        estado.cifrado_clinico = Some(Arc::new(
            crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"A".repeat(32), "").unwrap(),
        ));
        let sesion = |id| emitir_sesion(&estado, &HeaderMap::new(), id, false).headers()[header::SET_COOKIE]
            .to_str().unwrap().split(';').next().unwrap().to_owned();
        let propia_sesion = sesion(propia_admin);
        let ajena_sesion = sesion(ajena_admin);
        let restringida_sesion = sesion(restringida);
        let respaldo_sesion = sesion(respaldo);
        let app = crate::modulos::clinica::http::rutas().with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let resultado = tokio::task::spawn_blocking(move || {
            let mut db = Conexion::abrir(base).unwrap();
            let peticion = |metodo: &str, ruta: &str, cookie: &str, cuerpo: &str, esperado: u16| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let aceptar = if cuerpo.contains("autoguardado=1") { "Accept: application/json\r\n" } else { "" };
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: http://127.0.0.1:8083\r\n{aceptar}Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = Vec::new();
                tcp.read_to_end(&mut respuesta).unwrap();
                let respuesta = String::from_utf8_lossy(&respuesta).into_owned();
                assert!(respuesta.starts_with(&format!("HTTP/1.1 {esperado} ")), "{metodo} {ruta}: {respuesta:.300}");
                respuesta
            };
            if solo_antecedentes {
                let ingreso_urgente=format!("tipo_documento=3&hosp_documento=EMER-{propia}&hosp_nombre=UrgenciaFicticia&unidad=emergencia&procedencia=emergencia&hosp_motivo=PruebaClinica");
                peticion("POST","/hospital/estancias",&propia_sesion,&ingreso_urgente,303);
                let (urgente,movimiento)=db.exec_first::<(u64,u64),_>(
                    "SELECT e.id,m.id FROM hosp_estancias e JOIN hosp_movimientos m ON m.id_estancia=e.id
                     WHERE e.id_empresa=? AND e.unidad='emergencia' AND m.tipo='ingreso'",(propia,)).unwrap().unwrap();
                let emergencia="/hospital/servicios/emergencia";
                let ruta_evento=format!("{emergencia}/{urgente}/eventos");
                let triaje=format!("accion=triaje&movimiento={movimiento}&anterior=0&clave=aaaa0000-0000-4000-a000-000000000093&nivel=3&hosp_clasificacion%5Bhallazgo%5D=2");
                let triaje=format!("{triaje}&hosp_clasificacion%5Bjustificacion%5D=Justificacion+ficticia");
                peticion("POST",&ruta_evento,&propia_sesion,&triaje,303);
                let anterior=db.exec_first::<u64,_>("SELECT id FROM hosp_emergencia_eventos WHERE id_movimiento=? AND tipo='triaje'",(movimiento,)).unwrap().unwrap();
                let valorar=format!("accion=valoracion&movimiento={movimiento}&anterior={anterior}&clave=aaaa0000-0000-4000-a000-000000000094&hosp_campos%5Bdiagnostico%5D=Registro+ficticio&hosp_antecedentes%5Bpatologicos%5D=Asma+bronquial%3A+desde+2010&hosp_antecedentes%5Bfamiliares%5D=Diabetes+mellitus%3A+madre");
                let valorar = format!("{valorar}&hosp_examen%5B%5D=1R&hosp_examen%5B%5D=9R&hosp_examen%5B%5D=2S&hosp_campos%5Bexamen_fisico%5D=Estado+piel+-+faneras%3A+ejemplo%0Asegunda+linea");
                let valorar = format!("{valorar}&autoguardado=1&hosp_campos%5Btrauma%5D=Nota+trauma&hosp_antecedentes%5Bhabitos%5D=Ejemplo+habitos");
                peticion("POST",&ruta_evento,&propia_sesion,&valorar,200);
                let editor = format!("{emergencia}?estancia={urgente}&trabajo=ed-valoracion");
                let ficha = format!("{emergencia}?estancia={urgente}");
                let menu = peticion("GET",&ficha,&propia_sesion,"",200);
                for texto in ["data-clinica-selector", "data-clinica-buscar", "Navegación rápida de Emergencia", "href=\"#resumen-estancia\"", "data-seccion-hospitalaria=\"ed-triaje\"", "data-seccion-hospitalaria=\"ed-historial\""] {
                    assert!(menu.contains(texto), "Falta {texto}");
                }
                let consulta = peticion("GET",&format!("{editor}&consulta=ed-triaje"),&propia_sesion,"",200);
                let estancia = peticion("GET",&format!("/hospital/estancias/{urgente}"),&propia_sesion,"",200);
                assert!(estancia.contains("data-clinica-selector") && estancia.contains("Navegación rápida de la estancia"));
                assert!(consulta.contains(r#"data-ficha-vista="dividida""#));
                assert!(consulta.contains("Cerrar edición") && consulta.contains("Cerrar consulta"));
                peticion("GET",&ficha,&ajena_sesion,"",404);
                peticion("GET",&ficha,&restringida_sesion,"",403);
                if let Some(destino) = std::env::var_os("AITROL_PRUEBA_VISTA_MOVIL") {
                    let destino = std::path::PathBuf::from(destino);
                    assert!(destino.starts_with(std::path::PathBuf::from(&perfil).parent().unwrap()));
                    std::fs::write(destino.join("vista-emergencia-movil.html"),menu.split_once("\r\n\r\n").unwrap().1).unwrap();
                    std::fs::write(destino.join("vista-emergencia-dividida-movil.html"),consulta.split_once("\r\n\r\n").unwrap().1).unwrap();
                    std::fs::write(destino.join("vista-hospital-movil.html"),estancia.split_once("\r\n\r\n").unwrap().1).unwrap();
                }
                for (sufijo, marcas) in [("",3),("&nuevo_registro=1",0)] {
                    let html = peticion("GET",&format!("{editor}{sufijo}"),&propia_sesion,"",200);
                    let examen = html.split_once("data-ed-examen>").unwrap().1.split_once("</section>").unwrap().0;
                    assert_eq!(examen.matches(" checked>").count(),marcas);
                }
                let formulario = format!("/hospital/estancias/{urgente}/formularios/008");
                let vista = peticion("GET", &formulario, &propia_sesion, "", 200);
                assert!(vista.contains("ASMA BRONQUIAL: DESDE 2010") && vista.contains("DIABETES MELLITUS: MADRE"));
                assert!(vista.contains("ESTADO PIEL - FANERAS: EJEMPLO\nSEGUNDA LINEA"));
                assert_eq!(vista.matches(" checked>").count(), 3);
                let pdf = peticion("GET", &format!("{formulario}?pdf=1"), &propia_sesion, "", 200);
                assert_eq!(pdf.matches("SNS-MSP / HCU-form.008 / 2021").count(),2);
                assert!(pdf.contains("NOTA TRAUMA") && pdf.contains("EJEMPLO HABITOS"));
                let h = pdf.split_once("H. EXAMEN").unwrap().1.split_once("I. EXAMEN").unwrap().0;
                assert_eq!(h.matches("(X) Tj").count(), 3);
                for nombre in ["PIEL - FANERAS","AXILAS - MAMAS","RESPIRATORIO"] {
                    assert!(h.split_once(nombre).unwrap().1.split_once(" Tj ET\n").unwrap().1
                        .split_once(" Tj ET\n").unwrap().0.contains("(X)"), "{nombre}");
                }
                assert!(h.contains("ESTADO PIEL - FANERAS: EJEMPLO") && h.contains("SEGUNDA LINEA"));
                peticion("GET", &format!("{formulario}?pdf=1"), &ajena_sesion, "", 404);
                peticion("GET", &format!("{formulario}?pdf=1"), &restringida_sesion, "", 403);
                peticion("GET", &formulario, &ajena_sesion, "", 404);
                peticion("GET", &formulario, &restringida_sesion, "", 403);
                return;
            }
            let portada = peticion("GET", "/hospital", &propia_sesion, "", 200);
            let rt = "/hospital/servicios/radioterapia";
            let qt = "/hospital/servicios/quimioterapia";
            let resultados = "/hospital/servicios/resultados";
            let altas = "/hospital/servicios/alta";
            let emergencia = "/hospital/servicios/emergencia";
            for ruta in [rt, qt, resultados, altas] {
                assert!(portada.contains(ruta));
                peticion("GET", ruta, &restringida_sesion, "", 403);
            }
            for (area, listado) in [
                ("emergencia", "Pacientes de Emergencia"), ("cirugia", "Censo de pacientes"),
                ("laboratorio", "Pedidos de laboratorio"), ("farmacia", "Entrega de medicamentos"),
                ("imagenes", "Estudios de imágenes"), ("ucin", "Seguimiento neonatal"),
                ("uci", "Seguimiento en cuidados intensivos"), ("hospitalizacion", "Evolución de pacientes hospitalizados"),
                ("enfermeria", "Cuidados y entregas de turno"), ("ordenes", "Órdenes clínicas"),
                ("resultados", "Resultados clínicos"), ("interconsultas", "Solicitudes a especialistas"),
                ("banco-sangre", "Solicitudes transfusionales"), ("oncologia", "Interconsultas de oncología"),
                ("radioterapia", "Solicitudes y seguimiento radioterápico"), ("quimioterapia", "Solicitudes y seguimiento de ciclos"),
                ("nutricion", "Dietas y valoraciones nutricionales"), ("odontologia", "Valoraciones y procedimientos dentales"),
                ("alta", "Estancias hospitalarias"),
            ] {
                let ruta = format!("/hospital/servicios/{area}");
                let pagina = peticion("GET", &ruta, &propia_sesion, "", 200);
                let elementos = if area == "farmacia" {
                    ["Origen de las prescripciones", "Estado de la entrega", "Prescripciones para dispensar", listado]
                } else {
                    ["hosp-listado-accesos", "filtros-hospitalarios", "resultados-hospitalarios", listado]
                };
                for esperado in elementos {
                    assert!(pagina.contains(esperado), "{ruta}: falta {esperado}");
                }
            }
            db.exec_drop("INSERT INTO hosp_camas (id_empresa,unidad,habitacion,codigo,estado) VALUES
                (?,'uci','Pabellón ficticio','PRUEBA-CAMA-PROPIA','disponible'),(?,'uci','Pabellón ficticio','PRUEBA-CAMA-AJENA','disponible')", (propia, ajena)).unwrap();
            let camas = peticion("GET", "/hospital/recepcion?q=PRUEBA-CAMA&unidad=uci&estado=disponible", &propia_sesion, "", 200);
            assert!(camas.contains("PRUEBA-CAMA-PROPIA") && !camas.contains("PRUEBA-CAMA-AJENA"));
            let camas = peticion("GET", "/hospital/recepcion?q=PRUEBA-CAMA&estado=ocupada", &propia_sesion, "", 200);
            assert!(camas.contains("Sin camas para estos filtros") && !camas.contains("PRUEBA-CAMA-PROPIA"));
            let nuevo = peticion("GET", "/hospital/estancias/nueva?unidad=emergencia", &propia_sesion, "", 200);
            assert!(nuevo.contains(r#"<option value="emergencia" selected>Emergencia</option>"#));
            let ingreso = format!("tipo_documento=3&hosp_documento=HOSP-TEST-{propia}&hosp_nombre=PacienteFicticio&unidad=emergencia&procedencia=emergencia&hosp_motivo=Ensayo");
            peticion("POST", "/hospital/estancias", &propia_sesion, &ingreso, 303);
            let estancia = db.exec_first::<u64,_>("SELECT id FROM hosp_estancias WHERE id_empresa=?", (propia,)).unwrap().unwrap();
            let ficha = format!("/hospital/estancias/{estancia}");
            let atencion = format!("{emergencia}?estancia={estancia}");
            let cola = format!("{emergencia}?fase=sin_triaje&q=PacienteFicticio");
            let listado = peticion("GET", &cola, &propia_sesion, "", 200);
            assert!(listado.contains(&atencion) && listado.contains("Faltan 6 datos personales") && listado.contains("fecha de nacimiento"));
            let identidad = peticion("GET", &atencion, &propia_sesion, "", 200);
            assert!(identidad.contains("Datos personales incompletos") && identidad.contains("teléfono o celular"));
            assert!(identidad.contains("Completar datos personales") && identidad.contains("data-filiacion-guardar"));
            peticion("GET", &atencion, &ajena_sesion, "", 404);
            let datos_personales = format!("{ficha}/datos-personales");
            peticion("POST", &datos_personales, &ajena_sesion, "hosp_email=ajeno%40example.invalid", 404);
            peticion("POST", &datos_personales, &restringida_sesion, "hosp_email=sinpermiso%40example.invalid", 403);
            peticion("POST", &datos_personales, &propia_sesion, "hosp_email=invalido", 422);
            peticion("POST", &datos_personales, &propia_sesion, "hosp_email=caso%40example.invalid", 303);
            peticion("POST", &datos_personales, &propia_sesion, "hosp_email=reemplazo%40example.invalid", 303);
            let dato: (String,u64) = db.exec_first("SELECT p.email,p.id_usuario_modificacion FROM hosp_estancias e
                JOIN personas p ON p.id=e.id_persona WHERE e.id=?",(estancia,)).unwrap().unwrap();
            assert_eq!(dato,("caso@example.invalid".into(),propia_admin));
            assert!(!peticion("GET", &cola, &ajena_sesion, "", 200).contains(&atencion));
            assert!(!peticion("GET", &format!("{cola}&hasta=2000-01-01"), &propia_sesion, "", 200).contains(&atencion));
            peticion("GET", &format!("{emergencia}?desde=2026-02-30"), &propia_sesion, "", 422);
            for (ruta, etiqueta, titulo, clave) in [
                (rt, "Referencia del plan aprobado", "Seguimiento+RT", "aaaa0000-0000-4000-a000-000000000097"),
                (qt, "Referencia del protocolo aprobado", "Seguimiento+QT", "aaaa0000-0000-4000-a000-000000000098"),
            ] {
                let panel = peticion("GET", &format!("{ruta}?estancia={estancia}"), &propia_sesion, "", 200);
                assert!(panel.contains(etiqueta) && panel.contains("Abrir ficha de estancia"));
                let datos = format!("estancia={estancia}&clave={clave}&prioridad=normal&hosp_titulo={titulo}&hosp_detalle=Solicitud+de+prueba");
                peticion("POST", &format!("{ruta}/solicitudes"), &ajena_sesion, &datos, 404);
                peticion("POST", &format!("{ruta}/solicitudes"), &propia_sesion, &datos, 303);
                peticion("POST", &format!("{ruta}/solicitudes"), &propia_sesion, &datos, 303);
            }
            let solicitudes = db.exec::<(u64,String),_>("SELECT id,area FROM hosp_solicitudes WHERE id_estancia=? ORDER BY id", (estancia,)).unwrap();
            assert_eq!(solicitudes.iter().map(|(_, area)| area.as_str()).collect::<Vec<_>>(), ["radioterapia", "quimioterapia"]);
            let detalle = format!("{rt}/solicitudes/{}", solicitudes[0].0);
            peticion("GET", &detalle, &ajena_sesion, "", 404);
            peticion("POST", &detalle, &propia_sesion, "estado=en_atencion", 303);
            peticion("POST", &detalle, &propia_sesion, "estado=completada&hosp_resultado=Resultado+RT", 303);
            assert!(peticion("GET", &detalle, &propia_sesion, "", 200).contains("RESULTADO RT"));
            let lista = peticion("GET", &format!("{resultados}?estancia={estancia}&estado=pendiente"), &propia_sesion, "", 200);
            assert!(lista.contains("SEGUIMIENTO RT") && !lista.contains("SEGUIMIENTO QT"));
            let consulta = format!("{resultados}?q=PacienteFicticio&prioridad=normal");
            assert!(peticion("GET", &consulta, &propia_sesion, "", 200).contains("SEGUIMIENTO RT"));
            assert!(!peticion("GET", &format!("{consulta}&hasta=2000-01-01"), &propia_sesion, "", 200).contains("SEGUIMIENTO RT"));
            peticion("GET", &format!("{resultados}?estancia={estancia}"), &ajena_sesion, "", 404);
            let panel = peticion("GET", &ficha, &propia_sesion, "", 200);
            assert!(panel.contains(&format!("{ficha}?trabajo=quimioterapia&amp;consulta=#panel-clinico")));
            assert!(panel.contains(&format!("{ficha}?trabajo=&amp;consulta=radioterapia#panel-consulta")));
            let dividida = format!("{ficha}?trabajo=quimioterapia&consulta=radioterapia");
            let panel = peticion("GET", &dividida, &propia_sesion, "", 200);
            let (izquierda, derecha) = panel.split_once(r#"id="panel-consulta""#).unwrap();
            assert!(izquierda.contains("Referencia del protocolo aprobado") && derecha.contains("RESULTADO RT"));
            assert!(!derecha.contains("<form"));
            peticion("GET", &dividida, &ajena_sesion, "", 404);
            let triaje = peticion("GET", &format!("{atencion}&trabajo=ed-triaje&consulta=ed-triaje"), &propia_sesion, "", 200);
            assert!(triaje.contains("data-hosp-glasgow-total") && triaje.contains("data-rango-desde=\"15\""));
            assert!(triaje.contains("Sin registros") && triaje.contains(r#"id="panel-consulta""#));
            let cirugia = "/hospital/servicios/cirugia";
            let panel = peticion("GET", &format!("{atencion}&trabajo=cirugia&consulta=ed-triaje"), &propia_sesion, "", 200);
            assert!(panel.contains(r#"select name="hosp_titulo""#) && panel.contains("Apendicectomía"));
            assert!(panel.contains(r#"name="quirofano_id""#) && panel.contains(r#"name="equipo_ids[]" multiple"#));
            let sala: u64 = db.exec_first("INSERT INTO hosp_quirofanos (id_empresa,nombre) VALUES (?,'Sala quirúrgica propia') RETURNING id", (propia,)).unwrap().unwrap();
            let ajena_sala: u64 = db.exec_first("INSERT INTO hosp_quirofanos (id_empresa,nombre) VALUES (?,'Sala quirúrgica ajena') RETURNING id", (ajena,)).unwrap().unwrap();
            db.exec_drop("INSERT INTO amb_catalogos_agenda (id_empresa,campo,nombre,clave_nombre,es_quirofano) VALUES
                (?,'consultorio','Sala ambulatoria propia','sala ambulatoria propia',TRUE),
                (?,'consultorio','Sala de consulta','sala de consulta',FALSE)",(propia,propia)).unwrap();
            db.exec_drop("UPDATE users SET name='Equipo ajeno' WHERE id=?", (ajena_admin,)).unwrap();
            let catalogo = peticion("GET", &format!("{cirugia}/catalogos/quirofanos?q=sala"), &propia_sesion, "", 200);
            assert!(catalogo.contains("Sala quirúrgica propia") && catalogo.contains("Sala ambulatoria propia"));
            assert!(!catalogo.contains("Sala quirúrgica ajena") && !catalogo.contains("Sala de consulta"));
            let equipo = format!("{cirugia}/catalogos/equipo?q=pro");
            assert!(peticion("GET", &equipo, &propia_sesion, "", 200).contains(&format!(r#""id":"{propia_admin}""#)));
            assert!(!peticion("GET", &format!("{cirugia}/catalogos/equipo?q=equipo"), &propia_sesion, "", 200).contains("Equipo ajeno"));
            peticion("GET", &equipo, &restringida_sesion, "", 403);
            let solicitud = format!("{cirugia}/solicitudes");
            let base = format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000099&prioridad=urgente&hosp_detalle=Solicitud+de+prueba");
            let datos = |procedimiento, quirofano, profesional| format!("{base}&hosp_titulo={procedimiento}&quirofano_id=hospital%3A{quirofano}&equipo_ids%5B%5D={profesional}");
            peticion("POST", &solicitud, &propia_sesion, &datos("Inventado", sala, propia_admin), 422);
            peticion("POST", &solicitud, &propia_sesion, &datos("Apendicectom%C3%ADa", ajena_sala, propia_admin), 422);
            peticion("POST", &solicitud, &propia_sesion, &datos("Apendicectom%C3%ADa", sala, ajena_admin), 422);
            let datos = datos("Apendicectom%C3%ADa", sala, propia_admin);
            peticion("POST", &solicitud, &propia_sesion, &datos, 303);
            db.exec_drop("UPDATE hosp_quirofanos SET nombre='Sala renombrada' WHERE id=?", (sala,)).unwrap();
            peticion("POST", &solicitud, &propia_sesion, &datos, 303);
            let id: u64 = db.exec_first("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='cirugia'", (estancia,)).unwrap().unwrap();
            let cirugia_ficha = format!("{solicitud}/{id}");
            let guardada = peticion("GET", &cirugia_ficha, &propia_sesion, "", 200);
            assert!(guardada.contains("APENDICECTOMÍA") && guardada.contains("Sala quirúrgica propia") && guardada.contains("Profesional ficticio"));
            let farmacia = "/hospital/servicios/farmacia/solicitudes";
            let panel_receta = peticion("GET", &format!("{atencion}&trabajo=farmacia"), &propia_sesion, "", 200);
            assert!(panel_receta.contains("Medicamentos") && panel_receta.contains("Guardar prescripción"));
            assert!(panel_receta.contains(r#"name="id_producto""#) && panel_receta.contains(r#"name="amb_dosis""#));
            let alta_medicamento = |db: &mut Conexion, empresa, codigo| db.exec_first::<u64,_>("INSERT INTO inv_productos
                (id_empresa,codigo,nombre,unidad,tipo_producto,activo) VALUES (?,?,'Medicamento ficticio','unidad','producto',TRUE) RETURNING id",
                (empresa,codigo)).unwrap().unwrap();
            let medicamento = alta_medicamento(&mut db, propia, "RECETA-LOCAL");
            let medicamento_ajeno = alta_medicamento(&mut db, ajena, "RECETA-AJENA");
            let catalogo = peticion("GET", "/hospital/consumos/productos?inventariable=1&q=RECETA-", &propia_sesion, "", 200);
            assert!(catalogo.contains("RECETA-LOCAL") && !catalogo.contains("RECETA-AJENA"));
            let datos = |id| format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000100&prioridad=normal&id_producto={id}&base_estancia=%2Fhospital%2Fservicios%2Femergencia%3Festancia%3D{estancia}");
            peticion("POST", farmacia, &propia_sesion, &datos(medicamento), 422);
            let campos = "&amb_dosis=1&amb_unidad_dosis=tabletas&amb_via=oral&amb_intervalo_horas=8&amb_duracion_dias=2&hosp_detalle=Indicacion+ficticia";
            peticion("POST", farmacia, &propia_sesion, &format!("{}{campos}",datos(medicamento_ajeno)), 422);
            let nueva = format!("{}{campos}",datos(medicamento));
            let respuesta = peticion("POST", farmacia, &propia_sesion, &nueva, 303);
            assert!(respuesta.contains("trabajo=farmacia&consulta=farmacia#panel-consulta"));
            peticion("POST", farmacia, &propia_sesion, &nueva, 303);
            let orden: u64 = db.exec_first("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia'", (estancia,)).unwrap().unwrap();
            let consulta_receta = peticion("GET", &format!("{atencion}&trabajo=farmacia&consulta=farmacia"), &propia_sesion, "", 200);
            assert!(consulta_receta.contains("Medicamento ficticio") && consulta_receta.contains("Imprimir receta"));
            let pdf = format!("{farmacia}/{orden}/receta");
            let receta = peticion("GET", &pdf, &propia_sesion, "", 200);
            assert!(receta.contains("application/pdf") && receta.contains("%PDF-1.4") && receta.contains("Medicamento ficticio") && receta.contains("CADA 8 HORAS"));
            let impresion = peticion("GET", &format!("{pdf}?formato=impresion"), &propia_sesion, "", 200);
            assert!(impresion.contains("receta-hoja--hospital") && impresion.contains("Guardar como PDF"));
            assert!(impresion.contains("6 tabletas") && impresion.contains("Cada 8 horas"));
            let ruta_catalogo = "/hospital/servicios/formularios/msp";
            let ruta_modelos = format!("{ruta_catalogo}/modelos");
            let visor = peticion("GET", &format!("{ficha}/formularios"), &propia_sesion, "", 200);
            assert!(visor.contains("/visor-pdf-clinico.js") && visor.contains("data-hosp-doc-canvas"));
            assert!(visor.contains(&format!("{ficha}/formularios/008?pdf=1")));
            assert!(!visor.contains(&format!("{ruta_modelos}/008")));
            let historia=format!("{ficha}/formularios/msp-2");
            let campos_002="clave=aaaa0000-0000-4000-a000-000000001002&hosp_documento%5Bmotivo_consulta%5D=MOTIVO+SINTETICO&hosp_documento%5Bexamen_fisico%5D=HALLAZGO+SINTETICO";
            assert!(peticion("GET",&historia,&propia_sesion,"",200).contains("hosp_documento[examen_fisico]"));
            peticion("POST",&historia,&restringida_sesion,campos_002,403);
            peticion("POST",&historia,&ajena_sesion,campos_002,404);
            for _ in 0..2 {peticion("POST",&historia,&propia_sesion,campos_002,303);}
            let registros:Vec<String>=db.exec("SELECT contenido FROM hosp_registros_clinicos WHERE id_estancia=? AND formulario='002'",(estancia,)).unwrap();
            assert_eq!(registros.len(),1);
            assert!(!registros[0].contains("SINTETICO"));
            let impreso=peticion("GET",&format!("{historia}?pdf=1"),&propia_sesion,"",200);
            assert!(impreso.contains("MOTIVO SINTETICO") && impreso.contains("HALLAZGO SINTETICO"));
            peticion("GET",&format!("{historia}?pdf=1"),&ajena_sesion,"",404);
            let catalogo = peticion("GET", ruta_catalogo, &propia_sesion, "", 200);
            assert!(catalogo.contains("75 entradas") && catalogo.contains("Notas de enfermería"));
            assert!(catalogo.contains(&format!("{ruta_modelos}/008?vista=pdf")));
            assert!(catalogo.contains(&format!("{ruta_modelos}/123?vista=pdf")));
            assert!(catalogo.contains(&format!("{ruta_modelos}/SCORE-MAMA?vista=pdf")));
            let ruta_modelo = format!("{ruta_modelos}/008");
            let modelo = peticion("GET", &ruta_modelo, &propia_sesion, "", 200);
            assert!(modelo.contains("application/pdf") && modelo.contains("%PDF-"));
            assert!(!modelo.contains("PacienteFicticio"));
            let visor = peticion("GET", &format!("{ruta_modelo}?vista=pdf"), &propia_sesion, "", 200);
            assert!(visor.contains("data-hosp-doc-inicial") && visor.contains(&ruta_modelo));
            assert!(peticion("GET", &format!("{ficha}/formularios/008?vista=pdf"), &propia_sesion, "", 200)
                .contains("data-hosp-doc-inicial"));
            for alias in [41, 51, 63] {
                let redireccion = peticion("GET", &format!("{ruta_catalogo}/{alias}/modelo.pdf"),
                    &propia_sesion, "", 308);
                assert!(redireccion.contains(&format!("location: {ruta_modelos}/DNCSS-MSP-003")));
            }
            peticion("GET", &ruta_modelo, &restringida_sesion, "", 403);
            let notas = peticion("GET", &format!("{ruta_modelos}/021"), &propia_sesion, "", 200);
            assert!(notas.contains("application/pdf") && notas.contains("%PDF-"));
            peticion("GET", &format!("{ruta_modelos}/000"), &propia_sesion, "", 404);
            for (codigo, campo) in [
                ("003","/Borja "),
                ("005","/MediaBox [ 0.0 0.0 612 1008 ]"),
                ("007b","INTERCONSULTA"),
                ("008","N. PLAN DE TRATAMIENTO"),
                ("020","Sin constantes vitales registradas"),
            ] {
                let url = format!("{ficha}/formularios/{codigo}?pdf=1");
                let formulario = peticion("GET", &url, &propia_sesion, "", 200);
                assert!(formulario.contains("application/pdf"), "{codigo}: falta el PDF");
                assert!(formulario.contains("PACIENTEFICTICIO"), "{codigo}: falta el paciente");
                assert!(formulario.contains(campo), "{codigo}: falta {campo}");
                if matches!(codigo, "005" | "008") {
                    assert!(formulario.contains("Medicamento ficticio") && formulario.contains("INDICACION FICTICIA"));
                }
                peticion("GET", &url, &ajena_sesion, "", 404);
                peticion("GET", &url, &restringida_sesion, "", 403);
            }
            let movimiento: u64 = db.exec_first("SELECT id FROM hosp_movimientos WHERE id_estancia=? AND tipo='ingreso'", (estancia,)).unwrap().unwrap();
            let triaje = format!("accion=triaje&movimiento={movimiento}&anterior=0&clave=aaaa0000-0000-4000-a000-000000000098&nivel=3&hosp_campos%5Bpa%5D=115%2F70");
            peticion("POST", &format!("{emergencia}/{estancia}/eventos"), &propia_sesion, &triaje, 303);
            for codigo in ["008", "020"] {
                let pdf = peticion("GET", &format!("{ficha}/formularios/{codigo}?pdf=1"), &propia_sesion, "", 200);
                assert!(pdf.contains("application/pdf") && pdf.contains("115/70"));
            }
            peticion("GET", &pdf, &ajena_sesion, "", 404);
            peticion("GET", &pdf, &restringida_sesion, "", 403);
            peticion("POST", &format!("{farmacia}/{orden}"), &propia_sesion, "estado=cancelada&hosp_resultado=Cancelacion+de+prueba", 303);
            peticion("GET", &pdf, &propia_sesion, "", 404);
            let eventos = format!("{emergencia}/{estancia}/eventos");
            let triaje_id: u64 = db.exec_first("SELECT id FROM hosp_emergencia_eventos WHERE id_movimiento=? AND tipo='triaje'", (movimiento,)).unwrap().unwrap();
            let iniciar = format!("accion=iniciar&movimiento={movimiento}&anterior={triaje_id}&clave=aaaa0000-0000-4000-a000-000000000101&hosp_detalle=Inicio+de+prueba");
            peticion("POST", &eventos, &propia_sesion, &iniciar, 303);
            let emergencia_activa = peticion("GET", &atencion, &propia_sesion, "", 200);
            assert!(emergencia_activa.contains("En atención") && emergencia_activa.contains("Abrir caso de Cirugía") && emergencia_activa.contains("Registrar egreso"));
            let segunda_receta = nueva.replace("a000-000000000100", "a000-000000000102");
            peticion("POST", farmacia, &propia_sesion, &segunda_receta, 303);
            let dispensada: u64 = db.exec_first("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia' AND id<>?", (estancia,orden)).unwrap().unwrap();
            let alta = "egreso=alta&hosp_resumen=Resumen+ficticio&hosp_epicrisis%5Bevolucion%5D=Evolucion+ficticia";
            let traslado = format!("{ficha}/traslado");
            let nueva_cama = |db: &mut Conexion, unidad, codigo| db.exec_first::<u64,_>(
                "INSERT INTO hosp_camas (id_empresa,unidad,habitacion,codigo,estado) VALUES (?,?,'Sala ficticia',?,'disponible') RETURNING id",
                (propia,unidad,codigo)).unwrap().unwrap();
            let cama_cirugia = nueva_cama(&mut db,"cirugia","PRUEBA-CIRUGIA");
            let cama_hospital = nueva_cama(&mut db,"hospitalizacion","PRUEBA-HOSPITAL");
            let destino_cirugia = peticion("GET", &format!("{ficha}?trabajo=traslado&destino=cirugia"), &propia_sesion, "", 200);
            assert!(destino_cirugia.contains("PRUEBA-CIRUGIA") && !destino_cirugia.contains("PRUEBA-HOSPITAL"));
            let entrega="entrega_estructurada=1&entrega_gravedad=vigilancia&entrega_contingencia=Contingencia+de+prueba&entrega_resumen=Resumen+ficticio+del+paciente&entrega_pendientes=Plan+ficticio+del+equipo&entrega_medicacion=Listado+revisado";
            let datos_cirugia = format!("id_cama={cama_cirugia}&unidad_destino=cirugia&solicitud_cirugia={id}&{entrega}");
            peticion("POST", &traslado, &ajena_sesion, &datos_cirugia, 404);
            peticion("POST", &traslado, &propia_sesion, &format!("id_cama={cama_hospital}&unidad_destino=cirugia"), 422);
            peticion("POST", &traslado, &propia_sesion, &datos_cirugia, 409);

            peticion("POST", &cirugia_ficha, &propia_sesion, "estado=en_atencion", 409);
            let programar = format!("accion_quirurgica=programar&programacion=2026-12-13T10%3A30&quirofano_id=hospital%3A{sala}&equipo_ids%5B%5D={propia_admin}");
            peticion("POST", &cirugia_ficha, &propia_sesion, &programar, 303);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=preparar&preparacion=Preparacion+de+prueba", 303);
            peticion("POST", &cirugia_ficha, &propia_sesion, "estado=en_atencion", 409);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=pausa_quirurgica&hito_nota=Pausa+verificada", 303);
            peticion("POST", &cirugia_ficha, &propia_sesion, "estado=en_atencion", 303);
            let resultado="estado=completada&hosp_resultado=Resultado+quirurgico+ficticio";
            peticion("POST", &cirugia_ficha, &propia_sesion, resultado, 409);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=cierre_quirofano&hito_nota=Salida+verificada", 303);
            peticion("POST", &cirugia_ficha, &propia_sesion, resultado, 303);
            let operada = peticion("GET", &cirugia_ficha, &propia_sesion, "", 200);
            assert!(operada.contains("Trasladar a Recuperación") && operada.contains("RESULTADO QUIRURGICO FICTICIO"));
            peticion("POST", &traslado, &propia_sesion, &format!("id_cama={cama_cirugia}&unidad_destino=cirugia"), 422);
            peticion("POST", &traslado, &propia_sesion, &datos_cirugia, 303);
            let bandeja_traslados = "/hospital/pendientes?tarea=traslados";
            assert!(peticion("GET",bandeja_traslados,&propia_sesion,"",200).contains(&format!("{ficha}?consulta=traslado#panel-consulta")));
            assert!(!peticion("GET",bandeja_traslados,&ajena_sesion,"",200).contains(&format!("{ficha}?consulta=traslado#panel-consulta")));
            peticion("POST", &eventos, &propia_sesion, &iniciar, 422);
            let salidas = format!("{emergencia}?fase=salidas&q=PacienteFicticio");
            let salida_cirugia = "Traslado a Quirófano";
            assert!(peticion("GET", &salidas, &propia_sesion, "", 200).contains(salida_cirugia));
            assert!(!peticion("GET", &format!("{emergencia}?q=PacienteFicticio"), &propia_sesion, "", 200).contains(&atencion));

            let recibir = |db:&mut Conexion, unidad| {
                let movimiento:u64=db.exec_first("SELECT id FROM hosp_movimientos WHERE id_estancia=? AND tipo='traslado' AND unidad=?", (estancia,unidad)).unwrap().unwrap();
                let ruta=format!("{ficha}/traslados/{movimiento}/recibir");
                peticion("POST",&ruta,&ajena_sesion,"confirmacion=Prueba+ajena",404);
                peticion("POST",&ruta,&propia_sesion,"confirmacion=Recibo+el+plan+clinical",303);
                peticion("POST",&ruta,&propia_sesion,"confirmacion=Reintento",409);
            };
            let piso=format!("id_cama={cama_hospital}&unidad_destino=hospitalizacion&solicitud_cirugia={id}&{entrega}");
            peticion("POST", &traslado, &propia_sesion, &piso, 409);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=ingreso_recuperacion&hito_nota=Ingreso+ficticio",409);
            recibir(&mut db,"cirugia");
            peticion("POST", &traslado, &propia_sesion, &piso, 409);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=ingreso_recuperacion&hito_nota=Ingreso+ficticio",303);
            peticion("POST", &cirugia_ficha, &propia_sesion, "accion_quirurgica=salida_recuperacion&hito_nota=Salida+de+recuperacion+ficticia",303);
            assert!(peticion("GET",&cirugia_ficha,&propia_sesion,"",200).contains("Trasladar a Hospitalización"));
            peticion("POST", &traslado, &propia_sesion, &piso, 303);
            let cama_ocupada = format!("/hospital/recepcion/camas/{cama_hospital}/detalle");
            let cama = peticion("GET", &cama_ocupada, &propia_sesion, "", 200);
            assert!(cama.contains(r#""datos_faltantes":["apellidos","fecha de nacimiento","teléfono o celular""#));
            peticion("GET", &cama_ocupada, &ajena_sesion, "", 404);
            recibir(&mut db,"hospitalizacion");
            let entregas=peticion("GET",&format!("{ficha}?consulta=traslado"),&propia_sesion,"",200);
            assert!(entregas.contains("RESUMEN FICTICIO DEL PACIENTE") && entregas.contains("Recepción confirmada"));
            assert!(entregas.contains("Requiere vigilancia") && entregas.contains("CONTINGENCIA DE PRUEBA"));
            assert!(!peticion("GET",bandeja_traslados,&propia_sesion,"",200).contains(&format!("{ficha}?consulta=traslado#panel-consulta")));
            let hospitalizada = peticion("GET", &format!("/hospital/servicios/hospitalizacion?estancia={estancia}"), &propia_sesion, "", 200);
            assert!(hospitalizada.contains("PACIENTEFICTICIO") && hospitalizada.contains("Activa"));
            let evolucion="/hospital/servicios/hospitalizacion/solicitudes";
            peticion("POST",evolucion,&propia_sesion,&format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000105&prioridad=normal&hosp_titulo=Seguimiento+de+piso&hosp_detalle=Evolucion+ficticia&hosp_campos%5Bdiagnostico%5D=Problema+ficticio"),303);
            assert!(peticion("GET",&format!("/hospital/servicios/hospitalizacion?estancia={estancia}"),&propia_sesion,"",200).contains("SEGUIMIENTO DE PISO"));

            let dispensacion = format!("{farmacia}/{dispensada}");
            peticion("POST", &dispensacion, &propia_sesion, "estado=en_atencion", 303);
            peticion("POST", &dispensacion, &propia_sesion, "estado=completada&hosp_resultado=Dispensacion+de+prueba", 409);
            let sucursal: u64 = db.exec_first("INSERT INTO erp_sucursales (id_empresa,codigo,nombre)
                VALUES (?,'PRINCIPAL','Sucursal de dispensación') RETURNING id",(propia,)).unwrap().unwrap();
            let bodega: u64 = db.exec_first("INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre,activo)
                VALUES (?,?,'FARMACIA','Farmacia de prueba',TRUE) RETURNING id",(propia,sucursal)).unwrap().unwrap();
            let registrar_entrega = format!("/hospital/farmacia/entregas/hospital/{dispensada}");
            let entrega = format!("id_bodega={bodega}&receptor=Enfermera+ficticia&destino=enfermeria&cantidad=6&clave=aaaa0000-0000-4000-a000-000000000125&lote=FICTICIO&vencimiento=2099-01-01");
            peticion("POST", &registrar_entrega, &ajena_sesion, &entrega, 404);
            peticion("POST", &registrar_entrega, &propia_sesion, &entrega, 303);
            peticion("POST", &registrar_entrega, &propia_sesion, &entrega, 409);
            assert!(peticion("GET", &registrar_entrega, &propia_sesion, "", 200).contains("Enfermera ficticia"));
            let despacho: u64 = db.exec_first("SELECT f.id FROM hosp_dispensacion_despachos f JOIN hosp_dispensaciones d ON d.id=f.id_dispensacion WHERE d.id_solicitud=?",(dispensada,)).unwrap().unwrap();
            let recepcion = format!("{ficha}/despachos/{despacho}/recepcion");
            peticion("POST", &recepcion, &ajena_sesion, "accion=confirmar", 404);
            peticion("POST", &recepcion, &propia_sesion, "accion=confirmar", 303);
            let consumos = format!("{ficha}/consumos");
            assert!(peticion("GET", &dispensacion, &propia_sesion, "", 200).contains("Administración en Enfermería"));
            let dosis_ruta=format!("{consumos}/dosis");
            for hora in ["11%3A35","13%3A00","16%3A00","16%3A00"] {
                peticion("POST",&dosis_ruta,&propia_sesion,&format!("id_solicitud={dispensada}&programada_para=2026-12-13T{hora}"),303);
            }
            let turnos=db.exec::<u64,_>("SELECT id FROM hosp_dosis_programadas WHERE id_solicitud=? ORDER BY programada_para",(dispensada,)).unwrap();
            assert_eq!(turnos.len(),3);
            let enfermeria = format!("/hospital/servicios/enfermeria?estancia={estancia}&consulta=enfermeria");
            let vista = peticion("GET", &enfermeria, &propia_sesion, "", 200);
            assert!(vista.contains("Indicaciones médicas de medicación") && vista.contains("Cuidados, controles y turno"));
            assert!(vista.contains("Guardar administración") && vista.contains(&format!(r#"name="id_dosis" value="{}""#,turnos[0])));
            peticion("GET", &enfermeria, &ajena_sesion, "", 404);
            let cuidados = format!("{enfermeria}&panel=cuidados");
            let registro = "/hospital/servicios/enfermeria/solicitudes";
            let entrega = format!("estancia={estancia}&prioridad=normal&registro_enfermeria=1&clave=aaaa0000-0000-4000-a000-000000000109&hosp_titulo=Entrega+de+prueba&hosp_detalle=Detalle+ficticio&hosp_campos%5Bcategoria%5D=ENTREGA+DE+TURNO&hosp_campos%5Bmomento%5D=2026-12-13T11%3A35");
            peticion("POST", registro, &propia_sesion, &entrega, 422);
            let entrega = format!("{entrega}&hosp_campos%5Bturno%5D=Nocturno&hosp_campos%5Bpendientes%5D=Pendiente+ficticio");
            peticion("POST", registro, &ajena_sesion, &entrega, 404);
            assert!(peticion("POST", registro, &propia_sesion, &entrega, 303).contains("panel=cuidados"));
            let registrados = peticion("GET", &cuidados, &propia_sesion, "", 200);
            assert!(registrados.contains("ENTREGA DE PRUEBA") && registrados.contains("PENDIENTE FICTICIO"));
            let balance = format!("{ficha}/formularios/balance");
            let hoy = crate::modulos::panel::infraestructura::fecha(&mut db).unwrap().0;
            let liquidos = format!("clave=aaaa0000-0000-4000-a000-000000000110&fecha={hoy}&ingreso=150&egreso=25&detalle=Movimiento+ficticio&regreso=enfermeria");
            assert!(peticion("POST", &balance, &propia_sesion, &liquidos, 303).contains("panel=balance"));
            let jornada = peticion("GET", &format!("{enfermeria}&panel=balance&fecha={hoy}"), &propia_sesion, "", 200);
            assert!(jornada.contains("125 mL") && jornada.contains("MOVIMIENTO FICTICIO"));
            let formulario = peticion("GET", &format!("{consumos}?dosis={}",turnos[0]), &propia_sesion, "", 200);
            // Los despachos con saldo recibido se administran desde Enfermería.
            assert!(!formulario.contains(&format!(r#"name="id_dosis" value="{}""#,turnos[0])));
            let aplicacion = vista.split_once(&format!(r#"name="id_dosis" value="{}""#,turnos[0])).unwrap().1.split_once("</form>").unwrap().0;
            assert!(aplicacion.contains(&format!(r#"name="id_producto" value="{medicamento}""#)));
            assert!(aplicacion.contains(&format!(r#"name="id_solicitud" value="{dispensada}""#)));
            let administracion = format!("clave=aaaa0000-0000-4000-a000-000000000103&tipo=medicamento&id_producto={medicamento}&id_solicitud={dispensada}&cantidad=1");
            peticion("POST", &consumos, &propia_sesion, &format!("{administracion}&detalle=Solo+una+nota"), 422);
            let datos_dosis = format!("{administracion}&dosis=1+unidad+ficticia&via=Via+de+prueba&administrado_en=2026-12-13T11%3A35&cantidad_pauta=1");
            peticion("POST",&consumos,&propia_sesion,&datos_dosis,422);
            let dosis=format!("{datos_dosis}&id_dosis={}&regreso=enfermeria",turnos[0]);
            assert!(peticion("POST", &consumos, &propia_sesion, &dosis, 303).contains("consulta=enfermeria#dosis-programadas"));
            peticion("POST", &consumos, &propia_sesion, &dosis, 303);
            peticion("POST",&consumos,&propia_sesion,&dosis.replace("000000000103","000000000106"),409);
            let omitir=format!("{dosis_ruta}/{}/resultado",turnos[1]);
            peticion("POST",&omitir,&propia_sesion,"resultado=omitida",422);
            peticion("POST",&omitir,&propia_sesion,"resultado=omitida&motivo=Motivo+clinico+ficticio",303);
            let insumo = alta_medicamento(&mut db, propia, "INSUMO-PRUEBA");
            db.exec_drop("UPDATE inv_productos SET nombre='Insumo ficticio' WHERE id=?", (insumo,)).unwrap();
            peticion("POST", &consumos, &propia_sesion, &format!("clave=aaaa0000-0000-4000-a000-000000000104&tipo=insumo&id_producto={insumo}&cantidad=2"), 303);
            let historia = peticion("GET", &consumos, &propia_sesion, "", 200);
            let vista = peticion("GET", &enfermeria, &propia_sesion, "", 200);
            assert!(vista.contains("Dosis aplicada") && vista.contains("1 unidad ficticia"));
            assert!(historia.contains("Administrado el 13/12/2026 11:35") && historia.contains("1 unidad ficticia") && historia.contains("VIA DE PRUEBA"));
            assert!(historia.contains("Profesional ficticio") && historia.contains(&format!("Orden #{dispensada}")));
            let cuenta = format!("/administracion/cuentas-hospitalarias/{estancia}");
            let cargos = peticion("GET", &cuenta, &propia_sesion, "", 200);
            assert!(cargos.contains("Medicamento ficticio") && cargos.contains("Insumo ficticio") && cargos.contains("Pendientes <strong>2</strong>"));
            peticion("GET", &cuenta, &ajena_sesion, "", 404);

            let hospital = format!("/hospital/servicios/hospitalizacion?estancia={estancia}");
            let recetas = peticion("GET", &format!("{hospital}&trabajo=farmacia"), &propia_sesion, "", 200);
            assert!(recetas.contains(">Medicamentos<") && recetas.contains("data-pauta-total"));
            assert!(recetas.contains("Solicitar laboratorio") && recetas.contains("Solicitar imágenes"));
            assert!(recetas.contains("Solicitar procedimientos"));
            assert!(recetas.contains("Ver solicitudes") && recetas.contains("Ver resultados"));
            let orden = format!("estancia={estancia}&prioridad=normal&hosp_detalle=Motivo+ficticio&base_estancia=%2Fhospital%2Fservicios%2Fhospitalizacion%3Festancia%3D{estancia}");
            let laboratorio = "/hospital/servicios/laboratorio/solicitudes";
            let lab = format!("{orden}&clave=aaaa0000-0000-4000-a000-000000000108");
            peticion("POST", laboratorio, &propia_sesion, &lab, 422);
            peticion("POST", laboratorio, &propia_sesion, &format!("{lab}&hosp_items%5B%5D=e39542afb3671805"), 422);
            let lab = format!("{lab}&hosp_items%5B%5D=413&hosp_items%5B%5D=417");
            peticion("POST", laboratorio, &restringida_sesion, &lab, 403);
            peticion("POST", laboratorio, &ajena_sesion, &lab, 404);
            for _ in 0..2 {
                peticion("POST", laboratorio, &propia_sesion, &lab, 303);
            }
            let (lab_id, total): (u64, u64) = db.exec_first(
                "SELECT MAX(id),COUNT(*) FROM hosp_solicitudes WHERE id_estancia=? AND clave=?",
                (estancia,"aaaa0000-0000-4000-a000-000000000108")).unwrap().unwrap();
            assert_eq!(total, 1);
            peticion("POST", &format!("{laboratorio}/{lab_id}"), &propia_sesion, "estado=en_atencion", 303);
            peticion("POST", &format!("{laboratorio}/{lab_id}"), &propia_sesion, "estado=completada&informe_critico=1&hosp_resultado=Informe+ficticio", 303);
            let resultados = peticion("GET", &format!("{hospital}&consulta=resultados&tipo_resultado=laboratorio"), &propia_sesion, "", 200);
            assert!(resultados.contains("ACIDO URICO") && resultados.contains("ALBUMINA") && resultados.contains("INFORME FICTICIO"));
            let para_revisar = "/hospital/pendientes?tarea=informes";
            let informe = format!("{laboratorio}/{lab_id}");
            assert!(peticion("GET",para_revisar,&propia_sesion,"",200).contains(&informe));
            assert!(!peticion("GET",para_revisar,&ajena_sesion,"",200).contains(&informe));
            let revision = format!("{informe}/revision");
            peticion("POST",&revision,&ajena_sesion,"seguimiento=Prueba",404);
            peticion("POST",&revision,&restringida_sesion,"seguimiento=Prueba",403);
            let id_informe: u64 = db.exec_first("SELECT id FROM hosp_solicitud_eventos WHERE id_solicitud=? AND estado='completada'",(lab_id,)).unwrap().unwrap();
            let plazo: String = db.exec_first(r#"SELECT TO_CHAR((CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil') + INTERVAL '2 hours',
                'YYYY-MM-DD"T"HH24:MI')"#,()).unwrap().unwrap();
            let asignacion=format!("{informe}/asignacion");
            let asignar=|responsable,respaldo|format!("informe={id_informe}&version=0&responsable={responsable}&respaldo={respaldo}&vence={plazo}&motivo=Turno+de+prueba");
            let candidatos=peticion("GET","/hospital/pendientes/responsables/laboratorio?q=respaldo",&propia_sesion,"",200);
            assert!(candidatos.contains("Respaldo ficticio"));
            peticion("POST",&asignacion,&propia_sesion,&asignar(propia_admin,propia_admin),422);
            peticion("POST",&asignacion,&propia_sesion,&asignar(propia_admin,ajena_admin),422);
            peticion("POST",&asignacion,&ajena_sesion,&asignar(propia_admin,respaldo),404);
            let datos_asignacion=asignar(propia_admin,respaldo);
            peticion("POST",&asignacion,&propia_sesion,&datos_asignacion,303);
            peticion("POST",&asignacion,&propia_sesion,&datos_asignacion,303);
            let detalle=peticion("GET",&informe,&propia_sesion,"",200);
            assert!(detalle.contains("Seguimiento del informe crítico")
                && detalle.contains("Confirmar recepción") && detalle.contains("Respaldo ficticio"));
            let recepcion=format!("{informe}/recepcion");
            let datos_recepcion=format!("informe={id_informe}&version=1");
            let mis_informes=format!("{para_revisar}&mis=1");
            assert!(peticion("GET",&mis_informes,&propia_sesion,"",200).contains(&informe));
            assert!(!peticion("GET",&mis_informes,&respaldo_sesion,"",200).contains(&informe));
            peticion("POST",&recepcion,&respaldo_sesion,&datos_recepcion,403);
            peticion("POST",&revision,&propia_sesion,"seguimiento=Sin+acuse",409);

            db.exec_drop("UPDATE hosp_seguimiento_informes SET vence_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '1 minute' WHERE id_informe=?",(id_informe,)).unwrap();
            let escalado=peticion("GET",&mis_informes,&respaldo_sesion,"",200);
            assert!(escalado.contains(&informe) && escalado.contains("plazo vencido") && escalado.contains("Respaldo ficticio"));
            peticion("POST",&recepcion,&respaldo_sesion,&datos_recepcion,303);
            peticion("POST",&recepcion,&respaldo_sesion,&datos_recepcion,303);
            peticion("POST",&revision,&respaldo_sesion,"seguimiento=Se+registra+seguimiento",303);
            peticion("POST",&revision,&respaldo_sesion,"seguimiento=Se+registra+seguimiento",303);
            assert_eq!(db.exec::<String,_>("SELECT estado FROM hosp_solicitud_eventos WHERE id_solicitud=?
                AND estado IN ('informe_asignado','informe_recibido','informe_revisado') ORDER BY id",(lab_id,)).unwrap(),
                ["informe_asignado","informe_recibido","informe_revisado"]);
            assert!(!peticion("GET",para_revisar,&propia_sesion,"",200).contains(&informe));
            let historial = peticion("GET",&informe,&propia_sesion,"",200);
            assert!(historial.contains("Recepción del informe confirmada") && historial.contains("Respaldo ficticio"));
            assert!(historial.contains("Revisión clínica registrada") && historial.contains("Se registra seguimiento"));
            let orden_pdf = format!("{ficha}/ordenes/{lab_id}");
            assert!(peticion("GET", &orden_pdf, &propia_sesion, "", 200).contains("Abrir PDF para imprimir"));
            peticion("GET", &format!("{orden_pdf}?pdf=1"), &ajena_sesion, "", 404);
            peticion("GET", &format!("{orden_pdf}?pdf=1"), &restringida_sesion, "", 403);
            let documentos = peticion("GET", &format!("{ficha}/formularios"), &propia_sesion, "", 200);
            assert!(documentos.contains(&format!("{orden_pdf}?pdf=1")));
            assert!(documentos.contains("/formularios/msp-35?pdf=1") && !documentos.contains("PDF en blanco"));
            assert!(!documentos.contains("Registros asistenciales complementarios"));
            let referencias = format!("{ficha}/formularios/msp-35");
            let traslados = peticion("GET", &referencias, &propia_sesion, "", 200);
            assert!(traslados.contains("Traslado interno") && traslados.contains("Recepción confirmada"));
            peticion("GET", &referencias, &ajena_sesion, "", 404);
            let nueva_receta = format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000107&prioridad=normal&id_producto={medicamento}&base_estancia=%2Fhospital%2Fservicios%2Fhospitalizacion%3Festancia%3D{estancia}{campos}");
            assert!(peticion("POST", farmacia, &propia_sesion, &nueva_receta, 303).contains(&hospital));
            let hospitalaria:u64 = db.exec_first("SELECT MAX(id) FROM hosp_solicitudes WHERE id_estancia=? AND area='farmacia'",(estancia,)).unwrap().unwrap();
            let impresa = peticion("GET",&format!("{farmacia}/{hospitalaria}/receta?formato=impresion"),&propia_sesion,"",200);
            assert!(impresa.contains("Receta de Hospitalización") && impresa.contains("6 tabletas") && impresa.contains("Cada 8 horas"));

            for (area, clave) in [("nutricion","111"),("radioterapia","112"),("quimioterapia","113")] {
                let ruta = format!("/hospital/servicios/{area}/solicitudes");
                let datos = format!("estancia={estancia}&clave=aaaa0000-0000-4000-a000-000000000{clave}&prioridad=normal&hosp_titulo=Indicacion+{area}&hosp_detalle=Detalle+ficticio");
                peticion("POST", &ruta, &propia_sesion, &datos, 303);
                let orden: u64 = db.exec_first("SELECT MAX(id) FROM hosp_solicitudes WHERE id_estancia=? AND area=?",(estancia,area)).unwrap().unwrap();
                let registro = format!("{ruta}/{orden}");
                peticion("POST", &registro, &propia_sesion, "estado=en_atencion", 303);
                peticion("POST", &registro, &propia_sesion, &format!("estado=completada&hosp_resultado=Informe+{area}"), 303);
            }
            let evolucion = peticion("GET", &format!("{ficha}/formularios/005"), &propia_sesion, "", 200);
            for informe in ["INFORME NUTRICION","INFORME RADIOTERAPIA","INFORME QUIMIOTERAPIA"] {
                assert!(evolucion.contains(informe));
            }
            let egreso = format!("{ficha}/egreso");
            peticion("POST", &egreso, &propia_sesion, alta, 422);
            let egreso_conciliado=format!("{alta}&hosp_epicrisis%5Bconciliacion%5D=Plan+de+medicacion+conciliado");
            peticion("POST", &egreso, &propia_sesion, &egreso_conciliado, 303);
            let epicrisis = peticion("GET", &format!("{ficha}/formularios/006"), &propia_sesion, "", 200);
            for informe in ["INFORME NUTRICION","INFORME RADIOTERAPIA","INFORME QUIMIOTERAPIA"] {
                assert!(epicrisis.contains(informe));
            }
            peticion("POST", &egreso, &propia_sesion, alta, 409);
            assert_eq!(db.exec::<String,_>("SELECT estado FROM hosp_dosis_programadas WHERE id_solicitud=? ORDER BY programada_para",(dispensada,)).unwrap(),
                ["administrada","omitida","cancelada"]);
            assert_eq!(db.exec::<(String,String),_>(
                "SELECT tipo,unidad FROM hosp_movimientos WHERE id_estancia=? ORDER BY id",(estancia,)).unwrap(),
                [("ingreso","emergencia"),("traslado","quirofano"),("traslado","cirugia"),("traslado","hospitalizacion"),("egreso","hospitalizacion")]
                    .map(|(tipo,unidad)|(tipo.to_owned(),unidad.to_owned())));
            assert_eq!(db.exec::<String,_>("SELECT estado FROM hosp_camas WHERE id IN (?,?) ORDER BY id",(cama_cirugia,cama_hospital)).unwrap(),
                ["limpieza","limpieza"]);
            assert!(peticion("GET", &salidas, &propia_sesion, "", 200).contains(salida_cirugia));
            assert!(peticion("GET", &cuenta, &propia_sesion, "", 200).contains("Pendientes <strong>2</strong>"));
            assert!(peticion("GET", altas, &propia_sesion, "", 200).contains(&ficha));
            assert!(!peticion("GET", altas, &ajena_sesion, "", 200).contains(&ficha));

            let ciudad: u64 = db.exec_first("SELECT MIN(id) FROM ciudades",()).unwrap().unwrap();
            let directo = format!("tipo_documento=3&hosp_documento=HOSP-ALTA-{propia}&hosp_nombre=AltaDirectaFicticia&unidad=emergencia&procedencia=emergencia&hosp_motivo=Ensayo&hosp_telefono=042000000&hosp_celular=0990123456&hosp_ciudad={ciudad}");
            peticion("POST", "/hospital/estancias", &propia_sesion, &directo, 303);
            let caso: u64 = db.exec_first("SELECT id FROM hosp_estancias WHERE id_empresa=? AND id<>?", (propia,estancia)).unwrap().unwrap();
            let contacto: (String,String,u64) = db.exec_first("SELECT p.telefono,p.celular,p.id_ciudad FROM hosp_estancias e
                JOIN personas p ON p.id=e.id_persona WHERE e.id=?",(caso,)).unwrap().unwrap();
            assert_eq!(contacto,("042000000".into(),"0990123456".into(),ciudad));
            let egreso_directo = format!("/hospital/estancias/{caso}/egreso");
            peticion("POST", &egreso_directo, &restringida_sesion, alta, 403);
            peticion("POST", &egreso_directo, &propia_sesion, "egreso=alta", 422);
            peticion("POST", &egreso_directo, &propia_sesion, alta, 303);
            let salidas_directa = peticion("GET", &format!("{emergencia}?fase=salidas&q=AltaDirectaFicticia"), &propia_sesion, "", 200);
            assert!(salidas_directa.contains("ALTADIRECTAFICTICIA") && salidas_directa.contains("Alta médica"));
            let directa = peticion("GET", &format!("{emergencia}?estancia={caso}"), &propia_sesion, "", 200);
            assert!(directa.contains("Alta médica") && !directa.contains("Trasladar a Cirugía") && !directa.contains("Registrar egreso"));
            assert_eq!(db.exec_first::<(String,bool),_>("SELECT unidad,egreso_at IS NOT NULL AND id_persona_activa IS NULL FROM hosp_estancias WHERE id=?", (caso,)).unwrap(),
                Some(("emergencia".into(),true)));
            db.exec_drop("UPDATE personas SET primer_apellido='Prueba', fecha_nacimiento=CURRENT_DATE+1,
                telefono='   ',celular='0990123456',email='paciente@example.invalid',direccion='Domicilio de prueba',
                id_ciudad=(SELECT MIN(id) FROM ciudades) WHERE id=(SELECT id_persona FROM hosp_estancias WHERE id=?)",
                (estancia,)).unwrap();
            let alta_con_pendiente = peticion("GET", &salidas, &propia_sesion, "", 200);
            assert!(alta_con_pendiente.contains("Falta 1 dato personal") && alta_con_pendiente.contains("fecha de nacimiento"));
            db.exec_drop("UPDATE personas SET fecha_nacimiento=CAST('1980-01-01' AS DATE)
                WHERE id=(SELECT id_persona FROM hosp_estancias WHERE id=?)",(estancia,)).unwrap();
            assert!(peticion("GET", &ficha, &propia_sesion, "", 200).contains("Datos personales completos"));
            assert!(peticion("GET", &salidas, &propia_sesion, "", 200).contains("Datos personales completos"));
        }).await;
        servidor.abort();
        resultado.unwrap();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    #[ignore = "requiere aitrol_pruebas_http descartable con el esquema nativo completo y sin empresas"]
    async fn acceso_sucursales_y_panel_respetan_la_empresa_en_postgresql() {
        use std::io::{Read, Write};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil).unwrap().map(Result::unwrap).collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let base = Base::Postgres(crate::postgresql::Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: "aitrol_pruebas_http".into(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        });
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(db.exec_first::<String, _>("SELECT current_database()", ()).unwrap().as_deref(), Some("aitrol_pruebas_http"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_empresas",()).unwrap(),Some(0));
        for sql in [
            "INSERT INTO erp_empresas(id,ruc,razon_social,direccion,configuracion_inicial_pendiente) VALUES
                (1,'9900000000001','Empresa Uno','Matriz Uno',FALSE),
                (2,'9900000000002','Empresa Dos','Matriz Dos',FALSE)",
            "INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri) VALUES
                (1,'PRINCIPAL','Matriz Uno','001','001'),(1,'SUR','Sur Uno','001','002'),(2,'PRINCIPAL','Matriz Dos','001','001')",
            "INSERT INTO personas(id,nombre,apellido,identificacion,id_tipo_identificacion) VALUES
                (3,'Ana','Paz','0921234567',1),(6,'Cliente','Ajeno','0921234568',1),(7,'Proveedor Uno',NULL,'1111111111001',2)",
            "INSERT INTO erp_clientes(id,id_empresa,id_persona,activo) VALUES (3,1,3,TRUE),(6,2,6,TRUE)",
            "INSERT INTO erp_proveedores(id,id_empresa,id_persona,nombre,tipo_identificacion,identificacion,activo)
                VALUES (3,1,7,'Proveedor Uno','ruc','1111111111001',TRUE)",
            "INSERT INTO inv_bodegas(id,id_empresa,id_sucursal,codigo,nombre,es_principal) VALUES
                (7,1,2,'001','Bodega del Sur',TRUE),(8,2,3,'002','Bodega ajena',TRUE)",
            "INSERT INTO com_documentos(id,id_empresa,id_sucursal,modulo,tipo,numero,fecha,tercero,subtotal,impuesto,total,datos_factura,id_cliente,id_proveedor)
                VALUES (20,1,2,'ventas','documentos','001-002-000000005','2026-01-15','Cliente Uno',100,0,100,
                '{\"clave_acceso\":\"1501202601179001234500110010020000000050012345618\",\"ambiente\":\"1\"}',3,NULL),
                (21,1,2,'compras','retenciones','001-002-000000005','2026-01-15','Proveedor Uno',100,0,100,
                '{\"clave_acceso\":\"1501202607179001234500110010020000000050012345616\",\"ambiente\":\"1\"}',NULL,3),
                (22,1,2,'compras','documentos','1501202601179001234500110010020000000050012345618','2026-01-15','Proveedor Uno',100,0,100,NULL,NULL,3)",
            "INSERT INTO com_sri_consultas(id_empresa,id_documento,estado,mensajes,created_at)
                VALUES (1,20,'AUTORIZADO','[]','2026-01-15 10:00:00')",
        ] { db.exec_drop(sql, ()).unwrap(); }
        let clave = bcrypt::hash_with_result("Clave de prueba", 4).unwrap().format_for_version(bcrypt::Version::TwoY);
        db.exec_drop("INSERT INTO users (id,id_empresa,name,email,is_admin,password) VALUES (4,1,'Ana','ana@example.test',TRUE,?),(5,2,'Luis','luis@example.test',TRUE,?)", (&clave, &clave)).unwrap();
        let anio_actual = db.exec_first::<String, _>("SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil', 'YYYY')", ()).unwrap().unwrap();

        let mut estado = estado_prueba();
        estado.base = base.clone();
        let app = Router::new()
            .route("/", get(pagina).post(ingresar))
            .route("/configuraciones/contexto-operativo", get(panel::http::sucursal_de_trabajo).post(panel::http::contexto))
            .merge(configuracion::http::rutas())
            .merge(crate::modulos::comercial::http::rutas())
            .with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let sitio = "http://127.0.0.1:8083";
            let peticion = |metodo: &str, ruta: &str, cookie: &str, cuerpo: &str| -> String {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let accept = if cuerpo.is_empty() { "text/html" } else { "application/json" };
                write!(tcp, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1:8083\r\nOrigin: {sitio}\r\nCookie: {cookie}\r\nAccept: {accept}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
                let mut respuesta = String::new();
                tcp.read_to_string(&mut respuesta).unwrap();
                respuesta
            };
            let entrar = |email: &str| {
                let respuesta = peticion("POST", "/", "", &json!({"email":email,"password":"Clave de prueba"}).to_string());
                assert!(respuesta.starts_with("HTTP/1.1 303"), "{respuesta:.120}");
                respuesta.lines().find_map(|linea| linea.strip_prefix("set-cookie: "))
                    .and_then(|cookie| cookie.split(';').next()).unwrap().to_owned()
            };
            let ana = entrar("ana@example.test");
            let luis = entrar("luis@example.test");
            let inicio = peticion("GET", "/", &ana, "");
            assert!(inicio.starts_with("HTTP/1.1 302") && inicio.contains("location: /configuraciones/contexto-operativo"));
            let contexto = peticion("GET", "/configuraciones/contexto-operativo", &ana, "");
            assert!(contexto.starts_with("HTTP/1.1 200") && contexto.contains("Elige tu sucursal"));
            assert_eq!(contexto.matches("class=\"access-branch\"").count(), 2);
            assert!(contexto.contains("Matriz Uno") && contexto.contains("Sur Uno") && !contexto.contains("Matriz Dos"));
            assert!(!contexto.contains("name=\"periodo\""));
            let ajena = peticion("POST", "/configuraciones/contexto-operativo", &ana, r#"{"id_sucursal":3}"#);
            assert!(ajena.starts_with("HTTP/1.1 422") && ajena.contains("\"id_sucursal\""));
            let seleccion = peticion("POST", "/configuraciones/contexto-operativo", &ana, r#"{"id_sucursal":2}"#);
            assert!(seleccion.starts_with("HTTP/1.1 302"));
            let panel = peticion("GET", "/", &ana, "");
            assert!(panel.starts_with("HTTP/1.1 200") && panel.contains("Panel general") && panel.contains("Sur Uno"));
            assert!(panel.contains(&format!("<span class=\"aitrol-contexto-periodo\">{anio_actual}</span>")));
            let cambio = peticion("POST", "/configuraciones/contexto-operativo", &ana, r#"{"id_sucursal":2,"periodo":2025}"#);
            assert!(cambio.starts_with("HTTP/1.1 302"));
            assert!(peticion("GET", "/", &ana, "").contains("<span class=\"aitrol-contexto-periodo\">2025</span>"));
            let cambio = peticion("POST", "/configuraciones/contexto-operativo", &ana, r#"{"id_sucursal":2,"periodo":2026}"#);
            assert!(cambio.starts_with("HTTP/1.1 302"));
            let panel = peticion("GET", "/", &luis, "");
            assert!(panel.starts_with("HTTP/1.1 200") && panel.contains("Matriz Dos") && !panel.contains("Sur Uno"));
            assert!(panel.contains(r#"<canvas id="sales-chart""#));
            assert!(panel.contains(r#"value="area" selected"#));
            let serie_vacia = serde_json::to_string(&[0.0; 12]).unwrap();
            assert_eq!(panel.matches(&serie_vacia).count(), 2);

            let nueva = peticion("GET", "/configuraciones/sucursales/crear", &ana, "");
            assert!(nueva.starts_with("HTTP/1.1 200") && nueva.contains("Nueva sucursal"));
            let alta = peticion("POST", "/configuraciones/sucursales", &ana,
                r#"{"codigo":"este","nombre":"Este Uno","establecimiento_sri":"001","punto_emision_sri":"007"}"#);
            assert!(alta.starts_with("HTTP/1.1 200") && alta.contains("Sucursal guardada."));
            let editar = peticion("GET", "/configuraciones/sucursales/4/editar", &ana, "");
            assert!(editar.starts_with("HTTP/1.1 200") && editar.contains("Este Uno"));
            let cambio = peticion("PUT", "/configuraciones/sucursales/4", &ana, r#"{"codigo":"ESTE","nombre":"Este actualizado"}"#);
            assert!(cambio.starts_with("HTTP/1.1 200"));
            let detalle = peticion("GET", "/configuraciones/sucursales/4", &ana, "");
            assert!(detalle.starts_with("HTTP/1.1 200") && detalle.contains("Este actualizado") && detalle.contains(">007<"));
            let ajena = peticion("GET", "/configuraciones/sucursales/4", &luis, "");
            assert!(ajena.starts_with("HTTP/1.1 404"));
            let listado = peticion("GET", "/configuraciones/sucursales", &luis, "");
            assert!(listado.starts_with("HTTP/1.1 200") && listado.contains("Matriz Dos") && !listado.contains("Este actualizado"));
            let factura = peticion("GET", "/ventas/documentos/20", &ana, "");
            assert!(factura.starts_with("HTTP/1.1 200") && factura.contains("1501202601179001234500110010020000000050012345618") && factura.contains("SRI · Autorizado"),"{factura:.450}");
            assert!(peticion("GET", "/ventas/documentos/20", &luis, "").starts_with("HTTP/1.1 404"));
            let retencion = peticion("GET", "/compras/retenciones/21", &ana, "");
            assert!(retencion.starts_with("HTTP/1.1 200") && retencion.contains("1501202607179001234500110010020000000050012345616"));
            let compra = peticion("GET", "/compras/documentos/22", &ana, "");
            assert!(compra.starts_with("HTTP/1.1 200") && compra.contains(">Clave de acceso<"));
            let alta = peticion("GET", "/compras/documentos/crear", &ana, "");
            assert!(alta.starts_with("HTTP/1.1 200") && alta.contains("Registrar compra"));
            let datos_compra = json!({
                "numero":"DOC-HTTP","fecha":"2026-01-15","id_tercero":3,"forma_pago":"20",
                "lineas":[{"descripcion":"Servicio HTTP","cantidad":"1","precio":"10.00","tasa":"15"}]
            }).to_string();
            let mut db = Conexion::abrir(base).unwrap();
            let rechazada = peticion("POST", "/compras/documentos", &ana, &datos_compra);
            assert!(rechazada.starts_with("HTTP/1.1 422") && rechazada.contains("Activa la contabilización automática"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_documentos WHERE numero='DOC-HTTP'",()).unwrap(),Some(0));
            let formulario = peticion("GET", "/ventas/documentos/crear", &ana, "");
            assert!(formulario.starts_with("HTTP/1.1 200") && formulario.contains("Registrar factura"));
            assert!(formulario.contains("Bodega del Sur") && !formulario.contains("Bodega ajena"));
            let opciones = peticion("GET", "/ventas/documentos/opciones/terceros", &ana, "");
            assert!(opciones.starts_with("HTTP/1.1 200") && opciones.contains("Ana Paz") && !opciones.contains("Cliente Ajeno"));
            // El registro, contabilización y reversión de documentos se verifican
            // en rrhh_funciona_en_postgresql y las pruebas de venta, compra, retención y cotejo.
            db.exec_drop("UPDATE erp_empresas SET configuracion_inicial_pendiente = TRUE WHERE id = 1", ()).unwrap();
            let bloqueo = peticion("GET", "/ventas/documentos/20", &ana, "");
            assert!(bloqueo.starts_with("HTTP/1.1 302") && bloqueo.contains("location: /\r\n"));
            db.exec_drop("DELETE FROM inv_bodegas WHERE id_empresa = 2", ()).unwrap();
            db.exec_drop("DELETE FROM erp_sucursales WHERE id_empresa = 2", ()).unwrap();
            let sin_sucursal = peticion("GET", "/compras/documentos", &luis, "");
            assert!(sin_sucursal.starts_with("HTTP/1.1 302") && sin_sucursal.contains("location: /configuraciones/contexto-operativo"));
            let bloqueo_post = peticion("POST", "/compras/documentos", &luis, &datos_compra);
            assert!(bloqueo_post.starts_with("HTTP/1.1 409") && bloqueo_post.contains("\"id_sucursal\""));
            let contexto = peticion("GET", "/configuraciones/contexto-operativo", &luis, "");
            assert!(contexto.starts_with("HTTP/1.1 200") && contexto.contains("Configura tu primera sucursal"));
        }).await.unwrap();
        servidor.abort();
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
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(datos).unwrap(),
            serde_json::json!({"results":[{"id":"cedula","text":"Cédula"}],"pagination":{"more":false}})
        );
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
    fn los_origenes_adicionales_aislan_las_sesiones_y_las_cookies() {
        let mut estado = estado_prueba();
        estado.host = "aitrol.example".into();
        estado.origen = "https://aitrol.example".into();
        estado.origenes_adicionales = Arc::new(
            origenes_adicionales(&estado.host, &estado.origen, "http://100.109.1.57").unwrap(),
        );
        assert!(origenes_adicionales(&estado.host, &estado.origen, "http://aitrol.example").is_err());
        assert!(origenes_adicionales(&estado.host, &estado.origen, "https://otro.example/ruta").is_err());
        let cabeceras = |host: &'static str, origen: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, HeaderValue::from_static(host));
            headers.insert(header::ORIGIN, HeaderValue::from_static(origen));
            headers
        };
        let mut publica = cabeceras("aitrol.example", "https://aitrol.example");
        let mut privada = cabeceras("100.109.1.57", "http://100.109.1.57");
        assert!(origen_valido(&estado, &publica) && origen_valido(&estado, &privada));
        assert!(!origen_valido(&estado, &cabeceras("100.109.1.57", "https://aitrol.example")));
        assert!(!host_valido(&estado, &cabeceras("ajeno.example", "https://ajeno.example")));

        let respuesta = emitir_sesion(&estado, &publica, 101, false);
        let cookie_publica = respuesta.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(cookie_publica.contains("; Secure"));
        let cookie_publica = HeaderValue::from_str(cookie_publica.split(';').next().unwrap()).unwrap();
        publica.insert(header::COOKIE, cookie_publica.clone());
        privada.insert(header::COOKIE, cookie_publica);
        assert_eq!(id_sesion(&estado, &publica), Some(101));
        assert_eq!(id_sesion(&estado, &privada), None);

        let respuesta = emitir_sesion(&estado, &privada, 102, false);
        let cookie_privada = respuesta.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(!cookie_privada.contains("; Secure"));
        let cookie_privada = HeaderValue::from_str(cookie_privada.split(';').next().unwrap()).unwrap();
        privada.insert(header::COOKIE, cookie_privada.clone());
        assert_eq!(id_sesion(&estado, &privada), Some(102));
        assert_eq!(id_sesion(&estado, &publica), Some(101));
        publica.insert(header::COOKIE, cookie_privada);
        assert_eq!(id_sesion(&estado, &publica), None);
    }

    #[tokio::test]
    async fn el_registro_publico_responde_en_el_dominio_y_tailscale() {
        use std::io::{Read, Write};

        let mut estado = estado_prueba();
        estado.host = "aitrol.example".into();
        estado.origen = "https://aitrol.example".into();
        estado.origenes_adicionales = Arc::new(
            origenes_adicionales(&estado.host, &estado.origen, "http://100.109.1.57").unwrap(),
        );
        let app = Router::new()
            .route("/", get(pagina))
            .merge(crate::modulos::saas::rutas())
            .with_state(estado);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direccion = listener.local_addr().unwrap();
        let servidor = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let pedir = |host: &str, ruta: &str| {
                let mut tcp = std::net::TcpStream::connect(direccion).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                write!(tcp, "GET {ruta} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
                let mut respuesta = String::new();
                tcp.read_to_string(&mut respuesta).unwrap();
                respuesta
            };
            for host in ["aitrol.example", "100.109.1.57"] {
                let inicio = pedir(host, "/");
                assert!(inicio.starts_with("HTTP/1.1 200"));
                assert!(!inicio.contains("href=\"/registro\""));
                let registro = pedir(host, "/registro");
                assert!(registro.starts_with("HTTP/1.1 200"));
                assert!(registro.contains("href=\"/registro/ingresar\""));
                let ingreso = pedir(host, "/registro/ingresar");
                assert!(ingreso.starts_with("HTTP/1.1 200"));
                assert!(ingreso.contains("action=\"/registro/ingresar\""));
                assert!(pedir(host, "/registro/nueva-empresa").contains("location: /registro\r\n"));
                assert!(pedir(host, "/registro/planes").starts_with("HTTP/1.1 303"));
            }
            assert!(pedir("ajeno.example", "/registro").starts_with("HTTP/1.1 400"));
        }).await.unwrap();
        servidor.abort();
    }

    #[test]
    fn bloquea_al_tercer_intento_y_libera_al_vencer_el_plazo() {
        let mut memoria = Memoria::default();
        let ahora = Instant::now();
        let correo = "prueba@example.invalid";
        assert_eq!(memoria.registrar_fallo(correo, ahora), None);
        assert_eq!(memoria.registrar_fallo(correo, ahora), None);
        let tercero = ahora + Duration::from_secs(20);
        assert_eq!(memoria.registrar_fallo(correo, tercero), Some(300));
        assert_eq!(memoria.bloqueo(correo, ahora + BLOQUEO), Some(20));
        assert_eq!(memoria.bloqueo(correo, tercero + BLOQUEO), None);
    }

    #[tokio::test]
    async fn el_bloqueo_json_incluye_el_campo_de_validacion_y_el_tiempo_de_espera() {
        let respuesta = acceso_bloqueado("es", true, 61, false);
        assert_eq!(respuesta.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(respuesta.headers()[header::RETRY_AFTER], "61");
        let cuerpo = axum::body::to_bytes(respuesta.into_body(), 4096)
            .await
            .unwrap();
        let datos: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
        assert_eq!(
            datos["errors"]["email"][0],
            "Acceso bloqueado temporalmente. Intenta de nuevo en 2 minutos."
        );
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
                agregar_empresa: false,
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
