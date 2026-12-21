use std::{collections::HashMap, fmt::Write};

use crate::persistencia::{Conexion, Consulta};
use axum::http::StatusCode;

use crate::{
    modulos::{comercial::http::fecha_valida, panel::infraestructura::fecha},
    vista_acceso::escapar,
};

pub(in crate::modulos) fn facturas(db: &Conexion, buscar: bool) -> String {
    let entero = db.sql("SIGNED", "BIGINT");
    let nota_aplicada = crate::modulos::comercial::nota_credito::aplicada_sql(db,"d");
    let debito_aplicado = crate::modulos::comercial::nota_debito::aplicada_sql(db,"d");
    let vencimiento = db.sql(
        "DATE_ADD(f.fecha, INTERVAL COALESCE(CAST(NULLIF(JSON_UNQUOTE(JSON_EXTRACT(f.datos_factura, '$.plazo_dias')), 'null') AS SIGNED), 0) DAY)",
        "f.fecha + COALESCE(NULLIF(f.datos_factura->>'plazo_dias', 'null')::integer, 0)",
    );
    let (patron, filtro) = if buscar {
        let texto = db.sql("CHAR", "TEXT");
        (
            format!(", CONCAT('%', CAST(? AS {texto}), '%') AS patron"),
            db.sql(
                "AND (CONVERT(LOWER(f.numero) USING utf8mb4) COLLATE utf8mb4_unicode_ci LIKE CONVERT(cfg.patron USING utf8mb4) COLLATE utf8mb4_unicode_ci
                   OR CONVERT(LOWER(f.tercero) USING utf8mb4) COLLATE utf8mb4_unicode_ci LIKE CONVERT(cfg.patron USING utf8mb4) COLLATE utf8mb4_unicode_ci
                   OR CONVERT(LOWER(p.identificacion) USING utf8mb4) COLLATE utf8mb4_unicode_ci LIKE CONVERT(cfg.patron USING utf8mb4) COLLATE utf8mb4_unicode_ci
                   OR CONVERT(LOWER(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, '')))) USING utf8mb4) COLLATE utf8mb4_unicode_ci LIKE CONVERT(cfg.patron USING utf8mb4) COLLATE utf8mb4_unicode_ci)",
                "AND (LOWER(f.numero) LIKE cfg.patron OR LOWER(f.tercero) LIKE cfg.patron
               OR LOWER(p.identificacion) LIKE cfg.patron
               OR LOWER(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, '')))) LIKE cfg.patron)",
            ),
        )
    } else {
        (String::new(), "")
    };
    let fin_dia = db.sql(
        "DATE_ADD(cfg.corte, INTERVAL 29 HOUR)",
        "cfg.corte + INTERVAL '29 hours'",
    );
    format!("
WITH cfg AS (SELECT CAST(? AS {entero}) AS empresa, CAST(? AS {entero}) AS sucursal,
    CAST(? AS {entero}) AS cliente, CAST(? AS DATE) AS corte{patron}),
facturas AS (
    SELECT f.id, f.numero, f.fecha, CAST(f.total AS {entero}) AS total,
           {vencimiento} AS vence, f.id_cliente,
           COALESCE(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), f.tercero) AS tercero,
           p.identificacion
    FROM com_documentos f CROSS JOIN cfg
    LEFT JOIN erp_clientes c ON c.id = f.id_cliente AND c.id_empresa = f.id_empresa
    LEFT JOIN personas p ON p.id = c.id_persona
    WHERE f.id_empresa = cfg.empresa AND f.id_sucursal = cfg.sucursal AND (cfg.cliente = 0 OR f.id_cliente = cfg.cliente)
      AND f.modulo = 'ventas' AND f.tipo IN ('documentos','saldos-iniciales') AND f.fecha <= cfg.corte
      AND (f.anulado_at IS NULL OR f.anulado_at >= {fin_dia})
      {filtro}
), movimientos AS (
    SELECT d.id_documento_origen AS factura, d.fecha, d.tipo, d.numero AS referencia, d.total AS importe
    FROM com_documentos d JOIN facturas f ON f.id = d.id_documento_origen CROSS JOIN cfg
    WHERE d.id_empresa = cfg.empresa AND d.modulo = 'ventas' AND d.tipo IN ('notas-debito','notas-credito','retenciones')
      AND d.fecha <= cfg.corte AND (d.anulado_at IS NULL OR d.anulado_at >= {fin_dia})
      AND (d.tipo <> 'notas-credito' OR {nota_aplicada})
      AND (d.tipo <> 'notas-debito' OR {debito_aplicado})
    UNION ALL
    SELECT op.id_factura_venta, op.fecha, CASE WHEN op.tipo IN ('egreso','reembolso_pos') THEN 'reembolso' WHEN op.tipo='contracargo_pos' THEN 'contracargo' ELSE 'cobro' END, COALESCE(op.referencia, op.concepto), op.importe
    FROM cb_operaciones op JOIN facturas f ON f.id = op.id_factura_venta CROSS JOIN cfg
    WHERE op.id_empresa = cfg.empresa AND op.id_sucursal = cfg.sucursal AND op.tipo IN ('ingreso','egreso','reembolso_pos','contracargo_pos') AND op.fecha <= cfg.corte
      AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa = op.id_empresa
          AND r.id_reversa_de = op.id AND r.fecha <= cfg.corte)
), ajustes AS (
    SELECT factura,
           SUM(CASE WHEN tipo = 'notas-debito' THEN importe ELSE 0 END) AS debitos,
           SUM(CASE WHEN tipo = 'notas-credito' THEN importe ELSE 0 END) AS creditos,
           SUM(CASE WHEN tipo = 'retenciones' THEN importe ELSE 0 END) AS retenido,
           SUM(CASE WHEN tipo = 'cobro' THEN CAST(importe AS {entero}) WHEN tipo IN ('reembolso','contracargo') THEN -CAST(importe AS {entero}) ELSE 0 END) AS cobrado
    FROM movimientos GROUP BY factura
), saldos AS (
    SELECT f.*, COALESCE(a.debitos,0) AS debitos, COALESCE(a.creditos,0) AS creditos,
           COALESCE(a.retenido,0) AS retenido, COALESCE(a.cobrado,0) AS cobrado,
           f.total + COALESCE(a.debitos,0) - COALESCE(a.creditos,0) - COALESCE(a.retenido,0) - COALESCE(a.cobrado,0) AS saldo
    FROM facturas f LEFT JOIN ajustes a ON a.factura = f.id
) ")
}

pub(in crate::modulos) fn saldo_pendiente(db: &mut Conexion, empresa: u64, sucursal: u64, corte: &str) -> mysql::Result<i64> {
    let consulta = facturas(db, false);
    let entero = db.sql("SIGNED", "BIGINT");
    Ok(db.exec_first::<i64, _>(
        format!("{consulta} SELECT CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}) FROM saldos"),
        (empresa, sucursal, 0u64, corte),
    )?.unwrap_or(0))
}

#[derive(Clone, Copy)]
pub(super) enum Reporte {
    PorCobrar,
    Saldos,
    Vencida,
    Edad,
    Estado(u64),
}

impl Reporte {
    pub(super) fn titulo(self) -> &'static str {
        match self {
            Self::PorCobrar => "Cuentas por cobrar",
            Self::Saldos => "Saldos de cartera",
            Self::Vencida => "Cartera vencida",
            Self::Edad => "Edad de cartera",
            Self::Estado(_) => "Estado de cuenta",
        }
    }

    fn columnas(self) -> &'static [&'static str] {
        match self {
            Self::Saldos => &["Pendiente", "Vencido", "A favor", "Saldo neto"],
            Self::Edad => &[
                "Por vencer",
                "1-30 días",
                "31-60 días",
                "61-90 días",
                "Más de 90 días",
                "Total pendiente",
            ],
            _ => &[
                "Factura",
                "Notas de débito",
                "Notas de crédito",
                "Retenciones",
                "Cobros",
                "Saldo",
            ],
        }
    }
}

pub(super) fn reporte(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    periodo: u16,
    nombre_sucursal: &str,
    reporte: Reporte,
    filtros: &HashMap<String, String>,
    ver_estado: bool,
    cobrar: bool,
) -> Result<String, StatusCode> {
    let unavailable = |_| StatusCode::SERVICE_UNAVAILABLE;
    let (hoy, _) = fecha(db).map_err(unavailable)?;
    let cierre = format!("{periodo:04}-12-31");
    let limite = hoy.as_str().min(cierre.as_str());
    let corte = filtros
        .get("corte")
        .filter(|s| !s.is_empty())
        .map_or(limite, String::as_str);
    let (q, pagina) = buscar(filtros, 120)?;
    if !fecha_valida(corte) || corte > limite {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let individual = matches!(reporte, Reporte::Estado(_));
    let agrupado = matches!(reporte, Reporte::Saldos | Reporte::Edad);
    let puede_cobrar = cobrar && !agrupado && corte == hoy;
    let (cliente, nombre, contexto) = if let Reporte::Estado(cliente) = reporte {
        let (nombre, identificacion): (String, Option<String>) = db.exec_first(
            "SELECT TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), p.identificacion
             FROM erp_clientes c JOIN personas p ON p.id = c.id_persona WHERE c.id = ? AND c.id_empresa = ?",
            (cliente, empresa),
        ).map_err(unavailable)?.ok_or(StatusCode::NOT_FOUND)?;
        (
            cliente,
            nombre,
            format!("{} · {nombre_sucursal}", identificacion.unwrap_or_default()),
        )
    } else {
        (
            0,
            "Clientes / Reportes".into(),
            format!("Sucursal {nombre_sucursal}"),
        )
    };
    let q_normalizado = q.to_lowercase();
    let valores = (empresa, sucursal, cliente, corte, q_normalizado.as_str());
    let consulta = facturas(db, true);
    let entero = db.sql("SIGNED", "BIGINT");
    let cast = |expr: &str| format!("CAST(({expr}) AS {entero})");
    let pendiente = "SUM(GREATEST(saldo,0))";
    let vencido = "SUM(CASE WHEN vence < cfg.corte THEN GREATEST(saldo,0) ELSE 0 END)";
    let favor = "SUM(GREATEST(-saldo,0))";
    let resumen = [pendiente, vencido, favor].map(|expr| cast(&format!("COALESCE({expr},0)")));
    let (pendiente_total, vencido_total, favor_total): (i64, i64, i64) = db
        .exec_first(
            format!(
                "{consulta} SELECT {} FROM saldos CROSS JOIN cfg",
                resumen.join(",")
            ),
            valores,
        )
        .map_err(unavailable)?
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    let (condicion, orden) = match reporte {
        Reporte::PorCobrar | Reporte::Edad => ("WHERE saldo > 0", "vence,id"),
        Reporte::Vencida => ("WHERE saldo > 0 AND vence < cfg.corte", "vence,id"),
        Reporte::Saldos => ("WHERE saldo <> 0", ""),
        Reporte::Estado(_) => ("", "fecha DESC,id DESC"),
    };
    let inicio = (pagina - 1) * 25;
    let origen = format!("FROM saldos CROSS JOIN cfg {condicion}");
    let campos_identidad = "id_cliente,tercero,identificacion";
    let (filas, total, movimientos): (Vec<Fila>, u64, HashMap<u64, String>) = if agrupado {
        let grupo = format!("{origen} GROUP BY {campos_identidad}");
        let expresiones = if matches!(reporte, Reporte::Edad) {
            let diferencia = db.sql("DATEDIFF(cfg.corte, vence)", "(cfg.corte - vence)");
            let rangos = [
                "<= 0",
                "BETWEEN 1 AND 30",
                "BETWEEN 31 AND 60",
                "BETWEEN 61 AND 90",
                "> 90",
            ];
            rangos
                .into_iter()
                .map(|rango| format!("SUM(CASE WHEN {diferencia} {rango} THEN saldo ELSE 0 END)"))
                .chain([pendiente.into()])
                .collect::<Vec<_>>()
        } else {
            [pendiente, vencido, favor, "SUM(saldo)", "0", "0"]
                .map(str::to_owned)
                .to_vec()
        };
        let montos = expresiones
            .iter()
            .map(|expr| cast(expr))
            .collect::<Vec<_>>()
            .join(",");
        type Grupo = (
            Option<u64>,
            String,
            Option<String>,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
        );
        let filas: Vec<Grupo> = db
            .exec(
                format!(
                    "{consulta} SELECT {campos_identidad}, {montos} {grupo}
                     ORDER BY {pendiente} DESC,tercero,id_cliente LIMIT 25 OFFSET {inicio}"
                ),
                valores,
            )
            .map_err(unavailable)?;
        let total = db
            .exec_first::<u64, _>(
                format!("{consulta} SELECT COUNT(*) FROM (SELECT id_cliente {grupo}) grupos"),
                valores,
            )
            .map_err(unavailable)?
            .unwrap_or(0);
        let filas = filas
            .into_iter()
            .map(|(cliente, nombre, identificacion, a, b, c, d, e, f)| Fila {
                cliente,
                nombre,
                identificacion,
                documento: None,
                montos: [a, b, c, d, e, f],
            })
            .collect();
        (filas, total, HashMap::new())
    } else {
        let montos = [
            "total", "debitos", "creditos", "retenido", "cobrado", "saldo",
        ]
        .map(cast)
        .join(",");
        let pagina_sql = format!("{origen} ORDER BY {orden} LIMIT 25 OFFSET {inicio}");
        type Datos = (
            u64,
            Option<u64>,
            String,
            Option<String>,
            String,
            String,
            String,
            String,
        );
        let fecha = db.sql(
            "DATE_FORMAT(fecha,'%Y-%m-%d')",
            "to_char(fecha,'YYYY-MM-DD')",
        );
        let vence = db.sql(
            "DATE_FORMAT(vence,'%Y-%m-%d')",
            "to_char(vence,'YYYY-MM-DD')",
        );
        let lista = db.sql("JSON_ARRAY", "json_build_array");
        let texto = db.sql("CHAR", "TEXT");
        let datos: Vec<Datos> = db.exec(
            format!("{consulta} SELECT id,{campos_identidad},numero,{fecha},{vence},CAST({lista}({montos}) AS {texto}) {pagina_sql}"), valores,
        ).map_err(unavailable)?;
        let filas = datos
            .into_iter()
            .map(
                |(id, cliente, nombre, identificacion, numero, fecha, vence, importes)| {
                    Ok(Fila {
                        cliente,
                        nombre,
                        identificacion,
                        documento: Some((id, numero, fecha, vence)),
                        montos: serde_json::from_str(&importes)
                            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
                    })
                },
            )
            .collect::<Result<_, StatusCode>>()?;
        let total = db
            .exec_first::<u64, _>(format!("{consulta} SELECT COUNT(*) {origen}"), valores)
            .map_err(unavailable)?
            .unwrap_or(0);
        let mut movimientos = HashMap::<u64, String>::new();
        if individual {
            let fecha = db.sql(
                "DATE_FORMAT(m.fecha,'%d/%m/%Y')",
                "to_char(m.fecha,'DD/MM/YYYY')",
            );
            let datos: Vec<(u64,String,String,Option<String>,i64)> = db.exec(
                format!("{consulta} SELECT m.factura,{fecha},m.tipo,m.referencia,{} FROM movimientos m
                         WHERE m.factura IN (SELECT id FROM (SELECT id {pagina_sql}) pagina)
                         ORDER BY m.fecha,m.tipo,m.referencia", cast("m.importe")), valores,
            ).map_err(unavailable)?;
            for (id, fecha, tipo, referencia, importe) in datos {
                let etiqueta = match tipo.as_str() {
                    "notas-debito" => "Nota de débito",
                    "notas-credito" => "Nota de crédito",
                    "retenciones" => "Retención",
                    "reembolso" => "Reembolso",
                    "contracargo" => "Contracargo",
                    _ => "Cobro",
                };
                write!(movimientos.entry(id).or_default(), r#"<li class="mb-1"><span class="text-body-secondary">{fecha}</span> {etiqueta} · {} · {}</li>"#,
                    escapar(referencia.as_deref().unwrap_or("")), moneda(importe)).unwrap();
            }
        }
        (filas, total, movimientos)
    };
    let mut resumen = String::new();
    for (etiqueta, valor) in [
        ("Total pendiente", pendiente_total),
        ("Saldo vencido", vencido_total),
        ("Saldo a favor", favor_total),
        ("Saldo neto", pendiente_total - favor_total),
    ]
    .into_iter()
    .take(if individual { 4 } else { 3 })
    {
        let ancho = if individual {
            "col-sm-6 col-lg-3"
        } else {
            "col-sm-4"
        };
        let color = if etiqueta == "Saldo vencido" && valor > 0 {
            " text-danger-emphasis"
        } else {
            ""
        };
        write!(resumen, r#"<div class="{ancho}"><div class="card h-100 mb-0"><div class="card-body"><div class="small text-body-secondary">{etiqueta}</div><strong class="fs-5{color}">{}</strong></div></div></div>"#, moneda(valor)).unwrap();
    }
    let columnas = reporte.columnas();
    let mut cabeceras = String::new();
    if !individual {
        cabeceras.push_str("<th>Cliente</th>");
    }
    if !agrupado {
        cabeceras.push_str("<th>Documento</th><th>Emisión</th><th>Vencimiento</th>");
    }
    for etiqueta in columnas {
        write!(cabeceras, r#"<th class="text-end">{etiqueta}</th>"#).unwrap();
    }
    if puede_cobrar {
        cabeceras.push_str(r#"<th class="text-end">Acción</th>"#);
    }
    let mut tabla = String::new();
    for fila in filas {
        tabla.push_str("<tr>");
        if !individual {
            let nombre = nombre_cliente(fila.cliente, &fila.nombre, ver_estado, Some(corte));
            write!(tabla, "<th scope=\"row\">{nombre}").unwrap();
            if let Some(identificacion) = fila.identificacion {
                write!(
                    tabla,
                    r#"<small class="d-block text-body-secondary">{}</small>"#,
                    escapar(&identificacion)
                )
                .unwrap();
            }
            tabla.push_str("</th>");
        }
        let mut accion = String::new();
        if let Some((id, numero, fecha, vence)) = fila.documento {
            let numero = escapar(&numero);
            let documento = movimientos.get(&id).map_or(numero.clone(), |lista| format!("<details><summary>{numero}</summary><ul class=\"list-unstyled small my-2 text-wrap\">{lista}</ul></details>"));
            let color = if fila.montos[5] > 0 && vence.as_str() < corte {
                " text-danger-emphasis"
            } else {
                ""
            };
            write!(tabla,r#"<td class="text-nowrap">{documento}</td><td class="text-nowrap">{}</td><td class="text-nowrap{color}">{}</td>"#, fecha_visible(&fecha),fecha_visible(&vence)).unwrap();
            if puede_cobrar && fila.montos[5] > 0 {
                accion = format!(
                    r#"<a class="btn btn-sm btn-outline-primary" data-ajax-open="Registrar cobro" href="/ventas/documentos/{id}/cobro">Registrar cobro</a>"#
                );
            }
        }
        for (i, importe) in fila.montos.into_iter().take(columnas.len()).enumerate() {
            let negrita = if i + 1 == columnas.len() {
                " fw-semibold"
            } else {
                ""
            };
            write!(
                tabla,
                r#"<td class="text-end text-nowrap{negrita}">{}</td>"#,
                moneda(importe)
            )
            .unwrap();
        }
        if puede_cobrar {
            write!(tabla, r#"<td class="text-end text-nowrap">{accion}</td>"#).unwrap();
        }
        tabla.push_str("</tr>");
    }
    if tabla.is_empty() {
        let n = columnas.len()
            + usize::from(!individual)
            + if agrupado { 0 } else { 3 }
            + usize::from(puede_cobrar);
        write!(tabla,r#"<tr><td colspan="{n}" class="text-center p-4 text-body-secondary">No hay registros para esta consulta.</td></tr>"#).unwrap();
    }
    let titular = encabezado(reporte.titulo(), &nombre, "bi-wallet2");
    let contexto = escapar(&contexto);
    let paginacion = paginacion(q, &format!("corte={corte}&amp;"), pagina, total);
    let q = escapar(q);
    let ayuda = if individual {
        "Número de factura"
    } else {
        "Cliente, identificación o factura"
    };
    Ok(format!(
        r#"{titular}<div class="app-content"><div class="container-fluid"><p class="text-body-secondary mb-2">{contexto}</p>
        <div data-ajax-list><div class="row g-3 mb-3">{resumen}</div><div class="card clientes-directorio">
        <form class="row g-2 align-items-end m-0 p-3 border-bottom" method="get" action="" data-ajax-search>
            <div class="col-sm-3"><label for="cartera-corte" class="form-label">Fecha de corte</label><input class="form-control" type="date" id="cartera-corte" name="corte" value="{corte}" max="{limite}" required></div>
            <div class="col-sm-5"><label for="cartera-q" class="form-label">Buscar</label><input class="form-control" id="cartera-q" name="q" value="{q}" placeholder="{ayuda}" maxlength="120"></div>
            <div class="col-auto"><button class="btn btn-outline-primary" type="submit">Consultar</button></div>
        </form><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>{cabeceras}</tr></thead><tbody>{tabla}</tbody></table></div>
        <div class="card-footer pagination gap-2">{paginacion}</div></div></div></div></div>"#
    ))
}

struct Fila {
    cliente: Option<u64>,
    nombre: String,
    identificacion: Option<String>,
    documento: Option<(u64, String, String, String)>,
    montos: [i64; 6],
}

pub(super) fn buscar(
    filtros: &HashMap<String, String>,
    maximo: usize,
) -> Result<(&str, u64), StatusCode> {
    let q = filtros.get("q").map_or("", |valor| valor.trim());
    let pagina = filtros
        .get("page")
        .map_or(Ok(1), |p| p.parse::<u64>())
        .ok()
        .filter(|p| (1..=1_000_000).contains(p) && q.chars().count() <= maximo)
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok((q, pagina))
}

pub(super) fn paginacion(q: &str, adicionales: &str, pagina: u64, total: u64) -> String {
    let mut enlaces = String::new();
    let q: String = q.bytes().map(|b| format!("%{b:02X}")).collect();
    for (valida, destino, etiqueta) in [
        (pagina > 1, pagina - 1, "Anterior"),
        (
            pagina * 25 < total && pagina < 1_000_000,
            pagina + 1,
            "Siguiente",
        ),
    ] {
        if valida {
            write!(enlaces,r#"<a class="btn btn-sm btn-outline-secondary" href="?{adicionales}q={q}&amp;page={destino}">{etiqueta}</a>"#).unwrap();
        }
    }
    enlaces
}

pub(super) fn moneda(importe: i64) -> String {
    let signo = if importe < 0 { "-" } else { "" };
    let absoluto = importe.unsigned_abs();
    let entero = (absoluto / 100).to_string();
    let mut miles = String::new();
    for (i, digito) in entero.chars().enumerate() {
        if i > 0 && (entero.len() - i) % 3 == 0 {
            miles.push(',');
        }
        miles.push(digito);
    }
    format!("USD {signo}{miles}.{:02}", absoluto % 100)
}

pub(super) fn fecha_visible(fecha: &str) -> String {
    match fecha.split('-').collect::<Vec<_>>().as_slice() {
        [anio, mes, dia] => format!("{dia}/{mes}/{anio}"),
        _ => escapar(fecha),
    }
}

pub(super) fn nombre_cliente(
    id: Option<u64>,
    nombre: &str,
    permite: bool,
    corte: Option<&str>,
) -> String {
    let nombre = escapar(nombre);
    match id.filter(|_| permite) {
        Some(id) => {
            let corte = corte.map_or_else(String::new, |corte| format!("?corte={corte}"));
            format!(
                r#"<a href="/clientes/{id}/estado-de-cuenta{corte}" data-workspace-link="clientes.estado-cuenta.{id}" data-workspace-label="Estado de cuenta" data-workspace-forward>{nombre}</a>"#
            )
        }
        None => nombre,
    }
}

pub(super) fn encabezado(titulo: &str, subtitulo: &str, icono: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi {icono}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">{}</p></div></div></div>"#,
        escapar(titulo),
        escapar(subtitulo)
    )
}
