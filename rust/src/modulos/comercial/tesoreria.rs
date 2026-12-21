use std::fmt::Write;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};

use super::{dominio::Ambito, http::id_documento};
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
#[path = "cuentas_tesoreria.rs"]
mod cuentas;
#[path = "operaciones_tesoreria.rs"]
pub(super) mod operaciones;
#[path = "listados_tesoreria.rs"]
pub(super) mod listados;

pub(super) fn rutas() -> axum::Router<Estado> {
    listados::rutas()
        .merge(conciliaciones::rutas())
        .merge(cuentas::rutas())
        .merge(operaciones::rutas())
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
    vista: fn(&mut Conexion, &Ambito, u64) -> mysql::Result<Option<String>>,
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
        let contenido = vista(&mut db, &ambito, id)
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

fn datos_movimiento(db: &mut Conexion, ambito: &Ambito, id: u64) -> mysql::Result<Option<String>> {
    detalle_operacion(
        db,
        ambito,
        id,
        "'ingreso','egreso','reversa'",
        "/caja-bancos/movimientos",
    )
}

fn detalle_operacion(
    db: &mut Conexion,
    ambito: &Ambito,
    id: u64,
    tipos: &str,
    ruta: &str,
) -> mysql::Result<Option<String>> {
    let fecha = db.sql("CAST(m.fecha AS CHAR)", "CAST(m.fecha AS TEXT)");
    let fila: Option<(String, String, String, Option<String>, i64, String, Option<u64>, Option<u64>,Option<String>)> =
        db.exec_first(format!("SELECT {fecha},m.tipo,m.concepto,m.referencia,m.importe,m.moneda,
            (SELECT r.id FROM cb_operaciones r WHERE r.id_empresa=m.id_empresa
             AND r.id_sucursal=m.id_sucursal AND r.id_reversa_de=m.id LIMIT 1),m.id_reversa_de,
            (SELECT CONCAT(t.nombre,' · •••• ',t.ultimos_digitos) FROM cb_cuentas t WHERE t.id_empresa=m.id_empresa AND t.id_sucursal=m.id_sucursal AND t.id=m.id_tarjeta_debito)
            FROM cb_operaciones m
            WHERE m.id_empresa=? AND m.id_sucursal=? AND m.id=? AND m.tipo IN ({tipos})"),
            (ambito.empresa,ambito.sucursal,id))?;
    let Some((fecha, tipo, concepto, referencia, total, moneda, reversion, reversa, tarjeta)) = fila else {
        return Ok(None);
    };
    let asientos: Vec<(String, i64, i64, i64)> = db.exec(
        "SELECT CASE WHEN c.tipo='tarjeta_credito' THEN CONCAT(c.nombre,' · Deuda') ELSE c.nombre END,
         CASE WHEN c.tipo='tarjeta_credito' THEN -a.variacion ELSE a.variacion END,a.saldo_anterior,a.saldo FROM cb_asientos a
         JOIN cb_cuentas c ON c.id_empresa=a.id_empresa AND c.id=a.id_cuenta
         WHERE a.id_empresa=? AND c.id_sucursal=? AND a.id_operacion=? ORDER BY a.id",
        (ambito.empresa, ambito.sucursal, id),
    )?;
    let mut html = cabecera(db, ambito, Some(id), reversion)?;
    campos(
        &mut html,
        [
            ("N.º de operación", id.to_string()),
            ("Fecha", fecha),
            ("Tipo", listados::nombre_tipo(&tipo).into()),
            ("Concepto", concepto),
            ("Referencia", referencia.unwrap_or_else(|| "—".into())),
            ("Importe", importe_signado(total)),
            ("Moneda", moneda),
            (
                "Estado",
                if reversion.is_some() {
                    "Revertido"
                } else {
                    "Registrado"
                }
                .into(),
            ),
            (
                "Revierte la operación",
                reversa.map_or_else(|| "—".into(), |v| v.to_string()),
            ),
        ],
    );
    if let Some(tarjeta)=tarjeta {
        campos(&mut html,[("Tarjeta de débito utilizada",tarjeta)]);
    }
    html.push_str(r#"</dl><div class="table-responsive"><table class="table align-middle mb-0">
        <caption class="visually-hidden">Movimientos en el libro de cuentas</caption><thead><tr>
        <th scope="col">Cuenta</th><th scope="col">Variación</th><th scope="col">Saldo anterior</th><th scope="col">Saldo</th></tr></thead><tbody>"#);
    for (nombre, variacion, anterior, saldo) in asientos {
        write!(
            html,
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            e(&nombre),
            importe_signado(variacion),
            importe_signado(anterior),
            importe_signado(saldo)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    cerrar(&mut html, ruta);
    Ok(Some(html))
}

fn datos_conciliacion(
    db: &mut Conexion,
    ambito: &Ambito,
    id: u64,
) -> mysql::Result<Option<String>> {
    let fecha = db.sql("CAST(x.fecha AS CHAR)", "CAST(x.fecha AS TEXT)");
    let fila: Option<(String,String,u64,String,String,i64,String,Option<u64>,Option<u64>)> =
        db.exec_first(format!("SELECT {fecha},c.nombre,x.id_extracto,x.referencia,x.descripcion,x.importe,
            c.moneda,x.id_asiento,m.id FROM cb_lineas_extracto x
            JOIN cb_cuentas c ON c.id_empresa=x.id_empresa AND c.id=x.id_cuenta
            LEFT JOIN cb_asientos a ON a.id_empresa=x.id_empresa AND a.id=x.id_asiento AND a.id_cuenta=c.id
            LEFT JOIN cb_operaciones m ON m.id_empresa=a.id_empresa AND m.id=a.id_operacion AND m.id_sucursal=c.id_sucursal
            WHERE x.id_empresa=? AND c.id_sucursal=? AND x.id=?"),
            (ambito.empresa,ambito.sucursal,id))?;
    let Some((fecha, nombre, extracto, referencia, descripcion, total, moneda, asiento, operacion)) =
        fila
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
    let mut html = cabecera(db, ambito, operacion, None)?;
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
    cerrar(&mut html, "/caja-bancos/conciliacion");
    Ok(Some(html))
}

fn cabecera(
    db: &mut Conexion,
    ambito: &Ambito,
    operacion: Option<u64>,
    reversion: Option<u64>,
) -> mysql::Result<String> {
    let mut html = String::from(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><h1 class="card-header fs-5">Detalle del registro</h1><div class="card-body"><dl class="row">"#,
    );
    if let Some(operacion) = operacion {
        let numero = |db: &mut Conexion, id| {
            db.exec_first::<u64,_>(
            "SELECT numero FROM co_asientos WHERE id_empresa=? AND origen='tesoreria.operacion' AND id_origen=?",
            (ambito.empresa,id))
        };
        let original = numero(db, operacion)?;
        let reversion = reversion.map(|id| numero(db, id)).transpose()?.flatten();
        if original.is_some() {
            html.push_str(r#"<dt class="col-sm-5">Contabilidad</dt><dd class="col-sm-7">"#);
            referencias_contables(&mut html, original, reversion);
            html.push_str("</dd>");
        }
    }
    Ok(html)
}

fn campos(html: &mut String, campos: impl IntoIterator<Item = (&'static str, String)>) {
    for (etiqueta, valor) in campos {
        let valor = if etiqueta == "Estado" {
            listados::estado_visible(&valor)
        } else {
            e(&valor)
        };
        write!(
            html,
            r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7">{valor}</dd>"#,
        )
        .unwrap();
    }
}

fn cerrar(html: &mut String, ruta: &str) {
    write!(html, r#"</div><div class="card-footer text-end"><a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cerrar</a></div></section></div></div>"#).unwrap();
}

fn importe_signado(valor: i64) -> String {
    let signo = if valor < 0 { "−" } else { "" };
    let centavos = valor.unsigned_abs();
    format!("{signo}{}.{:02}", centavos / 100, centavos % 100)
}

fn referencias_contables(html: &mut String, original: Option<u64>, reversion: Option<u64>) {
    if original.is_none() && reversion.is_none() {
        return;
    }
    html.push_str(r#"<small class="d-block fw-normal text-body-secondary">"#);
    if let Some(numero) = original {
        write!(html, "Asiento N.º {numero}").unwrap();
    }
    if let Some(numero) = reversion {
        if original.is_some() {
            html.push_str(r#" <span aria-hidden="true">·</span> "#);
        }
        write!(html, "Reversión N.º {numero}").unwrap();
    }
    html.push_str("</small>");
}
