mod bancos;
pub(crate) mod datos;
pub(crate) mod gateway;
mod planes;
mod previsualizacion;
mod revision_payphone;
pub(crate) mod prueba;
pub(crate) mod transferencias;
mod vista;

pub(crate) use previsualizacion::{limitar_operacion, panel_previo};
pub(crate) use bancos::RUTA as RUTA_CUENTA_RECEPTORA;
pub(crate) const RUTA_PLANES: &str = "/registro/planes";
pub(crate) const ESTILOS_SUSCRIPCION: &str = r#"<link rel="stylesheet" href="/suscripcion-panel.css?v=pagos-en-dialogo">"#;

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};

use crate::{
    correo::MotivoVerificacion,
    nativo::{self, Estado},
    persistencia::Conexion,
};

pub(crate) const RUTA: &str = "/registro/empresas";
pub(crate) const RUTA_ALTA: &str = "/registro/nueva-empresa";
pub(crate) const RUTA_INGRESO: &str = "/registro/ingresar";
const RUTA_ACCESO_CUENTA: &str = "/registro/configurar-acceso";

#[derive(Debug)]
enum Error {
    Campo(&'static str),
    CampoEmpresa(&'static str, &'static str),
    Sesion,
    Prohibido,
    Limite,
    Servicio,
    Pasarela(gateway::Error),
}
impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Servicio
    }
}
impl From<gateway::Error> for Error {
    fn from(e: gateway::Error) -> Self {
        Self::Pasarela(e)
    }
}

impl Error {
    fn mensaje(&self) -> &'static str {
        match self {
            Self::Campo(m) | Self::CampoEmpresa(_, m) => m,
            Self::Sesion => "Inicia sesión para continuar.",
            Self::Prohibido => "No tienes acceso a esta operación.",
            Self::Limite => "Espera un momento antes de intentarlo nuevamente.",
            Self::Servicio => "No se pudo completar la operación. Vuelve a intentar.",
            Self::Pasarela(gateway::Error::Configuracion) => {
                "El servicio de pagos todavía no está configurado."
            }
            Self::Pasarela(gateway::Error::Ambiente) => {
                "El ambiente de la pasarela cambió. Consulta el intento original antes de volver a pagar."
            }
            Self::Pasarela(gateway::Error::Dominio) => {
                "El dominio configurado en Aitrol no coincide con el dominio de cobro de la pasarela."
            }
            Self::Pasarela(gateway::Error::Frecuencia) => {
                "La frecuencia de cobro de PayPhone no coincide con tu plan. Puedes pagar por transferencia si está disponible o pedir al administrador que revise la configuración de la pasarela."
            }
            Self::Pasarela(gateway::Error::Inconsistente) => {
                "La respuesta de la pasarela no corresponde a tu pedido. El pago requiere revisión."
            }
            Self::Pasarela(gateway::Error::Servicio) => {
                "No pudimos obtener el estado de PayPhone. Consulta el mismo intento antes de volver a pagar."
            }
        }
    }
    fn respuesta(&self, idioma: &str) -> Response {
        (self.estado(), vista::aviso(idioma, self.mensaje())).into_response()
    }

    fn estado(&self) -> StatusCode {
        match self {
            Self::Campo(_) | Self::CampoEmpresa(..) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Sesion => StatusCode::UNAUTHORIZED,
            Self::Prohibido => StatusCode::FORBIDDEN,
            Self::Limite => StatusCode::TOO_MANY_REQUESTS,
            Self::Servicio | Self::Pasarela(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

pub(crate) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/registro", get(registro))
        .route("/registro/codigo", post(solicitar_codigo))
        .route("/registro/confirmar", post(confirmar_codigo))
        .route(RUTA, get(panel).post(nueva_empresa))
        .route(RUTA_ALTA, get(formulario_empresa))
        .route(RUTA_ACCESO_CUENTA, get(formulario_acceso_cuenta).post(guardar_acceso_cuenta))
        .route(
            RUTA_INGRESO,
            get(nativo::mostrar_ingreso_empresa).post(nativo::ingresar_empresa),
        )
        .route(
            "/registro/completar/{id}",
            get(formulario_final).post(completar),
        )
        .route("/registro/consultar-ruc", post(consultar_ruc))
        .route("/registro/empresas/cambiar", post(cambiar))
        .route("/registro/empresas/{id}/renovar", post(renovar))
        .route("/registro/pagos/{id}/iniciar", post(iniciar_pago))
        .route("/registro/pagos/{id}/consultar", post(consultar_pago))
        .route("/registro/pagos/{id}/reintentar", post(reintentar_pago))
        .route("/registro/pagos/{id}/cambiar-plan", post(cambiar_plan))
        .route("/registro/resultado", get(resultado))
        .merge(bancos::rutas())
        .merge(transferencias::rutas())
        .merge(revision_payphone::rutas())
        .route(RUTA_PLANES, get(planes).post(guardar_plan))
        .route("/registro/planes/comprobar-payphone", post(comprobar_payphone))
}

fn host(estado: &Estado, h: &HeaderMap) -> Result<(), Response> {
    if nativo::host_valido(estado, h) {
        Ok(())
    } else {
        Err(StatusCode::BAD_REQUEST.into_response())
    }
}
fn origen(estado: &Estado, h: &HeaderMap) -> Result<(), Response> {
    host(estado, h)?;
    if nativo::origen_valido(estado, h) {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN.into_response())
    }
}

fn redirigir() -> Response {
    Redirect::to(RUTA).into_response()
}

async fn registro(State(estado): State<Estado>, h: HeaderMap) -> Response {
    if let Err(r) = host(&estado, &h) {
        return r;
    }
    if nativo::id_sesion(&estado, &h).is_some() {
        return Redirect::to(RUTA_ALTA).into_response();
    }
    let idioma = nativo::idioma(&estado, &h);
    let habilitado = if estado.correo.disponible() && !estado.registro.disponible() {
        let base = estado.base.clone();
        match tokio::task::spawn_blocking(move || {
            bancos::vigente(&mut Conexion::abrir(base)?).map(|banco| banco.is_some())
        }).await {
            Ok(Ok(disponible)) => disponible,
            _ => return Error::Servicio.respuesta(idioma),
        }
    } else {
        estado.correo.disponible() && estado.registro.disponible()
    };
    vista::registro(idioma, habilitado).into_response()
}

async fn solicitar_codigo(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let idioma = nativo::idioma(&estado, &h);
    let usuario = nativo::id_sesion(&estado, &h);
    if !estado.correo.disponible() {
        return Error::Servicio.respuesta(idioma);
    }
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return Error::Limite.respuesta(idioma);
    };
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let agregar_empresa = usuario.is_some() && d.get("agregar_empresa").is_some_and(|v| v == "1");
    let motivo = match (usuario.is_some(), agregar_empresa) {
        (false, _) => MotivoVerificacion::Registro,
        (true, true) => MotivoVerificacion::NuevaEmpresa,
        (true, false) => MotivoVerificacion::MisEmpresas,
    };
    let origen_publico = estado.origen_publico().to_owned();
    let base = estado.base.clone();
    let correo = estado.correo.clone();
    let payphone = estado.registro.disponible();
    let r = tokio::task::spawn_blocking(move || -> Result<_, Error> {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        if !payphone && bancos::vigente(&mut db)?.is_none() {
            return Err(Error::Servicio);
        }
        let desafio = datos::solicitar(&mut db, usuario, &d)?;
        if let Some(codigo) = &desafio.codigo {
            correo
                .enviar_verificacion(&desafio.correo, codigo, motivo, &origen_publico)
                .map_err(|_| {
                    Error::Campo(
                        "No pudimos enviar el correo. Espera un minuto y vuelve a intentar.",
                    )
                })?;
        }
        Ok(desafio)
    })
    .await;
    match r {
        Ok(Ok(d)) => vista::codigo(
            idioma,
            &d.id,
            &d.correo,
            usuario.is_some(),
            agregar_empresa,
            "",
        )
        .into_response(),
        Ok(Err(e)) => e.respuesta(idioma),
        Err(_) => Error::Servicio.respuesta(idioma),
    }
}

async fn confirmar_codigo(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let idioma = nativo::idioma(&estado, &h);
    let usuario = nativo::id_sesion(&estado, &h);
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return Error::Limite.respuesta(idioma);
    };
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let desafio = d.get("desafio").cloned().unwrap_or_default();
    let codigo = d.get("codigo").cloned().unwrap_or_default();
    let correo = d.get("email").cloned().unwrap_or_default();
    let agregar_empresa = usuario.is_some() && d.get("agregar_empresa").is_some_and(|v| v == "1");
    let base = estado.base.clone();
    let id_desafio = desafio.clone();
    let r = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        datos::confirmar(&mut db, usuario, &id_desafio, &codigo)
    })
    .await;
    match r {
        Ok(Ok(Some(id))) => {
            let mut respuesta = nativo::emitir_sesion(&estado, &h, id, false);
            if respuesta.status().is_redirection() {
                respuesta.headers_mut().insert(
                    axum::http::header::LOCATION,
                    axum::http::HeaderValue::from_static(if agregar_empresa {
                        RUTA_ALTA
                    } else if usuario.is_some() {
                        RUTA
                    } else {
                        "/"
                    }),
                );
            }
            respuesta
        }
        Ok(Ok(None)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            vista::codigo(
                idioma,
                &desafio,
                &correo,
                usuario.is_some(),
                agregar_empresa,
                "Código incorrecto, vencido o sin intentos disponibles.",
            ),
        )
            .into_response(),
        Ok(Err(e)) => e.respuesta(idioma),
        Err(_) => Error::Servicio.respuesta(idioma),
    }
}

async fn panel(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, false, |db, c, estado, idioma| {
        let banco = bancos::vigente(db)?.is_some();
        if !c.verificada {
            return Ok(vista::vincular(
                idioma,
                c,
                estado.correo.disponible() && (estado.registro.disponible() || banco),
                false,
            )
            .into_response());
        }
        if c.empresa.is_none() && !c.global {
            return Ok(Redirect::to("/").into_response());
        }
        let empresas = datos::empresas(db, c)?;
        let planes = datos::planes(db)?;
        let pagos = datos::historial(db, c)?;
        Ok(vista::panel(
            idioma,
            c,
            &empresas,
            &planes,
            &pagos,
            estado.registro.disponible(),
            estado.registro.modo(),
            banco,
        )
        .into_response())
    })
    .await
}

async fn formulario_empresa(State(estado): State<Estado>, h: HeaderMap) -> Response {
    if let Err(r) = host(&estado, &h) {
        return r;
    }
    if nativo::id_sesion(&estado, &h).is_none() {
        return Redirect::to("/registro").into_response();
    }
    atender(estado, h, false, |db, c, estado, idioma| {
        if c.global {
            return Ok(Redirect::to("/").into_response());
        }
        let banco = bancos::vigente(db)?.is_some();
        if !c.verificada {
            return Ok(vista::vincular(
                idioma,
                c,
                estado.correo.disponible() && (estado.registro.disponible() || banco),
                true,
            )
            .into_response());
        }
        if matches!(datos::acceso_limitado(db, c.usuario)?, Some(datos::AccesoLimitado::Alta)) {
            return Ok(Redirect::to("/").into_response());
        }
        let empresas = datos::empresas(db, c)?;
        if let Some(id) = empresas.iter().find_map(|e| e.pagado) {
            return Ok(Redirect::to(&format!("/registro/completar/{id}")).into_response());
        }
        if let Some(id) = empresas
            .iter()
            .filter(|e| e.empresa.is_none())
            .find_map(|e| e.pendiente.or(e.orden_cerrada))
        {
            return Ok(vista::pago_pendiente(idioma, &datos::pago(db, c, id)?, banco, &datos::planes(db)?).into_response());
        }
        if !estado.registro.disponible() {
            if banco {
                return Ok(Redirect::to("/registro/transferencia").into_response());
            }
            return Err(Error::Pasarela(gateway::Error::Configuracion));
        }
        let planes = datos::planes(db)?;
        Ok(vista::contratar(idioma, c, &planes, estado.registro.modo(), banco).into_response())
    })
    .await
}

async fn formulario_final(
    State(estado): State<Estado>,
    h: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    atender(estado, h, true, move |db, c, _, idioma| {
        let p = datos::pago(db, c, id)?;
        if p.estado == "aplicado" {
            return Ok(despues_del_alta(c));
        }
        if !registro_empresa_permitido(db, &p)? {
            return Err(Error::Campo("Confirma el pago para continuar."));
        }
        let datos = HashMap::new();
        Ok(vista::completar(idioma, c, &p, &datos, None).into_response())
    })
    .await
}

async fn completar(
    State(estado): State<Estado>,
    h: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let cabeceras = h.clone();
    atender(estado, h, true, move |db, c, estado, idioma| {
        let p = datos::pago(db, c, id)?;
        if p.estado == "aplicado" {
            return Ok(despues_del_alta(c));
        }
        if !registro_empresa_permitido(db, &p)? {
            return Err(Error::Campo("Confirma el pago para continuar."));
        }
        match datos::completar_empresa(db, c, id, &d) {
            Ok(usuario) => {
                let cuenta = datos::cuenta(db, usuario)?;
                let mut respuesta = nativo::emitir_sesion(estado, &cabeceras, usuario, false);
                if cuenta.puede_configurar_acceso() && respuesta.status().is_redirection() {
                    respuesta.headers_mut().insert(
                        axum::http::header::LOCATION,
                        axum::http::HeaderValue::from_static(RUTA_ACCESO_CUENTA),
                    );
                }
                Ok(respuesta)
            }
            Err(e @ (Error::Campo(_) | Error::CampoEmpresa(..))) => {
                let campo = match e {
                    Error::CampoEmpresa(clave, _) => clave,
                    _ => "",
                };
                Ok((
                    e.estado(),
                    vista::completar(idioma, c, &p, &d, Some((campo, e.mensaje()))),
                )
                    .into_response())
            }
            Err(e) => Err(e),
        }
    })
    .await
}

fn despues_del_alta(c: &datos::Cuenta) -> Response {
    if c.puede_configurar_acceso() {
        Redirect::to(RUTA_ACCESO_CUENTA).into_response()
    } else {
        redirigir()
    }
}

async fn formulario_acceso_cuenta(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, true, |_, c, _, idioma| {
        if !c.puede_configurar_acceso() {
            return Ok(Redirect::to("/").into_response());
        }
        Ok(vista::configurar_acceso(idioma, c, "", None).into_response())
    }).await
}

async fn guardar_acceso_cuenta(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    atender(estado, h, true, move |db, c, _, idioma| {
        if !c.puede_configurar_acceso() {
            return Ok(Redirect::to("/").into_response());
        }
        match datos::configurar_acceso(db, c, &d) {
            Ok(()) => Ok(Redirect::to("/").into_response()),
            Err(Error::Campo(m)) => Ok((StatusCode::UNPROCESSABLE_ENTITY, vista::configurar_acceso(
                idioma, c, d.get("nombre_titular").map_or("", String::as_str), Some(m),
            )).into_response()),
            Err(e) => Err(e),
        }
    }).await
}

fn registro_empresa_permitido(db: &mut Conexion, pago: &datos::Pago) -> Result<bool, Error> {
    if pago.estado == "pagado" && matches!(pago.modo.as_str(), "live" | "transfer") {
        return Ok(true);
    }
    Ok(pago.modo == "transfer" && pago.estado == "transferencia"
        && pago.prueba_hasta.unwrap_or(0) > datos::ahora(db)?)
}

async fn consultar_ruc(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    atender(estado, h, true, move |db, _, estado, _| {
        let ruc = d
            .get("ruc")
            .and_then(|s| crate::catastro_sri::ruc_consulta(s))
            .ok_or(Error::Campo("Ingresa una cédula o RUC válido."))?;
        let datos = crate::catastro_sri::consultar_alta(
            db,
            &crate::catastro_sri::directorio(&estado.raiz_proyecto),
            &ruc,
        )
        .map_err(|_| Error::Servicio)?;
        Ok(Json(datos).into_response())
    })
    .await
}

async fn nueva_empresa(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        estado.registro.verificar_integracion()?;
        let id = datos::solicitar_compra(db, c, &d, estado.registro.modo())?;
        Ok(procesar_pago(db, c, estado, id, true)?.responder(idioma, true, json))
    })
    .await
}

async fn renovar(
    State(estado): State<Estado>,
    h: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        estado.registro.verificar_integracion()?;
        let pago = datos::renovar(
            db,
            c,
            id,
            d.get("plan").map_or("", String::as_str),
            estado.registro.modo(),
        )?;
        Ok(procesar_pago(db, c, estado, pago, true)?.responder(idioma, true, json))
    })
    .await
}

async fn iniciar_pago(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        Ok(procesar_pago(db, c, estado, id, true)?.responder(idioma, true, json))
    })
    .await
}

async fn consultar_pago(
    State(estado): State<Estado>,
    h: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        Ok(procesar_pago(db, c, estado, id, false)?.responder(idioma, false, json))
    })
    .await
}

async fn reintentar_pago(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        let anterior = procesar_pago(db, c, estado, id, false)?;
        if !matches!(anterior.pago.estado.as_str(), "canceled" | "rejected" | "cerrado_revision" | "vencido")
        {
            return Ok(anterior.responder(idioma, true, json));
        }
        if anterior.pago.modo != estado.registro.modo() {
            return Err(Error::Pasarela(gateway::Error::Ambiente));
        }
        estado.registro.verificar_integracion()?;
        let nuevo = datos::nuevo_intento_payphone(db, c, &anterior.pago)?;
        Ok(procesar_pago(db, c, estado, nuevo, true)?.responder(idioma, true, json))
    })
    .await
}

async fn cambiar_plan(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let formulario = match nativo::datos_web(req).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, idioma| {
        let destino = if formulario.get("destino").is_some_and(|v| v == "panel") { "/" } else { RUTA };
        let cambiado = || if json {
            Json(serde_json::json!({"siguiente": {"url": destino}})).into_response()
        } else {
            Redirect::to(destino).into_response()
        };
        let elegido = formulario.get("plan").map_or("", String::as_str);
        let pago = datos::pago(db, c, id)?;
        if datos::cambiar_plan(db, c, &pago, elegido, false)? {
            return Ok(cambiado());
        }
        let anterior = procesar_pago(db, c, estado, id, false)?;
        if matches!(anterior.pago.estado.as_str(), "pagado" | "aplicado") {
            return Ok(anterior.responder(idioma, false, json));
        }
        if datos::cambiar_plan(db, c, &anterior.pago, elegido, true)? {
            return Ok(cambiado());
        }
        let (titulo, mensaje) = if anterior.pago.vencido_por_revisar() {
            (vista::PAGO_VENCIDO, vista::mensaje_vencido(&anterior.pago))
        } else {
            (vista::PLAN_PAGO_ABIERTO, vista::PLAN_PAGO_PENDIENTE)
        };
        if json {
            return Ok((StatusCode::CONFLICT, Json(serde_json::json!({
                "titulo": titulo,
                "message": mensaje,
            }))).into_response());
        }
        Ok((StatusCode::CONFLICT, vista::plan_con_pago_en_curso(destino, titulo, mensaje)).into_response())
    }).await
}

struct ResultadoPago {
    pago: datos::Pago,
    enlace: Option<String>,
}

impl ResultadoPago {
    fn responder(self, idioma: &str, iniciar: bool, json: bool) -> Response {
        let estado = self.pago.estado.as_str();
        let reintentar = self.enlace.is_none()
            && matches!(estado, "rejected" | "canceled" | "cerrado_revision" | "vencido");
        let siguiente = match estado {
            "pagado" => Some((format!("/registro/completar/{}", self.pago.id), "Completar registro")),
            "aplicado" => Some((RUTA.into(), "Abrir Mis empresas")),
            "canceled" | "rejected" => Some((RUTA.into(), "Ver Mis empresas")),
            _ => None,
        };
        let mensaje = match estado {
            "pagado" => "Pago confirmado. Ya puedes completar el registro.",
            "aplicado" => "Pago confirmado. La suscripción está activa.",
            "prueba" => "Pago de prueba confirmado.",
            "rejected" => "PayPhone rechazó este intento.",
            "canceled" => "PayPhone confirmó la cancelación de este intento.",
            "cerrado_revision" => "La revisión confirmó el cierre sin cobro. Puedes generar otro enlace o elegir transferencia.",
            "vencido" => vista::PAGO_VENCIDO_SIN_COBRO,
            "cobro_en_revision" => "PayPhone informó un cobro después del cierre. Contacta al administrador para conciliarlo.",
            "vencido_revision" | "vencido_transferible" => vista::mensaje_vencido(&self.pago),
            "vencido_transferencia" => "El enlace venció y elegiste pagar por transferencia o depósito.",
            "cambiado_transferencia" => "Elegiste pagar por transferencia o depósito. Consulta la orden bancaria en Mis empresas.",
            "review" => "El pago requiere revisión. Comprueba esta orden antes de volver a pagar.",
            "pending" if self.enlace.is_none() =>
                "El enlace de pago ya no está disponible. Si PayPhone mantiene la orden pendiente, pide al administrador que la revise.",
            "pending" => "El pago sigue pendiente de confirmación.",
            "preparing" => "La pasarela está preparando el pago. Comprueba esta orden en unos segundos.",
            "created" if self.enlace.is_some() => "La orden está lista para pagar en PayPhone.",
            _ => "La orden todavía no tiene un enlace de pago disponible.",
        };
        let en_revision = self.pago.vencido_por_revisar() || matches!(estado, "pending" | "review");
        let puede_preparar = self.enlace.is_some() || !en_revision;
        if json {
            return Json(serde_json::json!({
                "estado": estado,
                "mensaje": mensaje,
                "confirmado": self.pago.modo == "live" && matches!(estado, "pagado" | "aplicado"),
                "seguimiento": self.pago.admite_seguimiento(),
                "vencido_por_revisar": self.pago.vencido_por_revisar(),
                "enlace": iniciar.then_some(self.enlace).flatten(),
                "siguiente": siguiente.map(|(url, etiqueta)| serde_json::json!({ "url": url, "etiqueta": etiqueta })),
                "contenido": vista::contenido_pago_payphone(&self.pago, puede_preparar, reintentar),
            })).into_response();
        }
        if self.enlace.is_none() && (reintentar || en_revision || matches!(estado, "vencido_transferencia" | "cambiado_transferencia")) {
            return vista::aviso_revision_pago(idioma, &self.pago, mensaje, reintentar).into_response();
        }
        if let Some((ruta, _)) = siguiente {
            return Redirect::to(&ruta).into_response();
        }
        if iniciar {
            if let Some(url) = self.enlace {
                return vista::abrir_payphone(idioma, &url).into_response();
            }
            return vista::aviso(idioma, mensaje).into_response();
        }
        redirigir()
    }
}

fn procesar_pago(
    db: &mut Conexion,
    c: &datos::Cuenta,
    estado: &Estado,
    id: u64,
    iniciar: bool,
) -> Result<ResultadoPago, Error> {
    let mut pago = datos::reservar_consulta(db, c, id)?;
    if pago.modo == "transfer" {
        return Err(Error::Campo("Consulta esta transferencia desde Mis empresas."));
    }
    let mut enlace = None;
    if !matches!(pago.estado.as_str(), "pagado" | "aplicado" | "prueba" | "rejected" | "canceled" | "cobro_en_revision")
        && let Some(remoto) = estado.registro.consultar(&pago, iniciar && !pago.vencido_por_revisar()
            && !matches!(pago.estado.as_str(), "cerrado_revision" | "vencido" | "vencido_transferencia" | "cambiado_transferencia"))?
    {
        datos::aplicar(db, c, &pago, &remoto)?;
        pago = datos::pago(db, c, id)?;
        if pago.estado == remoto.estado {
            enlace = remoto.url;
        }
    }
    Ok(ResultadoPago { pago, enlace })
}

async fn resultado(
    State(estado): State<Estado>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = host(&estado, &h) {
        return r;
    }
    if nativo::id_sesion(&estado, &h).is_none() {
        return vista::retorno(
            nativo::idioma(&estado, &h),
            q.get("reference").map(String::as_str),
        )
        .into_response();
    }
    let referencia = q
        .get("reference")
        .filter(|r| r.len() == 64 && r.bytes().all(|b| b.is_ascii_hexdigit()))
        .cloned();
    let Some(referencia) = referencia else {
        return redirigir();
    };
    atender(estado, h, true, move |db, c, estado, idioma| {
        let p = datos::pago_referencia(db, c, &referencia)?;
        Ok(procesar_pago(db, c, estado, p.id, false)?.responder(idioma, false, false))
    })
    .await
}

async fn cambiar(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Some(empresa) = d
        .get("id_empresa")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0 && *v <= i64::MAX as u64)
    else {
        return Error::Campo("Selecciona una empresa.").respuesta(nativo::idioma(&estado, &h));
    };
    let cabeceras = h.clone();
    atender(estado, h, true, move |db, c, estado, _| {
        let id = datos::cambiar(db, c, empresa)?;
        Ok(nativo::emitir_sesion(estado, &cabeceras, id, false))
    })
    .await
}

async fn planes(
    State(estado): State<Estado>,
    h: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, h, false, move |db, c, estado, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        let planes = datos::planes(db)?;
        if let Some(codigo) = filtros.get("editar") {
            let plan = if codigo == "nuevo" {
                None
            } else {
                Some(planes.iter().find(|p| p.codigo == *codigo)
                    .ok_or(Error::Campo("Ese plan ya no está disponible."))?)
            };
            return Ok(vista::editar_plan(plan, &planes::catalogo(db)?).into_response());
        }
        Ok(vista::planes(
            estado.origen_publico(),
            &planes,
            estado.correo.disponible(),
            estado.registro.disponible(),
            estado.registro.modo(),
            bancos::vigente(db)?.is_some(),
            None,
        )
        .into_response())
    })
    .await
}

async fn comprobar_payphone(State(estado): State<Estado>, h: HeaderMap) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    atender(estado, h, false, |db, c, estado, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        let _permiso = estado.verificaciones.clone().try_acquire_owned().map_err(|_| Error::Limite)?;
        let estado_conexion = match estado.registro.comprobar_conexion() {
            Ok(true) if estado.registro.modo() == "live" =>
                ("success", "La pasarela aceptó la conexión en producción y reporta el retorno configurado. Falta validar una transacción real en PayPhone."),
            Ok(false) if estado.registro.modo() == "live" =>
                ("warning", "La pasarela aceptó la conexión en producción. El retorno a Aitrol sigue pendiente de configurar."),
            Ok(_) => ("warning", "La conexión funciona en pruebas. Para cobrar, habilita el ambiente de producción."),
            Err(gateway::Error::Ambiente) => ("warning", "El ambiente, proveedor o moneda de la pasarela no coincide con la configuración."),
            Err(gateway::Error::Dominio) =>
                ("danger", "AITROL_PASARELA_URL debe coincidir con BASE_URL de la pasarela."),
            Err(_) => ("danger", "La pasarela no aceptó la conexión. Revisa la URL, el token del servidor y la conectividad."),
        };
        Ok(vista::planes(
            estado.origen_publico(), &datos::planes(db)?, estado.correo.disponible(),
            estado.registro.disponible(), estado.registro.modo(),
            bancos::vigente(db)?.is_some(), Some(estado_conexion),
        ).into_response())
    }).await
}

async fn guardar_plan(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    atender(estado, h, false, move |db, c, _, _| {
        datos::guardar_plan(db, c.usuario, &d)?;
        Ok(Redirect::to(RUTA_PLANES).into_response())
    })
    .await
}

async fn atender(
    estado: Estado,
    h: HeaderMap,
    verificada: bool,
    f: impl FnOnce(&mut Conexion, &datos::Cuenta, &Estado, &str) -> Result<Response, Error>
    + Send
    + 'static,
) -> Response {
    if let Err(r) = host(&estado, &h) {
        return r;
    }
    let json = nativo::espera_json(&h);
    let Some(usuario) = nativo::id_sesion(&estado, &h) else {
        if json {
            let error = Error::Sesion;
            return nativo::error_json(error.estado(), "registro", error.mensaje());
        }
        return Redirect::to("/login").into_response();
    };
    let idioma = nativo::idioma(&estado, &h);
    let r = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base.clone())?;
        let cuenta = datos::cuenta(&mut db, usuario)?;
        if verificada && !cuenta.verificada {
            return Err(Error::Prohibido);
        }
        f(&mut db, &cuenta, &estado, idioma)
    })
    .await;
    let error = match r {
        Ok(Ok(r)) => return r,
        Ok(Err(e)) => e,
        Err(_) => Error::Servicio,
    };
    if json {
        nativo::error_json(error.estado(), "registro", error.mensaje())
    } else {
        error.respuesta(idioma)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::persistencia::Consulta;
    use serde_json::{Value, json};

    fn pasarela() -> gateway::Configuracion {
        gateway::Configuracion::leer(|k| match k {
            "AITROL_PASARELA_URL" => "https://registro.example.invalid".into(),
            "AITROL_PASARELA_TOKEN" => "prueba-token".into(),
            "AITROL_PASARELA_MODO" => "live".into(),
            _ => String::new(),
        })
    }

    fn respuesta(p: &datos::Pago, id: &str, estado: &str, tx: u64) -> Value {
        json!({"id":id,"reference":p.referencia,"provider":"payphone","currency":"USD","mode":p.modo,
            "demo":p.modo!="live","amount":p.monto,"amountWithTax":p.gravado,"tax":p.impuesto,
            "status":estado,"transactionId":tx,"confirmed_at":"2026-12-23T00:00:00Z",
            "payment_url":if estado=="created" {Some(format!("https://registro.example.invalid/pay/{id}"))} else {None}})
    }

    #[tokio::test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable con revisión 146"]
    async fn el_enlace_agrega_empresa_con_la_cuenta_existente() {
        use axum::{
            body::{Body, to_bytes},
            http::{HeaderValue, header},
        };
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::sync::{Arc, Mutex};

        let perfil =
            std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut estado = nativo::pruebas::estado_prueba();
        estado.base = nativo::configurar_base(&valores).unwrap();
        estado.registro = pasarela();
        let mut db = Conexion::abrir(estado.base.clone()).unwrap();
        let mut nonce = [0_u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let nonce = u64::from_le_bytes(nonce);
        let correo = format!("alta-existente-{nonce:x}@example.invalid");
        let ruc = format!("99{:011}", nonce % 100_000_000_000);
        let empresa = crate::modulos::empresas::insertar_id(
            &mut db,
            "INSERT INTO erp_empresas(ruc,razon_social) VALUES (?,'Empresa original')",
            (ruc,),
        )
        .unwrap();
        let clave = "ClaveEmpresa2026!";
        let hash = bcrypt::hash_with_result(clave, 4)
            .unwrap()
            .format_for_version(bcrypt::Version::TwoY);
        let usuario = crate::modulos::empresas::insertar_id(&mut db, "INSERT INTO users(name,email,password,id_empresa,activo,debe_cambiar_clave) VALUES ('Titular existente',?,?,?,TRUE,FALSE)", (&correo, hash, empresa)).unwrap();
        let mensajes = Arc::new(Mutex::new(Vec::<u8>::new()));
        let recibidos = mensajes.clone();
        estado.correo = crate::correo::Configuracion::simulado(
            "notificaciones@example.invalid",
            move |mensaje| {
                *recibidos.lock().unwrap() = mensaje.to_vec();
            },
        );

        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8083"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8083"),
        );
        let form = |cuerpo: String| {
            Request::builder()
                .method("POST")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(cuerpo))
                .unwrap()
        };
        let acceso = nativo::ingresar_empresa(
            State(estado.clone()),
            h.clone(),
            form(format!(
                "email={}&password={}",
                crate::correo::codificar(&correo),
                crate::correo::codificar(clave)
            )),
        )
        .await;
        assert_eq!(acceso.headers()[header::LOCATION], RUTA_ALTA);
        let cookie = acceso.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        h.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        assert_eq!(nativo::id_sesion(&estado, &h), Some(usuario));
        assert_eq!(
            registro(State(estado.clone()), h.clone()).await.headers()[header::LOCATION],
            RUTA_ALTA
        );
        let verifica = formulario_empresa(State(estado.clone()), h.clone()).await;
        assert_eq!(verifica.status(), StatusCode::OK);
        let html = String::from_utf8(
            to_bytes(verifica.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains(&correo) && html.contains("name=\"agregar_empresa\""));
        let enviado = solicitar_codigo(
            State(estado.clone()),
            h.clone(),
            form("agregar_empresa=1&email=ajeno%40example.invalid".into()),
        )
        .await;
        assert_eq!(enviado.status(), StatusCode::OK);
        let mensaje = String::from_utf8(mensajes.lock().unwrap().clone()).unwrap();
        assert!(mensaje.contains(&format!("To: {correo}\r\n")));
        let parte = mensaje.split("--aitrol-verificacion\r\n").nth(1).unwrap();
        let plano = STANDARD
            .decode(
                parte
                    .split_once("\r\n\r\n")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .collect::<String>(),
            )
            .unwrap();
        let plano = String::from_utf8(plano).unwrap();
        let codigo = plano
            .split_whitespace()
            .map(|p| p.trim_end_matches('.'))
            .find(|p| p.len() == 6 && p.bytes().all(|b| b.is_ascii_digit()))
            .unwrap();
        let desafio = db
            .exec_first::<String, _>(
                "SELECT desafio FROM saas_verificaciones WHERE id_usuario=?",
                (usuario,),
            )
            .unwrap()
            .unwrap();
        let confirmado = confirmar_codigo(
            State(estado.clone()),
            h,
            form(format!(
                "agregar_empresa=1&desafio={desafio}&codigo={codigo}"
            )),
        )
        .await;
        assert_eq!(confirmado.headers()[header::LOCATION], RUTA_ALTA);
        let cuenta = datos::cuenta(&mut db, usuario).unwrap();
        assert_eq!(
            (cuenta.id, cuenta.empresa, cuenta.verificada),
            (usuario, Some(empresa), true)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM users WHERE email=?", (&correo,))
                .unwrap(),
            Some(1)
        );
        db.exec_drop("DELETE FROM saas_cuentas WHERE id_usuario=?", (usuario,))
            .unwrap();
        db.exec_drop("DELETE FROM users WHERE id=?", (usuario,))
            .unwrap();
        db.exec_drop("DELETE FROM erp_empresas WHERE id=?", (empresa,))
            .unwrap();
    }

    #[test]
    fn pasarela_exige_coincidencia_de_orden_y_ambiente() {
        let mut config = pasarela();
        config.simulador = Some(std::sync::Arc::new(|metodo, ruta, _| {
            assert_eq!((metodo, ruta), ("GET", "/api/v1/integration"));
            (200, json!({"mode":"live","provider":"payphone","currency":"USD","demo":false,
                "mode_matches":true,"response_url":"https://otra.example.invalid/return"}))
        }));
        assert_eq!(config.verificar_integracion(), Err(gateway::Error::Dominio));
        let p = datos::Pago {
            id: 1,
            solicitud: 1,
            codigo_plan: "mensual".into(),
            referencia: "referencia".into(),
            monto: 1000,
            gravado: 0,
            impuesto: 0,
            correo: "prueba@example.invalid".into(),
            modo: "live".into(),
            id_pago: None,
            estado: "pendiente".into(),
            meses: 1,
            ruc: "1790000000001".into(),
            condiciones: Default::default(),
            prueba_hasta: None,
        };
        let id = "0123456789abcdef0123456789abcdef";
        let correcta = respuesta(&p, id, "paid", 123);
        assert!(config.comprobar(&p, &correcta).is_ok());
        for (campo, valor) in [
            ("amount", json!(999)),
            ("mode", json!("test")),
            ("transactionId", Value::Null),
            ("reference", json!("otra")),
            ("payment_url", json!("https://otro.example.invalid/pago")),
        ] {
            let mut alterada = correcta.clone();
            alterada[campo] = valor;
            assert!(config.comprobar(&p, &alterada).is_err());
        }
        let creada = respuesta(&p, id, "created", 0);
        config.simulador = Some(std::sync::Arc::new(move |metodo, ruta, cuerpo| {
            if metodo == "GET" && ruta.contains("/reference/") {
                return (404, json!({}));
            }
            assert_eq!(metodo, "POST");
            assert_eq!(ruta, "/api/v1/payments");
            assert_eq!(cuerpo.unwrap(), &json!({
                "reference": "referencia", "amount": 1000, "amountWithTax": 0, "tax": 0,
                "currency": "USD", "description": "Plan Aitrol (mensual)", "payment_method": "redirect",
                "prefill_customer": true, "customer": {"email": "prueba@example.invalid", "document": "1790000000001"},
                "billing": {"tipo_documento": "04"}, "metadata": {"registro_id": 1},
            }));
            (202, creada.clone())
        }));
        assert_eq!(
            config.consultar(&p, true).unwrap().unwrap().estado,
            "created"
        );
    }

    #[test]
    fn pago_del_registro_protege_la_frecuencia_anual_y_valida_la_url_del_checkout() {
        let mut config = pasarela();
        let pago = datos::Pago {
            id: 10,
            solicitud: 3,
            codigo_plan: "anual".into(),
            referencia: "registro-anual".into(),
            monto: 11500,
            gravado: 10000,
            impuesto: 1500,
            correo: "cliente@example.invalid".into(),
            modo: "live".into(),
            id_pago: None,
            estado: "created".into(),
            meses: 12,
            ruc: "0123456782".into(),
            condiciones: Default::default(),
            prueba_hasta: None,
        };
        let id = "0123456789abcdef0123456789abcdef";
        let creada = respuesta(&pago, id, "created", 0);
        for mensual_por_defecto in [true, false] {
            let creada = creada.clone();
            config.simulador = Some(std::sync::Arc::new(move |metodo, ruta, cuerpo| match (metodo, ruta) {
                ("GET", "/api/v1/payments/reference/registro-anual") => (404, json!({})),
                ("GET", "/api/v1/integration") => (200, json!({
                    "mode": "live", "mode_matches": true, "provider": "payphone", "currency": "USD",
                    "demo": false, "response_url": "https://registro.example.invalid/return",
                    "monthly_recurrence": {"default": mensual_por_defecto}
                })),
                ("POST", "/api/v1/payments") => {
                    assert!(!mensual_por_defecto);
                    assert_eq!(cuerpo.unwrap()["description"], "Plan Aitrol (anual)");
                    assert_eq!(cuerpo.unwrap()["billing"]["tipo_documento"], "05");
                    (201, creada.clone())
                }
                _ => panic!("Operación inesperada de la pasarela"),
            }));
            let resultado = config.consultar(&pago, true);
            if mensual_por_defecto {
                assert!(matches!(resultado, Err(gateway::Error::Frecuencia)));
            } else {
                assert_eq!(resultado.unwrap().unwrap().url, Some(format!("https://registro.example.invalid/pay/{id}")));
            }
        }

        let mut respuesta_anual = creada;
        let url_anual = format!("https://registro.example.invalid/suscribir/{id}");
        respuesta_anual["payment_url"] = json!(url_anual);
        respuesta_anual["subscription"] = json!({"id": id, "frequency": "yearly", "cycles": null});
        config.simulador = Some(std::sync::Arc::new(move |metodo, ruta, _| {
            assert_eq!((metodo, ruta), ("GET", "/api/v1/payments/reference/registro-anual"));
            (200, respuesta_anual.clone())
        }));
        assert_eq!(config.consultar(&pago, true).unwrap().unwrap().url.as_deref(), Some(url_anual.as_str()));

        let mut respuesta_mensual = respuesta(&pago, id, "created", 0);
        respuesta_mensual["subscription"] = json!({"id": id, "frequency": "monthly", "cycles": null});
        config.simulador = Some(std::sync::Arc::new(move |_, _, _| (200, respuesta_mensual.clone())));
        assert!(matches!(config.consultar(&pago, true), Err(gateway::Error::Frecuencia)));
        assert_eq!(config.consultar(&pago, false).unwrap().unwrap().estado, "created");
    }

    #[tokio::test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable con planes configurables"]
    async fn registro_guiado_envia_codigo_cobra_y_completa_empresa() {
        use axum::{
            body::{Body, to_bytes},
            http::{HeaderValue, Method, header},
        };
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::sync::{Arc, Mutex};

        let perfil =
            std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        let mut estado = nativo::pruebas::estado_prueba();
        estado.base = nativo::configurar_base(&valores).unwrap();
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let raiz = std::env::temp_dir().join(format!(
            "aitrol-registro-catastro-{:x}",
            u64::from_le_bytes(nonce)
        ));
        let directorio = crate::catastro_sri::directorio(&raiz);
        std::fs::create_dir_all(&directorio).unwrap();
        let archivo = raiz.join("prueba.txt");
        std::fs::write(
            &archivo,
            "NUMERO_RUC|RAZON_SOCIAL|ESTADO_CONTRIBUYENTE\n1799876547001|EMPRESA GUIADA|ACTIVO\n",
        )
        .unwrap();
        crate::catastro_sri::cargar(&directorio, "Pichincha", &archivo).unwrap();
        estado.raiz_proyecto = raiz.clone();
        let mut db = Conexion::abrir(estado.base.clone()).unwrap();
        let admin=db.exec_first::<u64,_>("SELECT id FROM users WHERE is_admin AND is_admin_global AND activo AND NOT debe_cambiar_clave LIMIT 1",()).unwrap().unwrap_or_else(||crate::modulos::empresas::insertar_id(&mut db,"INSERT INTO users(name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave) VALUES ('Admin guiado','admin-guiado@example.invalid','prueba',TRUE,TRUE,TRUE,FALSE)",()).unwrap());
        let opciones = crate::modulos::panel::infraestructura::catalogo_menu(&mut db).unwrap();
        let opcion = opciones.iter().find(|o| o.ruta.as_deref() == Some("clientes.index")).unwrap();
        let modulo = opciones.iter().find(|o| Some(o.id) == opcion.padre).unwrap();
        let excluida = opciones.iter().find(|o| o.ruta.as_deref() == Some("proveedores.index")).unwrap();
        let mut plan = HashMap::from([
            ("nombre".into(), "Profesional de prueba".into()),
            ("meses".into(), "1".into()),
            ("monto".into(), "10".into()),
            ("gravado".into(), "0".into()),
            ("impuesto".into(), "0".into()),
            ("activo".into(), "1".into()),
            ("usuarios".into(), "5".into()),
            ("documentos".into(), "200".into()),
            ("modulos".into(), "todos".into()),
        ]);
        let correos = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let recibidos = correos.clone();
        estado.correo = crate::correo::Configuracion::simulado(
            "notificaciones@example.invalid",
            move |mensaje| recibidos.lock().unwrap().push(mensaje.to_vec()),
        );
        let orden = Arc::new(Mutex::new(Vec::<Value>::new()));
        let recibida = orden.clone();
        let estado_pago = Arc::new(Mutex::new("created"));
        let estado_remoto = estado_pago.clone();
        let mut config = pasarela();
        config.simulador = Some(Arc::new(move |metodo, ruta, cuerpo| {
            if ruta == "/api/v1/integration" {
                return (
                    200,
                    json!({"mode":"live","mode_matches":true,"provider":"payphone","currency":"USD","demo":false,
                        "response_url":"https://registro.example.invalid/return","return_configured":true}),
                );
            }
            if metodo == "GET" && ruta.contains("/reference/") {
                return (404, json!({}));
            }
            if metodo == "POST" && ruta == "/api/v1/payments" {
                let d = cuerpo.unwrap().clone();
                assert_eq!(d["customer"]["email"], "alta-guiada@example.invalid");
                assert_eq!(d["customer"]["document"], "0923456789");
                assert_eq!(d["amount"], 1000);
                let mut ordenes = recibida.lock().unwrap();
                assert!(ordenes.len() < 2 && !ordenes.iter().any(|previa| previa["reference"] == d["reference"]));
                let id = format!("{:032}", 7 + ordenes.len());
                ordenes.push(d.clone());
                return (
                    201,
                    json!({"id":id,"reference":d["reference"],"provider":"payphone","currency":"USD","mode":"live","demo":false,"amount":d["amount"],"amountWithTax":d["amountWithTax"],"tax":d["tax"],"status":"created","payment_url":format!("https://registro.example.invalid/pay/{id}")}),
                );
            }
            let id = ruta.strip_prefix("/api/v1/payments/").unwrap();
            let id = if metodo == "POST" { id.strip_suffix("/verify").unwrap() } else { id };
            let indice = match id {
                "00000000000000000000000000000007" => 0,
                "00000000000000000000000000000008" => 1,
                _ => panic!("Orden inesperada en la simulación"),
            };
            let ordenes = recibida.lock().unwrap();
            let d = &ordenes[indice];
            let actual = *estado_remoto.lock().unwrap();
            let estado = match (indice, actual, ordenes.len()) {
                (0, "created", 2) | (_, "enlace_vigente" | "sin_cobro", _) => "pending",
                _ => actual,
            };
            let verificacion = match (metodo, actual) {
                ("POST", "sin_cobro" | "enlace_vigente") => Some("not_found"),
                ("POST", "pending") => Some("lookup_denied"),
                _ => None,
            };
            let transaccion = match estado {
                "canceled" => Some(987654328),
                "paid" if indice == 0 => Some(987654328),
                "paid" => Some(987654327),
                _ => None,
            };
            (
                200,
                json!({"id":id,"reference":d["reference"],"provider":"payphone",
                    "currency":"USD","mode":"live","demo":false,"amount":d["amount"],"amountWithTax":d["amountWithTax"],"tax":d["tax"],
                    "status":estado,"transactionId":transaccion,
                    "verification":verificacion,
                    "confirmed_at":transaccion.map(|_| "2026-12-23T00:00:00Z"),
                    "expires_at":if actual=="enlace_vigente" {"2090-01-01T00:00:00+00:00"} else {"2020-01-01T00:00:00+00:00"},
                    "payment_url":(estado=="created").then(||format!("https://registro.example.invalid/pay/{id}"))}),
            )
        }));
        estado.registro = config;
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8083"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8083"),
        );
        let sesion_admin = nativo::emitir_sesion(&estado, &h, admin, false);
        let mut headers_admin = h.clone();
        let cookie = sesion_admin.headers()[header::SET_COOKIE].to_str().unwrap()
            .split(';').next().unwrap();
        headers_admin.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        let editor = planes(
            State(estado.clone()),
            headers_admin.clone(),
            Query(HashMap::from([("editar".into(), "nuevo".into())])),
        ).await;
        assert_eq!(editor.status(), StatusCode::OK);
        let editor = String::from_utf8(to_bytes(editor.into_body(), 1_000_000).await.unwrap().to_vec()).unwrap();
        assert!(editor.contains("name=\"usuarios\"") && editor.contains("name=\"documentos\""));
        assert!(editor.contains(&format!("name=\"opcion_{}\"", opcion.id)));
        let diagnostico = comprobar_payphone(State(estado.clone()), headers_admin.clone()).await;
        let diagnostico = String::from_utf8(to_bytes(diagnostico.into_body(), 500_000).await.unwrap().to_vec()).unwrap();
        assert!(diagnostico.contains("retorno configurado"));
        assert!(orden.lock().unwrap().is_empty());
        let solicitud = Request::builder().method("POST")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&plan).unwrap())).unwrap();
        assert_eq!(guardar_plan(State(estado.clone()), headers_admin.clone(), solicitud).await.status(), StatusCode::SEE_OTHER);
        let codigo_plan = datos::planes(&mut db).unwrap().into_iter()
            .find(|p| p.condiciones.nombre == "Profesional de prueba").unwrap().codigo;
        let form = |cuerpo: String| {
            Request::builder()
                .method("POST")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(cuerpo))
                .unwrap()
        };
        let inicial = registro(State(estado.clone()), h.clone()).await;
        let html = String::from_utf8(
            to_bytes(inicial.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(
            html.contains("name=\"email\"")
                && !html.contains("name=\"password\"")
                && !html.contains("name=\"nombre\"")
        );
        let codigo = solicitar_codigo(
            State(estado.clone()),
            h.clone(),
            form("email=alta-guiada%40example.invalid".into()),
        )
        .await;
        assert_eq!(codigo.status(), StatusCode::OK);
        let mensaje = String::from_utf8(correos.lock().unwrap()[0].clone()).unwrap();
        assert!(
            mensaje.contains("To: alta-guiada@example.invalid\r\n")
                && mensaje.contains("multipart/alternative")
        );
        let mut partes = mensaje.split("--aitrol-verificacion\r\n").skip(1);
        let decodificar = |parte: &str| {
            let cuerpo = parte
                .split_once("\r\n\r\n")
                .unwrap()
                .1
                .split("--aitrol-verificacion")
                .next()
                .unwrap();
            String::from_utf8(
                STANDARD
                    .decode(cuerpo.split_whitespace().collect::<String>())
                    .unwrap(),
            )
            .unwrap()
        };
        let texto = decodificar(partes.next().unwrap());
        let html = decodificar(partes.next().unwrap());
        let otp = texto
            .split_whitespace()
            .find(|p| {
                p.trim_end_matches('.').len() == 6
                    && p.trim_end_matches('.').bytes().all(|b| b.is_ascii_digit())
            })
            .unwrap()
            .trim_end_matches('.');
        assert!(html.contains(otp) && html.contains("#0c192d"));
        for cuerpo in [&texto, &html] {
            assert!(cuerpo.contains("PayPhone"));
            assert!(cuerpo.contains("RUC de 13 dígitos y la razón social"));
            assert!(cuerpo.contains("tu nombre completo"));
        }
        let desafio=db.exec_first::<String,_>("SELECT desafio FROM saas_verificaciones WHERE correo='alta-guiada@example.invalid'",()).unwrap().unwrap();
        let confirmacion = confirmar_codigo(
            State(estado.clone()),
            h.clone(),
            form(format!(
                "desafio={desafio}&codigo={otp}&email=alta-guiada%40example.invalid"
            )),
        )
        .await;
        assert_eq!(confirmacion.status(), StatusCode::SEE_OTHER);
        assert_eq!(confirmacion.headers()[header::LOCATION], "/");
        let cookie = confirmacion.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        h.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        let titular = db
            .exec_first::<u64, _>(
                "SELECT id FROM users WHERE email='alta-guiada@example.invalid'",
                (),
            )
            .unwrap()
            .unwrap();
        assert!(datos::cuenta(&mut db, titular).unwrap().registro_pendiente);
        assert!(matches!(datos::guardar_plan(&mut db, titular, &plan), Err(Error::Prohibido)));
        assert_eq!(planes(State(estado.clone()), h.clone(), Query(HashMap::new())).await.status(), StatusCode::FORBIDDEN);
        let pantalla = nativo::pagina(State(estado.clone()), h.clone()).await;
        let html = String::from_utf8(
            to_bytes(pantalla.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(
            html.contains("name=\"documento\"")
                && html.contains("id=\"suscripcion-dialogo\"")
                && html.contains("Vista de solo lectura")
                && html.contains("class=\"app-sidebar")
                && html.contains("data-workspace-tabs")
                && html.contains("href=\"/adminlte/css/adminlte.min.css\"")
                && html.contains(ESTILOS_SUSCRIPCION)
                && html.contains("data-dashboard-card=\"alertas\"")
                && html.contains("data-dashboard-card=\"tendencia\"")
                && !html.contains("title=\"Disponible al activar la suscripción\"")
                && !html.contains("href=\"/clientes\"")
                && !html.contains("data-dashboard-edit")
                && !html.contains("data-workspace-audit")
                && !html.contains("name=\"razon_social\"")
                && !html.contains("Configurar registro y planes")
        );
        let public = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../public");
        let recursos = crate::recursos_publicos::RecursosPublicos::abrir(&public).await.unwrap();
        let rutas = Router::new()
            .route("/clientes", get(|| async { StatusCode::OK }).post(|| async { StatusCode::OK }))
            .route("/ambulatorio", get(|| async { StatusCode::OK }))
            .route("/hospital/servicios/emergencia", post(|| async { StatusCode::OK }))
            .route("/proveedores", get(|| async { StatusCode::OK }))
            .route("/ventas/documentos", get(|| async { StatusCode::OK }))
            .route("/adminlte/{*archivo}", get(move |metodo: Method, uri: axum::http::Uri| {
                let recursos = recursos.clone();
                async move {
                    recursos.responder(&metodo, &uri).await
                        .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
                }
            }))
            .route_layer(axum::middleware::from_fn_with_state(estado.clone(), limitar_operacion))
            .into_service();
        async fn pedir<S>(mut rutas: S, peticion: Request) -> Response
        where S: axum::ServiceExt<Request, Response=Response, Error=std::convert::Infallible> {
            std::future::poll_fn(|cx| rutas.poll_ready(cx)).await.unwrap();
            rutas.call(peticion).await.unwrap()
        }
        for (metodo, ruta, codigo) in [
            ("GET", "/clientes", StatusCode::SEE_OTHER),
            ("POST", "/clientes", StatusCode::FORBIDDEN),
            ("GET", "/adminlte/index.html", StatusCode::SEE_OTHER),
        ] {
            let mut peticion = Request::builder().method(metodo).uri(ruta).body(Body::empty()).unwrap();
            *peticion.headers_mut() = h.clone();
            assert_eq!(pedir(rutas.clone(), peticion).await.status(), codigo);
        }
        for (metodo, ruta, tipo) in [
            ("GET", "/adminlte/css/adminlte.min.css", "text/css; charset=utf-8"),
            ("HEAD", "/adminlte/css/adminlte.min.css", "text/css; charset=utf-8"),
            ("GET", "/adminlte/js/adminlte.min.js", "text/javascript; charset=utf-8"),
        ] {
            let mut peticion = Request::builder().method(metodo).uri(ruta).body(Body::empty()).unwrap();
            *peticion.headers_mut() = h.clone();
            let respuesta = pedir(rutas.clone(), peticion).await;
            assert_eq!(respuesta.status(), StatusCode::OK, "{metodo} {ruta}");
            assert_eq!(respuesta.headers()[header::CONTENT_TYPE], tipo);
            let cuerpo = to_bytes(respuesta.into_body(), 500_000).await.unwrap();
            assert_eq!(cuerpo.is_empty(), metodo == "HEAD");
        }
        for esperado in ["Profesional de prueba", "<dd>Hasta 5</dd>", "<dd>200 por mes</dd>", "Todos los módulos"] {
            assert!(html.contains(esperado), "{esperado}");
        }
        assert_eq!(html.matches("type=\"radio\" name=\"plan\"").count(), 1);
        for (nombre, usuarios, documentos, activo) in [
            ("Crecimiento anual", "12", "4800", "1"),
            ("Equipo anual", "", "0", "1"),
            ("Plan archivado", "4", "40", "0"),
        ] {
            let extra = HashMap::from([
                ("nombre".into(), nombre.into()), ("meses".into(), "12".into()),
                ("monto".into(), "120".into()), ("gravado".into(), "0".into()), ("impuesto".into(), "0".into()),
                ("activo".into(), activo.into()), ("usuarios".into(), usuarios.into()), ("documentos".into(), documentos.into()),
                ("modulos".into(), "seleccion".into()), (format!("opcion_{}", excluida.id), "1".into()),
            ]);
            datos::guardar_plan(&mut db, admin, &extra).unwrap();
        }
        let selector = nativo::pagina(State(estado.clone()), h.clone()).await;
        let selector = to_bytes(selector.into_body(), 150_000).await.unwrap();
        let selector = String::from_utf8_lossy(&selector);
        assert_eq!(selector.matches("type=\"radio\" name=\"plan\"").count(), 3);
        assert!(!selector.contains("Plan archivado"));
        let cuenta = datos::cuenta(&mut db, titular).unwrap();
        let ofertas = datos::planes(&mut db).unwrap();
        let alternativa = ofertas.iter().find(|p| p.condiciones.nombre == "Crecimiento anual").unwrap();
        let seleccionado = datos::solicitar_compra(&mut db, &cuenta, &HashMap::from([
            ("plan".into(), alternativa.codigo.clone()),
            ("documento".into(), "0923456789".into()),
        ]), "live").unwrap();
        let anterior = datos::pago(&mut db, &cuenta, seleccionado).unwrap();
        let mut h_modal = h.clone();
        h_modal.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        let respuesta = cambiar_plan(State(estado.clone()), h_modal.clone(), Path(seleccionado),
            form(format!("plan={codigo_plan}&destino=panel"))).await;
        assert_eq!(respuesta.status(), StatusCode::OK);
        assert!(!respuesta.headers().contains_key(header::LOCATION));
        let respuesta: Value = serde_json::from_slice(&to_bytes(respuesta.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(respuesta["siguiente"]["url"], "/");
        let historial = datos::historial(&mut db, &cuenta).unwrap();
        assert_eq!(historial.len(), 2);
        assert_eq!(historial[1].estado, "vencido");
        assert_eq!(historial[0].codigo_plan, codigo_plan);
        assert_ne!(historial[0].referencia, anterior.referencia);
        assert!(orden.lock().unwrap().is_empty());
        let pago = nueva_empresa(
            State(estado.clone()),
            h.clone(),
            form(format!("plan={codigo_plan}&documento=0923456789")),
        )
        .await;
        assert_eq!(pago.status(), StatusCode::OK);
        assert!(!pago.headers().contains_key(header::LOCATION));
        let entrega = String::from_utf8(to_bytes(pago.into_body(), 100_000).await.unwrap().to_vec()).unwrap();
        assert!(entrega.contains(r#"href="https://registro.example.invalid/pay/00000000000000000000000000000007" target="_top" data-payphone-continuar"#));
        assert!(entrega.contains(r#"src="/suscripcion-payphone.js""#));
        let referencia = orden.lock().unwrap()[0]["reference"]
            .as_str()
            .unwrap()
            .to_owned();
        let cuenta = datos::cuenta(&mut db, titular).unwrap();
        let anterior = datos::pago_referencia(&mut db, &cuenta, &referencia).unwrap();
        assert!(anterior.condiciones.opciones.is_none());
        plan.insert("codigo".into(), codigo_plan);
        plan.insert("nombre".into(), "Profesional actualizado".into());
        plan.insert("usuarios".into(), "10".into());
        plan.insert("monto".into(), "20".into());
        plan.insert("modulos".into(), "seleccion".into());
        plan.insert(format!("opcion_{}", opcion.id), "1".into());
        datos::guardar_plan(&mut db, admin, &plan).unwrap();
        let p = datos::pago_referencia(&mut db, &cuenta, &referencia).unwrap();
        assert_eq!(p.id, anterior.id);
        assert_eq!(p.codigo_plan, plan["codigo"]);
        assert_eq!(p.monto, 1000);
        assert_eq!(p.condiciones.nombre, "Profesional de prueba");
        assert_eq!(p.condiciones.usuarios, Some(5));
        assert_eq!(p.condiciones.documentos, Some(200));
        assert_eq!(p.condiciones.opciones.unwrap()[0].0, opcion.id);
        let id = p.id;
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let bloqueado = cambiar_plan(State(estado.clone()), h_modal, Path(id),
            form(format!("plan={}&destino=panel", alternativa.codigo))).await;
        assert_eq!(bloqueado.status(), StatusCode::CONFLICT);
        assert!(!bloqueado.headers().contains_key(header::LOCATION));
        let aviso: Value = serde_json::from_slice(&to_bytes(bloqueado.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(aviso["titulo"], vista::PLAN_PAGO_ABIERTO);
        assert_eq!(aviso["message"], vista::PLAN_PAGO_PENDIENTE);
        assert_eq!(datos::historial(&mut db, &cuenta).unwrap().len(), 2);
        let pantalla = nativo::pagina(State(estado.clone()), h.clone()).await;
        assert_eq!(pantalla.status(), StatusCode::OK);
        let pendiente = String::from_utf8(to_bytes(pantalla.into_body(), 150_000).await.unwrap().to_vec()).unwrap();
        assert!(pendiente.contains("Completa tu pago"));
        assert!(pendiente.contains(vista::SCRIPT_PAGO));
        assert!(!pendiente.contains("Todos los módulos"));
        assert!(pendiente.contains("data-payphone-accion=\"iniciar\""));
        assert!(pendiente.contains("data-payphone-seguimiento"));
        assert!(pendiente.contains(&format!("action=\"/registro/pagos/{id}/iniciar\"")));
        assert!(pendiente.contains(&format!("action=\"/registro/pagos/{id}/consultar\"")));
        let comparacion = pendiente.split_once("id=\"suscripcion-otros-planes\"").unwrap().1
            .split_once("</section></div>").unwrap().0;
        for esperado in ["Crecimiento anual", "Equipo anual", "Hasta 12", "4800 por mes", "Sin límite", "<dd>0</dd>", excluida.nombre.as_str()] {
            assert!(comparacion.contains(esperado), "{esperado}");
        }
        assert_eq!(comparacion.matches("<article ").count(), 2);
        assert!(!comparacion.contains("Profesional actualizado") && !comparacion.contains("Plan archivado"));
        assert!(comparacion.contains(&format!("/registro/pagos/{id}/cambiar-plan")));
        let lateral = pendiente.split_once("<aside class=\"app-sidebar").unwrap().1
            .split_once("</aside>").unwrap().0;
        assert!(lateral.contains(&opcion.nombre) && lateral.contains(&modulo.nombre));
        assert!(lateral.contains("nav nav-treeview") && lateral.contains("aria-disabled=\"true\""));
        assert!(!lateral.contains(&excluida.nombre) && !lateral.contains("href=\"/clientes\""));
        assert_eq!(
            formulario_final(State(estado.clone()), h.clone(), Path(id))
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let mut h_pago = h.clone();
        h_pago.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        let leer_pago = |respuesta: Response| async move {
            assert_eq!(respuesta.status(), StatusCode::OK);
            assert!(!respuesta.headers().contains_key(header::LOCATION));
            serde_json::from_slice::<Value>(&to_bytes(respuesta.into_body(), 100_000).await.unwrap()).unwrap()
        };
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let apertura = leer_pago(iniciar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(apertura["estado"], "created");
        assert_eq!(apertura["enlace"], "https://registro.example.invalid/pay/00000000000000000000000000000007");

        *estado_pago.lock().unwrap() = "pending";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let vencido = leer_pago(consultar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(vencido["estado"], "vencido_transferible");
        assert_eq!(vencido["vencido_por_revisar"], true);
        assert_eq!(vencido["seguimiento"], true);
        assert_eq!(vencido["confirmado"], false);
        assert!(vencido["enlace"].is_null() && vencido["siguiente"].is_null());
        assert!(vencido["mensaje"].as_str().unwrap().contains("transferencia o depósito"));
        let contenido = vencido["contenido"].as_str().unwrap();
        assert!(!contenido.contains("data-payphone-accion=\"iniciar\""));
        assert!(contenido.contains("data-payphone-accion=\"consultar\""));
        assert!(!contenido.contains("Generar nuevo enlace"));
        assert!(contenido.contains(&format!("Orden Aitrol <strong>#{id}</strong>")));
        assert_eq!(datos::pago(&mut db, &cuenta, id).unwrap().id_pago, p.id_pago);
        let panel = nativo::pagina(State(estado.clone()), h.clone()).await;
        let panel = to_bytes(panel.into_body(), 100_000).await.unwrap();
        let panel = String::from_utf8_lossy(&panel);
        assert!(panel.contains("Puedes continuar por transferencia o depósito"));
        assert!(!panel.contains(&format!("action=\"/registro/pagos/{id}/reintentar\"")));

        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let pendiente = leer_pago(reintentar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(pendiente["estado"], "vencido_transferible");
        assert!(pendiente["enlace"].is_null());
        assert_eq!(datos::historial(&mut db, &cuenta).unwrap().len(), 2);

        let revision = revision_payphone::rutas().with_state(estado.clone()).into_service();
        let buscar = |cabeceras: &HeaderMap| {
            let mut req = Request::builder().uri(format!("{}?orden={id}", revision_payphone::RUTA)).body(Body::empty()).unwrap();
            *req.headers_mut() = cabeceras.clone();
            req
        };
        assert_eq!(pedir(revision.clone(), buscar(&h)).await.status(), StatusCode::FORBIDDEN);
        let lista = pedir(revision.clone(), buscar(&headers_admin)).await;
        assert_eq!(lista.status(), StatusCode::OK);
        let lista = to_bytes(lista.into_body(), 100_000).await.unwrap();
        assert!(String::from_utf8_lossy(&lista).contains("00000000000000000000000000000007"));
        let solicitud_revision = |cabeceras: &HeaderMap, contenido: &str| {
            let mut req = form(contenido.into());
            *req.method_mut() = Method::POST;
            *req.uri_mut() = format!("{}/{id}", revision_payphone::RUTA).parse().unwrap();
            req.headers_mut().extend(cabeceras.clone());
            req
        };
        let evidencia = "accion=cerrar&confirmado=1&evidencia=Confirmacion-PP-19";
        assert_eq!(pedir(revision.clone(), solicitud_revision(&h, evidencia)).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(pedir(revision.clone(), solicitud_revision(&headers_admin, "accion=cerrar&confirmado=1")).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
        *estado_pago.lock().unwrap() = "enlace_vigente";
        db.exec_drop("UPDATE saas_pagos SET estado='pending',ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        assert_eq!(pedir(revision.clone(), solicitud_revision(&headers_admin, evidencia)).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let vigente = leer_pago(reintentar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(vigente["estado"], "pending");
        assert_eq!(vigente["vencido_por_revisar"], false);
        assert!(vigente["enlace"].is_null());
        assert_eq!(orden.lock().unwrap().len(), 1);
        *estado_pago.lock().unwrap() = "pending";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        assert_eq!(pedir(revision, solicitud_revision(&headers_admin, evidencia)).await.status(), StatusCode::OK);
        assert_eq!(db.exec_first::<u64,_>("SELECT id_usuario FROM auditoria_eventos WHERE ruta=? AND evento LIKE '%Confirmacion-PP-19'",
            (revision_payphone::RUTA,)).unwrap(), Some(admin));

        // Reproducir el mismo intento vencido para comprobar el camino sin autorización manual.
        db.exec_drop("UPDATE saas_pagos SET estado='pending',ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        *estado_pago.lock().unwrap() = "sin_cobro";
        let consultado = leer_pago(consultar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(consultado["estado"], "vencido");
        assert_eq!(consultado["seguimiento"], false);
        assert_eq!(datos::pago(&mut db, &cuenta, id).unwrap().estado, "vencido");
        assert!(consultado["contenido"].as_str().unwrap().contains("Generar nuevo enlace"));
        let panel = nativo::pagina(State(estado.clone()), h.clone()).await;
        let panel = to_bytes(panel.into_body(), 150_000).await.unwrap();
        assert!(String::from_utf8_lossy(&panel).contains(vista::PAGO_VENCIDO_SIN_COBRO));
        assert_eq!(orden.lock().unwrap().len(), 1);
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let creado = leer_pago(reintentar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(creado["enlace"], "https://registro.example.invalid/pay/00000000000000000000000000000008");
        let pagos = datos::historial(&mut db, &cuenta).unwrap();
        assert_eq!(pagos.len(), 3);
        assert_eq!(pagos[1].estado, "vencido");
        let nuevo = &pagos[0];
        assert_ne!(nuevo.id, id);
        assert_ne!(nuevo.id_pago, p.id_pago);
        assert_eq!(nuevo.monto, 1000);
        assert_eq!(nuevo.condiciones.usuarios, Some(5));
        assert_eq!(nuevo.solicitud, p.solicitud);
        assert_ne!(nuevo.referencia, referencia);
        let id_anterior = id;
        let id = nuevo.id;
        let referencia = nuevo.referencia.clone();
        *estado_pago.lock().unwrap() = "created";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id_anterior,)).unwrap();
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,)).unwrap();
        let repetido = leer_pago(reintentar_pago(State(estado.clone()), h_pago.clone(), Path(id_anterior)).await).await;
        assert_eq!(repetido["enlace"], creado["enlace"]);
        assert_eq!(orden.lock().unwrap().len(), 2);

        *estado_pago.lock().unwrap() = "paid";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id_anterior,)).unwrap();
        let anterior = leer_pago(consultar_pago(State(estado.clone()), h_pago.clone(), Path(id_anterior)).await).await;
        assert_eq!(anterior["estado"], "cobro_en_revision");
        assert_eq!(anterior["confirmado"], false);
        assert_eq!(anterior["seguimiento"], false);
        assert!(datos::cuenta(&mut db, titular).unwrap().empresa.is_none());
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (id,))
            .unwrap();
        let confirmado = leer_pago(consultar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(confirmado["estado"], "pagado");
        assert_eq!(confirmado["confirmado"], true);
        assert_eq!(confirmado["seguimiento"], false);
        assert!(confirmado["enlace"].is_null());
        assert_eq!(orden.lock().unwrap().len(), 2);
        assert_eq!(confirmado["siguiente"]["url"], format!("/registro/completar/{id}"));
        let repetido = leer_pago(reintentar_pago(State(estado.clone()), h_pago.clone(), Path(id)).await).await;
        assert_eq!(repetido["estado"], "pagado");
        assert_eq!(orden.lock().unwrap().len(), 2);
        let confirmacion = resultado(
            State(estado.clone()),
            h.clone(),
            Query(HashMap::from([("reference".into(), referencia)])),
        )
        .await;
        assert_eq!(
            confirmacion.headers()[header::LOCATION].to_str().unwrap(),
            format!("/registro/completar/{id}")
        );
        assert!(datos::cuenta(&mut db, titular).unwrap().empresa.is_none());
        let pendiente = datos::solicitar(
            &mut db,
            None,
            &HashMap::from([("email".into(), "alta-guiada@example.invalid".into())]),
        )
        .unwrap();
        assert_eq!(
            datos::confirmar(&mut db, None, &pendiente.id, &pendiente.codigo.unwrap()).unwrap(),
            Some(titular)
        );
        let formulario = formulario_final(State(estado.clone()), h.clone(), Path(id)).await;
        let html = String::from_utf8(
            to_bytes(formulario.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("name=\"ruc\"") && html.contains("name=\"razon_social\""));
        assert!(html.contains("Cuenta verificada") && html.contains("data-ruc-compacto"));
        assert!(!html.contains("name=\"nombre_titular\"") && !html.contains("name=\"password\""));
        assert!(
            html.contains("data-ruc-url=\"/registro/consultar-ruc\"")
                && html.contains("/empresa-catastro.js")
        );
        db.exec_drop(
            "INSERT INTO erp_empresas(ruc,razon_social) VALUES ('1799876546001','Empresa anterior')",
            (),
        ).unwrap();
        let rechazo = completar(
            State(estado.clone()), h.clone(), Path(id),
            form("ruc=1799876546001&razon_social=Empresa+anterior".into()),
        ).await;
        assert_eq!(rechazo.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let html = String::from_utf8(to_bytes(rechazo.into_body(), 100_000).await.unwrap().to_vec()).unwrap();
        assert!(html.contains(r#"id="ruc-error""#) && html.contains("Ya existe una empresa con ese RUC"));
        assert!(datos::cuenta(&mut db, titular).unwrap().empresa.is_none());
        db.exec_drop("DELETE FROM erp_empresas WHERE ruc='1799876546001'", ()).unwrap();
        let consulta = consultar_ruc(
            State(estado.clone()),
            h.clone(),
            form("ruc=1799876547001".into()),
        )
        .await;
        assert_eq!(consulta.status(), StatusCode::OK);
        let catastro: Value =
            serde_json::from_slice(&to_bytes(consulta.into_body(), 100_000).await.unwrap())
                .unwrap();
        assert_eq!(catastro["datos"]["ruc"], "1799876547001");
        assert_eq!(
            catastro["datos"]["campos"]["razon_social"],
            "EMPRESA GUIADA"
        );
        std::fs::remove_file(&archivo).unwrap();
        std::fs::remove_file(directorio.join("pichincha.ruc")).unwrap();
        for carpeta in directorio.ancestors().take_while(|p| *p != raiz.as_path()) {
            std::fs::remove_dir(carpeta).unwrap();
        }
        std::fs::remove_dir(&raiz).unwrap();
        let cuerpo = "ruc=1799876547001&razon_social=Empresa+guiada";
        let alta_completa = completar(State(estado.clone()), h.clone(), Path(id), form(cuerpo.into())).await;
        assert_eq!(alta_completa.status(), StatusCode::SEE_OTHER);
        assert_eq!(alta_completa.headers()[header::LOCATION], RUTA_ACCESO_CUENTA);
        let cookie = alta_completa.headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap();
        h.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        let cuenta = datos::cuenta(&mut db, titular).unwrap();
        assert!(cuenta.puede_configurar_acceso());
        let acceso = formulario_acceso_cuenta(State(estado.clone()), h.clone()).await;
        let acceso = to_bytes(acceso.into_body(), 100_000).await.unwrap();
        let acceso = String::from_utf8_lossy(&acceso);
        assert!(acceso.contains("Tu empresa está registrada") && acceso.contains("name=\"password\""));
        assert!(!acceso.contains("name=\"razon_social\""));
        let clave = "nombre_titular=Titular+prueba&password=PruebaSegura2026%21&password_confirmation=PruebaSegura2026%21";
        let guardada = guardar_acceso_cuenta(State(estado.clone()), h.clone(), form(clave.into())).await;
        assert_eq!(guardada.headers()[header::LOCATION], "/");
        let cuenta = datos::cuenta(&mut db, titular).unwrap();
        assert!(!cuenta.registro_pendiente);
        assert_eq!(cuenta.nombre, "Titular prueba");
        let hash: String = db.exec_first("SELECT password FROM users WHERE id=?", (titular,)).unwrap().unwrap();
        assert!(crate::credenciales::coincide("PruebaSegura2026!", &hash));
        assert_eq!(
            datos::pago(&mut db, &cuenta, id).unwrap().estado,
            "aplicado"
        );
        h_pago.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        let aplicado = leer_pago(consultar_pago(State(estado.clone()), h_pago, Path(id)).await).await;
        assert_eq!(aplicado["estado"], "aplicado");
        assert_eq!(aplicado["confirmado"], true);
        assert_eq!(aplicado["siguiente"]["url"], RUTA);
        assert_eq!(datos::empresas(&mut db, &cuenta).unwrap().len(), 1);
        let inicial = crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db, titular)
            .unwrap().unwrap().cabecera(&mut db, None, 2026).unwrap();
        assert!(inicial.administrador && !inicial.superadministrador);
        assert!(inicial.configuracion_inicial_pendiente);
        assert!(!inicial.ambulatorio && !inicial.hospitalizacion && !inicial.cambiar_empresa);
        let html = crate::modulos::panel::presentacion::shell(&inicial, "es", "Bodegas", "inventarios.bodegas.index", "").0;
        assert!(html.contains("Administrador") && html.contains("Cerrar sesión"));
        for ausente in ["Mis empresas y planes", "/registro/empresas", "Requiere configuración inicial", "bi-heart-pulse", "bi-hospital"] {
            assert!(!html.contains(ausente), "{ausente}");
        }
        db.exec_drop(
            "UPDATE erp_empresas SET configuracion_inicial_pendiente=FALSE WHERE id=?",
            (cuenta.empresa.unwrap(),),
        ).unwrap();
        let cuenta_erp = crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db, titular)
            .unwrap().unwrap();
        let cabecera = cuenta_erp.cabecera(&mut db, None, 2026).unwrap();
        assert!(!cabecera.ambulatorio && !cabecera.hospitalizacion);
        let datos_panel = cuenta_erp.datos(&mut db, &cabecera, "2026-12-29", [false, false]).unwrap();
        assert_eq!(datos_panel.accesos.iter().map(|acceso| acceso.ruta).collect::<Vec<_>>(), ["clientes.index"]);
        assert!(datos_panel.indicadores.is_empty() && datos_panel.alertas.is_empty() && datos_panel.productos.is_none());
        for (metodo, ruta, codigo) in [
            ("GET", "/clientes", StatusCode::OK),
            ("GET", "/proveedores", StatusCode::SEE_OTHER),
            ("GET", "/ventas/documentos", StatusCode::SEE_OTHER),
            ("GET", "/ambulatorio", StatusCode::SEE_OTHER),
            ("POST", "/hospital/servicios/emergencia", StatusCode::FORBIDDEN),
        ] {
            let mut peticion = Request::builder().method(metodo).uri(ruta).body(Body::empty()).unwrap();
            *peticion.headers_mut() = h.clone();
            assert_eq!(pedir(rutas.clone(), peticion).await.status(), codigo, "{ruta}");
        }
        let menu = cuenta_erp.menu(&mut db).unwrap();
        assert!(menu.iter().any(|o| o.id == opcion.id));
        assert!(menu.iter().any(|o| o.id == modulo.id));
        assert!(!menu.iter().any(|o| o.id == excluida.id));
        let opciones_configuracion = [
            ("configuracion.suscripciones.planes.index", RUTA_PLANES),
            ("configuracion.suscripciones.bancos.index", RUTA_CUENTA_RECEPTORA),
        ];
        assert!(menu.iter().all(|o| !opciones_configuracion.iter().any(|(clave, _)| o.ruta.as_deref() == Some(*clave))));

        // El titular ya pagó. La misma sesión debe reflejar altas y bajas del plan.
        let contratado = datos::pago(&mut db, &cuenta, id).unwrap();
        let incluidas = [
            "ventas.documentos.index", "compras.documentos.index", "proveedores.index",
            "configuracion.empresas.index", "configuracion.usuarios.index", "configuracion.roles.index",
        ];
        plan.remove(&format!("opcion_{}", opcion.id));
        for clave in incluidas {
            let nueva = opciones.iter().find(|o| o.ruta.as_deref() == Some(clave)).unwrap();
            plan.insert(format!("opcion_{}", nueva.id), "1".into());
        }
        datos::guardar_plan(&mut db, admin, &plan).unwrap();
        let panel = nativo::pagina(State(estado.clone()), h.clone()).await;
        assert_eq!(panel.status(), StatusCode::OK);
        let cuerpo = to_bytes(panel.into_body(), 500_000).await.unwrap();
        let html = String::from_utf8_lossy(&cuerpo);
        for clave in incluidas {
            assert!(html.contains(&format!(r#"data-workspace-link="{clave}""#)), "{clave}");
        }
        assert!(!html.contains(r#"data-workspace-link="clientes.index""#));
        assert!(!html.contains(RUTA_PLANES));
        for (ruta, codigo) in [
            ("/clientes", StatusCode::SEE_OTHER),
            ("/proveedores", StatusCode::OK),
            ("/ventas/documentos", StatusCode::OK),
            ("/ambulatorio", StatusCode::SEE_OTHER),
        ] {
            let mut peticion = Request::builder().uri(ruta).body(Body::empty()).unwrap();
            *peticion.headers_mut() = h.clone();
            assert_eq!(pedir(rutas.clone(), peticion).await.status(), codigo, "{ruta}");
        }
        plan.insert("modulos".into(), "todos".into());
        datos::guardar_plan(&mut db, admin, &plan).unwrap();
        assert!(datos::modulos_vigentes(&mut db, cuenta.empresa.unwrap()).unwrap().is_none());
        let historico = datos::pago(&mut db, &cuenta, id).unwrap();
        assert_eq!(historico.condiciones.guardar(), contratado.condiciones.guardar());
        assert_eq!(historico.monto, contratado.monto);

        db.exec_drop("UPDATE users SET id_empresa=? WHERE id=?", (cuenta.empresa.unwrap(), admin)).unwrap();
        let superadmin = crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db, admin).unwrap().unwrap();
        let cabecera = superadmin.cabecera(&mut db, None, 2026).unwrap();
        let configuracion = cabecera.menu.iter().find(|o| o.padre.is_none() && o.nombre == "Configuración").unwrap();
        let shell = crate::modulos::panel::presentacion::shell(&cabecera, "es", "Panel general", "dashboard", "").0;
        assert!(cabecera.superadministrador && shell.contains("Mis empresas y planes"));
        let rutas = super::rutas().with_state(estado.clone()).into_service();
        for (clave, ruta) in opciones_configuracion {
            assert!(cabecera.menu.iter().any(|o| o.padre == Some(configuracion.id) && o.ruta.as_deref() == Some(clave)));
            assert!(shell.contains(&format!(r#"href="{ruta}" data-workspace-link="{clave}""#)));
            let solicitud = |cabeceras: &HeaderMap| {
                let mut req = Request::builder().uri(ruta).body(Body::empty()).unwrap();
                *req.headers_mut() = cabeceras.clone();
                req
            };
            assert_eq!(pedir(rutas.clone(), solicitud(&headers_admin)).await.status(), StatusCode::OK);
            assert_eq!(pedir(rutas.clone(), solicitud(&h)).await.status(), StatusCode::FORBIDDEN);
        }
        // Una cuenta terminada vuelve a utilizar su contraseña de acceso habitual.
        assert!(
            datos::solicitar(
                &mut db,
                None,
                &HashMap::from([("email".into(), cuenta.correo)])
            )
            .unwrap()
            .codigo
            .is_none()
        );
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable con revisión 146"]
    fn cuenta_verificada_paga_dos_empresas_y_renueva_sin_duplicar() {
        let perfil =
            std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&valores).unwrap()).unwrap();
        let admin=db.exec_first::<u64,_>("SELECT id FROM users WHERE is_admin AND is_admin_global AND activo AND NOT debe_cambiar_clave LIMIT 1",()).unwrap()
            .unwrap_or_else(|| {
                crate::modulos::empresas::insertar_id(&mut db,"INSERT INTO users(name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave) VALUES ('Admin prueba','saas-admin@example.invalid','prueba',TRUE,TRUE,TRUE,FALSE)",()).unwrap()
            });
        let campos = |pares: &[(&str, &str)]| {
            pares
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>()
        };
        let datos_plan = |codigo: &str, monto: &str| {
            campos(&[
                ("codigo", codigo),
                ("monto", monto),
                ("gravado", "0"),
                ("impuesto", "0"),
                ("activo", "1"),
            ])
        };
        datos::guardar_plan(&mut db, admin, &datos_plan("mensual", "10")).unwrap();
        datos::guardar_plan(&mut db, admin, &datos_plan("anual", "100")).unwrap();
        let alta = campos(&[("email", "saas-titular-guiado@example.invalid")]);
        let desafio = datos::solicitar(&mut db, None, &alta).unwrap();
        let codigo = desafio.codigo.unwrap();
        let falso = if codigo == "000000" {
            "000001"
        } else {
            "000000"
        };
        assert!(
            datos::confirmar(&mut db, None, &desafio.id, falso)
                .unwrap()
                .is_none()
        );
        let titular = datos::confirmar(&mut db, None, &desafio.id, &codigo)
            .unwrap()
            .unwrap();
        assert!(
            datos::confirmar(&mut db, None, &desafio.id, &codigo)
                .unwrap()
                .is_none()
        );
        let c = datos::cuenta(&mut db, titular).unwrap();
        assert!(c.verificada && c.empresa.is_none() && !c.global && c.registro_pendiente);
        assert!(datos::guardar_plan(&mut db, titular, &datos_plan("mensual", "1")).is_err());
        let alta_empresa = campos(&[
            ("ruc", "1799876545001"),
            ("razon_social", "SaaS empresa uno"),
            ("plan", "mensual"),
        ]);
        let compra = campos(&[("documento", "0923456789"), ("plan", "mensual")]);
        let id = datos::solicitar_compra(&mut db, &c, &compra, "live").unwrap();
        assert_eq!(
            datos::solicitar_compra(&mut db, &c, &compra, "live").unwrap(),
            id
        );
        assert!(
            crate::modulos::empresas::registrar(
                &mut db,
                titular,
                crate::modulos::empresas::Registro::validar(&alta_empresa).unwrap()
            )
            .is_err()
        );
        let p = datos::pago(&mut db, &c, id).unwrap();
        assert_eq!(p.ruc, "0923456789");
        assert!(datos::completar_empresa(&mut db, &c, id, &alta_empresa).is_err());
        let config = pasarela();
        let r = config
            .comprobar(
                &p,
                &respuesta(&p, "00000000000000000000000000000004", "paid", 987654324),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        assert!(datos::cuenta(&mut db, titular).unwrap().empresa.is_none());
        assert_eq!(datos::pago(&mut db, &c, id).unwrap().estado, "pagado");
        assert_eq!(
            datos::completar_empresa(&mut db, &c, id, &alta_empresa).unwrap(),
            titular
        );
        assert_eq!(
            datos::completar_empresa(&mut db, &c, id, &alta_empresa).unwrap(),
            titular
        );
        let c = datos::cuenta(&mut db, titular).unwrap();
        assert!(c.puede_configurar_acceso());
        let codigo = match crate::credenciales::emitir_recuperacion(&mut db, &c.correo, false).unwrap() {
            crate::credenciales::CodigoRecuperacion::Emitido(codigo) => codigo,
            _ => panic!("La cuenta provisional debe poder recuperar su acceso"),
        };
        assert!(matches!(crate::credenciales::canjear_recuperacion(&mut db, &c.correo, &codigo, "Recuperada2026!", "").unwrap(),
            crate::credenciales::Restablecimiento::Guardado(id) if id == titular));
        let c = datos::cuenta(&mut db, titular).unwrap();
        assert!(!c.registro_pendiente);
        let primera = c.empresa.unwrap();
        let credenciales: (String, String) = db.exec_first("SELECT name,password FROM users WHERE id=?", (titular,)).unwrap().unwrap();
        let alta_dos = campos(&[
            ("ruc", "1799876546001"),
            ("razon_social", "SaaS empresa dos"),
            ("nombre_titular", "Nombre ajeno al formulario"),
            ("password", "datos ajenos al formulario"),
            ("plan", "anual"),
        ]);
        let id = datos::solicitar_compra(
            &mut db,
            &c,
            &campos(&[("documento", "0923456789"), ("plan", "anual")]),
            "live",
        )
        .unwrap();
        let p = datos::pago(&mut db, &c, id).unwrap();
        let r = config
            .comprobar(
                &p,
                &respuesta(&p, "00000000000000000000000000000005", "paid", 987654325),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        datos::completar_empresa(&mut db, &c, id, &alta_dos).unwrap();
        assert_eq!(db.exec_first::<(String, String), _>("SELECT name,password FROM users WHERE id=?", (titular,)).unwrap(), Some(credenciales));
        let lista = datos::empresas(&mut db, &c).unwrap();
        assert_eq!(lista.len(), 2);
        let segunda = lista.iter().find(|e| e.empresa != Some(primera)).unwrap();
        let secundaria = datos::cambiar(&mut db, &c, segunda.empresa.unwrap()).unwrap();
        assert_ne!(secundaria, titular);
        let alias = datos::cuenta(&mut db, secundaria).unwrap();
        assert_eq!(alias.id, titular);
        assert_eq!(alias.correo, c.correo);
        assert!(!alias.global);
        assert!(datos::tiene_otra_empresa(&mut db, titular, titular).unwrap());
        assert!(datos::tiene_otra_empresa(&mut db, titular, secundaria).unwrap());
        assert_eq!(datos::cambiar(&mut db, &alias, primera).unwrap(), titular);
        db.exec_drop(
            "UPDATE saas_empresas SET vence_el=CURRENT_DATE-1 WHERE id=?",
            (segunda.id,),
        )
        .unwrap();
        assert!(!datos::empresa_vigente(&mut db, segunda.empresa.unwrap()).unwrap());
        assert!(datos::cambiar(&mut db, &c, segunda.empresa.unwrap()).is_err());
        let id = datos::renovar(&mut db, &c, segunda.id, "mensual", "live").unwrap();
        let p = datos::pago(&mut db, &c, id).unwrap();
        let r = config
            .comprobar(
                &p,
                &respuesta(&p, "00000000000000000000000000000006", "paid", 987654326),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        assert!(datos::empresa_vigente(&mut db, segunda.empresa.unwrap()).unwrap());
    }
}
