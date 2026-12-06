use std::{collections::HashMap, fmt::Write};

use crate::persistencia::{Conexion, Consulta};
use axum::http::StatusCode;

use crate::{
    modulos::{comercial::http::fecha_valida, panel::infraestructura::fecha},
    vista_acceso::escapar,
};

fn facturas(db: &Conexion) -> String {
    let entero = db.sql("SIGNED", "BIGINT");
    let vencimiento = db.sql(
        "DATE_ADD(f.fecha, INTERVAL COALESCE(CAST(NULLIF(JSON_UNQUOTE(JSON_EXTRACT(f.datos_factura, '$.plazo_dias')), 'null') AS SIGNED), 0) DAY)",
        "f.fecha + COALESCE(NULLIF(f.datos_factura->>'plazo_dias', 'null')::integer, 0)",
    );
    let texto = db.sql("CHAR", "TEXT");
    let fin_dia = db.sql(
        "DATE_ADD(cfg.corte, INTERVAL 29 HOUR)",
        "cfg.corte + INTERVAL '29 hours'",
    );
    format!("
WITH cfg AS (SELECT CAST(? AS {entero}) AS empresa, CAST(? AS {entero}) AS sucursal,
    CAST(? AS {entero}) AS cliente, CAST(? AS DATE) AS corte, CONCAT('%', CAST(? AS {texto}), '%') AS patron,
    LOWER(CAST(? AS {texto})) AS identificacion, LOWER(CAST(? AS {texto})) AS nombre),
facturas AS (
    SELECT f.id, f.numero, f.fecha, CAST(f.total AS {entero}) AS total,
           {vencimiento} AS vence
    FROM com_documentos f CROSS JOIN cfg
    WHERE f.id_empresa = cfg.empresa AND f.id_sucursal = cfg.sucursal AND f.id_cliente = cfg.cliente
      AND f.modulo = 'ventas' AND f.tipo = 'documentos' AND f.fecha <= cfg.corte
      AND (f.anulado_at IS NULL OR f.anulado_at >= {fin_dia})
      AND (LOWER(f.numero) LIKE cfg.patron OR LOWER(f.tercero) LIKE cfg.patron
           OR cfg.identificacion LIKE cfg.patron OR cfg.nombre LIKE cfg.patron)
), ajustes AS (
    SELECT d.id_documento_origen AS factura,
           SUM(CASE WHEN d.tipo = 'notas-debito' THEN d.total ELSE 0 END) AS debitos,
           SUM(CASE WHEN d.tipo = 'notas-credito' THEN d.total ELSE 0 END) AS creditos,
           SUM(CASE WHEN d.tipo = 'retenciones' THEN d.total ELSE 0 END) AS retenido
    FROM com_documentos d JOIN facturas f ON f.id = d.id_documento_origen CROSS JOIN cfg
    WHERE d.id_empresa = cfg.empresa AND d.modulo = 'ventas' AND d.tipo IN ('notas-debito','notas-credito','retenciones')
      AND d.fecha <= cfg.corte AND (d.anulado_at IS NULL OR d.anulado_at >= {fin_dia})
    GROUP BY d.id_documento_origen
), cobros AS (
    SELECT op.id_factura_venta AS factura, SUM(op.importe) AS cobrado
    FROM cb_operaciones op JOIN facturas f ON f.id = op.id_factura_venta CROSS JOIN cfg
    WHERE op.id_empresa = cfg.empresa AND op.id_sucursal = cfg.sucursal AND op.tipo = 'ingreso' AND op.fecha <= cfg.corte
      AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa = op.id_empresa
          AND r.id_reversa_de = op.id AND r.fecha <= cfg.corte)
    GROUP BY op.id_factura_venta
), saldos AS (
    SELECT f.*, COALESCE(a.debitos,0) AS debitos, COALESCE(a.creditos,0) AS creditos,
           COALESCE(a.retenido,0) AS retenido, COALESCE(c.cobrado,0) AS cobrado,
           f.total + COALESCE(a.debitos,0) - COALESCE(a.creditos,0) - COALESCE(a.retenido,0) - COALESCE(c.cobrado,0) AS saldo
    FROM facturas f LEFT JOIN ajustes a ON a.factura = f.id LEFT JOIN cobros c ON c.factura = f.id
) ")
}

pub fn estado(
    db: &mut Conexion,
    empresa: u64,
    seleccion: Option<(u64, u64, u16)>,
    cliente: u64,
    filtros: &HashMap<String, String>,
) -> Result<String, StatusCode> {
    let unavailable = |_| StatusCode::SERVICE_UNAVAILABLE;
    let (hoy, anio) = fecha(db).map_err(unavailable)?;
    let (sucursal, periodo) = seleccion
        .filter(|(actual, _, periodo)| *actual == empresa && (1900..=anio + 1).contains(periodo))
        .map_or((None, anio), |(_, sucursal, periodo)| {
            (Some(sucursal), periodo)
        });
    let sucursales: Vec<(u64, String)> = db.exec(
        "SELECT id, nombre FROM erp_sucursales WHERE id_empresa = ? AND (? = 0 OR id = ?) LIMIT 2",
        (empresa, sucursal.unwrap_or(0), sucursal.unwrap_or(0)),
    ).map_err(unavailable)?;
    let [(sucursal, nombre_sucursal)] = sucursales.as_slice() else {
        return Err(StatusCode::CONFLICT);
    };
    let (nombre, identificacion): (String, String) = db.exec_first(
        "SELECT TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), p.identificacion
         FROM erp_clientes c JOIN personas p ON p.id = c.id_persona WHERE c.id = ? AND c.id_empresa = ? AND c.deleted_at IS NULL",
        (cliente, empresa),
    ).map_err(unavailable)?.ok_or(StatusCode::NOT_FOUND)?;
    let cierre = format!("{periodo:04}-12-31");
    let limite = hoy.as_str().min(cierre.as_str());
    let corte = filtros.get("corte").map_or(limite, String::as_str);
    let q = filtros.get("q").map_or("", |valor| valor.trim());
    let pagina = filtros
        .get("page")
        .map_or(Ok(1), |p| p.parse::<u64>())
        .ok()
        .filter(|p| (1..=1_000_000).contains(p))
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    if !fecha_valida(corte) || corte > limite || q.chars().count() > 120 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let q_normalizado = q.to_lowercase();
    let valores = (
        empresa,
        *sucursal,
        cliente,
        corte,
        q_normalizado.as_str(),
        identificacion.as_str(),
        nombre.as_str(),
    );
    let consulta = facturas(db);
    let entero = db.sql("SIGNED", "BIGINT");
    let sql_resumen = format!(
        "{consulta} SELECT COUNT(*), CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}),
        CAST(COALESCE(SUM(CASE WHEN vence < cfg.corte THEN GREATEST(saldo,0) ELSE 0 END),0) AS {entero}),
        CAST(COALESCE(SUM(GREATEST(-saldo,0)),0) AS {entero}) FROM saldos CROSS JOIN cfg"
    );
    let (total, pendiente, vencido, a_favor): (u64, i64, i64, i64) = db
        .exec_first(sql_resumen, valores)
        .map_err(unavailable)?
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let inicio = (pagina - 1) * 25;
    let emision = db.sql(
        "DATE_FORMAT(fecha,'%d/%m/%Y')",
        "to_char(fecha, 'DD/MM/YYYY')",
    );
    let vence = db.sql(
        "DATE_FORMAT(vence,'%d/%m/%Y')",
        "to_char(vence, 'DD/MM/YYYY')",
    );
    let sql_filas = format!("{consulta} SELECT numero, {emision}, {vence}, total,
        CAST(debitos AS {entero}), CAST(creditos AS {entero}), CAST(retenido AS {entero}), CAST(cobrado AS {entero}), CAST(saldo AS {entero})
        FROM saldos ORDER BY fecha DESC,id DESC LIMIT 25 OFFSET {inicio}");
    type Fila = (String, String, String, i64, i64, i64, i64, i64, i64);
    let filas: Vec<Fila> = db.exec(sql_filas, valores).map_err(unavailable)?;
    let moneda = |importe: i64| {
        let signo = if importe < 0 { "-" } else { "" };
        let absoluto = importe.unsigned_abs();
        format!("USD {signo}{}.{:02}", absoluto / 100, absoluto % 100)
    };
    let mut resumen = String::new();
    for (etiqueta, valor) in [
        ("Total pendiente", pendiente),
        ("Saldo vencido", vencido),
        ("Saldo a favor", a_favor),
        ("Saldo neto", pendiente - a_favor),
    ] {
        write!(resumen, r#"<div class="col-sm-6 col-lg-3"><div class="card h-100 mb-0"><div class="card-body"><div class="small text-body-secondary">{etiqueta}</div><strong class="fs-5">{}</strong></div></div></div>"#, moneda(valor)).unwrap();
    }
    let mut tabla = String::new();
    let mostrados = filas.len();
    for (numero, emision, vence, factura, debito, credito, retenido, cobrado, saldo) in filas {
        write!(
            tabla,
            "<tr><td>{}</td><td>{emision}</td><td>{vence}</td>",
            escapar(&numero)
        )
        .unwrap();
        for valor in [factura, debito, credito, retenido, cobrado, saldo] {
            write!(
                tabla,
                r#"<td class="text-end text-nowrap">{}</td>"#,
                moneda(valor)
            )
            .unwrap();
        }
        tabla.push_str("</tr>");
    }
    if tabla.is_empty() {
        tabla.push_str(r#"<tr><td colspan="9" class="text-center p-4 text-body-secondary">No hay registros para esta consulta.</td></tr>"#);
    }
    let enlace = |p, etiqueta| {
        let q: String = q.bytes().map(|b| format!("%{b:02X}")).collect();
        format!(
            r#"<a class="btn btn-sm btn-outline-secondary" href="?corte={corte}&amp;q={q}&amp;page={p}">{etiqueta}</a>"#
        )
    };
    let anterior = if pagina > 1 {
        enlace(pagina - 1, "Anterior")
    } else {
        String::new()
    };
    let hasta = inicio + mostrados as u64;
    let siguiente = if hasta < total && pagina < 1_000_000 {
        enlace(pagina + 1, "Siguiente")
    } else {
        String::new()
    };
    let nombre = escapar(&nombre);
    let identificacion = escapar(&identificacion);
    let sucursal = escapar(nombre_sucursal);
    let q = escapar(q);
    Ok(format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-wallet2"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">Estado de cuenta</h1><p class="mb-0 text-body-secondary">{nombre}</p></div></div></div>
        <div class="app-content"><div class="container-fluid"><p class="text-body-secondary mb-2">{identificacion} · {sucursal}</p>
        <div data-ajax-list><div class="row g-3 mb-3">{resumen}</div><div class="card clientes-directorio">
        <form class="row g-2 align-items-end m-0 p-3 border-bottom" method="get" action="/clientes/{cliente}/estado-de-cuenta" data-ajax-search>
            <div class="col-sm-3"><label for="cartera-corte" class="form-label">Fecha de corte</label><input class="form-control" type="date" id="cartera-corte" name="corte" value="{corte}" max="{limite}" required></div>
            <div class="col-sm-5"><label for="cartera-q" class="form-label">Buscar</label><input class="form-control" id="cartera-q" name="q" value="{q}" placeholder="Número de factura" maxlength="120"></div>
            <div class="col-auto"><button class="btn btn-outline-primary" type="submit">Consultar</button></div>
        </form><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
            <th>Documento</th><th>Emisión</th><th>Vencimiento</th><th class="text-end">Factura</th><th class="text-end">Notas de débito</th>
            <th class="text-end">Notas de crédito</th><th class="text-end">Retenciones</th><th class="text-end">Cobros</th><th class="text-end">Saldo</th>
        </tr></thead><tbody>{tabla}</tbody></table></div><div class="card-footer pagination gap-2">{anterior}{siguiente}</div>
        </div></div></div></div>"#
    ))
}
