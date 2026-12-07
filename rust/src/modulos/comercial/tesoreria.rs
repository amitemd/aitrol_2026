use std::fmt::Write;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};

use super::{dominio::Ambito, http::id_documento, vista::importe};
use crate::{
    modulos::panel::{
        infraestructura::{self, Cuenta},
        presentacion::shell,
    },
    nativo::{Estado, espera_json, host_valido, id_sesion, idioma, redireccion_web},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[path = "conciliacion_tesoreria.rs"]
mod conciliaciones;
#[path = "listados_tesoreria.rs"]
pub(super) mod listados;

pub(super) fn rutas() -> axum::Router<Estado> {
    listados::rutas().merge(conciliaciones::rutas())
}

pub(super) async fn movimiento(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    atender(
        estado,
        headers,
        &id,
        "caja-bancos.movimientos.index",
        datos_movimiento,
    )
    .await
}

pub(super) async fn conciliacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    atender(
        estado,
        headers,
        &id,
        "caja-bancos.conciliacion.index",
        datos_conciliacion,
    )
    .await
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    id: &str,
    permiso: &'static str,
    vista: fn(&mut Conexion, &Ambito, &Cuenta, u64) -> mysql::Result<Option<String>>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_documento(id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sesion_vencida = || {
        if espera_json(&headers) {
            StatusCode::UNAUTHORIZED.into_response()
        } else {
            redireccion_web("/")
        }
    };
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return sesion_vencida();
    };
    let seleccion = estado.contexto(&headers);
    let idioma = idioma(&estado, &headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let error_db = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(estado.base).map_err(error_db)?;
        let cuenta = Cuenta::cargar(&mut db, usuario)
            .map_err(error_db)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta.empresa.ok_or(StatusCode::FORBIDDEN)?;
        if !cuenta.permiso(permiso, "leer") {
            return Err(StatusCode::FORBIDDEN);
        }
        if empresa.configuracion_inicial_pendiente {
            return Ok(redireccion_web("/"));
        }
        let (_, anio) = infraestructura::fecha(&mut db).map_err(error_db)?;
        let seleccion = seleccion
            .filter(|(id, _, _)| *id == empresa.id)
            .map(|(_, s, p)| (s, p));
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(error_db)?;
        let sucursal = cabecera.sucursal.ok_or(StatusCode::FORBIDDEN)?;
        let ambito = Ambito {
            empresa: empresa.id,
            sucursal,
            periodo: cabecera.periodo,
        };
        let contenido = vista(&mut db, &ambito, &cuenta, id)
            .map_err(error_db)?
            .ok_or(StatusCode::NOT_FOUND)?;
        Ok(shell(
            &cabecera,
            idioma,
            "Detalle de Caja y bancos",
            permiso,
            &contenido,
        )
        .into_response())
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(StatusCode::UNAUTHORIZED)) => sesion_vencida(),
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn datos_movimiento(
    db: &mut Conexion,
    ambito: &Ambito,
    cuenta: &Cuenta,
    id: u64,
) -> mysql::Result<Option<String>> {
    detalle_operacion(
        db,
        ambito,
        cuenta,
        id,
        "'ingreso','egreso','reversa'",
        "/caja-bancos/movimientos",
    )
}

fn detalle_operacion(
    db: &mut Conexion,
    ambito: &Ambito,
    cuenta: &Cuenta,
    id: u64,
    tipos: &str,
    ruta: &str,
) -> mysql::Result<Option<String>> {
    let fecha = db.sql("CAST(m.fecha AS CHAR)", "CAST(m.fecha AS TEXT)");
    let fila: Option<(String, String, String, Option<String>, u64, String, bool, Option<u64>, Option<u64>)> =
        db.exec_first(format!("SELECT {fecha},m.tipo,m.concepto,m.referencia,m.importe,m.moneda,
            EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=m.id_empresa AND r.id_reversa_de=m.id),
            m.id_reversa_de,m.id_factura_venta FROM cb_operaciones m
            WHERE m.id_empresa=? AND m.id_sucursal=? AND m.id=? AND m.tipo IN ({tipos})"),
            (ambito.empresa,ambito.sucursal,id))?;
    let Some((fecha, tipo, concepto, referencia, total, moneda, revertido, reversa, factura)) =
        fila
    else {
        return Ok(None);
    };
    let asientos: Vec<(String, i64, u64, u64)> = db.exec(
        "SELECT c.nombre,a.variacion,a.saldo_anterior,a.saldo FROM cb_asientos a
         JOIN cb_cuentas c ON c.id_empresa=a.id_empresa AND c.id=a.id_cuenta
         WHERE a.id_empresa=? AND c.id_sucursal=? AND a.id_operacion=? ORDER BY a.id",
        (ambito.empresa, ambito.sucursal, id),
    )?;
    let mut html = cabecera(db, ambito, cuenta, Some(id))?;
    campos(
        &mut html,
        [
            ("N.º de operación", id.to_string()),
            ("Fecha", fecha),
            ("Tipo", tipo),
            ("Concepto", concepto),
            ("Referencia", referencia.unwrap_or_else(|| "—".into())),
            ("Importe", importe(total)),
            ("Moneda", moneda),
            (
                "Estado",
                if revertido { "Revertido" } else { "Vigente" }.into(),
            ),
            (
                "Revierte la operación",
                reversa.map_or_else(|| "—".into(), |v| v.to_string()),
            ),
        ],
    );
    html.push_str(r#"</dl><div class="table-responsive"><table class="table align-middle mb-0">
        <caption class="visually-hidden">Movimientos en el libro de cuentas</caption><thead><tr>
        <th scope="col">Cuenta</th><th scope="col">Variación</th><th scope="col">Saldo anterior</th><th scope="col">Saldo</th></tr></thead><tbody>"#);
    for (nombre, variacion, anterior, saldo) in asientos {
        write!(
            html,
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            e(&nombre),
            importe_signado(variacion),
            importe(anterior),
            importe(saldo)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    cerrar(&mut html, factura, cuenta, ruta);
    Ok(Some(html))
}

fn datos_conciliacion(
    db: &mut Conexion,
    ambito: &Ambito,
    cuenta: &Cuenta,
    id: u64,
) -> mysql::Result<Option<String>> {
    let fecha = db.sql("CAST(x.fecha AS CHAR)", "CAST(x.fecha AS TEXT)");
    let fila: Option<(String,String,u64,String,String,i64,String,Option<u64>,Option<u64>,Option<u64>)> =
        db.exec_first(format!("SELECT {fecha},c.nombre,x.id_extracto,x.referencia,x.descripcion,x.importe,
            c.moneda,x.id_asiento,m.id,m.id_factura_venta FROM cb_lineas_extracto x
            JOIN cb_cuentas c ON c.id_empresa=x.id_empresa AND c.id=x.id_cuenta
            LEFT JOIN cb_asientos a ON a.id_empresa=x.id_empresa AND a.id=x.id_asiento AND a.id_cuenta=c.id
            LEFT JOIN cb_operaciones m ON m.id_empresa=a.id_empresa AND m.id=a.id_operacion AND m.id_sucursal=c.id_sucursal
            WHERE x.id_empresa=? AND c.id_sucursal=? AND x.id=?"),
            (ambito.empresa,ambito.sucursal,id))?;
    let Some((
        fecha,
        nombre,
        extracto,
        referencia,
        descripcion,
        total,
        moneda,
        asiento,
        operacion,
        factura,
    )) = fila
    else {
        return Ok(None);
    };
    let alta = db.sql("CAST(created_at AS CHAR)", "CAST(created_at AS TEXT)");
    let historial: Vec<(String, u64, Option<String>, Option<String>)> = db.exec(
        format!(
            "SELECT accion,id_asiento,motivo,{alta} FROM cb_conciliaciones
            WHERE id_empresa=? AND id_linea_extracto=? ORDER BY id"
        ),
        (ambito.empresa, id),
    )?;
    let mut html = cabecera(db, ambito, cuenta, operacion)?;
    campos(
        &mut html,
        [
            ("Fecha del banco", fecha),
            ("Banco", nombre),
            ("N.º de extracto", extracto.to_string()),
            ("Referencia", referencia),
            ("Descripción", descripcion),
            ("Importe", importe_signado(total)),
            ("Moneda", moneda),
            (
                "Estado",
                if asiento.is_some() {
                    "Conciliado"
                } else {
                    "Pendiente"
                }
                .into(),
            ),
        ],
    );
    html.push_str("</dl>");
    if !historial.is_empty() {
        html.push_str(r#"<h2 class="h6">Historial de conciliación</h2><ul class="list-group">"#);
        for (accion, asiento, motivo, fecha) in historial {
            let estado = if accion == "conciliar" {
                "Conciliado"
            } else {
                "Desconciliado"
            };
            let motivo = motivo.map_or_else(String::new, |m| {
                format!(
                    r#"<small class="d-block text-body-secondary">{}</small>"#,
                    e(&m)
                )
            });
            write!(html, r#"<li class="list-group-item d-flex flex-wrap justify-content-between">
                <span>{estado} · asiento {asiento}{motivo}</span><small class="text-body-secondary">{}</small></li>"#,
                e(fecha.as_deref().unwrap_or("—"))).unwrap();
        }
        html.push_str("</ul>");
    }
    cerrar(&mut html, factura, cuenta, "/caja-bancos/conciliacion");
    Ok(Some(html))
}

fn cabecera(
    db: &mut Conexion,
    ambito: &Ambito,
    cuenta: &Cuenta,
    operacion: Option<u64>,
) -> mysql::Result<String> {
    let mut html = String::from(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><h1 class="card-header fs-5">Detalle del registro</h1><div class="card-body"><dl class="row">"#,
    );
    if let Some(operacion) = operacion
        && let Some((id,numero)) = db.exec_first::<(u64,u64),_>(
            "SELECT id,numero FROM co_asientos WHERE id_empresa=? AND origen='tesoreria.operacion' AND id_origen=?
             ORDER BY id DESC LIMIT 1", (ambito.empresa,operacion))?
    {
        let enlace = super::trazabilidad::referencia((id,numero), cuenta.permiso("contabilidad.asientos.index", "leer"));
        write!(html, r#"<dt class="col-sm-5">Contabilidad</dt><dd class="col-sm-7">{enlace}</dd>"#).unwrap();
    }
    Ok(html)
}

fn campos(html: &mut String, campos: impl IntoIterator<Item = (&'static str, String)>) {
    for (etiqueta, valor) in campos {
        write!(
            html,
            r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7">{}</dd>"#,
            e(&valor)
        )
        .unwrap();
    }
}

fn cerrar(html: &mut String, factura: Option<u64>, cuenta: &Cuenta, listado: &str) {
    let ruta = factura
        .filter(|_| cuenta.permiso("ventas.documentos.index", "leer"))
        .map_or_else(
            || listado.into(),
            |id| format!("/ventas/documentos/{id}/trazabilidad"),
        );
    write!(html, r#"</div><div class="card-footer text-end"><a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cerrar</a></div></section></div></div>"#).unwrap();
}

fn importe_signado(valor: i64) -> String {
    let signo = if valor < 0 { "−" } else { "" };
    format!("{signo}{}", importe(valor.unsigned_abs()))
}
