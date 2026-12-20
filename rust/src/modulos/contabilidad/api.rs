use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use aitrol::accesos::{AccesoDenegado, ContextoAutorizado, Credencial};
use axum::{
    Json,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use mysql::{Params, Value as Sql};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::balance::{decimal, fecha_corte};
use crate::{
    modulos::{configuracion::administracion::Error, panel::infraestructura::Cuenta},
    nativo::{Estado, error_json, host_valido},
    persistencia::{Conexion, Consulta},
};

const TIPO_USUARIO: &str = r"App\Models\User";
const MAX_SOLICITUDES: u8 = 60;
const VENTANA: Duration = Duration::from_secs(60);
type Ventanas = HashMap<u64, (Instant, u8)>;
static SOLICITUDES: LazyLock<Mutex<Ventanas>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Copy)]
pub(in crate::modulos) enum Accion {
    Leer,
    Escribir,
    Actualizar,
    Eliminar,
    Administrar,
}

impl Accion {
    fn permiso(self) -> &'static str {
        match self {
            Self::Leer => "leer",
            Self::Escribir => "escribir",
            Self::Actualizar => "actualizar",
            Self::Eliminar => "eliminar",
            Self::Administrar => "administrar",
        }
    }

    fn alcance(self) -> &'static str {
        match self {
            Self::Leer => "contabilidad:leer",
            Self::Escribir | Self::Actualizar | Self::Eliminar | Self::Administrar => "contabilidad:escribir",
        }
    }
}

pub(in crate::modulos) struct Contexto<'a> {
    pub empresa: u64,
    pub usuario: u64,
    pub origen: &'a str,
    pub cuenta: &'a Cuenta,
    habilidades: &'a [String],
}

impl Contexto<'_> {
    pub(in crate::modulos) fn tiene_alcance(&self, alcance: &str) -> bool {
        self.habilidades.iter().any(|valor| valor == "*" || valor == alcance)
    }

    pub(in crate::modulos) fn sucursal(&self, db: &mut Conexion, seleccion: &Value) -> Result<u64, Error> {
        let sucursales = self.cuenta.sucursales(db)?;
        let id = if seleccion.is_null() && sucursales.len() == 1 {
            Some(sucursales[0].id)
        } else {
            crate::modulos::configuracion::administracion::entero(seleccion)
        };
        id.filter(|id| sucursales.iter().any(|s| s.id == *id))
            .ok_or(Error::Campo("id_sucursal", "Selecciona una sucursal de tu empresa."))
    }
}

pub(super) async fn leer(
    estado: Estado,
    headers: HeaderMap,
    permiso: &'static str,
    operacion: impl FnOnce(&mut Conexion, u64, &str) -> Result<Response, Error> + Send + 'static,
) -> Response {
    ejecutar(
        estado,
        headers,
        permiso,
        Accion::Leer,
        move |db, contexto| operacion(db, contexto.empresa, contexto.origen),
    )
    .await
}

pub(super) async fn ejecutar(
    estado: Estado,
    headers: HeaderMap,
    permiso: &'static str,
    accion: Accion,
    operacion: impl FnOnce(&mut Conexion, Contexto<'_>) -> Result<Response, Error> + Send + 'static,
) -> Response {
    ejecutar_con_alcance(estado, headers, permiso, accion, accion.alcance(), operacion).await
}

pub(in crate::modulos) async fn ejecutar_con_alcance(
    estado: Estado,
    headers: HeaderMap,
    permiso: &'static str,
    accion: Accion,
    alcance: &'static str,
    operacion: impl FnOnce(&mut Conexion, Contexto<'_>) -> Result<Response, Error> + Send + 'static,
) -> Response {
    ejecutar_con_requisitos(estado, headers, permiso, accion, vec![alcance], Vec::new(), operacion).await
}

pub(in crate::modulos) async fn ejecutar_con_requisitos(
    estado: Estado,
    headers: HeaderMap,
    permiso: &'static str,
    accion: Accion,
    alcances: Vec<&'static str>,
    permisos_adicionales: Vec<(&'static str, Accion)>,
    operacion: impl FnOnce(&mut Conexion, Contexto<'_>) -> Result<Response, Error> + Send + 'static,
) -> Response {
    if !host_valido(&estado, &headers) {
        return privado(aviso(
            StatusCode::BAD_REQUEST,
            "El host de la solicitud no es válido.",
        ));
    }
    let Some((id_token, huella)) = credencial(&headers) else {
        return privado(error_http(StatusCode::UNAUTHORIZED));
    };
    let origen = estado.origen_publico().to_owned();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let marca = db.sql("UTC_TIMESTAMP()", "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'");
        let texto = db.sql("CHAR", "TEXT");
        let token: Option<(u64, u64, Option<u64>, Option<String>)> = db.exec_first(
            format!("SELECT t.id,u.id,t.id_empresa,CAST(t.abilities AS {texto})
                FROM personal_access_tokens t JOIN users u ON u.id=t.tokenable_id
                WHERE t.tokenable_type=? AND t.token=? AND (t.expires_at IS NULL OR t.expires_at>{marca})
                  AND t.id=COALESCE(?,t.id) AND u.activo=TRUE AND NOT u.debe_cambiar_clave"),
            (TIPO_USUARIO, &huella, id_token),
        )?;
        let Some((id_token, usuario, id_empresa, abilities)) = token else {
            return Ok(error_http(StatusCode::UNAUTHORIZED));
        };
        db.exec_drop(
            &format!("UPDATE personal_access_tokens SET last_used_at={marca} WHERE id=? AND token=?"),
            (id_token, huella),
        )?;
        let cuenta = Cuenta::cargar(&mut db, usuario)?.ok_or(Error::Estado(StatusCode::UNAUTHORIZED))?;
        let ruta = format!("api.v1.{permiso}");
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario, cuenta.empresa, Credencial::Token { id_empresa }, None, &ruta,
        );
        let empresa = match contexto {
            Ok(contexto) => contexto.id_empresa(),
            Err(AccesoDenegado::TokenDeOtraEmpresa) => return Ok(aviso(StatusCode::FORBIDDEN, "El token no corresponde a la empresa activa.")),
            Err(AccesoDenegado::ConfiguracionInicialPendiente) => return Ok(aviso(StatusCode::CONFLICT, "Completa la configuración inicial de la empresa antes de operar.")),
            Err(_) => return Ok(aviso(StatusCode::FORBIDDEN, "La cuenta debe tener una empresa activa.")),
        };
        let restante = match autorizar_frecuencia(usuario) {
            Ok(restante) => restante,
            Err(segundos) => {
                let mut respuesta = error_http(StatusCode::TOO_MANY_REQUESTS);
                respuesta.headers_mut().insert(header::RETRY_AFTER, segundos.into());
                if let Ok(ahora) = SystemTime::now().duration_since(UNIX_EPOCH) {
                    respuesta.headers_mut().insert("x-ratelimit-reset", (ahora.as_secs() + segundos).into());
                }
                return Ok(limites(respuesta, 0));
            }
        };
        let habilidades = abilities.as_deref()
            .and_then(|valor| serde_json::from_str::<Vec<String>>(valor).ok())
            .unwrap_or_default();
        let contexto = Contexto { empresa, usuario, origen: &origen, cuenta: &cuenta, habilidades: &habilidades };
        let habilidad = alcances.iter().all(|alcance| contexto.tiene_alcance(alcance));
        let autorizado = match accion {
            Accion::Administrar => cuenta.usuario.administrador,
            otra => cuenta.permiso(permiso, otra.permiso()),
        };
        if !habilidad || !autorizado || !permisos_adicionales.iter().all(|(opcion, accion)| cuenta.permiso(opcion, accion.permiso())) {
            return Ok(limites(error_http(StatusCode::FORBIDDEN), restante));
        }
        Ok::<_, Error>(limites(operacion(&mut db, contexto)
            .unwrap_or_else(error), restante))
    }).await;
    privado(match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(fallo)) => error(fallo),
        Err(_) => error(Error::Base),
    })
}

pub(in crate::modulos) async fn documento(request: Request) -> Result<Value, Response> {
    let tipo=request.headers().get(header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).unwrap_or("").to_owned();
    if tipo.split(';').next().is_some_and(|v|v.trim().eq_ignore_ascii_case("multipart/form-data")){
        let cuerpo=axum::body::to_bytes(request.into_body(),15*1024*1024).await.map_err(|_|privado(aviso(StatusCode::PAYLOAD_TOO_LARGE,"El archivo supera el límite permitido.")))?;
        return crate::modulos::configuracion::importaciones::documento_multipart(&tipo,cuerpo).ok_or_else(||privado(aviso(StatusCode::UNPROCESSABLE_ENTITY,"Revisa el archivo y los campos enviados.")));
    }
    let datos = crate::modulos::configuracion::administracion::datos(request)
        .await
        .map_err(privado)?;
    if !datos.is_object() {
        return Err(privado(aviso(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Envía un objeto con los datos del registro.",
        )));
    }
    Ok(datos)
}

pub(in crate::modulos) fn registro(datos: Value, ubicacion: Option<(&str, &str, u64)>) -> Response {
    let cuerpo = Json(json!({"data": datos}));
    match ubicacion {
        Some((origen, ruta, id)) => (
            StatusCode::CREATED,
            [(header::LOCATION, format!("{origen}/api/v1{ruta}/{id}"))],
            cuerpo,
        )
            .into_response(),
        None => cuerpo.into_response(),
    }
}

pub(super) fn id_ruta(valor: &str) -> Result<u64, Error> {
    (!valor.starts_with('0') && valor.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| valor.parse::<u64>().ok())
        .flatten()
        .and_then(super::validar_id)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) struct Lista<'a> {
    pub busqueda: &'a str,
    pub pagina: u64,
    pub limite: u64,
    limite_explicito: bool,
}

impl<'a> Lista<'a> {
    pub fn leer(q: &'a HashMap<String, String>) -> Result<Self, Error> {
        let (busqueda, pagina, limite) = super::filtro(q)?;
        let limite_explicito = q
            .get("per_page")
            .is_some_and(|valor| !valor.trim().is_empty());
        Ok(Self {
            busqueda,
            pagina,
            limite,
            limite_explicito,
        })
    }

    pub fn consultar(
        &self,
        db: &mut Conexion,
        columnas: &str,
        fuente: &str,
        orden: &str,
        mut parametros: Vec<Sql>,
    ) -> Result<(u64, Vec<Value>), Error> {
        db.lectura(|db| {
            let total = db
                .exec_first::<u64, _>(
                    format!("SELECT COUNT(*) {fuente}"),
                    Params::Positional(parametros.clone()),
                )?
                .ok_or(Error::Base)?;
            parametros.extend([self.limite.into(), ((self.pagina - 1) * self.limite).into()]);
            let filas = db.exec::<String, _>(
                format!("SELECT {columnas} {fuente} ORDER BY {orden} LIMIT ? OFFSET ?"),
                Params::Positional(parametros),
            )?;
            let filas = filas
                .iter()
                .map(|fila| super::convertir(fila))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((total, filas))
        })
    }

    pub fn pagina_json(
        &self,
        origen: &str,
        ruta: &str,
        total: u64,
        datos: Vec<Value>,
        periodo: Option<u16>,
    ) -> Response {
        use std::fmt::Write;
        let ruta = format!("{origen}/api/v1{ruta}");
        let mut filtros = String::new();
        if !self.busqueda.is_empty() {
            filtros.push_str("q=");
            for letra in self.busqueda.bytes() {
                if letra.is_ascii_alphanumeric() || b"-._~".contains(&letra) {
                    filtros.push(char::from(letra));
                } else {
                    write!(filtros, "%{letra:02X}").unwrap();
                }
            }
            filtros.push('&');
        }
        if self.limite_explicito {
            write!(filtros, "per_page={}&", self.limite).unwrap();
        }
        if let Some(periodo) = periodo {
            write!(filtros, "periodo={periodo}&").unwrap();
        }
        Json(paginado(
            self.pagina,
            self.limite,
            total,
            &ruta,
            &filtros,
            datos,
        ))
        .into_response()
    }
}

fn credencial(headers: &HeaderMap) -> Option<(Option<u64>, String)> {
    let valor = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (esquema, token) = valor.split_once(' ')?;
    if !esquema.eq_ignore_ascii_case("Bearer") || token.is_empty() || token.len() > 255 {
        return None;
    }
    let (id, secreto) = match token.split_once('|') {
        Some((id, secreto)) => (Some(super::validar_id(id.parse().ok()?)?), secreto),
        None => (None, token),
    };
    if secreto.is_empty()
        || secreto
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte == b'|')
    {
        return None;
    }
    Some((id, format!("{:x}", Sha256::digest(secreto.as_bytes()))))
}

fn autorizar_frecuencia(usuario: u64) -> Result<u8, u64> {
    let ahora = Instant::now();
    let mut solicitudes = SOLICITUDES.lock().unwrap();
    solicitudes.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < VENTANA);
    if solicitudes.len() >= 4096 && !solicitudes.contains_key(&usuario) {
        return Err(VENTANA.as_secs());
    }
    let (inicio, usos) = solicitudes.entry(usuario).or_insert((ahora, 0));
    if *usos >= MAX_SOLICITUDES {
        let espera = VENTANA - ahora.duration_since(*inicio);
        return Err(espera.as_secs() + u64::from(espera.subsec_nanos() != 0));
    }
    *usos += 1;
    Ok(MAX_SOLICITUDES - *usos)
}

fn limites(mut respuesta: Response, restante: u8) -> Response {
    let headers = respuesta.headers_mut();
    headers.insert("x-ratelimit-limit", u64::from(MAX_SOLICITUDES).into());
    headers.insert("x-ratelimit-remaining", u64::from(restante).into());
    respuesta
}

fn privado(mut respuesta: Response) -> Response {
    respuesta
        .headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    respuesta
}

fn aviso(estado: StatusCode, mensaje: &str) -> Response {
    (estado, Json(json!({"message": mensaje}))).into_response()
}

fn error_http(estado: StatusCode) -> Response {
    let mensaje = match estado {
        StatusCode::UNAUTHORIZED => "Unauthenticated.",
        StatusCode::FORBIDDEN => "This action is unauthorized.",
        StatusCode::NOT_FOUND => "Not Found",
        StatusCode::TOO_MANY_REQUESTS => "Too Many Attempts.",
        _ => "No se pudo consultar el reporte.",
    };
    aviso(estado, mensaje)
}

fn error(error: Error) -> Response {
    match error {
        Error::Campo(campo, mensaje) => {
            error_json(StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje)
        }
        Error::CampoAnidado(campo, mensaje) => {
            error_json(StatusCode::UNPROCESSABLE_ENTITY, &campo, mensaje)
        }
        Error::CampoDetallado(campo, mensaje) => {
            error_json(StatusCode::UNPROCESSABLE_ENTITY, &campo, &mensaje)
        }
        Error::Estado(estado) => error_http(estado),
        Error::Conflicto(mensaje) => aviso(StatusCode::CONFLICT, mensaje),
        Error::Base => error_http(StatusCode::SERVICE_UNAVAILABLE),
    }
}

pub(super) struct Filtros {
    pub desde: String,
    pub hasta: String,
    pub cuenta: Option<u64>,
    pub centro: Option<u64>,
    pub pagina: usize,
    pub limite: usize,
    limite_explicito: bool,
}

impl Filtros {
    pub fn leer(db: &mut Conexion, q: &HashMap<String, String>) -> Result<Self, Error> {
        let hasta = fecha_corte(db, q)?;
        let desde = q
            .get("desde")
            .map(|valor| valor.trim())
            .filter(|valor| !valor.is_empty())
            .map_or_else(|| format!("{}-01-01", &hasta[..4]), str::to_owned);
        let (pagina, limite) = super::reportes_periodo::paginar(q)?;
        let cuenta = super::otros_reportes::entero_opcional(q, "id_cuenta", 1)?;
        let centro = super::otros_reportes::entero_opcional(q, "id_centro_costo", 0)?;
        let limite_explicito = q
            .get("per_page")
            .is_some_and(|valor| !valor.trim().is_empty());
        Ok(Self {
            desde,
            hasta,
            cuenta,
            centro,
            pagina,
            limite,
            limite_explicito,
        })
    }

    pub fn pagina_json(&self, origen: &str, ruta: &str, total: u64, data: Vec<Value>) -> Value {
        use std::fmt::Write;
        let ruta = format!("{origen}/api/v1{ruta}");
        let mut filtros = format!("desde={}&hasta={}&", self.desde, self.hasta);
        if let Some(cuenta) = self.cuenta {
            write!(filtros, "id_cuenta={cuenta}&").unwrap();
        }
        if let Some(centro) = self.centro {
            write!(filtros, "id_centro_costo={centro}&").unwrap();
        }
        if self.limite_explicito {
            write!(filtros, "per_page={}&", self.limite).unwrap();
        }
        paginado(
            self.pagina as u64,
            self.limite as u64,
            total,
            &ruta,
            &filtros,
            data,
        )
    }
}

pub(super) fn respuesta_reporte(
    mut data: Value,
    desde: Option<&str>,
    hasta: &str,
    requiere_cuenta: bool,
    totales: impl IntoIterator<Item = (&'static str, i128)>,
) -> Value {
    let totales: Map<_, _> = totales
        .into_iter()
        .map(|(clave, centavos)| (clave.to_owned(), json!(decimal(centavos))))
        .collect();
    data["moneda"] = json!("USD");
    data["desde"] = json!(desde);
    data["hasta"] = json!(hasta);
    data["totales"] = Value::Object(totales);
    data["requiere_cuenta"] = json!(requiere_cuenta);
    data
}

pub(super) fn descargar_csv(ruta: &str, contenido: String) -> Response {
    let nombre = ruta.rsplit('/').next().unwrap();
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=UTF-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{nombre}.csv\""),
            ),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
        ],
        contenido,
    )
        .into_response()
}

pub(in crate::modulos) fn paginado(
    pagina: u64,
    limite: u64,
    total: u64,
    ruta: &str,
    filtros: &str,
    data: Vec<Value>,
) -> Value {
    let ultima = total.div_ceil(limite).max(1);
    let enlace = |pagina| format!("{ruta}?{filtros}page={pagina}");
    let anterior = pagina.checked_sub(1).filter(|&valor| valor > 0);
    let siguiente = (pagina < ultima).then_some(pagina + 1);
    let mut enlaces = vec![json!({"url": anterior.map(enlace), "page": anterior,
        "label": "Anterior", "active": false})];
    let segmentos = if ultima < 14 {
        vec![1..=ultima]
    } else if pagina <= 7 {
        vec![1..=10, ultima - 1..=ultima]
    } else if pagina > ultima - 7 {
        vec![1..=2, ultima - 9..=ultima]
    } else {
        vec![1..=2, pagina - 3..=pagina + 3, ultima - 1..=ultima]
    };
    for (indice, segmento) in segmentos.into_iter().enumerate() {
        if indice != 0 {
            enlaces.push(json!({"url": null, "label": "...", "active": false}));
        }
        enlaces.extend(segmento.map(
            |n| json!({"url": enlace(n), "page": n, "label": n.to_string(), "active": n == pagina}),
        ));
    }
    enlaces.push(json!({"url": siguiente.map(enlace), "page": siguiente,
        "label": "Siguiente", "active": false}));
    let omitidas = (pagina - 1) * limite;
    let desde = (!data.is_empty()).then_some(omitidas + 1);
    let hasta = (!data.is_empty()).then_some(omitidas + data.len() as u64);
    json!({
        "current_page": pagina, "data": data, "first_page_url": enlace(1),
        "from": desde, "last_page": ultima, "last_page_url": enlace(ultima), "links": enlaces,
        "next_page_url": siguiente.map(enlace), "path": ruta, "per_page": limite,
        "prev_page_url": anterior.map(enlace), "to": hasta, "total": total,
    })
}

// El detalle de una partida se comparte entre los reportes paginados de la API.
pub(super) fn metadatos_partida(db: &impl Consulta) -> String {
    let objeto = db.sql("JSON_OBJECT", "json_build_object");
    let texto = db.sql("CHAR", "TEXT");
    format!(
        "CAST({objeto}(
        'id',l.id,'id_empresa',l.id_empresa,'id_asiento',l.id_asiento,'id_cuenta',l.id_cuenta,
        'id_centro_costo',l.id_centro_costo,'movimiento_patrimonio',l.movimiento_patrimonio,
        'referencia',a.referencia,'flujo',a.flujo,'clase',c.clase,
        'detalle',l.detalle,'centro_codigo',cc.codigo,'centro_costo',cc.nombre,
        'efectivo',CASE WHEN c.efectivo THEN 1 ELSE 0 END
    ) AS {texto})"
    )
}

pub(super) fn leer_metadatos(texto: &str) -> Result<Value, Error> {
    let mut datos: Value = serde_json::from_str(texto).map_err(|_| Error::Base)?;
    datos["efectivo"] = json!(datos["efectivo"].as_u64() == Some(1));
    Ok(datos)
}

#[cfg(test)]
pub(super) mod pruebas {
    use super::*;

    #[test]
    fn limite_contable_es_independiente_por_usuario() {
        for restante in (0..MAX_SOLICITUDES).rev() {
            assert_eq!(autorizar_frecuencia(u64::MAX), Ok(restante));
        }
        assert!(matches!(autorizar_frecuencia(u64::MAX), Err(1..=60)));
        assert_eq!(autorizar_frecuencia(u64::MAX - 1), Ok(MAX_SOLICITUDES - 1));
    }

    pub(in crate::modulos::contabilidad) fn reportes(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        empresa: u64,
        usuario: u64,
        centro: u64,
        centro_ajeno: u64,
    ) {
        let emitir =
            |db: &mut Conexion, titular, empresa_token, secreto: &str, alcance, vencido: bool| {
                let secreto = format!("{secreto}-{empresa_token}-{titular}");
                let huella = format!("{:x}", Sha256::digest(secreto.as_bytes()));
                let id: u64 = db
                    .exec_first(
                        "INSERT INTO personal_access_tokens
                    (id_empresa,tokenable_type,tokenable_id,name,token,abilities,expires_at)
                 VALUES (?,?,?,'Prueba de reportes',?,?,CAST(? AS TIMESTAMP)) RETURNING id",
                        (
                            empresa_token,
                            TIPO_USUARIO,
                            titular,
                            huella,
                            alcance,
                            vencido.then_some("2000-01-01 00:00:00"),
                        ),
                    )
                    .unwrap()
                    .unwrap();
                (id, format!("{id}|{secreto}"))
            };
        let (id_token, token) = emitir(
            db,
            usuario,
            empresa,
            "contabilidad-lectura",
            r#"["contabilidad:leer"]"#,
            false,
        );
        let (_, solo_escribir) = emitir(
            db,
            usuario,
            empresa,
            "contabilidad-escritura",
            r#"["contabilidad:escribir"]"#,
            false,
        );
        let (_, vencido) = emitir(
            db,
            usuario,
            empresa,
            "contabilidad-vencida",
            r#"["*"]"#,
            true,
        );
        let otra_empresa: u64 = db
            .exec_first(
                "SELECT id_empresa FROM co_centros_costos WHERE id=?",
                (centro_ajeno,),
            )
            .unwrap()
            .unwrap();
        let (_, token_ajeno) = emitir(
            db,
            usuario,
            otra_empresa,
            "contabilidad-ajena",
            r#"["*"]"#,
            false,
        );
        let sin_permiso: u64 = db.exec_first(
            "INSERT INTO users (id_empresa,name,email,password) VALUES (?,'Consulta de prueba',?,'sin sesión') RETURNING id",
            (empresa, format!("consulta-migracion-{empresa}@example.invalid")),
        ).unwrap().unwrap();
        let (_, limitado) = emitir(
            db,
            sin_permiso,
            empresa,
            "contabilidad-limitada",
            r#"["*"]"#,
            false,
        );

        let raiz = "/api/v1/contabilidad/reportes";
        let fechas = "?desde=2020-06-01&hasta=2020-07-31";
        let caja = format!("{raiz}/flujo-caja");
        for (credencial, codigo) in [
            ("", 401),
            (vencido.as_str(), 401),
            (solo_escribir.as_str(), 403),
            (token_ajeno.as_str(), 403),
            (limitado.as_str(), 403),
        ] {
            pedir("GET", &format!("{caja}{fechas}"), credencial, "", codigo);
        }
        let permiso: u64 = db.exec_first(
            "INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'contabilidad.reportes.flujo-caja','leer')
             ON CONFLICT (id_empresa,opcion,accion) DO UPDATE SET accion=EXCLUDED.accion RETURNING id",
            (empresa,),
        ).unwrap().unwrap();
        db.exec_drop(
            "INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",
            (empresa, sin_permiso, permiso),
        ).unwrap();
        let consulta = |ruta: &str, credencial: &str| {
            let respuesta = pedir("GET", ruta, credencial, "", 200);
            let (headers, cuerpo) = respuesta.split_once("\r\n\r\n").unwrap();
            assert!(headers.contains("cache-control: private, no-store"));
            serde_json::from_str::<Value>(cuerpo).unwrap()
        };
        let caja_api = consulta(&format!("{caja}{fechas}"), &limitado);
        assert_eq!(caja_api["moneda"], "USD");
        assert_eq!(caja_api["totales"]["cierre"], "690.00");
        assert_eq!(caja_api["data"][0]["egresos"], "20.00");
        let datos = consulta(&format!("{raiz}/cambios-patrimonio{fechas}"), &token);
        assert_eq!(datos["totales"]["cierre"], "670.00");
        assert_eq!(datos["data"][0]["aporte"], "40.00");
        assert!(datos["data"][0]["id"].is_u64());
        assert!(datos["data"][1].get("aporte").is_none());
        assert_eq!(datos["data"][1]["codigo"], Value::Null);

        let ruta_resultados = format!("{raiz}/resultados-centros-costos");
        let datos = consulta(&format!("{ruta_resultados}{fechas}&per_page=1"), &token);
        assert_eq!(datos["current_page"], 1);
        assert_eq!(datos["total"], 1);
        assert_eq!(datos["data"][0]["centro_codigo"], "DEMO");
        assert_eq!(datos["totales"]["resultado"], "130.00");
        pedir(
            "GET",
            &format!("{ruta_resultados}{fechas}&id_centro_costo={centro_ajeno}"),
            &token,
            "",
            404,
        );
        pedir(
            "GET",
            &format!("{ruta_resultados}?desde=2020-08-01&hasta=2020-07-01"),
            &token,
            "",
            422,
        );
        let ruta_movimientos = format!("{raiz}/movimientos-centros-costos");
        let datos = consulta(
            &format!("{ruta_movimientos}{fechas}&id_centro_costo={centro}&per_page=1&page=2"),
            &token,
        );
        assert_eq!(datos["current_page"], 2);
        assert_eq!(datos["total"], 2);
        assert_eq!(datos["from"], 2);
        assert_eq!(datos["data"][0]["id_empresa"], empresa);
        assert_eq!(datos["data"][0]["id_centro_costo"], centro);
        assert_eq!(datos["data"][0]["numero"], 3);
        assert_eq!(datos["data"][0]["efectivo"], false);
        assert_eq!(datos["data"][0]["debe"], "20.00");
        assert!(
            datos["prev_page_url"]
                .as_str()
                .unwrap()
                .ends_with("per_page=1&page=1")
        );
        let datos = consulta(
            &format!("{ruta_movimientos}{fechas}&id_centro_costo=0&per_page=1"),
            &token,
        );
        assert_eq!(datos["data"][0]["centro_costo"], Value::Null);
        assert_eq!(datos["data"][0]["efectivo"], true);

        let diario = format!("{raiz}/libro-diario");
        let datos = consulta(&format!("{diario}{fechas}&per_page=1"), &token);
        assert_eq!(datos["total"], 9);
        assert_eq!(datos["totales"]["debe"], "240.00");
        assert_eq!(datos["data"][0]["debe"], "150.00");
        assert!(datos["data"][0]["id_asiento"].is_u64());
        let efectivo = datos["data"][0]["id_cuenta"].as_u64().unwrap();

        let mayor = format!("{raiz}/mayorizacion");
        let datos = consulta(&format!("{mayor}{fechas}"), &token);
        assert_eq!(datos["requiere_cuenta"], true);
        assert_eq!(datos["data"], json!([]));
        assert_eq!(datos["totales"], json!({}));
        pedir("GET", &format!("{mayor}/exportar{fechas}"), &token, "", 422);
        let datos = consulta(
            &format!("{mayor}{fechas}&id_cuenta={efectivo}&per_page=1&page=2"),
            &token,
        );
        assert_eq!(datos["totales"]["apertura"], "500.00");
        assert_eq!(datos["totales"]["cierre"], "690.00");
        assert_eq!(datos["data"][0]["saldo"], "660.00");
        assert_eq!(datos["data"][0]["id_cuenta"], efectivo);
        let exportacion = pedir(
            "GET",
            &format!("{mayor}/exportar{fechas}&id_cuenta={efectivo}"),
            &token,
            "",
            200,
        );
        assert!(exportacion.contains(";10.00;0.00;660.00"));

        let comprobacion = format!("{raiz}/balance-comprobacion");
        let datos = consulta(&format!("{comprobacion}{fechas}&per_page=1"), &token);
        assert_eq!(datos["totales"]["cierre"], "0.00");
        assert_eq!(datos["totales"]["haber"], "240.00");
        assert_eq!(datos["data"][0]["apertura"], "500.00");
        let resultados = format!("{raiz}/estado-resultados");
        let datos = consulta(&format!("{resultados}{fechas}"), &token);
        assert_eq!(datos["totales"]["resultado"], "130.00");
        assert_eq!(datos["data"][0]["importe"], "150.00");
        assert_eq!(datos["data"][0]["haber"], "150.00");
        let balance = format!("{raiz}/balance-financiero");
        let datos = consulta(&format!("{balance}{fechas}"), &token);
        assert_eq!(datos["desde"], Value::Null);
        assert_eq!(datos["totales"]["activos"], "870.00");
        assert_eq!(datos["totales"]["diferencia"], "0.00");
        assert_eq!(datos["indicadores"]["capital_trabajo"], "670.00");
        assert_eq!(datos["indicadores"]["liquidez_corriente"], 4.35);

        for (ruta, contenido) in [
            (caja, "operacion;150.00;20.00;130.00"),
            (
                format!("{raiz}/cambios-patrimonio"),
                "200.00;;;;;;;130.00;330.00",
            ),
            (
                ruta_resultados,
                "DEMO;\"Centro de prueba\";150.00;20.00;130.00",
            ),
            (ruta_movimientos, "2020-07-04;5"),
            (diario, "2020-07-02;3"),
            (comprobacion, ";500.00;220.00;30.00;690.00"),
            (resultados, ";ingreso;150.00"),
            (balance, ";activo;690.00"),
        ] {
            let respuesta = pedir(
                "GET",
                &format!("{ruta}/exportar{fechas}&per_page=1"),
                &token,
                "",
                200,
            );
            assert!(respuesta.contains("content-type: text/csv") && respuesta.contains(contenido));
        }
        db.exec_drop(
            "UPDATE erp_empresas SET configuracion_inicial_pendiente=TRUE WHERE id=?",
            (empresa,),
        )
        .unwrap();
        pedir(
            "GET",
            &format!("{raiz}/flujo-caja{fechas}"),
            &token,
            "",
            409,
        );
        db.exec_drop(
            "UPDATE erp_empresas SET configuracion_inicial_pendiente=FALSE WHERE id=?",
            (empresa,),
        )
        .unwrap();
        assert!(
            db.exec_first::<bool, _>(
                "SELECT last_used_at IS NOT NULL FROM personal_access_tokens WHERE id=?",
                (id_token,),
            )
            .unwrap()
            .unwrap()
        );
        db.exec_drop("DELETE FROM personal_access_tokens WHERE id=?", (id_token,))
            .unwrap();
        pedir(
            "GET",
            &format!("{raiz}/flujo-caja{fechas}"),
            &token,
            "",
            401,
        );
    }
}
