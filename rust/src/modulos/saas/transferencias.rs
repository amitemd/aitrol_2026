use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

use crate::{
    modulos::configuracion::importaciones::documento_multipart,
    nativo::{self, Estado},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{Error, RUTA, atender, bancos, datos, origen, vista};

const RUTA_TRANSFERENCIA: &str = "/registro/transferencia";
const REVISION: &str = "/registro/transferencias/revision";
const MAX_COMPROBANTE: usize = 5 * 1024 * 1024;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_TRANSFERENCIA, get(formulario).post(registrar))
        .route("/registro/transferencia/comprobar/{id}", post(comprobar_payphone))
        .route(REVISION, get(revision))
        .route(
            "/registro/transferencias/{id}/comprobante",
            get(comprobante),
        )
        .route("/registro/transferencias/{id}/resolver", post(resolver))
}

pub(super) fn enlace(banco: bool, solicitud: Option<u64>) -> String {
    if !banco {
        return String::new();
    }
    let consulta = solicitud.map_or_else(String::new, |id| format!("?empresa={id}"));
    format!(
        r#"<a class="btn btn-outline-primary w-100 mt-2" href="{RUTA_TRANSFERENCIA}{consulta}" data-plan-transferencia><i class="bi bi-bank me-2" aria-hidden="true"></i>Pagar por transferencia o depósito</a>"#
    )
}

async fn formulario(
    State(estado): State<Estado>,
    h: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, _| {
        let banco = bancos::vigente(db)?
            .ok_or(Error::Campo("El pago por transferencia todavía no está habilitado."))?;
        let solicitud = filtros.get("empresa").map(|id| id.parse::<u64>()).transpose()
            .map_err(|_| Error::Prohibido)?;
        if let Some(id) = solicitud {
            empresa_para_transferir(db, c, id)?;
        }
        let empresas = datos::empresas(db, c)?;
        let empresa = empresas.iter().rev().find(|empresa| match solicitud {
            Some(id) => empresa.id == id,
            None => empresa.empresa.is_none() && empresa.ruc.is_empty(),
        });
        if let Some(id) = empresa.and_then(|empresa| empresa.pagado) {
            if json {
                return Ok(paso_bancario("Pago confirmado", "Completa los datos de tu empresa para continuar.",
                    &format!("/registro/completar/{id}"), "Registrar empresa", false));
            }
            return Ok(Redirect::to(&format!("/registro/completar/{id}")).into_response());
        }
        let mut plan = filtros.get("plan").cloned();
        let mut enlace_vencido = false;
        if let Some(id) = empresa.and_then(|empresa| empresa.pendiente) {
            let mut pago = datos::pago(db, c, id)?;
            if pago.modo == "transfer" {
                if json {
                    let prueba_vigente = pago.prueba_hasta.unwrap_or(0) > datos::ahora(db)?;
                    return Ok(transferencia_recibida(id, solicitud.is_some(), prueba_vigente, false));
                }
                return Ok(Redirect::to("/").into_response());
            }
            if !filtros.contains_key("pendiente") && estado.registro.disponible()
                && estado.registro.modo() == pago.modo
            {
                match super::procesar_pago(db, c, estado, id, false) {
                    Ok(resultado) => pago = resultado.pago,
                    Err(Error::Limite | Error::Pasarela(_)) => pago = datos::pago(db, c, id)?,
                    Err(error) => return Err(error),
                }
            }
            if pago.estado == "pagado" {
                let destino = format!("/registro/completar/{id}");
                if json {
                    return Ok(paso_bancario("Pago confirmado", "Completa los datos de tu empresa para continuar.", &destino, "Registrar empresa", true));
                }
                return Ok(Redirect::to(&destino).into_response());
            }
            if pago.estado == "aplicado" {
                if json {
                    return Ok(paso_bancario("Pago confirmado", "La suscripción está activa.", RUTA, "Ver mis empresas", true));
                }
                return Ok(Redirect::to(RUTA).into_response());
            }
            if matches!(pago.estado.as_str(), "vencido_transferible" | "vencido" | "cerrado_revision" | "canceled" | "rejected" | "prueba") {
                enlace_vencido = pago.estado == "vencido_transferible";
                plan.get_or_insert(pago.codigo_plan);
            } else {
                let mensaje = if pago.estado == "vencido_revision" {
                    vista::PAGO_VENCIDO_POR_REVISAR
                } else if filtros.contains_key("pendiente") {
                    "PayPhone aún muestra esta orden como pendiente. Cuando confirme el cierre sin cobro, podrás consultar los datos bancarios."
                } else {
                    "Hay un intento de pago con PayPhone. Comprueba su estado para continuar."
                };
                let aviso = format!(r#"<section class="card card-body suscripcion-transferencia p-4"><h1 class="h4" data-transferencia-titulo>Transferencia o depósito</h1>
                <p role="status">{mensaje}</p><p class="small text-body-secondary">Orden Aitrol #{id}</p>
                <form method="post" action="{RUTA_TRANSFERENCIA}/comprobar/{id}" data-transferencia-comprobar class="d-flex flex-wrap gap-2"><button class="btn btn-primary">Comprobar estado en PayPhone</button><a class="btn btn-outline-secondary" href="/" data-transferencia-regresar>Volver al panel</a></form></section>"#);
                return Ok(pagina_bancaria(&aviso, json));
            }
        }
        let mut html = format!(r#"<div class="suscripcion-transferencia"><header class="d-flex align-items-center justify-content-between gap-3 mb-3" data-transferencia-titulo><h1 class="h3 mb-0">Transferencia o depósito</h1><a class="btn btn-outline-secondary" href="/">Volver al panel</a></header>
            {}<div class="row g-3"><section class="col-lg-4"><div class="card card-body p-4 h-100"><h2 class="h5"><i class="bi bi-bank me-2" aria-hidden="true"></i>Cuenta receptora</h2><dl class="mb-3">
            <dt>Banco</dt><dd>{}</dd><dt>Titular</dt><dd>{}</dd><dt>Tipo de cuenta</dt><dd>{}</dd><dt>Número de cuenta</dt><dd class="font-monospace">{}</dd></dl>
            <p>Transfiere o deposita el total del plan que elijas y guarda tu comprobante.</p><p class="small text-body-secondary mb-0">Al enviarlo, tienes acceso temporal mientras revisamos el abono. Dura 36 horas de lunes a jueves y 72 horas de viernes a domingo, según la hora de Ecuador. Si vence, el acceso operativo se pausa hasta confirmar el pago.</p></div></section>
            <section class="col-lg-8"><div class="card card-body p-4"><h2 class="h5">Envía tu comprobante</h2><form method="post" action="{RUTA_TRANSFERENCIA}" enctype="multipart/form-data" data-transferencia-enviar class="d-grid gap-3">
            <input type="hidden" name="banco_receptor" value="{}">"#,
            if enlace_vencido { r#"<p class="alert alert-info">El enlace de PayPhone venció. Puedes pagar por transferencia o depósito. Si tu banco ya muestra un cargo de PayPhone, compártelo con el administrador antes de hacer otro pago.</p>"# } else { "" },
            e(&banco.nombre), e(&banco.titular), e(&banco.tipo), e(&banco.numero), banco.id);
        if let Some(id) = solicitud {
            write!(html, r#"<input type="hidden" name="empresa" value="{id}">"#).unwrap();
        }
        let planes = datos::planes(db)?;
        if !planes.iter().any(|p| p.activo) {
            return Err(Error::Campo("Todavía no hay planes disponibles."));
        }
        html.push_str(&vista::opciones_planes_con(&planes, plan.as_deref()));
        if solicitud.is_none() {
            html.push_str(&vista::documento_pagador("documento-transferencia"));
        }
        html.push_str(r#"<div><label class="form-label" for="referencia-banco">Número de referencia del comprobante</label><input class="form-control" id="referencia-banco" name="referencia" required minlength="3" maxlength="80" aria-describedby="referencia-ayuda"><p id="referencia-ayuda" class="form-text mb-0">Busca el número de operación o depósito en el recibo de tu banco.</p></div>
            <div><label class="form-label" for="comprobante-banco">Adjunta el PDF o una foto del recibo</label><input class="form-control" type="file" id="comprobante-banco" name="comprobante" accept="application/pdf,image/jpeg,image/png" aria-describedby="formato-banco" required><p id="formato-banco" class="form-text mb-0">PDF, JPG o PNG de hasta 5 MB. Comprueba que el importe y la referencia sean legibles.</p></div>
            <button class="btn btn-primary" type="submit"><i class="bi bi-cloud-arrow-up me-2" aria-hidden="true"></i>Enviar comprobante para revisión</button></form></div></section></div></div>"#);
        Ok(pagina_bancaria(&html, json))
    }).await
}

async fn comprobar_payphone(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    if let Err(respuesta) = origen(&estado, &h) {
        return respuesta;
    }
    let json = nativo::espera_json(&h);
    atender(estado, h, true, move |db, c, estado, _| {
        let resultado = super::procesar_pago(db, c, estado, id, false)?;
        let pago = resultado.pago;
        let destino = match pago.estado.as_str() {
            "pagado" => {
                let destino = format!("/registro/completar/{id}");
                if json {
                    return Ok(paso_bancario("Pago confirmado en PayPhone", "Completa los datos de tu empresa para continuar.", &destino, "Registrar empresa", true));
                }
                destino
            }
            "aplicado" => {
                if json {
                    return Ok(paso_bancario("Pago confirmado en PayPhone", "La suscripción está activa.", RUTA, "Ver mis empresas", true));
                }
                RUTA.to_owned()
            }
            estado => {
                let empresa = if empresa_para_transferir(db, c, pago.solicitud).is_ok() {
                    format!("&empresa={}", pago.solicitud)
                } else {
                    String::new()
                };
                let aviso = if matches!(estado, "pendiente" | "created" | "pending" | "review" | "preparing" | "vencido_revision") {
                    "&pendiente=1"
                } else {
                    ""
                };
                format!("{RUTA_TRANSFERENCIA}?plan={}{empresa}{aviso}", pago.codigo_plan)
            }
        };
        if json {
            return Ok(Json(json!({"formulario": destino})).into_response());
        }
        Ok(Redirect::to(&destino).into_response())
    }).await
}

fn pagina_bancaria(contenido: &str, json: bool) -> Response {
    let mut respuesta = if json {
        Json(json!({"contenido": contenido})).into_response()
    } else {
        vista::pagina("Transferencia o depósito", contenido).into_response()
    };
    respuesta.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    respuesta
}

fn paso_bancario(titulo: &str, mensaje: &str, url: &str, boton: &str, actualizar: bool) -> Response {
    let contenido = format!(r#"<section class="suscripcion-transferencia py-2"><h3 class="h5">{}</h3><p>{}</p><a class="btn btn-primary" href="{}">{}</a></section>"#,
        e(titulo), e(mensaje), e(url), e(boton));
    Json(json!({"contenido": contenido, "actualizar": actualizar})).into_response()
}

fn transferencia_recibida(id: u64, registrada: bool, prueba_vigente: bool, actualizar: bool) -> Response {
    let (url, boton) = if registrada {
        (RUTA.to_owned(), "Ver mis empresas")
    } else if prueba_vigente {
        (format!("/registro/completar/{id}"), "Configurar empresa y empezar la prueba")
    } else {
        ("/".to_owned(), "Volver al panel")
    };
    paso_bancario("Comprobante recibido", "Tu transferencia o depósito quedó en revisión.", &url, boton, actualizar)
}

async fn registrar(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let json = nativo::espera_json(&h);
    let idioma = nativo::idioma(&estado, &h);
    let Some(usuario) = nativo::id_sesion(&estado, &h) else {
        if json {
            return nativo::error_json(StatusCode::UNAUTHORIZED, "registro", Error::Sesion.mensaje());
        }
        return Redirect::to("/login").into_response();
    };
    let Ok(permiso) = estado.verificaciones.clone().try_acquire_owned() else {
        if json {
            return nativo::error_json(Error::Limite.estado(), "registro", Error::Limite.mensaje());
        }
        return Error::Limite.respuesta(idioma);
    };
    let tipo = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let Ok(bytes) = to_bytes(req.into_body(), MAX_COMPROBANTE + 12_000).await else {
        if json {
            return nativo::error_json(StatusCode::PAYLOAD_TOO_LARGE, "comprobante", "El comprobante supera 5 MB.");
        }
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            vista::aviso(idioma, "El comprobante supera 5 MB."),
        )
            .into_response();
    };
    let Some(doc) = documento_multipart(&tipo, bytes) else {
        if json {
            return nativo::error_json(StatusCode::UNPROCESSABLE_ENTITY, "comprobante", "Adjunta un comprobante en PDF, JPG o PNG.");
        }
        return Error::Campo("Adjunta un comprobante en PDF, JPG o PNG.").respuesta(idioma);
    };
    atender(estado, h, true, move |db, c, _, _| {
        let _permiso = permiso;
        if usuario != c.usuario || matches!(db, Conexion::Maria(_)) {
            return Err(Error::Prohibido);
        }
        let d: HashMap<String, String> = doc
            .as_object()
            .ok_or(Error::Servicio)?
            .iter()
            .filter_map(|(clave, valor)| Some((clave.clone(), valor.as_str()?.to_owned())))
            .collect();
        let comprobante = doc["comprobante"]["base64"]
            .as_str()
            .ok_or(Error::Campo("Adjunta el comprobante bancario."))?;
        let archivo = STANDARD
            .decode(comprobante)
            .map_err(|_| Error::Campo("El comprobante no es válido."))?;
        if archivo.len() > MAX_COMPROBANTE || formato(&archivo).is_none() {
            return Err(Error::Campo("Adjunta un PDF, JPG o PNG de hasta 5 MB."));
        }
        let (id, registrada) = guardar_transferencia(db, c, &d, comprobante)?;
        if json {
            let pago = datos::pago(db, c, id)?;
            let prueba_vigente = pago.prueba_hasta.unwrap_or(0) > datos::ahora(db)?;
            return Ok(transferencia_recibida(id, registrada, prueba_vigente, true));
        }
        let destino = if registrada {
            RUTA.to_owned()
        } else {
            format!("/registro/completar/{id}")
        };
        Ok(Redirect::to(&destino).into_response())
    })
    .await
}

fn formato(datos: &[u8]) -> Option<&'static str> {
    if datos.starts_with(b"%PDF-") {
        Some("pdf")
    } else if datos.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if datos.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else {
        None
    }
}

fn empresa_para_transferir(db: &mut Conexion, c: &datos::Cuenta, id: u64) -> Result<u64, Error> {
    db.exec_first::<u64, _>(
        "SELECT id_empresa FROM saas_empresas WHERE id=? AND id_cuenta=? AND id_empresa IS NOT NULL",
        (id, c.id),
    )?.ok_or(Error::Prohibido)
}

fn horas_prueba(dia_iso: u64) -> u64 {
    if (5..=7).contains(&dia_iso) { 72 } else { 36 }
}

fn guardar_transferencia(
    db: &mut Conexion,
    c: &datos::Cuenta,
    d: &HashMap<String, String>,
    comprobante: &str,
) -> Result<(u64, bool), Error> {
    let referencia = d.get("referencia").map_or("", |s| s.trim());
    if !(3..=80).contains(&referencia.len())
        || !referencia
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./ ".contains(&b))
        || !referencia.bytes().any(|b| b.is_ascii_alphanumeric())
    {
        return Err(Error::Campo(
            "Ingresa la referencia que figura en el comprobante bancario.",
        ));
    }
    let referencia = referencia.to_ascii_uppercase();
    let banco = d
        .get("banco_receptor")
        .and_then(|valor| valor.parse::<u64>().ok())
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Campo(
            "Vuelve a abrir el formulario para consultar la cuenta receptora.",
        ))?;
    let solicitud = d
        .get("empresa")
        .map(|valor| valor.parse::<u64>())
        .transpose()
        .map_err(|_| Error::Prohibido)?;
    db.escritura(|db| {
        if !bancos::publicado(db, banco)? {
            return Err(Error::Campo("La cuenta receptora no está disponible. Vuelve al panel para revisar los medios de pago."));
        }
        let id = match solicitud {
            Some(id) => {
                empresa_para_transferir(db, c, id)?;
                datos::nuevo_pago(db, c, id, d.get("plan").map_or("", String::as_str), "transfer", None)?
            }
            None => datos::solicitar_compra_en(db, c, d, "transfer")?,
        };
        let pago = datos::pago(db, c, id)?;
        if pago.estado == "transferencia" {
            return Ok((id, solicitud.is_some()));
        }
        if pago.estado != "pendiente" {
            return Err(Error::Campo("Consulta el estado de tu transferencia antes de intentar otro pago."));
        }
        if db.exec_first::<u64, _>("SELECT id FROM saas_pagos WHERE referencia_transferencia=?", (&referencia,))?.is_some() {
            return Err(Error::Campo("Esta referencia de transferencia ya se registró."));
        }
        let (dia, anterior): (u64, Option<u64>) = db.exec_first(
            "SELECT EXTRACT(ISODOW FROM CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil')::bigint,
                (SELECT MIN(p.prueba_hasta) FROM saas_pagos p WHERE p.id_saas_empresa=?
                 AND p.modo='transfer' AND p.estado='rejected' AND p.created_at > COALESCE(
                    (SELECT MAX(aplicado_at) FROM saas_pagos WHERE id_saas_empresa=? AND estado='aplicado'), timestamp '1970-01-01'))",
            (pago.solicitud, pago.solicitud),
        )?.ok_or(Error::Servicio)?;
        let vence = anterior.unwrap_or(datos::ahora(db)? + horas_prueba(dia) * 3600);
        db.exec_drop("UPDATE saas_pagos SET estado='transferencia',referencia_transferencia=?,comprobante_transferencia=?,prueba_hasta=?,id_banco_receptor=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",
            (&referencia, comprobante, vence, banco, id))?;
        Ok((id, solicitud.is_some()))
    })
}

async fn revision(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, false, |db, c, _, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        let mut html = String::from(r#"<header class="d-flex flex-wrap justify-content-between gap-2 mb-3"><h1 class="h3">Transferencias por revisar</h1><a class="btn btn-outline-secondary" href="/registro/planes">Volver a planes</a></header><p>Confirma el abono en la cuenta bancaria antes de aprobar una transferencia.</p>
            <div class="card table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Empresa</th><th>Cuenta receptora</th><th>Referencia</th><th>Total</th><th>Comprobante</th><th>Acciones</th></tr></thead><tbody>"#);
        let pendientes = db.exec::<(u64, String, String, u64, Option<String>, Option<String>), _>(
            "SELECT p.id,p.correo,p.referencia_transferencia,p.monto,e.razon_social,
                    CASE WHEN b.id IS NOT NULL THEN CONCAT(b.nombre,' · •••• ',RIGHT(b.numero,4)) END
             FROM saas_pagos p JOIN saas_empresas e ON e.id=p.id_saas_empresa
             LEFT JOIN saas_bancos_receptores b ON b.id=p.id_banco_receptor
             WHERE p.modo='transfer' AND p.estado='transferencia' ORDER BY p.id DESC LIMIT 100", (),
        )?;
        if pendientes.is_empty() {
            html.push_str(r#"<tr><td colspan="6" class="text-center text-body-secondary py-4">No hay transferencias pendientes.</td></tr>"#);
        }
        for (id, correo, referencia, monto, empresa, banco) in pendientes {
            write!(html, r#"<tr><td>{}<div class="small text-body-secondary">{}</div></td><td>{}</td><td>{}</td><td>USD {}</td><td><a href="/registro/transferencias/{id}/comprobante">Descargar</a></td>
                <td><form method="post" action="/registro/transferencias/{id}/resolver" class="d-flex flex-wrap gap-2"><button class="btn btn-sm btn-primary" name="decision" value="aprobar">Confirmar abono</button><button class="btn btn-sm btn-outline-danger" name="decision" value="rechazar">Rechazar</button></form></td></tr>"#,
                e(empresa.as_deref().unwrap_or("Empresa por registrar")), e(&correo), e(banco.as_deref().unwrap_or("Sin cuenta registrada")), e(&referencia), vista::dinero(monto)).unwrap();
        }
        html.push_str("</tbody></table></div>");
        Ok(vista::pagina("Transferencias por revisar", &html).into_response())
    }).await
}

async fn comprobante(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    atender(estado, h, false, move |db, c, _, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        let dato: String = db.exec_first("SELECT comprobante_transferencia FROM saas_pagos WHERE id=? AND modo='transfer' AND comprobante_transferencia IS NOT NULL", (id,))?
            .ok_or(Error::Campo("No se encontró el comprobante."))?;
        let bytes = STANDARD.decode(dato).map_err(|_| Error::Servicio)?;
        let extension = formato(&bytes).ok_or(Error::Servicio)?;
        let descarga = format!("attachment; filename=\"transferencia-{id}.{extension}\"");
        Ok(([
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CONTENT_DISPOSITION, descarga.as_str()),
            (header::CACHE_CONTROL, "no-store"),
        ], bytes).into_response())
    }).await
}

async fn resolver(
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
    atender(estado, h, false, move |db, c, _, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        let aprobar = match d.get("decision").map(String::as_str) {
            Some("aprobar") => true,
            Some("rechazar") => false,
            _ => return Err(Error::Campo("Selecciona qué hacer con la transferencia.")),
        };
        revisar(db, c.usuario, id, aprobar)?;
        Ok(Redirect::to(REVISION).into_response())
    })
    .await
}

fn revisar(db: &mut Conexion, revisor: u64, id: u64, aprobar: bool) -> Result<(), Error> {
    db.escritura(|db| {
        let (titular, empresa): (u64, Option<u64>) = db.exec_first(
            "SELECT e.id_cuenta,e.id_empresa FROM saas_empresas e JOIN saas_pagos p ON p.id_saas_empresa=e.id WHERE p.id=? AND p.modo='transfer' FOR UPDATE OF e",
            (id,),
        )?.ok_or(Error::Prohibido)?;
        let estado: String = db.exec_first("SELECT estado FROM saas_pagos WHERE id=? FOR UPDATE", (id,))?.ok_or(Error::Prohibido)?;
        if matches!(estado.as_str(), "aplicado" | "pagado") && aprobar || estado == "rejected" && !aprobar {
            return Ok(());
        }
        if estado != "transferencia" {
            return Err(Error::Campo("Esta transferencia ya fue revisada."));
        }
        if aprobar && empresa.is_some() {
            let cuenta = datos::cuenta(db, titular)?;
            let pago = datos::pago(db, &cuenta, id)?;
            datos::activar_pago(db, &cuenta, &pago, None, None)?;
        } else {
            db.exec_drop("UPDATE saas_pagos SET estado=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",
                (if aprobar { "pagado" } else { "rejected" }, id))?;
        }
        db.exec_drop("UPDATE saas_pagos SET transferencia_revisada_por=?,transferencia_revisada_en=CURRENT_TIMESTAMP WHERE id=?", (revisor, id))?;
        Ok(())
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_viernes_a_domingo_la_revision_tiene_72_horas() {
        for (dia, horas) in [36, 36, 36, 36, 72, 72, 72].into_iter().enumerate() {
            assert_eq!(horas_prueba(dia as u64 + 1), horas);
        }
    }

    #[tokio::test]
    #[ignore = "requiere PostgreSQL local descartable con la revisión de transferencias"]
    async fn transferencia_habilita_prueba_con_cupos_y_activa_tras_la_revision() {
        let perfil =
            std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        let mut estado = nativo::pruebas::estado_prueba();
        estado.base = nativo::configurar_base(&valores).unwrap();
        let mut db = Conexion::abrir(estado.base.clone()).unwrap();
        let admin = db.exec_first::<u64, _>("SELECT id FROM users WHERE is_admin AND is_admin_global AND activo AND NOT debe_cambiar_clave LIMIT 1", ())
            .unwrap().unwrap_or_else(|| crate::modulos::empresas::insertar_id(&mut db,
                "INSERT INTO users(name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave)
                 VALUES ('Admin de pruebas','admin-transferencia@example.invalid','prueba',TRUE,TRUE,TRUE,FALSE)", ()).unwrap());
        let menu = db
            .exec_first::<u64, _>(
                "SELECT id FROM menu WHERE ruta='clientes.index' AND activo LIMIT 1",
                (),
            )
            .unwrap()
            .unwrap();
        let plan = HashMap::from([
            ("nombre".into(), "Solo clientes".into()),
            ("meses".into(), "1".into()),
            ("monto".into(), "35".into()),
            ("gravado".into(), "0".into()),
            ("impuesto".into(), "0".into()),
            ("activo".into(), "1".into()),
            ("usuarios".into(), "1".into()),
            ("documentos".into(), "1".into()),
            ("modulos".into(), "seleccion".into()),
            (format!("opcion_{menu}"), "1".into()),
        ]);
        datos::guardar_plan(&mut db, admin, &plan).unwrap();
        let codigo = datos::planes(&mut db)
            .unwrap()
            .into_iter()
            .find(|p| p.condiciones.nombre == "Solo clientes")
            .unwrap()
            .codigo;
        let desafio = datos::solicitar(
            &mut db,
            None,
            &HashMap::from([("email".into(), "alta-transferencia@example.invalid".into())]),
        )
        .unwrap();
        let titular = datos::confirmar(&mut db, None, &desafio.id, &desafio.codigo.unwrap())
            .unwrap()
            .unwrap();
        let cuenta = datos::cuenta(&mut db, titular).unwrap();
        let archivo = "%PDF-1.4\nComprobante de prueba";
        let cabeceras = |usuario| {
            let mut h = HeaderMap::new();
            h.insert(
                header::HOST,
                header::HeaderValue::from_static("127.0.0.1:8083"),
            );
            h.insert(
                header::ORIGIN,
                header::HeaderValue::from_static("http://127.0.0.1:8083"),
            );
            let sesion = nativo::emitir_sesion(&estado, &h, usuario, false);
            let cookie = sesion.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap();
            h.insert(
                header::COOKIE,
                header::HeaderValue::from_str(cookie).unwrap(),
            );
            h
        };
        let h = cabeceras(titular);
        let mut h_modal = h.clone();
        h_modal.insert(header::ACCEPT, header::HeaderValue::from_static("application/json"));
        let leer_modal = |respuesta: Response| async move {
            assert!(!respuesta.headers().contains_key(header::LOCATION));
            serde_json::from_slice::<serde_json::Value>(&to_bytes(respuesta.into_body(), 100_000).await.unwrap()).unwrap()
        };
        let admin_h = cabeceras(admin);
        let solicitud_banco = |revision, nombre, numero, habilitado| {
            Request::builder()
                .method("POST")
                .header(header::CONTENT_TYPE, "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "revision": revision, "nombre": nombre, "titular": "Titular de prueba",
                        "tipo": "Corriente", "numero": numero, "habilitado": habilitado,
                    })
                    .to_string(),
                ))
                .unwrap()
        };
        assert!(bancos::vigente(&mut db).unwrap().is_none());
        let sin_banco = formulario(State(estado.clone()), h.clone(), Query(HashMap::new())).await;
        assert_eq!(sin_banco.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let sin_permiso = bancos::guardar(
            State(estado.clone()),
            h.clone(),
            solicitud_banco(0, "Banco ficticio", "0000", "1"),
        )
        .await;
        assert_eq!(sin_permiso.status(), StatusCode::FORBIDDEN);
        let invalido = bancos::guardar(
            State(estado.clone()),
            admin_h.clone(),
            solicitud_banco(0, "Banco ficticio", "000A", "1"),
        )
        .await;
        assert_eq!(invalido.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let guardado = bancos::guardar(
            State(estado.clone()),
            admin_h.clone(),
            solicitud_banco(0, "Banco de prueba", "0000123456", "1"),
        )
        .await;
        assert_eq!(guardado.status(), StatusCode::SEE_OTHER);
        let banco = bancos::vigente(&mut db).unwrap().unwrap();
        let checkout = formulario(State(estado.clone()), h.clone(), Query(HashMap::new())).await;
        assert_eq!(checkout.status(), StatusCode::OK);
        let html = String::from_utf8(
            to_bytes(checkout.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("0000123456"));
        assert!(html.contains("Número de referencia del comprobante"));
        assert!(html.contains("PDF, JPG o PNG de hasta 5 MB"));
        assert!(html.contains(&format!(r#"name="banco_receptor" value="{}""#, banco.id)));
        let datos_transferencia: HashMap<String, String> = HashMap::from([
            ("plan".into(), codigo),
            ("documento".into(), "0923456789".into()),
            ("referencia".into(), "PRUEBA-549".into()),
            ("banco_receptor".into(), banco.id.to_string()),
        ]);
        let pago_anterior = datos::solicitar_compra(&mut db, &cuenta, &datos_transferencia, "live").unwrap();
        let panel = nativo::pagina(State(estado.clone()), h.clone()).await;
        let panel = to_bytes(panel.into_body(), 100_000).await.unwrap();
        assert!(String::from_utf8_lossy(&panel).contains("Pagar por transferencia o depósito"));
        let bloqueo = formulario(State(estado.clone()), h.clone(), Query(HashMap::new())).await;
        assert_eq!(bloqueo.status(), StatusCode::OK);
        let bloqueo = to_bytes(bloqueo.into_body(), 100_000).await.unwrap();
        let bloqueo = String::from_utf8_lossy(&bloqueo);
        assert!(bloqueo.contains(&format!("/registro/transferencia/comprobar/{pago_anterior}")));
        assert!(!bloqueo.contains("0000123456"));
        let bloqueo_modal = formulario(State(estado.clone()), h_modal.clone(), Query(HashMap::new())).await;
        assert_eq!(bloqueo_modal.status(), StatusCode::OK);
        let bloqueo_modal = leer_modal(bloqueo_modal).await;
        let contenido = bloqueo_modal["contenido"].as_str().unwrap();
        assert!(contenido.contains("data-transferencia-comprobar"));
        assert!(!contenido.contains("0000123456"));
        let mut estado_consulta = estado.clone();
        estado_consulta.registro = super::super::gateway::Configuracion::leer(|k| match k {
            "AITROL_PASARELA_URL" => "https://registro.example.invalid".into(),
            "AITROL_PASARELA_TOKEN" => "prueba-token".into(),
            _ => String::new(),
        });
        estado_consulta.registro.simulador = Some(std::sync::Arc::new(|metodo, ruta, _| {
            assert_eq!(metodo, "GET");
            assert!(ruta.starts_with("/api/v1/payments/reference/"));
            (404, json!({}))
        }));
        let revision_modal = comprobar_payphone(State(estado_consulta.clone()), h_modal.clone(), Path(pago_anterior)).await;
        assert_eq!(revision_modal.status(), StatusCode::OK);
        let revision_modal = leer_modal(revision_modal).await;
        assert!(revision_modal["formulario"].as_str().unwrap().ends_with("&pendiente=1"));
        assert!(matches!(guardar_transferencia(&mut db, &cuenta, &datos_transferencia, &STANDARD.encode(archivo)), Err(Error::Campo(_))));
        let orden = datos::pago(&mut db, &cuenta, pago_anterior).unwrap();
        let situacion = std::sync::Arc::new(std::sync::Mutex::new("pending"));
        let simulada = situacion.clone();
        estado_consulta.registro.simulador = Some(std::sync::Arc::new(move |metodo, _, _| {
            let verificacion = *simulada.lock().unwrap();
            let aprobado = verificacion == "confirmed";
            (200, json!({"id":"00000000000000000000000000000003","reference":orden.referencia,
                "provider":"payphone","mode":"live","currency":"USD","demo":false,
                "amount":orden.monto,"amountWithTax":orden.gravado,"tax":orden.impuesto,
                "status":if aprobado { "paid" } else { "pending" },
                "transactionId":aprobado.then_some(123456783),"confirmed_at":aprobado.then_some("2026-12-29T13:00:00Z"),
                "payment_url":null,"expires_at":"2020-01-01T00:00:00Z",
                "verification":(metodo=="POST").then_some(verificacion)}))
        }));
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (pago_anterior,)).unwrap();
        let sin_resultado = comprobar_payphone(State(estado_consulta.clone()), h_modal.clone(), Path(pago_anterior)).await;
        assert_eq!(sin_resultado.status(), StatusCode::OK);
        assert!(leer_modal(sin_resultado).await["formulario"].as_str().unwrap().ends_with("&pendiente=1"));
        assert_eq!(datos::pago(&mut db, &cuenta, pago_anterior).unwrap().estado, "vencido_revision");
        let aviso = formulario(State(estado_consulta.clone()), h_modal.clone(), Query(HashMap::new())).await;
        let aviso = leer_modal(aviso).await;
        let aviso = aviso["contenido"].as_str().unwrap();
        assert!(aviso.contains(vista::PAGO_VENCIDO));
        assert!(!aviso.contains("0000123456"));
        assert!(matches!(guardar_transferencia(&mut db, &cuenta, &datos_transferencia, &STANDARD.encode(archivo)), Err(Error::Campo(_))));
        *situacion.lock().unwrap() = "lookup_denied";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (pago_anterior,)).unwrap();
        let disponible = formulario(State(estado_consulta.clone()), h.clone(), Query(HashMap::new())).await;
        assert_eq!(disponible.status(), StatusCode::OK);
        let disponible = to_bytes(disponible.into_body(), 100_000).await.unwrap();
        assert!(String::from_utf8_lossy(&disponible).contains("0000123456"));
        assert_eq!(datos::pago(&mut db, &cuenta, pago_anterior).unwrap().estado, "vencido_transferible");
        let disponible_modal = formulario(State(estado.clone()), h_modal.clone(), Query(HashMap::new())).await;
        let disponible_modal = leer_modal(disponible_modal).await;
        let contenido = disponible_modal["contenido"].as_str().unwrap();
        assert!(contenido.contains("data-transferencia-enviar"));
        assert!(contenido.contains(r#"for="documento-transferencia""#));
        let mut plan_invalido = datos_transferencia.clone();
        plan_invalido.insert("plan".into(), "no-disponible".into());
        assert!(matches!(guardar_transferencia(&mut db, &cuenta, &plan_invalido, &STANDARD.encode(archivo)), Err(Error::Campo(_))));
        assert_eq!(datos::pago(&mut db, &cuenta, pago_anterior).unwrap().estado, "vencido_transferible");
        let deshabilitado = bancos::guardar(
            State(estado.clone()),
            admin_h.clone(),
            solicitud_banco(banco.id, "Otro banco", "0000789012", ""),
        )
        .await;
        assert_eq!(deshabilitado.status(), StatusCode::SEE_OTHER);
        assert!(bancos::vigente(&mut db).unwrap().is_none());
        let desactualizado = bancos::guardar(
            State(estado.clone()),
            admin_h.clone(),
            solicitud_banco(banco.id, "Banco anterior", "0000123456", "1"),
        )
        .await;
        assert_eq!(desactualizado.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let mut multipart = String::new();
        for (nombre, valor) in &datos_transferencia {
            write!(multipart, "--banco-pruebas\r\nContent-Disposition: form-data; name=\"{nombre}\"\r\n\r\n{valor}\r\n").unwrap();
        }
        write!(multipart, "--banco-pruebas\r\nContent-Disposition: form-data; name=\"comprobante\"; filename=\"prueba.pdf\"\r\n\r\n{archivo}\r\n--banco-pruebas--\r\n").unwrap();
        let solicitud = || Request::builder()
            .method("POST")
            .header(
                header::CONTENT_TYPE,
                "multipart/form-data; boundary=banco-pruebas",
            )
            .body(axum::body::Body::from(multipart.clone()))
            .unwrap();
        let recibido = registrar(State(estado.clone()), h_modal, solicitud()).await;
        assert_eq!(recibido.status(), StatusCode::OK);
        let recibido = leer_modal(recibido).await;
        assert_eq!(recibido["actualizar"], true);
        assert!(recibido["contenido"].as_str().unwrap().contains("Comprobante recibido"));
        let respuesta = registrar(State(estado.clone()), h.clone(), solicitud()).await;
        assert_eq!(respuesta.status(), StatusCode::SEE_OTHER);
        let id = respuesta.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .strip_prefix("/registro/completar/")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        assert_eq!(
            db.exec_first::<u64, _>("SELECT id_banco_receptor FROM saas_pagos WHERE id=?", (id,))
                .unwrap(),
            Some(banco.id)
        );
        let revision_admin = revision(State(estado.clone()), admin_h).await;
        let html = String::from_utf8(
            to_bytes(revision_admin.into_body(), 100_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("Banco de prueba · •••• 3456"));
        assert!(!html.contains("Otro banco"));
        assert_eq!(
            comprobante(State(estado.clone()), h, Path(id))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        let descarga = comprobante(State(estado.clone()), cabeceras(admin), Path(id)).await;
        assert_eq!(descarga.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(descarga.into_body(), 1024).await.unwrap().as_ref(),
            archivo.as_bytes()
        );
        let p = datos::pago(&mut db, &cuenta, id).unwrap();
        assert_eq!(p.estado, "transferencia");
        assert_ne!(id, pago_anterior);
        let anterior = datos::pago(&mut db, &cuenta, pago_anterior).unwrap();
        assert_ne!(anterior.referencia, p.referencia);
        assert_eq!(anterior.estado, "vencido_transferencia");
        *situacion.lock().unwrap() = "confirmed";
        db.exec_drop("UPDATE saas_pagos SET ultima_consulta=0 WHERE id=?", (pago_anterior,)).unwrap();
        let tardio = super::super::procesar_pago(&mut db, &cuenta, &estado_consulta, pago_anterior, false).unwrap();
        assert_eq!(tardio.pago.estado, "cobro_en_revision");
        assert_eq!(datos::pago(&mut db, &cuenta, id).unwrap().estado, "transferencia");
        assert!(
            (129_550..=259_200)
                .contains(&(p.prueba_hasta.unwrap() - datos::ahora(&mut db).unwrap()))
        );
        assert_eq!(
            guardar_transferencia(
                &mut db,
                &cuenta,
                &datos_transferencia,
                &STANDARD.encode(archivo)
            )
            .unwrap()
            .0,
            id
        );
        let ficha = HashMap::from([
            ("ruc".into(), "1799876549001".into()),
            ("razon_social".into(), "Empresa temporal".into()),
        ]);
        datos::completar_empresa(&mut db, &cuenta, id, &ficha).unwrap();
        let empresa = datos::cuenta(&mut db, titular).unwrap().empresa.unwrap();
        assert!(datos::empresa_vigente(&mut db, empresa).unwrap());
        let alcance = super::super::prueba::Alcance::vigente(&mut db, empresa)
            .unwrap()
            .unwrap();
        assert!(alcance.permite("/clientes"));
        assert!(!alcance.permite("/inventarios/productos"));
        let cabecera = crate::modulos::panel::infraestructura::Cuenta::cargar(&mut db, titular)
            .unwrap().unwrap().cabecera(&mut db, None, 2026).unwrap();
        assert!(cabecera.administrador && !cabecera.superadministrador);
        assert!(!cabecera.ambulatorio && !cabecera.hospitalizacion);
        assert!(!super::super::prueba::puede_habilitar_usuario(&mut db, empresa).unwrap());
        let documento = |ambiente: char, final_: char| {
            format!("{}{ambiente}{}{final_}", "0".repeat(23), "0".repeat(24))
        };
        let reservar = |db: &mut Conexion, clave: String| -> Result<(), Error> {
            db.escritura(|tx| {
                super::super::prueba::reservar_documento(tx, empresa, &clave)?.map_err(Error::Campo)
            })
        };
        assert!(reservar(&mut db, documento('2', '1')).is_err());
        assert!(reservar(&mut db, documento('1', '1')).is_ok());
        assert!(reservar(&mut db, documento('1', '1')).is_ok());
        assert!(reservar(&mut db, documento('1', '2')).is_err());
        db.exec_drop("UPDATE saas_pagos SET prueba_hasta=1 WHERE id=?", (id,))
            .unwrap();
        assert!(!datos::empresa_vigente(&mut db, empresa).unwrap());
        revisar(&mut db, admin, id, true).unwrap();
        revisar(&mut db, admin, id, true).unwrap();
        assert!(datos::empresa_vigente(&mut db, empresa).unwrap());
        assert_eq!(
            datos::pago(&mut db, &cuenta, id).unwrap().estado,
            "aplicado"
        );
        assert!(
            super::super::prueba::activa(&mut db, empresa)
                .unwrap()
                .is_none()
        );
        assert!(!super::super::prueba::puede_habilitar_usuario(&mut db, empresa).unwrap());
        assert!(reservar(&mut db, documento('1', '2')).is_ok());
        let primero = documento('2', '1');
        let segundo = documento('2', '2');
        assert!(reservar(&mut db, primero.clone()).is_ok());
        assert!(reservar(&mut db, primero.clone()).is_ok());
        assert!(matches!(reservar(&mut db, segundo.clone()), Err(Error::Campo(mensaje)) if mensaje.contains("cupo mensual")));
        db.exec_drop("UPDATE saas_emisiones SET mes=mes - INTERVAL '1 month' WHERE id_empresa=? AND clave_acceso=?", (empresa, &primero)).unwrap();
        assert!(reservar(&mut db, segundo.clone()).is_ok());
        assert!(reservar(&mut db, primero).is_ok());
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM saas_emisiones WHERE id_empresa=?", (empresa,)).unwrap(), Some(2));
    }
}
