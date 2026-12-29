use std::{collections::HashMap, fmt::Write};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::get,
};

use super::{
    api,
    balance::{celda_csv, decimal, fecha_corte},
};
use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};
use serde_json::{Value, json};

pub const RUTA_COMPROBACION: &str = "/contabilidad/reportes/balance-comprobacion";
pub const RUTA_RESULTADOS: &str = "/contabilidad/reportes/estado-resultados";

#[derive(Clone, Copy)]
enum Reporte {
    Comprobacion,
    Resultados,
}

impl Reporte {
    fn ruta(self) -> &'static str {
        match self {
            Self::Comprobacion => RUTA_COMPROBACION,
            Self::Resultados => RUTA_RESULTADOS,
        }
    }

    fn permiso(self) -> &'static str {
        match self {
            Self::Comprobacion => "contabilidad.reportes.balance-comprobacion",
            Self::Resultados => "contabilidad.reportes.estado-resultados",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Comprobacion => "Balance de comprobación",
            Self::Resultados => "Estado de resultados",
        }
    }

    fn columnas(self) -> &'static [&'static str] {
        match self {
            Self::Comprobacion => &[
                "Saldo inicial",
                "Debe del período",
                "Haber del período",
                "Saldo final",
            ],
            Self::Resultados => &["Importe"],
        }
    }

    fn totales(self) -> &'static [&'static str] {
        match self {
            Self::Comprobacion => self.columnas(),
            Self::Resultados => &["Ingresos", "Gastos", "Resultado"],
        }
    }
}

pub(super) fn rutas() -> Router<Estado> {
    let comprobacion = Router::new()
        .route(RUTA_COMPROBACION, get(indice))
        .route(
            "/contabilidad/reportes/balance-comprobacion/exportar",
            get(exportar),
        )
        .route(
            "/api/v1/contabilidad/reportes/balance-comprobacion",
            get(indice_api),
        )
        .route(
            "/api/v1/contabilidad/reportes/balance-comprobacion/exportar",
            get(exportar_api),
        )
        .layer(Extension(Reporte::Comprobacion));
    let resultados = Router::new()
        .route(RUTA_RESULTADOS, get(indice))
        .route(
            "/contabilidad/reportes/estado-resultados/exportar",
            get(exportar),
        )
        .route(
            "/api/v1/contabilidad/reportes/estado-resultados",
            get(indice_api),
        )
        .route(
            "/api/v1/contabilidad/reportes/estado-resultados/exportar",
            get(exportar_api),
        )
        .layer(Extension(Reporte::Resultados));
    comprobacion.merge(resultados)
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, reporte, q, false).await
}

async fn indice_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, reporte, q, false).await
}

async fn exportar_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, reporte, q, true).await
}

async fn atender_api(
    estado: Estado,
    headers: HeaderMap,
    reporte: Reporte,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    api::leer(
        estado,
        headers,
        reporte.permiso(),
        move |db, empresa, origen| {
            let f = api::Filtros::leer(db, &q)?;
            let filas = consultar(db, empresa, reporte, &f.desde, &f.hasta)?;
            if exportar {
                return Ok(api::descargar_csv(reporte.ruta(), csv(reporte, &filas)));
            }
            let importes = totales(reporte, &filas)?;
            let comprobacion = matches!(reporte, Reporte::Comprobacion);
            let campos = if comprobacion {
                &["apertura", "debe", "haber", "cierre"][..]
            } else {
                &["ingresos", "gastos", "resultado"]
            };
            let data = filas
                .iter()
                .skip((f.pagina - 1) * f.limite)
                .take(f.limite)
                .map(|fila| fila.json(if comprobacion { "cierre" } else { "importe" }))
                .collect();
            let data = f.pagina_json(origen, reporte.ruta(), filas.len() as u64, data);
            let mut respuesta = api::respuesta_reporte(
                data,
                Some(&f.desde),
                &f.hasta,
                false,
                campos.iter().copied().zip(importes),
            );
            respuesta["control"] = super::control::consultar(db, empresa, &f.hasta)?.json();
            Ok(Json(respuesta).into_response())
        },
    )
    .await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, reporte, q, true).await
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    reporte: Reporte,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(reporte.permiso(), "leer"),
        false,
        move |db, sesion| {
            let hasta = fecha_corte(db, &q)?;
            let inicio = format!("{}-01-01", &hasta[..4]);
            let desde = q
                .get("desde")
                .map(|fecha| fecha.trim())
                .filter(|fecha| !fecha.is_empty())
                .unwrap_or(&inicio);
            let (pagina, limite) = paginar(&q)?;
            let (filas, control) = db.lectura(|db| {
                let filas = consultar(db, sesion.empresa, reporte, desde, &hasta)?;
                let control = if exportar { None } else { Some(super::control::consultar(db, sesion.empresa, &hasta)?) };
                Ok::<_, Error>((filas, control))
            })?;
            if exportar {
                let nombre = reporte.ruta().rsplit('/').next().unwrap();
                return Ok((
                    [
                        (header::CONTENT_TYPE, "text/csv; charset=UTF-8".to_owned()),
                        (
                            header::CONTENT_DISPOSITION,
                            format!("attachment; filename=\"{nombre}.csv\""),
                        ),
                        (header::CACHE_CONTROL, "private, no-store".to_owned()),
                    ],
                    csv(reporte, &filas),
                )
                    .into_response());
            }
            let totales = totales(reporte, &filas)?;
            let control = control.ok_or(Error::Base)?;
            let puede_ver_asientos = sesion.cuenta.permiso("contabilidad.asientos.index", "leer");
            let aviso = control.aviso(reporte.ruta(), &format!("desde={desde}&amp;"), puede_ver_asientos) + &control.detalle();
            let contenido = vista(reporte, (desde, &hasta), (pagina, limite), &filas, &totales, &aviso);
            sesion.pagina(db, reporte.titulo(), reporte.permiso(), &contenido)
        },
    )
    .await
}

pub(super) fn paginar(q: &HashMap<String, String>) -> Result<(usize, usize), Error> {
    let numero = |campo, defecto, max| {
        q.get(campo)
            .filter(|valor| !valor.is_empty())
            .map_or(Some(defecto), |valor| valor.parse::<usize>().ok())
            .filter(|valor| (1..=max).contains(valor))
            .ok_or(Error::Campo(
                campo,
                "La paginación solicitada no es válida.",
            ))
    };
    Ok((numero("page", 1, 100_000)?, numero("per_page", 30, 100)?))
}

struct Fila {
    id: u64,
    codigo: String,
    nombre: String,
    clase: String,
    saldo: [i128; 4],
}

impl Fila {
    fn json(&self, campo: &str) -> Value {
        let [apertura, debe, haber, importe] = self.saldo;
        let mut fila = json!({"id": self.id, "codigo": self.codigo, "cuenta": self.nombre, "clase": self.clase,
            "apertura": decimal(apertura), "debe": decimal(debe), "haber": decimal(haber)});
        fila[campo] = json!(decimal(importe));
        fila
    }
}

fn consultar(
    db: &mut Conexion,
    empresa: u64,
    reporte: Reporte,
    desde: &str,
    hasta: &str,
) -> Result<Vec<Fila>, Error> {
    let (clases, orden) = match reporte {
        Reporte::Comprobacion => ("", "c.codigo, c.id"),
        Reporte::Resultados => (
            "AND c.clase IN ('ingreso','gasto')",
            "c.clase DESC, c.codigo, c.id",
        ),
    };
    let mut filas = consultar_cuentas(db, empresa, desde, hasta, clases, orden)?;
    if matches!(reporte, Reporte::Resultados) {
        filas.retain(|fila| fila.saldo[1] != 0 || fila.saldo[2] != 0);
        for fila in &mut filas {
            let [_, debe, haber, _] = fila.saldo;
            fila.saldo[3] = if fila.clase == "ingreso" {
                haber.checked_sub(debe)
            } else {
                debe.checked_sub(haber)
            }
            .ok_or(Error::Base)?;
        }
    }
    Ok(filas)
}

fn consultar_cuentas(
    db: &mut Conexion,
    empresa: u64,
    desde: &str,
    hasta: &str,
    clases: &str,
    orden: &str,
) -> Result<Vec<Fila>, Error> {
    type FilaSql = (u64, String, String, String, String, String, String);
    let texto = db.sql("CHAR", "TEXT");
    let datos: Vec<FilaSql> = db.exec(format!(
        "SELECT c.id,c.codigo, c.nombre, c.clase,
              CAST(SUM(CASE WHEN a.fecha < CAST(? AS DATE) THEN CAST(l.debe AS DECIMAL(30,0)) - CAST(l.haber AS DECIMAL(30,0)) ELSE 0 END) AS {texto}),
              CAST(SUM(CASE WHEN a.fecha >= CAST(? AS DATE) THEN l.debe ELSE 0 END) AS {texto}),
              CAST(SUM(CASE WHEN a.fecha >= CAST(? AS DATE) THEN l.haber ELSE 0 END) AS {texto})
         FROM co_lineas l
         JOIN co_asientos a ON a.id = l.id_asiento AND a.id_empresa = l.id_empresa
         JOIN co_cuentas c ON c.id = l.id_cuenta AND c.id_empresa = l.id_empresa
         WHERE l.id_empresa = ? AND a.fecha <= CAST(? AS DATE) {clases}
         GROUP BY c.id, c.codigo, c.nombre, c.clase ORDER BY {orden}"), (desde, desde, desde, empresa, hasta))?;
    let numero = |texto: &str| texto.parse::<i128>().map_err(|_| Error::Base);
    let mut filas = Vec::with_capacity(datos.len());
    for (id, codigo, nombre, clase, apertura, debe, haber) in datos {
        let (apertura, debe, haber) = (numero(&apertura)?, numero(&debe)?, numero(&haber)?);
        let cierre = apertura
            .checked_add(debe)
            .and_then(|total| total.checked_sub(haber))
            .ok_or(Error::Base)?;
        filas.push(Fila {
            id,
            codigo,
            nombre,
            clase,
            saldo: [apertura, debe, haber, cierre],
        });
    }
    Ok(filas)
}

pub(super) fn filas_situacion(
    db: &mut Conexion,
    empresa: u64,
    f: &api::Filtros,
) -> Result<(u64, Vec<Value>), Error> {
    let mut filas = consultar_cuentas(
        db,
        empresa,
        &f.hasta,
        &f.hasta,
        "AND c.clase IN ('activo','pasivo','patrimonio')",
        "c.clase,c.codigo,c.id",
    )?;
    filas.retain(|fila| fila.saldo[3] != 0);
    let data = filas
        .iter_mut()
        .skip((f.pagina - 1) * f.limite)
        .take(f.limite)
        .map(|fila| {
            if fila.clase != "activo" {
                fila.saldo[3] = -fila.saldo[3];
            }
            fila.json("importe")
        })
        .collect();
    Ok((filas.len() as u64, data))
}

fn importes(reporte: Reporte, fila: &Fila) -> &[i128] {
    match reporte {
        Reporte::Comprobacion => &fila.saldo,
        Reporte::Resultados => &fila.saldo[3..],
    }
}

pub(in crate::modulos) fn resumen_resultados(db: &mut Conexion, empresa: u64, desde: &str, hasta: &str) -> Result<[i128; 3], Error> {
    let filas = consultar(db, empresa, Reporte::Resultados, desde, hasta)?;
    let [ingresos, gastos, resultado, _] = totales(Reporte::Resultados, &filas)?;
    Ok([ingresos, gastos, resultado])
}

fn totales(reporte: Reporte, filas: &[Fila]) -> Result<[i128; 4], Error> {
    let sumar = |total: &mut i128, valor| {
        *total = total.checked_add(valor).ok_or(Error::Base)?;
        Ok::<_, Error>(())
    };
    let mut totales = [0; 4];
    for fila in filas {
        match reporte {
            Reporte::Comprobacion => {
                for (total, saldo) in totales.iter_mut().zip(fila.saldo) {
                    sumar(total, saldo)?;
                }
            }
            Reporte::Resultados => sumar(
                &mut totales[usize::from(fila.clase == "gasto")],
                fila.saldo[3],
            )?,
        }
    }
    if matches!(reporte, Reporte::Resultados) {
        totales[2] = totales[0].checked_sub(totales[1]).ok_or(Error::Base)?;
    }
    Ok(totales)
}

fn csv(reporte: Reporte, filas: &[Fila]) -> String {
    let mut csv = String::from("\u{feff}Código;Cuenta;Clase");
    for columna in reporte.columnas() {
        write!(csv, ";{}", celda_csv(columna)).unwrap();
    }
    csv.push('\n');
    for fila in filas {
        write!(
            csv,
            "{};{};{}",
            celda_csv(&fila.codigo),
            celda_csv(&fila.nombre),
            celda_csv(&fila.clase)
        )
        .unwrap();
        for importe in importes(reporte, fila) {
            write!(csv, ";{}", decimal(*importe)).unwrap();
        }
        csv.push('\n');
    }
    csv
}

fn vista(
    reporte: Reporte,
    (desde, hasta): (&str, &str),
    (pagina, limite): (usize, usize),
    filas: &[Fila],
    totales: &[i128; 4],
    aviso: &str,
) -> String {
    let ruta = reporte.ruta();
    let mut html = format!(
        r#"<h1 class="h4">{}</h1><section class="card">
        <form method="get" action="{ruta}" class="row g-2 align-items-end m-0 p-3 border-bottom">
        <label class="col-sm-auto">Desde<input class="form-control" type="date" name="desde" value="{desde}" required></label>
        <label class="col-sm-auto">Hasta<input class="form-control" type="date" name="hasta" value="{hasta}" required></label>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Consultar</button>
        <a href="{ruta}/exportar?desde={desde}&amp;hasta={hasta}" class="btn btn-outline-secondary">CSV</a></div></form>
        {aviso}<dl class="row g-2 m-0 px-3 py-2 border-bottom">"#,
        reporte.titulo()
    );
    for (etiqueta, monto) in reporte.totales().iter().zip(totales) {
        write!(
            html,
            r#"<div class="col-6 col-lg-3"><div class="bg-body-tertiary rounded border p-2 h-100">
            <dt class="small">{etiqueta}</dt><dd class="fw-semibold mb-0">{} USD</dd></div></div>"#,
            decimal(*monto)
        )
        .unwrap();
    }
    html.push_str(
        r#"</dl><div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <thead><tr><th>Código</th><th>Cuenta</th><th>Clase</th>"#,
    );
    for columna in reporte.columnas() {
        write!(html, r#"<th class="text-end">{columna}</th>"#).unwrap();
    }
    html.push_str("</tr></thead><tbody>");
    let inicio = (pagina - 1) * limite;
    for fila in filas.iter().skip(inicio).take(limite) {
        write!(
            html,
            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td>",
            e(&fila.codigo),
            e(&fila.nombre),
            e(&fila.clase)
        )
        .unwrap();
        for monto in importes(reporte, fila) {
            write!(html, r#"<td class="text-end">{}</td>"#, decimal(*monto)).unwrap();
        }
        html.push_str("</tr>");
    }
    if filas.len() <= inicio {
        write!(
            html,
            r#"<tr><td colspan="{}">No hay movimientos para el período seleccionado.</td></tr>"#,
            3 + reporte.columnas().len()
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    if pagina > 1 || filas.len() > inicio + limite {
        write!(html, r#"<form method="get" action="{ruta}" class="card-footer d-flex gap-2 align-items-center">
            <input type="hidden" name="desde" value="{desde}"><input type="hidden" name="hasta" value="{hasta}">
            <input type="hidden" name="per_page" value="{limite}">"#).unwrap();
        if pagina > 1 {
            write!(html, r#"<button name="page" value="{}" class="btn btn-outline-secondary">Anterior</button>"#, pagina - 1).unwrap();
        }
        write!(html, "<span>Página {pagina}</span>").unwrap();
        if filas.len() > inicio + limite && pagina < 100_000 {
            write!(html, r#"<button name="page" value="{}" class="btn btn-outline-secondary">Siguiente</button>"#, pagina + 1).unwrap();
        }
        html.push_str("</form>");
    }
    html.push_str("</section>");
    html
}
