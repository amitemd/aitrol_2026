use std::{collections::HashMap, fmt::Write};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::json;

use super::{
    api,
    asientos::RUTA_ASIENTOS,
    balance::{celda_csv, decimal, fecha_corte},
    opciones_cuentas,
    reportes_periodo::paginar,
    validar_id,
};
use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const RUTA_DIARIO: &str = "/contabilidad/reportes/libro-diario";
pub const RUTA_MAYOR: &str = "/contabilidad/reportes/mayorizacion";
const RUTA_OPCIONES: &str = "/contabilidad/reportes/opciones/cuentas";
const CLAVE_MAYOR: &str = "contabilidad.reportes.mayorizacion";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Libro {
    Diario,
    Mayor,
}

impl Libro {
    fn ruta(self) -> &'static str {
        match self {
            Self::Diario => RUTA_DIARIO,
            Self::Mayor => RUTA_MAYOR,
        }
    }
    fn titulo(self) -> &'static str {
        match self {
            Self::Diario => "Libro diario",
            Self::Mayor => "Mayorización",
        }
    }
    fn permiso(self) -> &'static str {
        match self {
            Self::Diario => "contabilidad.reportes.libro-diario",
            Self::Mayor => CLAVE_MAYOR,
        }
    }
}

pub(super) fn rutas() -> Router<Estado> {
    let diario = Router::new()
        .route(RUTA_DIARIO, get(indice))
        .route(
            "/contabilidad/reportes/libro-diario/exportar",
            get(exportar),
        )
        .route(
            "/api/v1/contabilidad/reportes/libro-diario",
            get(indice_api),
        )
        .route(
            "/api/v1/contabilidad/reportes/libro-diario/exportar",
            get(exportar_api),
        )
        .layer(Extension(Libro::Diario));
    let mayor = Router::new()
        .route(RUTA_MAYOR, get(indice))
        .route(
            "/contabilidad/reportes/mayorizacion/exportar",
            get(exportar),
        )
        .route(RUTA_OPCIONES, get(opciones))
        .route(
            "/api/v1/contabilidad/reportes/mayorizacion",
            get(indice_api),
        )
        .route(
            "/api/v1/contabilidad/reportes/mayorizacion/exportar",
            get(exportar_api),
        )
        .layer(Extension(Libro::Mayor));
    diario.merge(mayor)
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE_MAYOR, "leer"),
        false,
        move |db, sesion| opciones_cuentas(db, sesion.empresa, &q, true, false),
    )
    .await
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(libro): Extension<Libro>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, libro, q, false).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(libro): Extension<Libro>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, libro, q, true).await
}

async fn indice_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(libro): Extension<Libro>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, libro, q, false).await
}

async fn exportar_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(libro): Extension<Libro>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, libro, q, true).await
}

async fn atender_api(
    estado: Estado,
    headers: HeaderMap,
    libro: Libro,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    api::leer(
        estado,
        headers,
        libro.permiso(),
        move |db, empresa, origen| {
            let f = api::Filtros::leer(db, &q)?;
            let mayor = libro == Libro::Mayor;
            if mayor && f.cuenta.is_none() {
                if exportar {
                    return Err(Error::Campo(
                        "id_cuenta",
                        "Selecciona una cuenta contable para exportar el mayor.",
                    ));
                }
                return Ok(Json(api::respuesta_reporte(
                    json!({"data": []}),
                    Some(&f.desde),
                    &f.hasta,
                    true,
                    [],
                ))
                .into_response());
            }
            let filtros = Filtros {
                desde: &f.desde,
                hasta: &f.hasta,
                cuenta: f.cuenta.filter(|_| mayor),
                pagina: f.pagina,
                limite: f.limite,
                json: !exportar,
            };
            db.lectura(|db| {
                if let Some(cuenta) = filtros.cuenta {
                    db.exec_first::<u64, _>(
                        "SELECT id FROM co_cuentas WHERE id_empresa=? AND id=?",
                        (empresa, cuenta),
                    )?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
                }
                let filas = consultar(db, empresa, libro, &filtros, exportar)?;
                if exportar {
                    return Ok(api::descargar_csv(libro.ruta(), csv(libro, &filas)?));
                }
                let (apertura, debe, haber, cierre) = resumen(db, empresa, libro, &filtros)?;
                let totales = [
                    ("apertura", apertura),
                    ("debe", debe),
                    ("haber", haber),
                    ("cierre", cierre),
                ];
                let mut datos = Vec::new();
                for (fecha, numero, _, codigo, cuenta, concepto, debe, haber, acumulado, extra) in
                    filas.into_iter().take(f.limite)
                {
                    let mut fila = api::leer_metadatos(extra.as_deref().ok_or(Error::Base)?)?;
                    fila["fecha"] = json!(fecha);
                    fila["numero"] = json!(numero);
                    fila["codigo"] = json!(codigo);
                    fila["cuenta"] = json!(cuenta);
                    fila["concepto"] = json!(concepto);
                    fila["debe"] = json!(decimal(i128::from(debe)));
                    fila["haber"] = json!(decimal(i128::from(haber)));
                    if mayor {
                        fila["saldo"] = json!(saldo(acumulado.as_deref())?);
                    }
                    datos.push(fila);
                }
                let (mut parametros, cuenta) = parametros(empresa, &filtros);
                parametros.push(f.desde.as_str().into());
                let total = db
                    .exec_first::<u64, _>(
                        format!("SELECT COUNT(*) {PARTIDAS}{cuenta} AND a.fecha>=CAST(? AS DATE)"),
                        Params::Positional(parametros),
                    )?
                    .ok_or(Error::Base)?;
                let datos = f.pagina_json(origen, libro.ruta(), total, datos);
                let inicio = if mayor { 0 } else { 1 };
                let fin = if mayor { 4 } else { 3 };
                let mut respuesta = api::respuesta_reporte(
                    datos,
                    Some(&f.desde),
                    &f.hasta,
                    false,
                    totales[inicio..fin].iter().copied(),
                );
                respuesta["control"] = super::control::consultar(db, empresa, &f.hasta)?.json();
                Ok(Json(respuesta).into_response())
            })
        },
    )
    .await
}

type Fila = (
    String,
    u64,
    u64,
    String,
    String,
    String,
    u64,
    u64,
    Option<String>,
    Option<String>,
);
type Totales = (i128, i128, i128, i128);

struct Filtros<'a> {
    desde: &'a str,
    hasta: &'a str,
    cuenta: Option<u64>,
    pagina: usize,
    limite: usize,
    json: bool,
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    libro: Libro,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(libro.permiso(),"leer"),false,move |db,sesion| {
        let hasta = fecha_corte(db,&q)?;
        let inicio = format!("{}-01-01",&hasta[..4]);
        let desde = q.get("desde").map(|valor| valor.trim()).filter(|valor|!valor.is_empty()).unwrap_or(&inicio);
        let (pagina,limite) = paginar(&q)?;
        let cuenta = q.get("id_cuenta").map(|valor| valor.trim()).filter(|valor| !valor.is_empty()).map(|valor| {
            valor.parse::<u64>().ok().and_then(validar_id).ok_or(Error::Campo("id_cuenta","Selecciona una cuenta válida."))
        }).transpose()?.filter(|_| libro==Libro::Mayor);
        let seleccion = if let Some(cuenta) = cuenta {
            Some(db.exec_first::<String,_>("SELECT CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id=?",
                (sesion.empresa,cuenta))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?)
        } else { None };
        let filtros = Filtros {desde,hasta:&hasta,cuenta,pagina,limite, json: false};
        // Las cifras de resumen y el detalle paginado deben corresponder al mismo corte de la consulta.
        let (filas,totales,control) = db.lectura(|db| {
            let filas = consultar(db,sesion.empresa,libro,&filtros,exportar)?;
            if exportar {
                return Ok::<_,Error>((filas,(0,0,0,0),None));
            }
            let totales = resumen(db,sesion.empresa,libro,&filtros)?;
            let control = super::control::consultar(db, sesion.empresa, &hasta)?;
            Ok((filas,totales,Some(control)))
        })?;
        if exportar {
            let nombre = libro.ruta().rsplit('/').next().unwrap();
            return Ok(([
                (header::CONTENT_TYPE,"text/csv; charset=UTF-8".to_owned()),
                (header::CONTENT_DISPOSITION,format!("attachment; filename=\"{nombre}.csv\"")),
                (header::CACHE_CONTROL,"private, no-store".to_owned()),
            ],csv(libro,&filas)?).into_response());
        }
        let cuenta_aviso = cuenta.map_or_else(String::new, |id| format!("id_cuenta={id}&amp;"));
        let control = control.ok_or(Error::Base)?;
        let puede_ver_asientos = sesion.cuenta.permiso("contabilidad.asientos.index","leer");
        let aviso = control.aviso(libro.ruta(), &format!("desde={desde}&amp;{cuenta_aviso}"), puede_ver_asientos) + &control.detalle();
        let contenido = vista(libro,&filtros,&filas,totales,seleccion.as_deref(),puede_ver_asientos, &aviso)?;
        sesion.pagina(db,libro.titulo(),libro.permiso(),&contenido)
    }).await
}

const PARTIDAS: &str = "FROM co_lineas l
    JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento
    JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
    LEFT JOIN co_centros_costos cc ON cc.id_empresa=l.id_empresa AND cc.id=l.id_centro_costo
    WHERE l.id_empresa=? AND a.fecha<=CAST(? AS DATE)";
const SALDO: &str = "CAST(l.debe AS DECIMAL(30,0))-CAST(l.haber AS DECIMAL(30,0))";

fn parametros(empresa: u64, filtros: &Filtros<'_>) -> (Vec<Sql>, &'static str) {
    let mut valores = vec![empresa.into(), filtros.hasta.into()];
    if let Some(cuenta) = filtros.cuenta {
        valores.push(cuenta.into());
        (valores, " AND c.id=?")
    } else {
        (valores, "")
    }
}

fn consultar(
    db: &mut Conexion,
    empresa: u64,
    libro: Libro,
    filtros: &Filtros<'_>,
    exportar: bool,
) -> Result<Vec<Fila>, Error> {
    let (mut valores, cuenta) = parametros(empresa, filtros);
    let texto = db.sql("CHAR", "TEXT");
    let campos = "a.fecha,a.numero,a.id AS id_asiento,c.codigo,c.nombre,a.concepto,l.debe,l.haber";
    let extra = if filtros.json {
        api::metadatos_partida(db)
    } else {
        "NULL".into()
    };
    let mut sql=match libro {
        Libro::Diario=>format!("SELECT CAST(a.fecha AS {texto}),a.numero,a.id,c.codigo,c.nombre,a.concepto,l.debe,l.haber,NULL,{extra}
            {PARTIDAS} AND a.fecha>=CAST(? AS DATE) ORDER BY a.fecha,a.numero,l.id"),
        Libro::Mayor=>format!("SELECT CAST(fecha AS {texto}),numero,id_asiento,codigo,nombre,concepto,debe,haber,CAST(saldo AS {texto}),extra
            FROM (SELECT {campos},c.id AS cuenta,l.id,
                {extra} AS extra,
                SUM({SALDO}) OVER(PARTITION BY c.id ORDER BY a.fecha,a.numero,l.id ROWS UNBOUNDED PRECEDING) AS saldo
                {PARTIDAS}{cuenta}) mayor WHERE fecha>=CAST(? AS DATE) ORDER BY codigo,cuenta,fecha,numero,id"),
    };
    valores.push(filtros.desde.into());
    if !exportar {
        sql.push_str(" LIMIT ? OFFSET ?");
        valores.push(((filtros.limite + 1) as u64).into());
        valores.push((((filtros.pagina - 1) * filtros.limite) as u64).into());
    }
    Ok(db.exec(sql, Params::Positional(valores))?)
}

fn resumen(
    db: &mut Conexion,
    empresa: u64,
    libro: Libro,
    filtros: &Filtros<'_>,
) -> Result<Totales, Error> {
    let (mut valores, cuenta) = parametros(empresa, filtros);
    let texto = db.sql("CHAR", "TEXT");
    let fila: (String, String, String) = if libro == Libro::Mayor {
        let mut fechas = vec![Sql::from(filtros.desde); 3];
        fechas.append(&mut valores);
        db.exec_first(format!("SELECT CAST(COALESCE(SUM(CASE WHEN a.fecha<CAST(? AS DATE) THEN {SALDO} ELSE 0 END),0) AS {texto}),
            CAST(COALESCE(SUM(CASE WHEN a.fecha>=CAST(? AS DATE) THEN l.debe ELSE 0 END),0) AS {texto}),
            CAST(COALESCE(SUM(CASE WHEN a.fecha>=CAST(? AS DATE) THEN l.haber ELSE 0 END),0) AS {texto}) {PARTIDAS}{cuenta}"),
            Params::Positional(fechas))?.ok_or(Error::Base)?
    } else {
        valores.push(filtros.desde.into());
        db.exec_first(format!("SELECT '0',CAST(COALESCE(SUM(l.debe),0) AS {texto}),CAST(COALESCE(SUM(l.haber),0) AS {texto})
            {PARTIDAS} AND a.fecha>=CAST(? AS DATE)"), Params::Positional(valores))?.ok_or(Error::Base)?
    };
    let parsear = |valor: &str| valor.parse::<i128>().map_err(|_| Error::Base);
    let (apertura, debe, haber) = (parsear(&fila.0)?, parsear(&fila.1)?, parsear(&fila.2)?);
    let cierre = apertura
        .checked_add(debe)
        .and_then(|total| total.checked_sub(haber))
        .ok_or(Error::Base)?;
    Ok((apertura, debe, haber, cierre))
}

fn saldo(valor: Option<&str>) -> Result<String, Error> {
    valor
        .map(|valor| valor.parse::<i128>().map(decimal).map_err(|_| Error::Base))
        .transpose()
        .map(|valor| valor.unwrap_or_default())
}

fn csv(libro: Libro, filas: &[Fila]) -> Result<String, Error> {
    let mut csv = String::from("\u{feff}Fecha;Asiento;Código;Cuenta;Concepto;Debe;Haber");
    if libro == Libro::Mayor {
        write!(csv, ";{}", celda_csv("Saldo deudor / acreedor")).unwrap();
    }
    csv.push('\n');
    for (fecha, numero, _, codigo, nombre, concepto, debe, haber, acumulado, _) in filas {
        write!(
            csv,
            "{fecha};{numero};{};{};{};{};{}",
            celda_csv(codigo),
            celda_csv(nombre),
            celda_csv(concepto),
            decimal(i128::from(*debe)),
            decimal(i128::from(*haber))
        )
        .unwrap();
        if libro == Libro::Mayor {
            write!(csv, ";{}", saldo(acumulado.as_deref())?).unwrap();
        }
        csv.push('\n');
    }
    Ok(csv)
}

fn vista(
    libro: Libro,
    f: &Filtros<'_>,
    filas: &[Fila],
    (apertura, debe, haber, cierre): Totales,
    seleccion: Option<&str>,
    ver_asientos: bool,
    aviso: &str,
) -> Result<String, Error> {
    let ruta = libro.ruta();
    let Filtros {
        desde,
        hasta,
        cuenta,
        pagina,
        limite,
        ..
    } = f;
    let consultar_cuenta = cuenta.map_or_else(String::new, |id| format!("&amp;id_cuenta={id}"));
    let mut html = format!(
        r#"<h1 class="h4">{}</h1><section class="card"><form action="{ruta}" method="get" class="row g-2 align-items-end m-0 p-3 border-bottom">"#,
        libro.titulo()
    );
    if libro == Libro::Mayor {
        write!(html,r#"<label class="col-md-4">Cuenta<select class="form-select" name="id_cuenta" data-select2-url="{RUTA_OPCIONES}"
            data-select2-min="0" data-select2-placeholder="Todas las cuentas"><option value="">Todas las cuentas</option>"#).unwrap();
        if let Some((id, seleccion)) = cuenta.zip(seleccion) {
            write!(
                html,
                r#"<option value="{id}" selected>{}</option>"#,
                e(seleccion)
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    }
    write!(html,r#"<label class="col-auto">Desde<input class="form-control" type="date" name="desde" value="{desde}" required></label>
        <label class="col-auto">Hasta<input class="form-control" type="date" name="hasta" value="{hasta}" required></label>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Consultar</button>
        <a class="btn btn-outline-secondary" href="{ruta}/exportar?desde={desde}&amp;hasta={hasta}{consultar_cuenta}">CSV</a></div>
        </form>{aviso}<dl class="row g-2 m-0 px-3 py-2 border-bottom">"#).unwrap();
    let tarjetas = [
        ("Saldo inicial", apertura),
        ("Debe", debe),
        ("Haber", haber),
        ("Saldo final", cierre),
    ];
    let tarjetas = if libro == Libro::Mayor {
        &tarjetas[..]
    } else {
        &tarjetas[1..3]
    };
    for (etiqueta, importe) in tarjetas {
        write!(
            html,
            r#"<div class="col-6 col-lg-3"><div class="bg-body-tertiary rounded border p-2 h-100">
            <dt class="small">{etiqueta}</dt><dd class="fw-semibold mb-0">{} USD</dd></div></div>"#,
            decimal(*importe)
        )
        .unwrap();
    }
    html.push_str(r#"</dl><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead>
        <tr><th>Fecha</th><th>Asiento</th><th>Código</th><th>Cuenta</th><th>Concepto</th><th class="text-end">Debe</th><th class="text-end">Haber</th>"#);
    if libro == Libro::Mayor {
        html.push_str(r#"<th class="text-end">Saldo deudor / acreedor</th>"#);
    }
    html.push_str("</tr></thead><tbody>");
    for (fecha, numero, id, codigo, nombre, concepto, debe, haber, acumulado, _) in
        filas.iter().take(*limite)
    {
        let numero = if ver_asientos {
            format!(r#"<a href="{RUTA_ASIENTOS}/{id}">{numero}</a>"#)
        } else {
            numero.to_string()
        };
        write!(html,r#"<tr><td>{}</td><td>{numero}</td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td>"#,
            e(fecha),e(codigo),e(nombre),e(concepto),decimal(i128::from(*debe)),decimal(i128::from(*haber))).unwrap();
        if libro == Libro::Mayor {
            write!(
                html,
                r#"<td class="text-end">{}</td>"#,
                saldo(acumulado.as_deref())?
            )
            .unwrap();
        }
        html.push_str("</tr>");
    }
    if filas.is_empty() {
        let columnas = if libro == Libro::Mayor { 8 } else { 7 };
        write!(html,r#"<tr><td colspan="{columnas}">No hay movimientos para el período seleccionado.</td></tr>"#).unwrap();
    }
    html.push_str("</tbody></table></div>");
    if *pagina > 1 || filas.len() > *limite {
        write!(html,r#"<form action="{ruta}" method="get" class="card-footer d-flex align-items-center gap-2">
            <input type="hidden" name="desde" value="{desde}"><input type="hidden" name="hasta" value="{hasta}">
            <input type="hidden" name="per_page" value="{limite}">"#).unwrap();
        if let Some(cuenta) = cuenta {
            write!(
                html,
                r#"<input type="hidden" name="id_cuenta" value="{cuenta}">"#
            )
            .unwrap();
        }
        if *pagina > 1 {
            write!(html,r#"<button class="btn btn-outline-secondary" name="page" value="{}">Anterior</button>"#,pagina-1).unwrap();
        }
        write!(html, "<span>Página {pagina}</span>").unwrap();
        if filas.len() > *limite && *pagina < 100_000 {
            write!(html,r#"<button class="btn btn-outline-secondary" name="page" value="{}">Siguiente</button>"#,pagina+1).unwrap();
        }
        html.push_str("</form>");
    }
    html.push_str("</section>");
    Ok(html)
}
