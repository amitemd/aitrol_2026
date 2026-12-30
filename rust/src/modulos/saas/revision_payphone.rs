use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};

use crate::{
    modulos::configuracion::{importaciones::identificador, persistencia::marca},
    nativo::{self, Estado},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{Error, atender, datos, gateway::Confirmacion, origen, vista};

pub(super) const RUTA: &str = "/registro/planes/payphone";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(listado))
        .route("/registro/planes/payphone/{id}", post(revisar))
}

async fn listado(State(estado): State<Estado>, h: HeaderMap, Query(filtros): Query<HashMap<String, String>>) -> Response {
    atender(estado, h, false, move |db, c, _, _| {
        if !c.global { return Err(Error::Prohibido); }
        let orden = filtros.get("orden").map(|valor| valor.trim().trim_start_matches('#')).filter(|valor| !valor.is_empty())
            .map(|valor| valor.parse::<i64>().ok().filter(|id| *id > 0).ok_or(Error::Campo("Ingresa un número de orden válido.")))
            .transpose()?;
        let id = orden.unwrap_or_default();
        let filas = db.exec::<(u64, String, u64, String, String, Option<u64>), _>(
            "SELECT id,correo,monto,estado,id_pago,transaccion FROM saas_pagos WHERE modo='live'
             AND id_pago IS NOT NULL AND estado IN ('pending','review','vencido_revision','vencido_transferible','vencido_transferencia','cambiado_transferencia','cobro_en_revision','cerrado_revision','vencido')
             AND (?=CAST(0 AS BIGINT) OR id=?) ORDER BY CASE WHEN estado='cobro_en_revision' THEN 0 WHEN estado IN ('cerrado_revision','vencido') THEN 2 ELSE 1 END,id DESC LIMIT 100", (id,id),
        )?;
        let mut html = encabezado();
        html.push_str(r#"<h1 class="h3">Revisión de pagos PayPhone</h1><p>Busca la orden en <strong>PayPhone Business → Ventas</strong>. Verifica el identificador y el importe.</p>
            <p>Registra el cierre manual solo cuando tengas confirmación de que el enlace vencido quedó sin cobro. Usa la referencia de esa confirmación o del caso de soporte.</p>"#);
        write!(html,r#"<form method="get" action="{RUTA}" class="d-flex flex-wrap align-items-center gap-2 mb-3"><label for="orden-payphone">Orden Aitrol</label><input class="form-control w-auto" id="orden-payphone" name="orden" inputmode="numeric" value="{}"><button class="btn btn-outline-primary">Buscar</button></form>"#,
            orden.map(|v| v.to_string()).unwrap_or_default()).unwrap();
        html.push_str(r#"<div class="card table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Orden</th><th>Importe</th><th>Referencia PayPhone</th><th>Acciones</th></tr></thead><tbody>"#);
        if filas.is_empty() {
            html.push_str(r#"<tr><td colspan="4" class="text-center p-4">No hay pagos por revisar.</td></tr>"#);
        }
        for (id, correo, monto, estado, id_pago, tx) in filas {
            write!(html,r#"<tr><td><strong>#{id}</strong><div class="small text-body-secondary">{}</div></td><td>USD {}</td><td><code>{}</code></td><td>"#,
                e(&correo), vista::dinero(monto), e(&id_pago)).unwrap();
            if estado == "cobro_en_revision" {
                write!(html, "<strong>Cobro informado después del cierre</strong><div>Transacción {}. Concilia este abono en PayPhone Business.</div>", tx.unwrap_or_default()).unwrap();
            } else if estado == "cerrado_revision" {
                write!(html,r#"<p class="mb-1">Cierre sin cobro registrado</p><form method="post" action="{RUTA}/{id}"><button class="btn btn-sm btn-outline-secondary" name="accion" value="consultar">Volver a comprobar</button></form>"#).unwrap();
            } else if matches!(estado.as_str(), "vencido" | "vencido_transferencia" | "cambiado_transferencia") {
                let mensaje = match estado.as_str() {
                    "vencido_transferencia" => "Enlace vencido · cambió a transferencia",
                    "cambiado_transferencia" => "Cambió a transferencia",
                    _ => "Enlace vencido · sin cobro detectado",
                };
                write!(html,r#"<p class="mb-1">{mensaje}</p><form method="post" action="{RUTA}/{id}"><button class="btn btn-sm btn-outline-secondary" name="accion" value="consultar">Volver a comprobar</button></form>"#).unwrap();
            } else {
                if matches!(estado.as_str(), "vencido_revision" | "vencido_transferible") {
                    html.push_str("<p class=\"mb-1\">Enlace vencido · cobro por revisar</p>");
                }
                write!(html,r#"<form method="post" action="{RUTA}/{id}" class="mb-2"><button class="btn btn-sm btn-outline-primary" name="accion" value="consultar">Comprobar en PayPhone</button></form>
                  <details><summary>Registrar cierre sin cobro</summary><form method="post" action="{RUTA}/{id}" class="d-grid gap-2 mt-2">
                  <label for="evidencia-{id}">Referencia de la confirmación</label><input class="form-control" id="evidencia-{id}" name="evidencia" required minlength="6" maxlength="100">
                  <label><input type="checkbox" name="confirmado" value="1" required> Verifiqué que este intento terminó sin cobro.</label>
                  <button class="btn btn-sm btn-outline-primary" name="accion" value="cerrar">Habilitar otro intento</button></form></details>"#).unwrap();
            }
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div>");
        Ok(pagina(&html))
    }).await
}

async fn revisar(State(estado): State<Estado>, h: HeaderMap, Path(id): Path<u64>, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) { return r; }
    let datos = match nativo::datos_web(req).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    atender(estado, h, false, move |db, c, estado, _| {
        if !c.global { return Err(Error::Prohibido); }
        let evidencia = evidencia(&datos)?;
        let titular: u64 = db.exec_first(
            "SELECT s.id_cuenta FROM saas_pagos p JOIN saas_empresas s ON s.id=p.id_saas_empresa WHERE p.id=? AND p.modo='live' AND p.id_pago IS NOT NULL", (id,),
        )?.ok_or(Error::Prohibido)?;
        let cuenta = datos::cuenta(db, titular)?;
        let pago = datos::reservar_consulta(db, &cuenta, id)?;
        if !pago.vencido_por_revisar() && !matches!(pago.estado.as_str(), "pending" | "review")
            && !(matches!(pago.estado.as_str(), "cerrado_revision" | "vencido" | "vencido_transferencia" | "cambiado_transferencia") && evidencia.is_none())
        {
            return Err(Error::Campo("Esta orden ya no está pendiente de revisión."));
        }
        let remoto = estado.registro.consultar(&pago, false)?.ok_or(Error::Servicio)?;
        if let Some(referencia) = evidencia
            && matches!(remoto.estado.as_str(), "pending" | "review")
        {
            cerrar(db, c.usuario, &pago, &remoto, referencia)?;
            return Ok(resultado("Cierre registrado. El titular ya puede generar otro enlace o elegir transferencia."));
        }
        datos::aplicar(db, &cuenta, &pago, &remoto)?;
        let revisado = datos::pago(db, &cuenta, id)?;
        if revisado.estado == "cobro_en_revision" {
            return Ok(resultado("PayPhone informó un cobro después del cierre y ya existe otro intento. El cobro quedó por conciliar."));
        }
        if revisado.estado == "vencido" {
            return Ok(resultado(vista::PAGO_VENCIDO_SIN_COBRO));
        }
        if revisado.estado == "cambiado_transferencia" {
            return Ok(resultado("El titular eligió transferencia. La orden bancaria sigue su propio proceso de revisión."));
        }
        if revisado.vencido_por_revisar() || revisado.estado == "vencido_transferencia" {
            return Ok(resultado("El enlace venció. Verifica el cobro en PayPhone Business antes de registrar el cierre."));
        }
        Ok(resultado(match remoto.estado.as_str() {
            "paid" => "PayPhone confirmó el cobro. El pago ya está registrado en Aitrol.",
            "canceled" | "rejected" => "PayPhone confirmó el cierre. El titular puede generar otro enlace.",
            _ => "PayPhone sigue sin confirmar el resultado. Revisa la orden en PayPhone Business.",
        }))
    }).await
}

fn evidencia(datos: &HashMap<String, String>) -> Result<Option<&str>, Error> {
    match datos.get("accion").map(String::as_str) {
        Some("consultar") => Ok(None),
        Some("cerrar") => datos.get("evidencia").map(|v| v.trim())
            .filter(|v| datos.get("confirmado").is_some_and(|valor| valor == "1")
                && (6..=100).contains(&v.chars().count()) && !v.chars().any(char::is_control))
            .map(Some).ok_or(Error::Campo("Confirma el resultado e ingresa la referencia de la revisión.")),
        _ => Err(Error::Campo("Selecciona una acción de revisión.")),
    }
}

fn cerrar(db: &mut Conexion, revisor: u64, pago: &datos::Pago, remoto: &Confirmacion, referencia: &str) -> Result<(), Error> {
    if remoto.transaccion.is_some() || remoto.conciliacion_en_curso || !datos::enlace_vencido(db, remoto)?
    {
        return Err(Error::Campo("Revisa el resultado en PayPhone. El cierre manual requiere un enlace vencido y una orden sin transacción identificada ni confirmación en curso."));
    }
    db.escritura(|db| {
        let (_, empresa): (u64, Option<u64>) = db.exec_first("SELECT id,id_empresa FROM saas_empresas WHERE id=? FOR UPDATE", (pago.solicitud,))?.ok_or(Error::Prohibido)?;
        let estado: String = db.exec_first("SELECT estado FROM saas_pagos WHERE id=? AND id_saas_empresa=? AND id_pago=? AND transaccion IS NULL FOR UPDATE", (pago.id, pago.solicitud, &remoto.id))?.ok_or(Error::Prohibido)?;
        if !matches!(estado.as_str(), "pending" | "review" | "vencido_revision" | "vencido_transferible") {
            return Err(Error::Campo("La orden cambió durante la revisión. Vuelve a comprobarla."));
        }
        let solicitud = identificador().ok_or(Error::Servicio)?;
        let evento = format!("PayPhone: cierre revisado sin cobro de orden #{} · {referencia}", pago.id);
        let marca = marca(db);
        db.exec_drop(&format!("INSERT INTO auditoria_eventos(id_empresa,id_usuario,nivel,origen,evento,solicitud,ruta,metodo,estado_http,modulo,created_at)
            VALUES (?,?,'warning','aplicacion',?,CAST(? AS uuid),?,'POST',200,'suscripciones',{marca})"),
            (empresa, revisor, evento, solicitud, RUTA))?;
        db.exec_drop("UPDATE saas_pagos SET estado='cerrado_revision',updated_at=CURRENT_TIMESTAMP WHERE id=?", (pago.id,))?;
        Ok(())
    })
}

fn encabezado() -> String {
    r#"<a class="btn btn-outline-secondary mb-3" href="/registro/planes">Volver a planes</a>"#.into()
}

fn resultado(mensaje: &str) -> Response {
    pagina(&format!(r#"<h1 class="h3">Revisión de PayPhone</h1><p>{}</p><a class="btn btn-primary" href="{RUTA}">Volver a pagos por revisar</a>"#, e(mensaje)))
}

fn pagina(contenido: &str) -> Response {
    ([ (header::CACHE_CONTROL, "no-store") ], vista::pagina("Revisión de PayPhone", contenido)).into_response()
}
