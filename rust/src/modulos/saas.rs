pub(crate) mod datos;
pub(crate) mod gateway;
mod vista;

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};

use crate::{
    nativo::{self, Estado},
    persistencia::Conexion,
};

pub(crate) const RUTA: &str = "/registro/empresas";

#[derive(Debug)]
enum Error {
    Campo(&'static str),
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
            Self::Campo(m) => m,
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
            Self::Pasarela(gateway::Error::Inconsistente) => {
                "La respuesta de la pasarela no corresponde a tu pedido. El pago requiere revisión."
            }
            Self::Pasarela(gateway::Error::Servicio) => {
                "No pudimos obtener el estado de PayPhone. Consulta el mismo intento antes de volver a pagar."
            }
        }
    }
    fn respuesta(&self, idioma: &str) -> Response {
        let estado = match self {
            Self::Campo(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Sesion => StatusCode::UNAUTHORIZED,
            Self::Prohibido => StatusCode::FORBIDDEN,
            Self::Limite => StatusCode::TOO_MANY_REQUESTS,
            Self::Servicio | Self::Pasarela(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        (estado, vista::aviso(idioma, self.mensaje())).into_response()
    }
}

pub(crate) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/registro", get(registro))
        .route("/registro/codigo", post(solicitar_codigo))
        .route("/registro/confirmar", post(confirmar_codigo))
        .route(RUTA, get(panel).post(nueva_empresa))
        .route("/registro/nueva-empresa", get(formulario_empresa))
        .route("/registro/consultar-ruc", post(consultar_ruc))
        .route("/registro/empresas/cambiar", post(cambiar))
        .route("/registro/empresas/{id}/renovar", post(renovar))
        .route("/registro/pagos/{id}/iniciar", post(iniciar_pago))
        .route("/registro/pagos/{id}/consultar", post(consultar_pago))
        .route("/registro/resultado", get(resultado))
        .route("/registro/planes", get(planes).post(guardar_plan))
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
        return redirigir();
    }
    vista::registro(
        nativo::idioma(&estado, &h),
        estado.correo.disponible() && estado.registro.disponible(),
    )
    .into_response()
}

async fn solicitar_codigo(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let idioma = nativo::idioma(&estado, &h);
    let usuario = nativo::id_sesion(&estado, &h);
    if !estado.correo.disponible() || !estado.registro.disponible() {
        return Error::Servicio.respuesta(idioma);
    }
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        return Error::Limite.respuesta(idioma);
    };
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let base = estado.base.clone();
    let correo = estado.correo.clone();
    let r=tokio::task::spawn_blocking(move||->Result<_,Error>{let _permiso=permiso;let mut db=Conexion::abrir(base)?;let desafio=datos::solicitar(&mut db,usuario,&d)?;
        if let Some(codigo)=&desafio.codigo{correo.enviar(&desafio.correo,"Aitrol - Confirma tu correo",&format!("Tu código de verificación es {codigo}. Vence en 10 minutos. Si no solicitaste el acceso, ignora este correo.")).map_err(|_|Error::Campo("No pudimos enviar el correo. Espera un minuto y vuelve a intentar."))?;}
        Ok(desafio)
    }).await;
    match r {
        Ok(Ok(d)) => vista::codigo(idioma, &d.id, &d.correo, usuario.is_some(), "").into_response(),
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
    let base = estado.base.clone();
    let id_desafio = desafio.clone();
    let r = tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let mut db = Conexion::abrir(base)?;
        datos::confirmar(&mut db, usuario, &id_desafio, &codigo)
    })
    .await;
    match r {
        Ok(Ok(Some(id))) => nativo::emitir_sesion(&estado, &h, id, false),
        Ok(Ok(None)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            vista::codigo(
                idioma,
                &desafio,
                &correo,
                usuario.is_some(),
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
        if !c.verificada {
            return Ok(vista::vincular(
                idioma,
                c,
                estado.correo.disponible() && estado.registro.disponible(),
            )
            .into_response());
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
        )
        .into_response())
    })
    .await
}

async fn formulario_empresa(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, true, |db, _, estado, idioma| {
        if !estado.registro.disponible() {
            return Err(Error::Pasarela(gateway::Error::Configuracion));
        }
        let planes = datos::planes(db)?;
        Ok(vista::empresa(idioma, &planes, estado.registro.modo()).into_response())
    })
    .await
}

async fn consultar_ruc(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let d = match nativo::datos_web(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    atender(estado, h, true, move |_, _, estado, _| {
        let ruc = d
            .get("ruc")
            .and_then(|s| crate::catastro_sri::ruc_consulta(s))
            .ok_or(Error::Campo("Ingresa una cédula o RUC válido."))?;
        let datos = crate::catastro_sri::consultar_json(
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
    atender(estado, h, true, move |db, c, estado, _| {
        estado.registro.verificar_integracion()?;
        let id = datos::solicitar_empresa(db, c, &d, estado.registro.modo())?;
        procesar_pago(db, c, estado, id, true)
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
    atender(estado, h, true, move |db, c, estado, _| {
        estado.registro.verificar_integracion()?;
        let pago = datos::renovar(
            db,
            c,
            id,
            d.get("plan").map_or("", String::as_str),
            estado.registro.modo(),
        )?;
        procesar_pago(db, c, estado, pago, true)
    })
    .await
}

async fn iniciar_pago(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    atender(estado, h, true, move |db, c, estado, _| {
        procesar_pago(db, c, estado, id, true)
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
    atender(estado, h, true, move |db, c, estado, _| {
        procesar_pago(db, c, estado, id, false)
    })
    .await
}

fn procesar_pago(
    db: &mut Conexion,
    c: &datos::Cuenta,
    estado: &Estado,
    id: u64,
    iniciar: bool,
) -> Result<Response, Error> {
    let p = datos::reservar_consulta(db, c, id)?;
    if matches!(
        p.estado.as_str(),
        "aplicado" | "prueba" | "rejected" | "canceled"
    ) {
        return Ok(redirigir());
    }
    if let Some(r) = estado.registro.consultar(&p, iniciar)? {
        datos::aplicar(db, c, &p, &r)?;
        if iniciar {
            if let Some(url) = r.url {
                return Ok(Redirect::to(&url).into_response());
            }
        }
    }
    Ok(redirigir())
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
    atender(estado, h, true, move |db, c, estado, _| {
        let p = datos::pago_referencia(db, c, &referencia)?;
        procesar_pago(db, c, estado, p.id, false)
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

async fn planes(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, false, |db, c, estado, idioma| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        Ok(vista::planes(
            idioma,
            &datos::planes(db)?,
            estado.correo.disponible(),
            estado.registro.disponible(),
            estado.registro.modo(),
        )
        .into_response())
    })
    .await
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
        Ok(Redirect::to("/registro/planes").into_response())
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
    let Some(usuario) = nativo::id_sesion(&estado, &h) else {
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
    match r {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => e.respuesta(idioma),
        Err(_) => Error::Servicio.respuesta(idioma),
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

    #[test]
    fn pasarela_exige_coincidencia_de_orden_y_ambiente() {
        let mut config = pasarela();
        let p = datos::Pago {
            id: 1,
            solicitud: 1,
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
            assert_eq!(cuerpo.unwrap()["amount"], 1000);
            (201, creada.clone())
        }));
        assert_eq!(
            config.consultar(&p, true).unwrap().unwrap().estado,
            "created"
        );
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable con revisión 145"]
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
        let alta = campos(&[
            ("nombre", "Titular de prueba"),
            ("email", "saas-titular@example.invalid"),
            ("password", "PruebaSegura2026!"),
            ("password_confirmation", "PruebaSegura2026!"),
        ]);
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
        assert!(c.verificada && c.empresa.is_none() && !c.global);
        assert!(datos::guardar_plan(&mut db, titular, &datos_plan("mensual", "1")).is_err());
        let alta_empresa = campos(&[
            ("ruc", "1799876543001"),
            ("razon_social", "SaaS empresa uno"),
            ("plan", "mensual"),
        ]);
        let id = datos::solicitar_empresa(&mut db, &c, &alta_empresa, "live").unwrap();
        assert_eq!(
            datos::solicitar_empresa(&mut db, &c, &alta_empresa, "live").unwrap(),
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
        let config = pasarela();
        let r = config
            .comprobar(
                &p,
                &respuesta(&p, "00000000000000000000000000000001", "paid", 987654321),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        let c = datos::cuenta(&mut db, titular).unwrap();
        let primera = c.empresa.unwrap();
        let alta_dos = campos(&[
            ("ruc", "1799876544001"),
            ("razon_social", "SaaS empresa dos"),
            ("plan", "anual"),
        ]);
        let id = datos::solicitar_empresa(&mut db, &c, &alta_dos, "live").unwrap();
        let p = datos::pago(&mut db, &c, id).unwrap();
        let r = config
            .comprobar(
                &p,
                &respuesta(&p, "00000000000000000000000000000002", "paid", 987654322),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        let lista = datos::empresas(&mut db, &c).unwrap();
        assert_eq!(lista.len(), 2);
        let segunda = lista.iter().find(|e| e.empresa != Some(primera)).unwrap();
        let secundaria = datos::cambiar(&mut db, &c, segunda.empresa.unwrap()).unwrap();
        assert_ne!(secundaria, titular);
        let alias = datos::cuenta(&mut db, secundaria).unwrap();
        assert_eq!(alias.id, titular);
        assert_eq!(alias.correo, c.correo);
        assert!(!alias.global);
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
                &respuesta(&p, "00000000000000000000000000000003", "paid", 987654323),
            )
            .unwrap();
        assert!(datos::aplicar(&mut db, &c, &p, &r).unwrap());
        assert!(datos::empresa_vigente(&mut db, segunda.empresa.unwrap()).unwrap());
    }
}
