//! Contratos de firma local de facturas de certificación, web y API v1.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error},
            empresas::firma,
        },
        contabilidad::api::{self, Accion},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

use super::{
    Documento, TIPOS, cargar_en_ambito, clave_valida, firmar_comprobante, registrar_en_empresa,
    sri, validar_xml,
};

const VENTAS: &str = "ventas.documentos.index";
const FACTURA: super::Tipo = TIPOS[0];
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
type Filtros = HashMap<String, String>;
static ENVIOS: LazyLock<Mutex<HashMap<u64, (Instant, u8)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Copy)]
enum Operacion {
    Estado,
    Firmar,
    Descargar,
    Enviar,
}

impl Operacion {
    fn escritura(self) -> bool {
        matches!(self, Self::Firmar | Self::Enviar)
    }
}

#[derive(Clone, Copy)]
struct Ambito {
    empresa: u64,
    sucursal: u64,
    usuario: u64,
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/ventas/documentos/{registro}/firma-local",
            post(firmar_web),
        )
        .route(
            "/ventas/documentos/{registro}/firma-local/xml",
            get(descargar_web),
        )
        .route(
            "/ventas/documentos/{registro}/firma-local/enviar",
            post(enviar_web),
        )
        .route(
            "/api/v1/ventas/documentos/{registro}/firma-local",
            get(estado_api).post(firmar_api),
        )
        .route(
            "/api/v1/ventas/documentos/{registro}/firma-local/xml",
            get(descargar_api),
        )
        .route(
            "/api/v1/ventas/documentos/{registro}/firma-local/enviar",
            post(enviar_api),
        )
}

fn limitar_envio(usuario: u64) -> Result<(), Error> {
    let ahora = Instant::now();
    let mut envios = ENVIOS.lock().map_err(|_| Error::Base)?;
    envios.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < Duration::from_secs(60));
    if envios.len() >= 4096 && !envios.contains_key(&usuario) {
        return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
    }
    let (_, usos) = envios.entry(usuario).or_insert((ahora, 0));
    if *usos >= 6 {
        return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
    }
    *usos += 1;
    Ok(())
}

fn ambiente(d: &Documento) -> Option<u8> {
    let ambiente = d.fiscal["ambiente"]
        .as_str()
        .and_then(|valor| valor.parse().ok())
        .or_else(|| {
            d.fiscal["ambiente"]
                .as_u64()
                .and_then(|valor| u8::try_from(valor).ok())
        })?;
    if !matches!(ambiente, 1 | 2)
        || aitrol::fiscal::clave_de_acceso(&d.clave).is_none()
        || d.clave.as_bytes()[23] != b'0' + ambiente
    {
        return None;
    }
    Some(ambiente)
}

struct EstadoLocal {
    estado: &'static str,
    firmado_at: Option<String>,
    recepcion: Option<String>,
}

impl EstadoLocal {
    fn json(&self, id: u64) -> Value {
        json!({
            "id_documento": id,
            "estado": self.estado,
            "firmado_at": self.firmado_at,
            "estado_recepcion": self.recepcion,
        })
    }
}

fn estado_local(
    db: &mut Conexion,
    ambito: Ambito,
    id: u64,
    d: &Documento,
) -> Result<EstadoLocal, Error> {
    let fecha = db.sql("CAST(firmado_at AS CHAR)", "CAST(firmado_at AS TEXT)");
    let firmado_at: Option<String> = db.exec_first(
        format!("SELECT {fecha} FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?"),
        (ambito.empresa, id),
    )?;
    let recepcion: Option<String> = if firmado_at.is_some() {
        db.exec_first(
            "SELECT CASE WHEN estado IN ('RECIBIDA','EN_PROCESO') THEN 'RECEPCION_CONFIRMADA'
                 WHEN estado='XML_INVALIDO' THEN 'RECEPCION_INCIERTA' ELSE estado END
             FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado IN
                 ('RECEPCION_CONFIRMADA','RECEPCION_RECHAZADA','RECEPCION_INCIERTA','RECIBIDA','EN_PROCESO','XML_INVALIDO')
             ORDER BY id DESC LIMIT 1",
            (ambito.empresa,id),
        )?
    } else {
        None
    };
    let decision: Option<String> = db.exec_first(
        "SELECT estado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=?
         AND estado IN ('AUTORIZADO','NO_AUTORIZADO') ORDER BY id DESC LIMIT 1",
        (ambito.empresa, id),
    )?;
    let ambiente = ambiente(d);
    let estado = if d.anulado || d.estado.as_deref()==Some("ANULADO") {
        "anulada"
    } else if d.estado.as_deref()==Some("PENDIENTE_ANULAR") {
        "pendiente_anulacion"
    } else if d.estado.as_deref()==Some("VIGENCIA_NO_AUTORIZADO") {
        "no_autorizada"
    } else if ambiente.is_none() {
        "sin_datos_fiscales"
    } else if d.autorizado() {
        "autorizada"
    } else if recepcion.as_deref() == Some("RECEPCION_CONFIRMADA")
        && decision.as_deref() == Some("NO_AUTORIZADO")
    {
        "no_autorizada"
    } else {
        match recepcion.as_deref() {
            Some("RECEPCION_CONFIRMADA") => "enviada_pendiente_autorizacion",
            Some("RECEPCION_RECHAZADA") => "rechazada_en_recepcion",
            Some("RECEPCION_INCIERTA") => "recepcion_por_confirmar",
            _ if firmado_at.is_some() => "firmada_pendiente_envio",
            _ if ambiente == Some(1) => "pendiente_firma",
            _ => "fuera_del_ambiente_de_pruebas",
        }
    };
    Ok(EstadoLocal {
        estado,
        firmado_at,
        recepcion,
    })
}

fn respuesta_estado(db: &mut Conexion, ambito: Ambito, id: u64) -> Result<Value, Error> {
    let documento = cargar_en_ambito(db, ambito.empresa, ambito.sucursal, FACTURA, id, false)?;
    Ok(estado_local(db, ambito, id, &documento)?.json(id))
}

fn firmar_local(
    db: &mut Conexion,
    ambito: Ambito,
    id: u64,
    configuracion: &Estado,
) -> Result<Value, Error> {
    db.escritura(|tx| {
        let mut d = cargar_en_ambito(tx,ambito.empresa,ambito.sucursal,FACTURA,id,true)?;
        let anterior = estado_local(tx,ambito,id,&d)?;
        if anterior.firmado_at.is_some() && !d.anulado {
            return Ok(anterior.json(id));
        }
        if anterior.estado != "pendiente_firma" {
            return Err(Error::Conflicto("La firma local está disponible para facturas vigentes del ambiente de pruebas sin autorización."));
        }
        clave_valida(tx,ambito.empresa,FACTURA,&d.clave)?;
        firmar_comprobante(tx,ambito.empresa,ambito.usuario,FACTURA,id,&mut d,configuracion)?;
        respuesta_estado(tx,ambito,id)
    })
}

fn registrar(
    db: &mut Conexion,
    ambito: Ambito,
    id: u64,
    resultado: sri::Resultado,
) -> Result<(), Error> {
    registrar_en_empresa(db, ambito.empresa, ambito.usuario, FACTURA, id, resultado)
}

fn enviar_local(
    db: &mut Conexion,
    ambito: Ambito,
    id: u64,
    configuracion: &Estado,
) -> Result<Value, Error> {
    if !configuracion.sri_envio_pruebas {
        return Err(Error::Conflicto(
            "Activa el envío manual de facturas al ambiente de pruebas.",
        ));
    }
    limitar_envio(ambito.usuario)?;
    db.escritura(|tx| {
        let d = cargar_en_ambito(tx, ambito.empresa, ambito.sucursal, FACTURA, id, true)?;
        if d.anulado || ambiente(&d) != Some(1) {
            return Err(Error::Conflicto(
                "El envío está reservado para facturas vigentes del ambiente de pruebas.",
            ));
        }
        clave_valida(tx, ambito.empresa, FACTURA, &d.clave)?;
        if d.autorizado() {
            return respuesta_estado(tx, ambito, id);
        }
        let firmado = d.firmado.as_deref().ok_or(Error::Conflicto(
            "Firma la factura en AITROL antes de enviarla.",
        ))?;
        validar_xml(FACTURA, &d.clave, firmado)?;
        if firmado.len() > sri::LIMITE_XML_RECEPCION {
            return Err(Error::Campo(
                "xml",
                "El XML firmado supera el límite de 320 KB del SRI para envíos individuales.",
            ));
        }
        let anterior = estado_local(tx, ambito, id, &d)?;
        if anterior.recepcion.is_some() || !super::primer_envio(d.estado.as_deref()) {
            let consulta = sri::consultar(
                &d.clave,
                FACTURA.xml,
                #[cfg(test)]
                configuracion.sri_simulado.as_deref(),
            );
            let resultado_consulta = consulta.estado;
            registrar(tx, ambito, id, consulta)?;
            // Una recepción confirmada o un estado incierto de autorización requiere consulta, no un nuevo envío.
            if resultado_consulta != "SIN_RESPUESTA"
                || anterior.recepcion.as_deref() == Some("RECEPCION_CONFIRMADA")
                || matches!(d.estado.as_deref(), Some("XML_INVALIDO" | "EN_PROCESO"))
            {
                let mut respuesta = respuesta_estado(tx, ambito, id)?;
                respuesta["resultado_consulta"] = json!(resultado_consulta);
                return Ok(respuesta);
            }
        }
        firma::validar_xml(&configuracion.raiz_proyecto, FACTURA.xml, firmado, true)?;
        crate::modulos::saas::prueba::reservar_documento(tx, ambito.empresa, &d.clave)?
            .map_err(Error::Conflicto)?;
        let recepcion = sri::transmitir(
            &d.clave,
            firmado,
            #[cfg(test)]
            configuracion.sri_simulado.as_deref(),
        );
        let recibida = matches!(recepcion.estado, "RECEPCION_CONFIRMADA" | "EN_PROCESO");
        registrar(tx, ambito, id, recepcion)?;
        let resultado_consulta = if recibida {
            let consulta = sri::consultar(
                &d.clave,
                FACTURA.xml,
                #[cfg(test)]
                configuracion.sri_simulado.as_deref(),
            );
            let resultado = consulta.estado;
            registrar(tx, ambito, id, consulta)?;
            Some(resultado)
        } else {
            None
        };
        let mut respuesta = respuesta_estado(tx, ambito, id)?;
        respuesta["resultado_consulta"] = json!(resultado_consulta);
        Ok(respuesta)
    })
}

fn descargar(db: &mut Conexion, ambito: Ambito, id: u64) -> Result<Response, Error> {
    let d = cargar_en_ambito(db, ambito.empresa, ambito.sucursal, FACTURA, id, false)?;
    if d.anulado {
        return Err(Error::Conflicto("La factura fue anulada."));
    }
    let firmado = d.firmado.ok_or(NO_ENCONTRADO)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/xml".to_owned()),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=factura-pruebas-{id}-firmada.xml"),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        firmado,
    )
        .into_response())
}

fn operar(
    db: &mut Conexion,
    ambito: Ambito,
    id: u64,
    operacion: Operacion,
    configuracion: &Estado,
) -> Result<Response, Error> {
    let datos = match operacion {
        Operacion::Estado => respuesta_estado(db, ambito, id)?,
        Operacion::Firmar => firmar_local(db, ambito, id, configuracion)?,
        Operacion::Enviar => enviar_local(db, ambito, id, configuracion)?,
        Operacion::Descargar => return descargar(db, ambito, id),
    };
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"data":datos})),
    )
        .into_response())
}

async fn web(estado: Estado, headers: HeaderMap, id: String, operacion: Operacion) -> Response {
    let configuracion = estado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(VENTAS, "leer"),
        operacion.escritura(),
        move |db, s| {
            if operacion.escritura() && !s.cuenta.permiso(VENTAS, "actualizar") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let id = crate::modulos::comercial::http::id_documento(&id).ok_or(NO_ENCONTRADO)?;
            let ambito = Ambito {
                empresa: s.empresa,
                sucursal: s.sucursal()?,
                usuario: s.cuenta.usuario.id,
            };
            let respuesta = operar(db, ambito, id, operacion, &configuracion)?;
            if !s.json && operacion.escritura() {
                return Ok(Redirect::to(&format!("/ventas/documentos/{id}/sri")).into_response());
            }
            Ok(respuesta)
        },
    )
    .await
}

async fn mediante_api(
    estado: Estado,
    headers: HeaderMap,
    id: String,
    filtros: Filtros,
    operacion: Operacion,
) -> Response {
    let configuracion = estado.clone();
    let mut alcances = vec!["ventas:leer"];
    let mut permisos = Vec::new();
    if operacion.escritura() {
        alcances.push("ventas:escribir");
        permisos.push((VENTAS, Accion::Actualizar));
    }
    api::ejecutar_con_requisitos(
        estado,
        headers,
        VENTAS,
        Accion::Leer,
        alcances,
        permisos,
        move |db, c| {
            let id = crate::modulos::comercial::http::id_documento(&id).ok_or(NO_ENCONTRADO)?;
            let sucursal = c.sucursal(db, &json!(filtros.get("id_sucursal")))?;
            operar(
                db,
                Ambito {
                    empresa: c.empresa,
                    sucursal,
                    usuario: c.usuario,
                },
                id,
                operacion,
                &configuracion,
            )
        },
    )
    .await
}

async fn firmar_web(State(e): State<Estado>, h: HeaderMap, Path(id): Path<String>) -> Response {
    web(e, h, id, Operacion::Firmar).await
}
async fn descargar_web(State(e): State<Estado>, h: HeaderMap, Path(id): Path<String>) -> Response {
    web(e, h, id, Operacion::Descargar).await
}
async fn enviar_web(State(e): State<Estado>, h: HeaderMap, Path(id): Path<String>) -> Response {
    web(e, h, id, Operacion::Enviar).await
}
async fn estado_api(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    mediante_api(e, h, id, q, Operacion::Estado).await
}
async fn firmar_api(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    mediante_api(e, h, id, q, Operacion::Firmar).await
}
async fn descargar_api(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    mediante_api(e, h, id, q, Operacion::Descargar).await
}
async fn enviar_api(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    mediante_api(e, h, id, q, Operacion::Enviar).await
}
