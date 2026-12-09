use std::{fmt::Write, fs, io::Read, net::IpAddr, path::Path, time::Duration};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::post,
};
use hmac::{Hmac, Mac};
use hyper_util::{client::legacy::{Client, connect::HttpConnector}, rt::TokioExecutor};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{nativo::Estado, persistencia::{Conexion, Consulta}, vista_acceso::escapar};

use super::{
    configuracion::{administracion::{self, Acceso, Error, Sesion}, importaciones::identificador},
    panel::infraestructura,
};

const PERMISO_VENTAS: &str = "ventas.reportes.index";
const PERMISO_COMPRAS: &str = "compras.reportes.index";
const PERMISO_BANCOS: &str = "caja-bancos.cuentas.index";
const PERMISO_COBRAR: &str = "clientes.reportes.cuentas-por-cobrar";
const PERMISO_PAGAR: &str = "proveedores.reportes.cuentas-por-pagar";
const PERMISO_RESULTADOS: &str = "contabilidad.reportes.estado-resultados";
const PERMISO_ASIENTOS: &str = "contabilidad.asientos.index";

#[derive(Clone, Default)]
pub(crate) struct Configuracion {
    core: Option<Core>,
    estado_core: &'static str,
    cartera: [bool; 2],
    pacientes: bool,
}

impl Configuracion {
    pub(crate) fn leer(proyecto: &Path, valor: &impl Fn(&str) -> String) -> Self {
        let mut url = valor("VICKY_CORE_URL");
        let mut token = valor("VICKY_CORE_ERP_TOKEN");
        let mut incompatible = false;
        if (url.is_empty() || token.is_empty())
            && let Some((url_archivo, token_archivo)) = credenciales_privadas(proyecto, &valor("VICKY_CORE_CONNECTION_FILE"))
        {
            incompatible = !url.is_empty() && url.trim_end_matches('/') != url_archivo.trim_end_matches('/')
                || !token.is_empty() && token != token_archivo;
            if url.is_empty() { url = url_archivo; }
            if token.is_empty() { token = token_archivo; }
        }
        let valido = (40..=128).contains(&token.len())
            && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let (core, estado_core) = if incompatible {
            (None, "La URL o el token de Vicky no coinciden con el archivo privado de conexión.")
        } else if url.is_empty() {
            (None, "Falta configurar la URL de Vicky Core.")
        } else if !valido {
            (None, "Falta un token de Vicky Core válido.")
        } else if let Some(core) = Core::nuevo(&url, token) {
            (Some(core), "Vicky Core está configurado. Prueba con «Cómo funciona Contabilidad» para comprobar la conexión.")
        } else {
            (None, "Vicky Core necesita una URL HTTP de red privada, Tailscale o localhost.")
        };
        let habilitado = |clave| matches!(valor(clave).to_ascii_lowercase().as_str(), "true" | "(true)" | "1");
        Self {
            core, estado_core,
            cartera: [habilitado("VICKY_CARTERA_COBRAR"), habilitado("VICKY_CARTERA_PAGAR")],
            pacientes: habilitado("VICKY_PACIENTES"),
        }
    }
}

fn credenciales_privadas(proyecto: &Path, archivo: &str) -> Option<(String, String)> {
    let padre = proyecto.parent()?;
    let publico = if cfg!(windows) && padre.file_name()?.to_str()?.eq_ignore_ascii_case("htdocs") {
        padre.to_path_buf()
    } else {
        proyecto.join("public")
    };
    let ruta = if archivo.is_empty() {
        if publico == padre {
            padre.parent()?.join("vicky-private/aitrol_2026.json")
        } else {
            proyecto.join("storage/app/private/aitrol_2026.json")
        }
    } else {
        let ruta = Path::new(archivo);
        if !ruta.is_absolute() { return None; }
        ruta.to_path_buf()
    };
    if !fs::symlink_metadata(&ruta).ok()?.is_file() || ruta.canonicalize().ok()?.starts_with(publico.canonicalize().ok()?) { return None; }
    let mut contenido = Vec::new();
    fs::File::open(ruta).ok()?.take(2049).read_to_end(&mut contenido).ok()?;
    if contenido.len() > 2048 { return None; }
    let datos: Value = serde_json::from_slice(&contenido).ok()?;
    Some((datos["url"].as_str()?.to_owned(), datos["token"].as_str()?.to_owned()))
}

#[derive(Clone)]
struct Core {
    destino: Uri,
    autorizacion: HeaderValue,
    token: String,
    cliente: Client<HttpConnector, Body>,
}

impl Core {
    fn nuevo(url: &str, token: String) -> Option<Self> {
        let url: Uri = url.trim_end_matches('/').parse().ok()?;
        let autoridad = url.authority()?;
        if url.scheme_str() != Some("http") || url.path() != "/" || url.query().is_some()
            || autoridad.as_str().contains('@') || autoridad.port_u16() == Some(0) || !host_privado(autoridad.host())
        { return None; }
        let destino = Uri::builder().scheme("http").authority(autoridad.clone())
            .path_and_query("/v1/business/consult/aitrol_2026").build().ok()?;
        let mut autorizacion = HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
        autorizacion.set_sensitive(true);
        let mut conector = HttpConnector::new();
        conector.set_connect_timeout(Some(Duration::from_secs(2)));
        let cliente = Client::builder(TokioExecutor::new()).pool_max_idle_per_host(0).build(conector);
        Some(Self { destino, autorizacion, token, cliente })
    }

    async fn preguntar(&self, empresa: u64, flujo: &str) -> Result<String, (StatusCode, &'static str)> {
        let sin_conexion = (StatusCode::SERVICE_UNAVAILABLE, "Vicky Core no respondió desde la red del servidor de Aitrol.");
        let mut hmac = Hmac::<Sha256>::new_from_slice(self.token.as_bytes()).map_err(|_| sin_conexion)?;
        hmac.update(empresa.to_string().as_bytes());
        let tenant: String = hmac.finalize().into_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
        let solicitud = axum::http::Request::builder().method("POST").uri(&self.destino)
            .header(header::AUTHORIZATION, self.autorizacion.clone())
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"requestId": identificador().ok_or(sin_conexion)?, "tenantKey":tenant,"workflow":flujo}).to_string()))
            .map_err(|_| sin_conexion)?;
        tokio::time::timeout(Duration::from_secs(33), async {
            let respuesta = self.cliente.request(solicitud).await.map_err(|_| sin_conexion)?;
            if matches!(respuesta.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                return Err((StatusCode::SERVICE_UNAVAILABLE, "Vicky Core respondió, pero rechazó el token de Aitrol."));
            }
            if !respuesta.status().is_success() { return Err(sin_conexion); }
            let bytes = to_bytes(Body::new(respuesta.into_body()), 64 * 1024).await.map_err(|_| sin_conexion)?;
            let datos: Value = serde_json::from_slice(&bytes).map_err(|_| sin_conexion)?;
            let respuesta = datos["answer"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or(sin_conexion)?;
            Ok(respuesta.chars().take(3000).collect())
        }).await.map_err(|_| (StatusCode::GATEWAY_TIMEOUT, "Vicky Core agotó el tiempo de respuesta."))?
    }
}

fn host_privado(host: &str) -> bool {
    if host == "localhost" { return true; }
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || a == 100 && (64..=127).contains(&b)
        }
        Ok(IpAddr::V6(ip)) => ip.is_loopback(),
        Err(_) => false,
    }
}

pub(crate) fn rutas() -> Router<Estado> {
    Router::new().route("/asistente/vicky", post(consultar)).layer(DefaultBodyLimit::max(16 * 1024))
}

async fn consultar(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    let Some(pregunta) = datos["pregunta"].as_str().map(str::trim)
        .filter(|p| !p.is_empty() && p.chars().count() <= 1000 && !p.contains('\0'))
    else { return crate::nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY,"pregunta","Escribe una pregunta de hasta 1000 caracteres."); };
    let consulta = reconocer(pregunta);
    let acceso = if matches!(consulta, ConsultaVicky::Comercial(..) | ConsultaVicky::Bancos | ConsultaVicky::Cartera(_)) {
        Acceso::Operativo(consulta.permiso().expect("Las consultas por sucursal requieren permiso"), "leer")
    } else {
        Acceso::Catalogo
    };
    let app = estado.clone();
    let core = estado.vicky.core.clone();
    let consulta_db = consulta.clone();
    let respuesta = administracion::ejecutar(estado,headers,acceso,true,move |db,sesion| {
        if sesion.cuenta.empresa.as_ref().is_some_and(|e| e.configuracion_inicial_pendiente) {
            return Err(Error::Conflicto("Completa la configuración inicial de la empresa."));
        }
        if !app.admitir_consulta_vicky(sesion.cuenta.usuario.id) {
            return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
        }
        if consulta_db.permiso().is_some_and(|permiso| !sesion.cuenta.permiso(permiso, "leer")) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if matches!(consulta_db, ConsultaVicky::Guia(..)) {
            return Ok(Json(json!({"empresa_autorizada":sesion.empresa})).into_response());
        }
        responder(db, &sesion, &app.vicky, consulta_db).map(|datos| Json(datos).into_response())
    }).await;
    if let ConsultaVicky::Guia(flujo, link) = consulta && respuesta.status().is_success() {
        let contexto = to_bytes(respuesta.into_body(), 1024).await.ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok());
        let Some(empresa) = contexto.and_then(|v|v["empresa_autorizada"].as_u64()) else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        return match core {
            Some(core) => match core.preguntar(empresa, flujo).await {
                Ok(texto) => Json(enlace(&texto, link)).into_response(),
                Err((estado, mensaje)) => crate::nativo::error_json(estado, "pregunta", mensaje),
            },
            None => Json(enlace("Vicky Core requiere configuración. Puedes abrir el módulo para consultar sus opciones.", link)).into_response(),
        };
    }
    if respuesta.status() == StatusCode::SERVICE_UNAVAILABLE {
        return crate::nativo::error_json(
            StatusCode::SERVICE_UNAVAILABLE, "pregunta",
            "No pude leer los datos de Aitrol para esta consulta.",
        );
    }
    respuesta
}

#[derive(Clone, Copy)]
struct Enlace {
    permiso: &'static str,
    titulo: &'static str,
    ruta: &'static str,
}

const CLIENTES: Enlace = Enlace { permiso: "clientes.lista", titulo: "Clientes", ruta: "/clientes" };
const PROVEEDORES: Enlace = Enlace { permiso: "proveedores.lista", titulo: "Proveedores", ruta: "/proveedores" };
const VENTAS: Enlace = Enlace { permiso: PERMISO_VENTAS, titulo: "Reportes de ventas", ruta: "/ventas/reportes" };
const COMPRAS: Enlace = Enlace { permiso: PERMISO_COMPRAS, titulo: "Reportes de compras", ruta: "/compras/reportes" };
const RESULTADOS: Enlace = Enlace { permiso: PERMISO_RESULTADOS, titulo: "Estado de resultados", ruta: "/contabilidad/reportes/estado-resultados" };
const ASIENTOS: Enlace = Enlace { permiso: PERMISO_ASIENTOS, titulo: "Asientos contables", ruta: "/contabilidad/asientos" };
const COBRAR: Enlace = Enlace { permiso: PERMISO_COBRAR, titulo: "Cuentas por cobrar", ruta: "/clientes/reportes/cuentas-por-cobrar" };
const BANCOS: Enlace = Enlace { permiso: PERMISO_BANCOS, titulo: "Caja y bancos", ruta: "/caja-bancos/cuentas" };

#[derive(Clone)]
enum ConsultaVicky {
    Ayuda,
    Estado,
    Navegar(Enlace),
    Guia(&'static str, Enlace),
    Comercial(bool, bool),
    Bancos,
    Contar(Enlace),
    Pacientes,
    Cartera(bool),
    Resultados,
    AsientosDescuadrados,
}

impl ConsultaVicky {
    fn permiso(&self) -> Option<&'static str> {
        match self {
            Self::Navegar(link) | Self::Guia(_, link) | Self::Contar(link) => Some(link.permiso),
            Self::Comercial(true, _) => Some(PERMISO_VENTAS),
            Self::Comercial(false, _) => Some(PERMISO_COMPRAS),
            Self::Bancos => Some(PERMISO_BANCOS),
            Self::Pacientes => Some("pacientes.reportes"),
            Self::Cartera(true) => Some(PERMISO_COBRAR),
            Self::Cartera(false) => Some(PERMISO_PAGAR),
            Self::Resultados => Some(PERMISO_RESULTADOS),
            Self::AsientosDescuadrados => Some(PERMISO_ASIENTOS),
            Self::Ayuda | Self::Estado => None,
        }
    }
}

fn reconocer(pregunta: &str) -> ConsultaVicky {
    use ConsultaVicky::*;
    let texto: String = pregunta.to_lowercase().chars().map(|c| match c {
        'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' | 'ü' => 'u', 'ñ' => 'n',
        c if c.is_ascii_alphanumeric() => c,
        _ => ' ',
    }).collect();
    let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    let tiene = |palabras: &[&str]| palabras.iter().any(|palabra| texto.contains(palabra));
    let guia = tiene(&["como funciona", "como uso", "guia", "explica", "ejemplo"]);
    let consulta = tiene(&["cuanto", "cuantos", "total", "cuenta", "contar"]);
    let anio = tiene(&["ano", "anual"]);
    if tiene(&["edita", "actualiza", "elimina", "borra", "envia", "registrar", "crea"]) {
        return Ayuda;
    }
    if tiene(&["estado de vicky", "conexion de vicky"]) { return Estado; }
    if tiene(&["asiento"]) && tiene(&["descuadr", "no cuadr", "sin cuadr", "diferencia"]) { return AsientosDescuadrados; }
    if tiene(&["estado de resultado"]) { return Resultados; }
    if tiene(&["cuanto me deben", "cuanto debo cobrar", "por cobrar", "cartera de clientes"]) { return Cartera(true); }
    if tiene(&["cuanto debo", "cuanto tengo que pagar", "por pagar", "cartera de proveedores"]) { return Cartera(false); }
    if guia {
        for (nombres, flujo, enlace) in [
            (&["contabilidad", "asiento", "libro diario"][..], "accounting", ASIENTOS),
            (&["ventas"][..], "sales", VENTAS),
            (&["compras"][..], "purchasing", COMPRAS),
            (&["bancos", "tesoreria"][..], "finance", BANCOS),
        ] {
            if tiene(nombres) { return Guia(flujo, enlace); }
        }
    }
    if tiene(&["abre ", "listado", "lista de", "ver "]) {
        for (nombres, enlace) in [
            (&["clientes"][..], CLIENTES), (&["proveedores"][..], PROVEEDORES),
            (&["ventas"][..], VENTAS), (&["compras"][..], COMPRAS),
            (&["asientos", "contabilidad"][..], ASIENTOS), (&["bancos"][..], BANCOS),
        ] {
            if tiene(nombres) && !consulta { return Navegar(enlace); }
        }
    }
    if consulta && tiene(&["clientes"]) { return Contar(CLIENTES); }
    if consulta && tiene(&["proveedores"]) { return Contar(PROVEEDORES); }
    if consulta && tiene(&["pacientes"]) { return Pacientes; }
    if tiene(&["saldo bancario", "saldo en bancos", "saldo del banco"]) { return Bancos; }
    if tiene(&["vendi", "ventas del", "total de ventas"]) { return Comercial(true, anio); }
    if tiene(&["compre", "compras del", "total de compras"]) { return Comercial(false, anio); }
    Ayuda
}

fn enlace(respuesta: &str, enlace: Enlace) -> Value {
    json!({"respuesta":respuesta,"destino":{"titulo":enlace.titulo,"ruta":enlace.permiso,"url":enlace.ruta,"abrir":false}})
}

fn responder(db: &mut Conexion, sesion: &Sesion, configuracion: &Configuracion, consulta: ConsultaVicky) -> Result<Value, Error> {
    use ConsultaVicky::*;
    let empresa = sesion.empresa;
    let entero = db.sql("SIGNED", "BIGINT");
    let datos = match consulta {
        Ayuda => json!({"respuesta":"Puedo orientarte en Aitrol y consultar ventas, compras, bancos, cartera, directorios y contabilidad según tus permisos. Prueba «Cuánto vendí este mes», «Cuántos proveedores tengo», «Revisa asientos descuadrados» o «Estado de Vicky»."}),
        Estado => json!({"respuesta":format!("Vicky está abierta en el panel nativo de Rust. {}",configuracion.estado_core)}),
        Navegar(modulo) => enlace(&format!("Puedes abrir {} desde aquí.",modulo.titulo),modulo),
        Guia(..) => unreachable!(),
        Contar(modulo) => {
            let sql = if modulo.permiso == CLIENTES.permiso {
                "SELECT COUNT(*) FROM erp_clientes WHERE id_empresa=? AND activo"
            } else {
                "SELECT COUNT(*) FROM erp_proveedores WHERE id_empresa=? AND activo AND deleted_at IS NULL"
            };
            let total = db.exec_first::<u64,_>(sql,(empresa,))?.ok_or(Error::Base)?;
            enlace(&format!("{} activos en tu empresa: **{total}**.",modulo.titulo),modulo)
        }
        Pacientes => {
            if !configuracion.pacientes {
                return Ok(json!({"respuesta":"La fuente de pacientes aún no está habilitada para esta empresa."}));
            }
            let total = db.exec_first::<u64,_>("SELECT COUNT(*) FROM vicky_pacientes WHERE id_empresa=?",(empresa,))?.ok_or(Error::Base)?;
            json!({"respuesta":format!("Pacientes registrados en tu empresa: **{total}**.")})
        }
        Comercial(ventas, anio) => {
            let (hoy, _) = infraestructura::fecha(db)?;
            let desde = if anio { format!("{}-01-01", &hoy[..4]) } else { format!("{}-01", &hoy[..7]) };
            let (tipo, link, titulo) = if ventas { ("ventas", VENTAS, "Ventas netas") } else { ("compras", COMPRAS, "Compras netas") };
            let (total, cantidad): (i64,u64) = db.exec_first(format!("SELECT CAST(COALESCE(SUM(CASE WHEN tipo='notas-credito' THEN -CAST(total AS {entero}) ELSE CAST(total AS {entero}) END),0) AS {entero}),COUNT(*)
                FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo=? AND tipo IN ('documentos','notas-credito','notas-debito')
                AND anulado_at IS NULL AND fecha BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)"),
                (empresa,sesion.sucursal()?,tipo,&desde,&hoy))?.ok_or(Error::Base)?;
            enlace(&format!("{titulo} de la sucursal activa del {desde} al {hoy}: **{}** en {cantidad} documentos vigentes.",importe(total.into(),"USD")),link)
        }
        Bancos => {
            let saldos: Vec<(String,i64)> = db.exec(format!("SELECT moneda,CAST(SUM(saldo) AS {entero}) FROM cb_cuentas
                WHERE id_empresa=? AND id_sucursal=? AND activo AND tipo='banco' GROUP BY moneda ORDER BY moneda"),
                (empresa,sesion.sucursal()?))?;
            enlace(&saldos_texto("Saldo de cuentas bancarias activas de la sucursal", &saldos), BANCOS)
        }
        Cartera(cobrar) => {
            let (tabla, titulo) = if cobrar { ("vicky_cartera_cobrar", "Cuentas por cobrar") } else { ("vicky_cartera_pagar", "Cuentas por pagar") };
            if configuracion.cartera[usize::from(!cobrar)] && infraestructura::existe(db,tabla,None)? {
                let saldos: Vec<(String,i64)> = db.exec(format!("SELECT moneda,CAST(SUM(saldo_centavos) AS {entero}) FROM {tabla}
                    WHERE id_empresa=? AND saldo_centavos>0 GROUP BY moneda ORDER BY moneda"),(empresa,))?;
                json!({"respuesta":saldos_texto(titulo,&saldos)})
            } else if cobrar {
                let sucursal = sesion.sucursal()?;
                let (hoy, _) = infraestructura::fecha(db)?;
                let total = super::clientes::cartera::saldo_pendiente(db,empresa,sucursal,&hoy)
                    .map_err(|error| registrar_error_cartera("clientes", error))?;
                enlace(&format!("{titulo} en la sucursal activa al {hoy}: **{}**.",importe(total.into(),"USD")),COBRAR)
            } else {
                let (hoy, _) = infraestructura::fecha(db)?;
                let total = saldo_proveedores(db,empresa,sesion.sucursal()?,&hoy)?;
                json!({"respuesta":format!("{titulo} de compras contabilizadas en la sucursal activa al {hoy}: **{}**.",importe(total.into(),"USD"))})
            }
        }
        Resultados => {
            let (hoy, anio) = infraestructura::fecha(db)?;
            let desde = format!("{anio}-01-01");
            let [ingresos, gastos, resultado] = super::contabilidad::reportes_periodo::resumen_resultados(db,empresa,&desde,&hoy)?;
            enlace(&format!("Estado de resultados de la empresa del {desde} al {hoy}.\n\n- Ingresos: {}\n- Gastos: {}\n- Resultado: **{}**.",
                importe(ingresos,"USD"),importe(gastos,"USD"),importe(resultado,"USD")),RESULTADOS)
        }
        AsientosDescuadrados => {
            let total = db.exec_first::<u64,_>("SELECT COUNT(*) FROM (
                SELECT a.id FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
                WHERE a.id_empresa=? GROUP BY a.id HAVING SUM(l.debe)<>SUM(l.haber)) diferencias",(empresa,))?.ok_or(Error::Base)?;
            let texto = if total == 0 { "No encontré asientos con diferencia entre Debe y Haber en la empresa activa.".into() }
                else { format!("Hay **{total}** asientos con diferencia entre Debe y Haber en la empresa activa.") };
            enlace(&texto,ASIENTOS)
        }
    };
    Ok(datos)
}

fn saldo_proveedores(db: &mut Conexion, empresa: u64, sucursal: u64, fecha: &str) -> Result<i64, Error> {
    let entero = db.sql("SIGNED", "BIGINT");
    let fin = db.sql("DATE_ADD(cfg.corte, INTERVAL 29 HOUR)", "cfg.corte + INTERVAL '29 hours'");
    let sql = format!("WITH cfg AS (
        SELECT CAST(? AS {entero}) empresa,CAST(? AS {entero}) sucursal,CAST(? AS DATE) corte
    ), contabilizados AS (
        SELECT d.id,d.tipo,d.id_documento_origen,CAST(d.total AS {entero}) importe
        FROM com_documentos d CROSS JOIN cfg
        WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras'
          AND d.tipo IN ('documentos','notas-debito','notas-credito','retenciones')
          AND d.fecha<=cfg.corte AND (d.anulado_at IS NULL OR d.anulado_at>={fin})
          AND EXISTS (SELECT 1 FROM co_asientos a WHERE a.id_empresa=cfg.empresa AND a.id_origen=d.id
              AND a.origen='comercial.documento' AND a.fecha<=cfg.corte)
    ), ajustes AS (
        SELECT id_documento_origen factura,SUM(CASE WHEN tipo='notas-debito' THEN importe ELSE -importe END) total
        FROM contabilizados WHERE tipo<>'documentos' GROUP BY id_documento_origen
    ), pagos AS (
        SELECT p.id_factura_compra factura,SUM(p.importe) total
        FROM cb_operaciones p CROSS JOIN cfg WHERE p.id_empresa=cfg.empresa AND p.id_sucursal=cfg.sucursal
          AND p.tipo='egreso' AND p.fecha<=cfg.corte AND p.id_factura_compra IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_reversa_de=p.id AND r.fecha<=cfg.corte)
        GROUP BY p.id_factura_compra
    )
    SELECT CAST(COALESCE(SUM(GREATEST(f.importe+COALESCE(a.total,0)-COALESCE(p.total,0),0)),0) AS {entero})
    FROM contabilizados f LEFT JOIN ajustes a ON a.factura=f.id LEFT JOIN pagos p ON p.factura=f.id
    WHERE f.tipo='documentos'");
    db.exec_first::<i64,_>(sql,(empresa,sucursal,fecha))
        .map_err(|error| registrar_error_cartera("proveedores", error))?.ok_or(Error::Base)
}

fn registrar_error_cartera(modulo: &str, error: mysql::Error) -> Error {
    match error {
        mysql::Error::MySqlError(error) => eprintln!("Vicky: cartera de {modulo}, error de base {} ({})",error.code,error.state),
        mysql::Error::FromRowError(fila) => eprintln!("Vicky: cartera de {modulo}, tipo de resultado incompatible en {} columnas",fila.len()),
        _ => eprintln!("Vicky: no se pudo leer la cartera de {modulo}"),
    }
    Error::Base
}

fn importe(total: i128, moneda: &str) -> String {
    let absoluto = total.unsigned_abs();
    format!("{}{},{:02} {moneda}", if total < 0 { "-" } else { "" }, absoluto/100, absoluto%100)
}

fn saldos_texto(titulo: &str, saldos: &[(String,i64)]) -> String {
    if saldos.is_empty() { return format!("{titulo}: sin saldos registrados para esta consulta."); }
    let importes = saldos.iter().map(|(moneda,total)| importe((*total).into(),moneda)).collect::<Vec<_>>();
    format!("{titulo}: **{}**.",importes.join(" · "))
}

pub(super) fn widget<'a>(administrador: bool, rutas: impl Iterator<Item = &'a str> + Clone) -> String {
    let mut atajos = String::new();
    for (permiso, ruta, pregunta, titulo, icono) in [
        (PERMISO_VENTAS, VENTAS.ruta, "¿Cuánto vendí este mes?", "Ventas del mes", "bar-chart"),
        (PERMISO_VENTAS, VENTAS.ruta, "¿Cuánto vendí este año?", "Ventas del año", "graph-up"),
        (PERMISO_COMPRAS, COMPRAS.ruta, "¿Cuánto compré este mes?", "Compras del mes", "bag-check"),
        (PERMISO_BANCOS, BANCOS.ruta, "¿Cuál es mi saldo bancario?", "Bancos", "bank"),
        (CLIENTES.permiso, CLIENTES.ruta, "Listado de clientes", "Clientes", "people"),
        (PROVEEDORES.permiso, PROVEEDORES.ruta, "Listado de proveedores", "Proveedores", "truck"),
        (PERMISO_COBRAR, COBRAR.ruta, "¿Cuánto tengo por cobrar?", "Por cobrar", "wallet2"),
        (PERMISO_PAGAR, "", "¿Cuánto tengo por pagar?", "Por pagar", "receipt"),
        (PERMISO_RESULTADOS, RESULTADOS.ruta, "Dame un estado de resultados del año", "Estado de resultados", "clipboard-data"),
        (PERMISO_ASIENTOS, ASIENTOS.ruta, "Revisa los asientos descuadrados", "Asientos descuadrados", "journal-check"),
    ] {
        if administrador || rutas.clone().any(|r| r == permiso || r == ruta) {
            write!(atajos,r#"<button type="button" data-vicky-question="{}"><i class="bi bi-{icono}" aria-hidden="true"></i> {titulo}</button>"#,escapar(pregunta)).unwrap();
        }
    }
    atajos.push_str(r#"<button type="button" data-vicky-question="Estado de Vicky"><i class="bi bi-info-circle" aria-hidden="true"></i> Estado de Vicky</button>"#);
    include_str!("vicky.html").replace("__ATAJOS__", &atajos)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::{Json, extract::Request};

    #[test]
    fn separa_consultas_locales_de_las_guias_en_core() {
        assert!(matches!(reconocer("¿Cuánto debo en total?"), ConsultaVicky::Cartera(false)));
        assert!(matches!(reconocer("¿Cuánto me deben?"), ConsultaVicky::Cartera(true)));
        assert!(matches!(reconocer("¿Cuánto vendí este año?"), ConsultaVicky::Comercial(true, true)));
        assert!(matches!(reconocer("Edita un paciente"), ConsultaVicky::Ayuda));
        assert!(matches!(reconocer("¿Cómo funciona Contabilidad?"), ConsultaVicky::Guia("accounting", _)));
        assert!(Core::nuevo("http://192.168.66.21:43110", "a".repeat(40)).is_some());
        assert!(Core::nuevo("http://100.106.113.53:43110", "a".repeat(40)).is_some());
        assert!(Core::nuevo("http://publico.example:43110", "a".repeat(40)).is_none());
        assert!(Core::nuevo("http://127.0.0.1:43110/otra-ruta", "a".repeat(40)).is_none());
    }

    #[tokio::test]
    async fn core_recibe_una_guia_sin_datos_clinicos_ni_pregunta_libre() {
        let endpoint = Router::new().route("/v1/business/consult/aitrol_2026", post(|req: Request| async move {
            assert_eq!(req.headers()[header::AUTHORIZATION], format!("Bearer {}", "a".repeat(40)));
            let datos: Value = serde_json::from_slice(&to_bytes(req.into_body(),4096).await.unwrap()).unwrap();
            assert_eq!(datos["workflow"], "accounting");
            assert_eq!(datos["tenantKey"].as_str().unwrap().len(), 64);
            assert_eq!(datos.as_object().unwrap().len(), 3);
            Json(json!({"answer":"Guía sintética de contabilidad"}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}",listener.local_addr().unwrap());
        let servidor = tokio::spawn(async move { axum::serve(listener,endpoint).await.unwrap(); });
        assert_eq!(Core::nuevo(&url, "a".repeat(40)).unwrap().preguntar(19,"accounting").await.unwrap(),"Guía sintética de contabilidad");
        servidor.abort();
    }
}
