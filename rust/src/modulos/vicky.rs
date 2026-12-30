use std::{collections::HashMap,fmt::Write, fs, io::Read, net::IpAddr, path::Path, sync::{Arc,Mutex},time::{Duration,Instant}};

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
    correo: bool,
    guias: Arc<Mutex<HashMap<String,Recibo>>>,
}

#[derive(Clone)]
struct Recibo {empresa:u64,usuario:u64,flujo:&'static str,permiso:&'static str,vence:Instant}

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
            correo: habilitado("VICKY_CORREO"),
            guias: Default::default(),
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

    fn tenant(&self,empresa:u64)->String {
        let mut hmac=Hmac::<Sha256>::new_from_slice(self.token.as_bytes()).expect("HMAC acepta cualquier clave");
        hmac.update(empresa.to_string().as_bytes());
        hmac.finalize().into_bytes().iter().map(|byte|format!("{byte:02x}")).collect()
    }

    async fn preguntar(&self, empresa: u64, flujo: &str) -> Result<(String,Option<(String,String)>), (StatusCode, &'static str)> {
        let sin_conexion = (StatusCode::SERVICE_UNAVAILABLE, "Vicky Core no respondió desde la red del servidor de Aitrol.");
        let tenant=self.tenant(empresa);
        let id=identificador().ok_or(sin_conexion)?;
        let solicitud = axum::http::Request::builder().method("POST").uri(&self.destino)
            .header(header::AUTHORIZATION, self.autorizacion.clone())
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"requestId": id, "tenantKey":tenant,"workflow":flujo}).to_string()))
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
            let recibo=datos["requestId"].as_str().filter(|v|*v==id).and_then(|_|datos["agent"].as_str())
                .filter(|v|v.len()<=64&&v.as_bytes().first().is_some_and(u8::is_ascii_lowercase)&&v.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'_'|b'-')))
                .map(|agente|(id,agente.to_owned()));
            Ok((respuesta.chars().take(3000).collect(),recibo))
        }).await.map_err(|_| (StatusCode::GATEWAY_TIMEOUT, "Vicky Core agotó el tiempo de respuesta."))?
    }

    async fn valorar(&self,empresa:u64,id:&str,valoracion:&str,correccion:Option<Value>)->StatusCode{
        let mut partes=self.destino.clone().into_parts();
        partes.path_and_query=Some("/v1/business/feedback/aitrol_2026".parse().unwrap());
        let Ok(uri)=Uri::from_parts(partes) else{return StatusCode::SERVICE_UNAVAILABLE;};
        let mut datos=json!({"requestId":id,"tenantKey":self.tenant(empresa),"rating":valoracion});
        if let Some(correccion)=correccion{datos["correction"]=correccion;}
        let Ok(solicitud)=axum::http::Request::builder().method("POST").uri(uri)
            .header(header::AUTHORIZATION,self.autorizacion.clone()).header(header::CONTENT_TYPE,"application/json").header(header::ACCEPT,"application/json")
            .body(Body::from(datos.to_string())) else{return StatusCode::SERVICE_UNAVAILABLE;};
        tokio::time::timeout(Duration::from_secs(8),self.cliente.request(solicitud)).await.ok().and_then(Result::ok)
            .map(|r|r.status()).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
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
    Router::new().route("/asistente/vicky", post(consultar))
        .route("/asistente/vicky/valoracion",post(valorar))
        .route("/asistente/vicky/correo",post(enviar_correo))
        .layer(DefaultBodyLimit::max(32 * 1024))
}

fn configuracion_pendiente(sesion: &Sesion) -> bool {
    sesion.cuenta.empresa.as_ref().is_some_and(|empresa| empresa.configuracion_inicial_pendiente)
}

async fn consultar(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    let faustito = datos["asistente"].as_str() == Some("faustito");
    let consulta = match datos.get("diagnostico") {
        Some(tema) => match tema.as_str() {
            Some("contabilidad") => ConsultaVicky::AsientosDescuadrados,
            Some("emision") => ConsultaVicky::PreparacionFiscal,
            _ => return crate::nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY, "diagnostico", "Elige una revisión disponible."),
        },
        None => {
            let Some(pregunta) = datos["pregunta"].as_str().map(str::trim)
                .filter(|p| !p.is_empty() && p.chars().count() <= 1000 && !p.contains('\0'))
            else { return crate::nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY,"pregunta","Escribe una pregunta de hasta 1000 caracteres."); };
            let anterior = if faustito { datos["tema_anterior"].as_str() } else { None };
            reconocer(pregunta, anterior)
        }
    };
    let acceso = if matches!(consulta, ConsultaVicky::Comercial(..) | ConsultaVicky::Bancos | ConsultaVicky::Cartera(_)) {
        Acceso::Operativo(consulta.permiso().expect("Las consultas por sucursal requieren permiso"), "leer")
    } else {
        Acceso::Catalogo
    };
    let app = estado.clone();
    let core = estado.vicky.core.clone();
    let guias=estado.vicky.guias.clone();
    let consulta_db = consulta.clone();
    let respuesta = administracion::ejecutar(estado,headers,acceso,true,move |db,sesion| {
        if !app.admitir_consulta_vicky(sesion.cuenta.usuario.id) {
            return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
        }
        if faustito && matches!(consulta_db, ConsultaVicky::Correo) {
            return Ok(Json(json!({"respuesta":"Puedo ayudarte a revisar lo que pasó. Si quieres preparar un correo, abre el asistente de Vicky desde el panel."})).into_response());
        }
        if configuracion_pendiente(&sesion) && !matches!(consulta_db, ConsultaVicky::PreparacionFiscal | ConsultaVicky::Social(_)) {
            if !matches!(consulta_db, ConsultaVicky::Ayuda | ConsultaVicky::Estado) {
                return Err(Error::Conflicto("Completa la configuración inicial de la empresa para usar esta consulta."));
            }
            return Ok(Json(enlace("Te acompaño en la configuración inicial. Abre la revisión de la empresa para ver qué falta y pulsa el avatar de Faustito para seguir los pasos. Puedes empezar por la sucursal, el período contable y el IVA.", INICIO)).into_response());
        }
        if consulta_db.permiso().is_some_and(|permiso| !sesion.cuenta.permiso(permiso, "leer")) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if matches!(consulta_db, ConsultaVicky::PreparacionFiscal)
            && ![INICIO.permiso, "ventas.documentos.index", "compras.documentos.index", "compras.retenciones.index"]
                .iter().any(|permiso| sesion.cuenta.permiso(permiso, "leer"))
        {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if matches!(consulta_db, ConsultaVicky::Guia(..)) {
            return Ok(Json(json!({"empresa_autorizada":sesion.empresa,"usuario":sesion.cuenta.usuario.id,"corregir":sesion.cuenta.usuario.administrador&&consulta_db.permiso().is_some_and(|p|sesion.cuenta.permiso(p,"actualizar"))})).into_response());
        }
        if matches!(consulta_db,ConsultaVicky::Correo) {
            if !(app.vicky.correo&&sesion.cuenta.usuario.administrador){return Err(Error::Estado(StatusCode::FORBIDDEN));}
            if !app.correo.disponible(){return Err(Error::Conflicto("Configura el correo saliente de Aitrol."));}
            return Ok(Json(json!({"respuesta":"Completa el destinatario, asunto y mensaje. Confirma los datos antes de enviarlo.","componer_correo":true})).into_response());
        }
        responder(db, &sesion, &app.vicky, consulta_db).map(|datos| Json(datos).into_response())
    }).await;
    if let ConsultaVicky::Guia(flujo, link) = consulta && respuesta.status().is_success() {
        let contexto = to_bytes(respuesta.into_body(), 1024).await.ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok());
        let Some(contexto)=contexto else{return StatusCode::SERVICE_UNAVAILABLE.into_response();};
        let (Some(empresa),Some(usuario)) = (contexto["empresa_autorizada"].as_u64(),contexto["usuario"].as_u64()) else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        return match core {
            Some(core) => match core.preguntar(empresa, flujo).await {
                Ok((texto,recibo)) => {
                    let mut respuesta=enlace(&texto,link);
                    if let Some((id,agente))=recibo {
                        if let Ok(mut guias)=guias.lock(){
                            let ahora=Instant::now();
                            guias.retain(|_,r|r.vence>ahora);
                            if guias.len()<10_000 {
                                guias.insert(id.clone(),Recibo{empresa,usuario,flujo,permiso:link.permiso,vence:ahora+Duration::from_secs(3600)});
                                respuesta["consulta_id"]=json!(id);
                                respuesta["agente"]=json!(agente);
                                if contexto["corregir"].as_bool()==Some(true){respuesta["pasos_correccion"]=json!(pasos(flujo));}
                            }
                        }
                    }
                    Json(respuesta).into_response()
                }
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

fn pasos(flujo:&str)->Value{
    match flujo{
        "accounting"=>json!({"journal_entry":"Asiento contable","ledger":"Libro mayor","reconciliation":"Conciliación contable","trial_balance":"Balance de comprobación","close":"Cierre contable","invoice":"Factura contabilizada","credit_note":"Nota de crédito contabilizada","payment":"Pago contabilizado","accounting_period":"Período contable"}),
        "sales"=>json!({"quote":"Cotización","order":"Pedido","invoice":"Factura de venta","credit_note":"Nota de crédito de venta","payment":"Pago de una venta","delivery":"Entrega al cliente","customer":"Ficha de cliente","return":"Devolución de venta"}),
        "purchasing"=>json!({"purchase_request":"Solicitud de compra","purchase_order":"Orden de compra","receipt":"Recepción de compras","supplier_invoice":"Factura de proveedor","payment":"Pago de una compra","supplier":"Ficha de proveedor","return":"Devolución de compra"}),
        "finance"=>json!({"budget":"Presupuesto","cash_flow":"Flujo de caja","collection":"Cobro bancario","payment":"Pago bancario","treasury":"Tesorería","forecast":"Proyección financiera","reconciliation":"Conciliación bancaria"}),
        _=>json!({})
    }
}

fn validar_correccion(datos:&Value,recibo:&Recibo,s:&Sesion)->Result<Option<Value>,Error>{
    if datos["correccion"].is_null(){return Ok(None);}
    if !s.cuenta.usuario.administrador||!s.cuenta.permiso(recibo.permiso,"actualizar"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
    if datos["valoracion"].as_str()!=Some("needs_review")||!aceptado(&datos["confirmada"]){
        return Err(Error::Campo("correccion","Confirma la regla antes de guardar una corrección."));
    }
    let pasos=pasos(recibo.flujo);
    let error=||Error::Campo("correccion","Revisa los pasos y la relación seleccionados.");
    let c=datos["correccion"].as_object().filter(|c|c.keys().all(|k|matches!(k.as_str(),"step"|"relation"|"relatedStep"))).ok_or_else(error)?;
    let step=c.get("step").and_then(Value::as_str).filter(|v|pasos.get(*v).is_some()).ok_or_else(error)?;
    let relacion=c.get("relation").and_then(Value::as_str).filter(|v|matches!(*v,"before"|"after"|"requires_approval"|"requires_review")).ok_or_else(error)?;
    let mut correccion=json!({"step":step,"relation":relacion});
    if matches!(relacion,"before"|"after"){
        let otro=c.get("relatedStep").and_then(Value::as_str).filter(|v|*v!=step&&pasos.get(*v).is_some()).ok_or_else(error)?;
        correccion["relatedStep"]=json!(otro);
    }else if c.get("relatedStep").is_some_and(|v|!v.is_null()&&v.as_str()!=Some("")){return Err(error());}
    Ok(Some(correccion))
}

fn aceptado(valor:&Value)->bool{
    administracion::bandera(valor).unwrap_or_else(||matches!(valor.as_str(),Some("on"|"yes"|"true")))
}

async fn valorar(State(estado):State<Estado>,headers:HeaderMap,solicitud:Request)->Response{
    let datos=match administracion::datos(solicitud).await{Ok(d)=>d,Err(r)=>return r};
    let Some(id)=datos["consulta_id"].as_str().filter(|id|id.len()==36&&id.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')).map(str::to_owned)else{
        return crate::nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY,"consulta_id","La referencia de la consulta no es válida.");
    };
    let Some(valoracion)=datos["valoracion"].as_str().filter(|v|matches!(*v,"helpful"|"needs_review")).map(str::to_owned)else{
        return crate::nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY,"valoracion","Selecciona una valoración válida.");
    };
    let core=estado.vicky.core.clone();
    let app=estado.clone();
    let consulta=id.clone();
    let autorizada=administracion::ejecutar(estado,headers,Acceso::Catalogo,true,move|_,s|{
        if configuracion_pendiente(&s){return Err(Error::Conflicto("Completa la configuración inicial de la empresa."));}
        if !app.admitir_consulta_vicky(s.cuenta.usuario.id){return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));}
        let recibo=app.vicky.guias.lock().map_err(|_|Error::Base)?.get(&consulta).cloned()
            .filter(|r|r.empresa==s.empresa&&r.usuario==s.cuenta.usuario.id&&r.vence>Instant::now())
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !s.cuenta.permiso(recibo.permiso,"leer"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let correccion=validar_correccion(&datos,&recibo,&s)?;
        Ok(Json(json!({"empresa":s.empresa,"correccion":correccion})).into_response())
    }).await;
    if !autorizada.status().is_success(){return autorizada;}
    let Some(contexto)=to_bytes(autorizada.into_body(),4096).await.ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok())else{return StatusCode::SERVICE_UNAVAILABLE.into_response();};
    let (Some(empresa),Some(core))=(contexto["empresa"].as_u64(),core)else{return StatusCode::SERVICE_UNAVAILABLE.into_response();};
    let correccion=contexto["correccion"].as_object().map(|_|contexto["correccion"].clone());
    let estado=core.valorar(empresa,&id,&valoracion,correccion).await;
    if estado.is_success(){Json(json!({"guardada":true})).into_response()}
    else{
        let (codigo,mensaje)=match estado{
            StatusCode::NOT_FOUND=>(StatusCode::NOT_FOUND,"Esta guía ya no está disponible para valorar."),
            StatusCode::CONFLICT|StatusCode::UNPROCESSABLE_ENTITY=>(StatusCode::UNPROCESSABLE_ENTITY,"Revisa la valoración o los pasos seleccionados."),
            _=>(StatusCode::SERVICE_UNAVAILABLE,"Vicky no pudo guardar la valoración. Intenta de nuevo.")
        };
        crate::nativo::error_json(codigo,"valoracion",mensaje)
    }
}

async fn enviar_correo(State(estado):State<Estado>,headers:HeaderMap,solicitud:Request)->Response{
    let datos=match administracion::datos(solicitud).await{Ok(d)=>d,Err(r)=>return r};
    let app=estado.clone();
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|_,s|{
        if !app.vicky.correo||!s.cuenta.usuario.administrador{return Err(Error::Estado(StatusCode::FORBIDDEN));}
        if configuracion_pendiente(&s){return Err(Error::Conflicto("Completa la configuración inicial de la empresa."));}
        if !app.admitir_consulta_vicky(s.cuenta.usuario.id){return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));}
        let destinatario=datos["destinatario"].as_str().filter(|v|crate::credenciales::correo_valido(v)&&v.len()<=254).ok_or(Error::Campo("destinatario","Ingresa un correo electrónico válido."))?;
        let asunto=datos["asunto"].as_str().filter(|v|!v.trim().is_empty()&&v.chars().count()<=160&&!v.chars().any(char::is_control)).ok_or(Error::Campo("asunto","Ingresa un asunto de hasta 160 caracteres."))?;
        let mensaje=datos["mensaje"].as_str().filter(|v|!v.trim().is_empty()&&v.chars().count()<=5000&&!v.contains('\0')).ok_or(Error::Campo("mensaje","Ingresa un mensaje de hasta 5000 caracteres."))?;
        if !aceptado(&datos["confirmado"]){return Err(Error::Campo("confirmado","Confirma los datos antes de enviar el correo."));}
        if !app.correo.disponible(){return Err(Error::Estado(StatusCode::SERVICE_UNAVAILABLE));}
        app.correo.enviar(destinatario,asunto,mensaje).map_err(|_|Error::Estado(StatusCode::SERVICE_UNAVAILABLE))?;
        Ok(Json(json!({"enviado":true})).into_response())
    }).await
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

const INICIO: Enlace = Enlace {
    permiso: "configuracion.importaciones.index",
    titulo: "Configuración inicial",
    ruta: super::configuracion::RUTA,
};

#[derive(Clone)]
enum ConsultaVicky {
    Ayuda,
    Social(&'static str),
    Correo,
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
    PreparacionFiscal,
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
            Self::Ayuda | Self::Social(_) | Self::Estado | Self::Correo | Self::PreparacionFiscal => None,
        }
    }
}

fn reconocer(pregunta: &str, anterior: Option<&str>) -> ConsultaVicky {
    use ConsultaVicky::*;
    let texto: String = pregunta.to_lowercase().chars().map(|c| match c {
        'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' | 'ü' => 'u', 'ñ' => 'n',
        c if c.is_ascii_alphanumeric() => c,
        _ => ' ',
    }).collect();
    let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    match texto.as_str() {
        "hola" | "hola faustito" | "hola vicky" | "buenos dias" | "buenas tardes" | "buenas noches" => {
            return Social("¡Hola! Cuéntame qué estabas intentando hacer y lo revisamos paso a paso.");
        }
        "gracias" | "muchas gracias" | "gracias faustito" | "gracias vicky" | "gracias por la ayuda" => {
            return Social("Con gusto. Si surge otra duda, la revisamos juntos.");
        }
        "y ahora que hago" | "como lo resuelvo" | "como lo corrijo" | "por donde empiezo"
        | "que hago ahora" | "y que hago ahora" | "puedes volver a revisar" | "ya esta listo" => {
            return match anterior {
                Some("emision") => PreparacionFiscal,
                Some("contabilidad") => AsientosDescuadrados,
                _ => Social("Vamos paso a paso. ¿Estabas por emitir un comprobante, registrar una compra o revisar un asiento?"),
            };
        }
        _ => {}
    }
    let tiene = |palabras: &[&str]| palabras.iter().any(|palabra| texto.contains(palabra));
    let guia = tiene(&["como funciona", "como uso", "guia", "explica", "ejemplo"]);
    let consulta = tiene(&["cuanto", "cuantos", "total", "cuenta", "contar"]);
    let anio = tiene(&["ano", "anual"]);
    if tiene(&["correo","email"])&&tiene(&["redact","prepar","envi","compon","escrib"]) {return Correo;}
    if tiene(&["edita", "actualiza", "elimina", "borra", "envia", "crea"]) {
        return Ayuda;
    }
    if tiene(&["estado de vicky", "conexion de vicky"]) { return Estado; }
    if tiene(&["asiento"]) && tiene(&["descuadr", "no cuadr", "sin cuadr", "diferencia", "sin asiento", "trazabilidad", "inconsistente"]) { return AsientosDescuadrados; }
    if tiene(&["revisa", "falta", "listo", "preparad", "no puedo", "no me deja", "error", "problema", "vigente", "configur"])
        && tiene(&["factur", "retencion", "configuracion fiscal", "iva", "punto de emision", "firma electronica", "periodo contable"])
    { return PreparacionFiscal; }
    if tiene(&["registrar"]) { return Ayuda; }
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
        Ayuda => json!({"respuesta":"Todavía necesito un poco de contexto. Dime qué estabas haciendo y qué paso te detuvo. Por ejemplo, «No puedo emitir una retención» o «Mi asiento no cuadra».", "orientacion":true}),
        Social(texto) => json!({"respuesta":texto}),
        Estado => json!({"respuesta":format!("Vicky está abierta en el panel nativo de Rust. {}",configuracion.estado_core)}),
        Navegar(modulo) => enlace(&format!("Puedes abrir {} desde aquí.",modulo.titulo),modulo),
        Guia(..) | Correo => unreachable!(),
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
            let aplicada=crate::modulos::comercial::nota_debito::aplicada_sql(db,"com_documentos");
            let tipos = crate::modulos::comercial::tipos_neto_sql(tipo);
            let (total, cantidad): (i64,u64) = db.exec_first(format!("SELECT CAST(COALESCE(SUM(CASE WHEN tipo='notas-credito' THEN -CAST(total AS {entero}) ELSE CAST(total AS {entero}) END),0) AS {entero}),COUNT(*)
                FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo=? AND tipo IN ({tipos})
                AND anulado_at IS NULL AND fecha BETWEEN CAST(? AS DATE) AND CAST(? AS DATE) AND (tipo<>'notas-debito' OR {aplicada})"),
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
            let (hoy, _) = infraestructura::fecha(db)?;
            let control = super::contabilidad::control::diagnostico(db, empresa, &hoy)?;
            let (inconsistentes, sin_asiento) = (control.inconsistentes, control.sin_asiento);
            let mut texto = if inconsistentes == 0 && sin_asiento == 0 {
                format!("Al {hoy}, los asientos revisados cuadran y las operaciones del control tienen su asiento vinculado.")
            } else {
                format!("Al {hoy} hay {inconsistentes} asientos inconsistentes y {sin_asiento} operaciones por revisar sin asiento vinculado.")
            };
            if let Some(numero) = control.primer_numero {
                write!(texto, " En Asientos contables, empieza por el N.º {numero} y compara el documento de origen, las partidas y el total.").unwrap();
            }
            if sin_asiento > 0 {
                write!(texto, " Revisa {} en el control de operaciones del Libro diario. Comprueba con contabilidad la fecha de activación antes de registrar correcciones.",
                    control.grupos_pendientes.join(", ")).unwrap();
            }
            let mut resultado = enlace(&texto, ASIENTOS);
            resultado["tema"] = json!("contabilidad");
            resultado["control"] = json!({"inconsistentes":inconsistentes,"sin_asiento":sin_asiento});
            resultado
        }
        PreparacionFiscal => {
            let (hoy, _) = infraestructura::fecha(db)?;
            let sucursal = sesion.sucursal_disponible(db)?;
            let avisos = super::configuracion::guia::diagnostico_emision(db, empresa, sucursal, &hoy)?;
            let texto = if avisos.is_empty() {
                "La revisión básica de esta empresa está al día. Antes de emitir, comprueba también los datos del cliente o proveedor y del documento.".to_owned()
            } else {
                format!("Revisemos estos puntos para operar.\n\n- {}", avisos.join("\n- "))
            };
            let mut resultado = if sesion.cuenta.permiso(INICIO.permiso, "leer") {
                enlace(&texto, INICIO)
            } else {
                json!({"respuesta":texto})
            };
            resultado["tema"] = json!("emision");
            resultado["pendientes"] = json!(avisos);
            resultado
        }
    };
    Ok(datos)
}

fn saldo_proveedores(db: &mut Conexion, empresa: u64, sucursal: u64, fecha: &str) -> Result<i64, Error> {
    crate::modulos::comercial::cartera_proveedores::saldo_pendiente(db, empresa, sucursal, fecha)
        .map_err(|error| registrar_error_cartera("proveedores", error))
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

pub(super) fn widget<'a>(administrador: bool, rutas: impl Iterator<Item = &'a str> + Clone, preparacion: bool) -> String {
    let plantilla = include_str!("vicky.html");
    if preparacion {
        return plantilla.replace("__ATAJOS__", r#"<button type="button" data-vicky-question="Cómo configuro mi empresa"><i class="bi bi-list-check" aria-hidden="true"></i> Cómo configuro mi empresa</button>"#)
            .replace("__PRESENTACION__", "Te ayudo a encontrar los pasos para preparar tu empresa.");
    }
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
        if administrador || rutas.clone().any(|r| r == permiso || crate::modulos::panel::ruta_nativa(r) == Some(ruta)) {
            write!(atajos,r#"<button type="button" data-vicky-question="{}"><i class="bi bi-{icono}" aria-hidden="true"></i> {titulo}</button>"#,escapar(pregunta)).unwrap();
        }
    }
    atajos.push_str(r#"<button type="button" data-vicky-question="Estado de Vicky"><i class="bi bi-info-circle" aria-hidden="true"></i> Estado de Vicky</button>"#);
    plantilla.replace("__ATAJOS__", &atajos)
        .replace("__PRESENTACION__", "Consulta los datos de tu empresa o pide ayuda para encontrar un módulo.")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::{Json, extract::Request};

    #[test]
    fn separa_consultas_locales_de_las_guias_en_core() {
        assert!(matches!(reconocer("¿Cuánto debo en total?", None), ConsultaVicky::Cartera(false)));
        assert!(matches!(reconocer("¿Cuánto me deben?", None), ConsultaVicky::Cartera(true)));
        assert!(matches!(reconocer("¿Cuánto vendí este año?", None), ConsultaVicky::Comercial(true, true)));
        assert!(matches!(reconocer("Edita un paciente", None), ConsultaVicky::Ayuda));
        assert!(matches!(reconocer("¿Cómo funciona Contabilidad?", None), ConsultaVicky::Guia("accounting", _)));
        assert!(matches!(reconocer("¿Qué me falta para facturar?", None), ConsultaVicky::PreparacionFiscal));
        assert!(matches!(reconocer("Revisa operaciones sin asiento", None), ConsultaVicky::AsientosDescuadrados));
        assert!(matches!(reconocer("No puedo registrar una retención", None), ConsultaVicky::PreparacionFiscal));
        assert!(matches!(reconocer("Hola, Faustito", Some("emision")), ConsultaVicky::Social(_)));
        assert!(matches!(reconocer("¿Y ahora qué hago?", Some("emision")), ConsultaVicky::PreparacionFiscal));
        assert!(matches!(reconocer("¿Y ahora qué hago?", Some("contabilidad")), ConsultaVicky::AsientosDescuadrados));
        assert!(matches!(reconocer("¿Y ahora qué hago?", Some("otro")), ConsultaVicky::Social(_)));
        assert!(matches!(reconocer("¿Cuánto vendí este año?", Some("contabilidad")), ConsultaVicky::Comercial(true, true)));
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
        assert_eq!(Core::nuevo(&url, "a".repeat(40)).unwrap().preguntar(19,"accounting").await.unwrap().0,"Guía sintética de contabilidad");
        servidor.abort();
    }
}
