use std::{collections::HashMap, fmt::Write};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use super::{
    api,
    balance::{celda_csv, decimal, fecha_corte},
    reportes_periodo::paginar,
    validar_id,
};
use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub(crate) const RUTA_CAJA: &str = "/contabilidad/reportes/flujo-caja";
pub(crate) const RUTA_PATRIMONIO: &str = "/contabilidad/reportes/cambios-patrimonio";
pub(crate) const RUTA_RESULTADOS: &str = "/contabilidad/reportes/resultados-centros-costos";
pub(crate) const RUTA_MOVIMIENTOS: &str = "/contabilidad/reportes/movimientos-centros-costos";

#[derive(Clone, Copy)]
enum Reporte {
    Caja,
    Patrimonio,
    Resultados,
    Movimientos,
}

const COLUMNAS_PATRIMONIO: &[&str] = &[
    "Código",
    "Componente",
    "Saldo inicial",
    "Aportes",
    "Retiros",
    "Distribuciones",
    "Traspaso de resultados",
    "Otros movimientos",
    "Aperturas registradas",
    "Variación del resultado acumulado",
    "Saldo final",
];

const FLUJOS: &[(&str, &str)] = &[
    ("operacion", "Operación"),
    ("inversion", "Inversión"),
    ("financiacion", "Financiación"),
    ("apertura", "Saldos iniciales"),
];

impl Reporte {
    fn ruta(self) -> &'static str {
        match self {
            Self::Caja => RUTA_CAJA,
            Self::Patrimonio => RUTA_PATRIMONIO,
            Self::Resultados => RUTA_RESULTADOS,
            Self::Movimientos => RUTA_MOVIMIENTOS,
        }
    }

    fn permiso(self) -> &'static str {
        match self {
            Self::Caja => "contabilidad.reportes.flujo-caja",
            Self::Patrimonio => "contabilidad.reportes.cambios-patrimonio",
            Self::Resultados => "contabilidad.reportes.resultados-centros-costos",
            Self::Movimientos => "contabilidad.reportes.movimientos-centros-costos",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Caja => "Estado de flujo de caja",
            Self::Patrimonio => "Estado de cambios en el patrimonio",
            Self::Resultados => "Resultados por centro de costos",
            Self::Movimientos => "Movimientos por centro de costos",
        }
    }

    fn columnas(self) -> &'static [&'static str] {
        match self {
            Self::Caja => &["Actividad", "Entradas", "Salidas", "Flujo neto"],
            Self::Patrimonio => COLUMNAS_PATRIMONIO,
            Self::Resultados => &[
                "Código",
                "Centro de costos",
                "Ingresos",
                "Costos y gastos",
                "Resultado",
            ],
            Self::Movimientos => &[
                "Fecha",
                "Asiento",
                "Código del centro",
                "Centro de costos",
                "Código de cuenta",
                "Cuenta",
                "Concepto",
                "Detalle",
                "Debe",
                "Haber",
            ],
        }
    }

    fn usa_centro(self) -> bool {
        matches!(self, Self::Resultados | Self::Movimientos)
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_CAJA, get(indice))
        .route("/contabilidad/reportes/flujo-caja/exportar", get(exportar))
        .route("/api/v1/contabilidad/reportes/flujo-caja", get(indice_api))
        .route(
            "/api/v1/contabilidad/reportes/flujo-caja/exportar",
            get(exportar_api),
        )
        .layer(Extension(Reporte::Caja))
        .merge(
            Router::new()
                .route(RUTA_PATRIMONIO, get(indice))
                .route(
                    "/contabilidad/reportes/cambios-patrimonio/exportar",
                    get(exportar),
                )
                .route(
                    "/api/v1/contabilidad/reportes/cambios-patrimonio",
                    get(indice_api),
                )
                .route(
                    "/api/v1/contabilidad/reportes/cambios-patrimonio/exportar",
                    get(exportar_api),
                )
                .layer(Extension(Reporte::Patrimonio)),
        )
        .merge(
            Router::new()
                .route(RUTA_RESULTADOS, get(indice))
                .route(
                    "/contabilidad/reportes/resultados-centros-costos/exportar",
                    get(exportar),
                )
                .route(
                    "/api/v1/contabilidad/reportes/resultados-centros-costos",
                    get(indice_api),
                )
                .route(
                    "/api/v1/contabilidad/reportes/resultados-centros-costos/exportar",
                    get(exportar_api),
                )
                .layer(Extension(Reporte::Resultados)),
        )
        .merge(
            Router::new()
                .route(RUTA_MOVIMIENTOS, get(indice))
                .route(
                    "/contabilidad/reportes/movimientos-centros-costos/exportar",
                    get(exportar),
                )
                .route(
                    "/api/v1/contabilidad/reportes/movimientos-centros-costos",
                    get(indice_api),
                )
                .route(
                    "/api/v1/contabilidad/reportes/movimientos-centros-costos/exportar",
                    get(exportar_api),
                )
                .layer(Extension(Reporte::Movimientos)),
        )
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, reporte, q, false).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(reporte): Extension<Reporte>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, reporte, q, true).await
}

struct Filtros<'a> {
    desde: &'a str,
    hasta: &'a str,
    centro: Option<u64>,
    pagina: usize,
    limite: usize,
    csv: bool,
    json: bool,
}

enum Celda {
    Texto(String),
    Importe(i128),
    Actividad(&'static str, &'static str),
    Numero(u64),
    CentroSinAsignar,
    Ausente,
}

type Fila = Vec<Celda>;
type Centro = (u64, String, String, bool);

struct Datos {
    filas: Vec<Fila>,
    totales: Vec<(&'static str, i128)>,
    metadatos: Vec<Value>,
    cantidad: u64,
}

impl Datos {
    fn nuevo(filas: Vec<Fila>, totales: Vec<(&'static str, i128)>) -> Self {
        Self {
            filas,
            totales,
            metadatos: Vec::new(),
            cantidad: 0,
        }
    }
}

pub(super) fn entero_opcional(
    q: &HashMap<String, String>,
    campo: &'static str,
    minimo: u64,
) -> Result<Option<u64>, Error> {
    q.get(campo)
        .map(|valor| valor.trim())
        .filter(|valor| !valor.is_empty())
        .map(|valor| {
            valor
                .parse::<u64>()
                .ok()
                .filter(|&id| id >= minimo)
                .filter(|&id| id == 0 || validar_id(id).is_some())
                .ok_or(Error::Campo(campo, "Selecciona un valor válido."))
        })
        .transpose()
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    reporte: Reporte,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    administracion::ejecutar(
        estado, headers, Acceso::Operativo(reporte.permiso(), "leer"), false,
        move |db, sesion| {
            let hasta = fecha_corte(db, &q)?;
            let inicio = format!("{}-01-01", &hasta[..4]);
            let desde = q.get("desde").map(|valor| valor.trim()).filter(|valor| !valor.is_empty()).unwrap_or(&inicio);
            let f = preparar(reporte, &q, desde, &hasta, exportar, false)?;
            let (datos, centros, control) = db.lectura(|db| {
                let empresa = sesion.empresa;
                let datos = consultar(db, empresa, reporte, &f)?;
                let centros = if reporte.usa_centro() && !exportar {
                    db.exec::<Centro, _>("SELECT id,codigo,nombre,activo FROM co_centros_costos WHERE id_empresa=? ORDER BY codigo,id", (empresa,))?
                } else {
                    Vec::new()
                };
                let control = if exportar { None } else { Some(super::control::consultar(db, empresa, f.hasta)?) };
                Ok::<_, Error>((datos, centros, control))
            })?;
            if exportar {
                return Ok(descargar(reporte, &datos));
            }
            let centro_aviso = f.centro.map_or_else(String::new, |id| format!("id_centro_costo={id}&amp;"));
            let control = control.ok_or(Error::Base)?;
            let puede_ver_asientos = sesion.cuenta.permiso("contabilidad.asientos.index", "leer");
            let aviso = control.aviso(reporte.ruta(), &format!("desde={}&amp;{centro_aviso}",f.desde), puede_ver_asientos) + &control.detalle();
            sesion.pagina(db, reporte.titulo(), reporte.permiso(), &vista(reporte, &f, &datos, &centros, &aviso))
        },
    ).await
}

fn preparar<'a>(
    reporte: Reporte,
    q: &HashMap<String, String>,
    desde: &'a str,
    hasta: &'a str,
    csv: bool,
    json: bool,
) -> Result<Filtros<'a>, Error> {
    let (pagina, limite) = paginar(q)?;
    entero_opcional(q, "id_cuenta", 1)?;
    let centro = entero_opcional(q, "id_centro_costo", 0)?.filter(|_| reporte.usa_centro());
    Ok(Filtros {
        desde,
        hasta,
        centro,
        pagina,
        limite,
        csv,
        json,
    })
}

fn consultar(
    db: &mut Conexion,
    empresa: u64,
    reporte: Reporte,
    f: &Filtros<'_>,
) -> Result<Datos, Error> {
    if let Some(id) = f.centro.filter(|&id| id > 0) {
        db.exec_first::<u64, _>(
            "SELECT id FROM co_centros_costos WHERE id_empresa=? AND id=?",
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    }
    match reporte {
        Reporte::Caja => caja(db, empresa, f),
        Reporte::Patrimonio => patrimonio(db, empresa, f),
        Reporte::Resultados => resultados(db, empresa, f),
        Reporte::Movimientos => movimientos(db, empresa, f),
    }
}

fn descargar(reporte: Reporte, datos: &Datos) -> Response {
    api::descargar_csv(reporte.ruta(), csv(reporte, &datos.filas))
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
            let filtros = api::Filtros::leer(db, &q)?;
            let f = Filtros {
                desde: &filtros.desde,
                hasta: &filtros.hasta,
                centro: filtros.centro.filter(|_| reporte.usa_centro()),
                pagina: filtros.pagina,
                limite: filtros.limite,
                csv: exportar,
                json: !exportar,
            };
            let datos = db.lectura(|db| consultar(db, empresa, reporte, &f))?;
            if exportar {
                return Ok(descargar(reporte, &datos));
            }
            let mut respuesta = presentar_api(reporte, &filtros, datos, origen);
            respuesta["control"] = super::control::consultar(db, empresa, &filtros.hasta)?.json();
            Ok(Json(respuesta).into_response())
        },
    )
    .await
}

fn presentar_api(reporte: Reporte, f: &api::Filtros, datos: Datos, origen: &str) -> Value {
    let (campos, totales): (&[&str], &[&str]) = match reporte {
        Reporte::Caja => (
            &["flujo", "ingresos", "egresos", "neto"],
            &["apertura", "cierre", "neto", "diferencia"],
        ),
        Reporte::Patrimonio => (
            &[
                "codigo",
                "cuenta",
                "apertura",
                "aporte",
                "retiro",
                "distribucion",
                "traspaso_resultado",
                "otro",
                "registro_inicial",
                "resultado",
                "cierre",
            ],
            &[
                "apertura",
                "aporte",
                "retiro",
                "distribucion",
                "traspaso_resultado",
                "otro",
                "registro_inicial",
                "resultado",
                "cierre",
            ],
        ),
        Reporte::Resultados => (
            &[
                "centro_codigo",
                "centro_costo",
                "ingresos",
                "gastos",
                "resultado",
            ],
            &["ingresos", "gastos", "resultado"],
        ),
        Reporte::Movimientos => (
            &[
                "fecha",
                "numero",
                "centro_codigo",
                "centro_costo",
                "codigo",
                "cuenta",
                "concepto",
                "detalle",
                "debe",
                "haber",
            ],
            &["debe", "haber"],
        ),
    };
    let totales = totales
        .iter()
        .zip(datos.totales)
        .map(|(&clave, (_, importe))| (clave, importe));
    let data = datos
        .filas
        .into_iter()
        .enumerate()
        .take(if reporte.usa_centro() {
            f.limite
        } else {
            usize::MAX
        })
        .map(|(indice, fila)| {
            let mut objeto = datos
                .metadatos
                .get(indice)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (&campo, celda) in campos.iter().zip(fila) {
                let valor = match celda {
                    Celda::Texto(texto) => json!(texto),
                    Celda::Numero(numero) => json!(numero),
                    Celda::Importe(importe) => json!(decimal(importe)),
                    Celda::Actividad(clave, _) => json!(clave),
                    Celda::Ausente
                        if matches!(reporte, Reporte::Patrimonio) && campo != "codigo" =>
                    {
                        continue;
                    }
                    Celda::Ausente | Celda::CentroSinAsignar => Value::Null,
                };
                objeto.insert(campo.to_owned(), valor);
            }
            Value::Object(objeto)
        })
        .collect();
    let respuesta = if reporte.usa_centro() {
        f.pagina_json(origen, reporte.ruta(), datos.cantidad, data)
    } else {
        json!({"data": data})
    };
    api::respuesta_reporte(respuesta, Some(&f.desde), &f.hasta, false, totales)
}

const PARTIDAS: &str = "FROM co_lineas l
    JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento
    JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta";
const CENTROS: &str =
    "LEFT JOIN co_centros_costos cc ON cc.id_empresa=l.id_empresa AND cc.id=l.id_centro_costo";
const SALDO: &str = "CAST(l.haber AS DECIMAL(30,0))-CAST(l.debe AS DECIMAL(30,0))";

fn centavos(valor: &str) -> Result<i128, Error> {
    valor.parse().map_err(|_| Error::Base)
}

fn caja(db: &mut Conexion, empresa: u64, f: &Filtros<'_>) -> Result<Datos, Error> {
    let texto = db.sql("CHAR", "TEXT");
    // Las entradas y salidas se calculan sobre el efectivo neto de cada asiento.
    let grupos: Vec<(String, String, String, String)> = db.exec(
        format!("SELECT flujo,
            CAST(SUM(CASE WHEN neto>0 THEN neto ELSE 0 END) AS {texto}),
            CAST(SUM(CASE WHEN neto<0 THEN -neto ELSE 0 END) AS {texto}),CAST(SUM(neto) AS {texto})
            FROM (
                SELECT CASE WHEN a.fecha<CAST(? AS DATE) THEN 'previo' ELSE COALESCE(a.flujo,'') END AS flujo,
                    SUM(-({SALDO})) AS neto
                {PARTIDAS} WHERE l.id_empresa=? AND a.fecha<=CAST(? AS DATE) AND c.efectivo=TRUE
                    AND (a.origen IS NULL OR a.origen NOT IN ('rrhh.prestamo.historial','rrhh.prestamo.reversion'))
                GROUP BY a.id,a.fecha,a.flujo
            ) efectivo GROUP BY flujo"),
        (f.desde, empresa, f.hasta),
    )?;
    let mut clasificados = HashMap::new();
    let mut apertura = 0;
    let mut movimiento = 0;
    for (flujo, entradas, salidas, neto) in grupos {
        let neto = centavos(&neto)?;
        if flujo == "previo" {
            apertura = neto;
        } else {
            movimiento += neto;
            clasificados.insert(flujo, (centavos(&entradas)?, centavos(&salidas)?, neto));
        }
    }
    let mut neto_clasificado = 0;
    let filas = FLUJOS
        .iter()
        .map(|&(clave, etiqueta)| {
            let (entradas, salidas, neto) = clasificados.get(clave).copied().unwrap_or_default();
            neto_clasificado += neto;
            vec![
                Celda::Actividad(clave, etiqueta),
                Celda::Importe(entradas),
                Celda::Importe(salidas),
                Celda::Importe(neto),
            ]
        })
        .collect();
    let totales = vec![
        ("Saldo inicial", apertura),
        ("Saldo final", apertura + movimiento),
        ("Variación del efectivo", movimiento),
        ("Diferencia", movimiento - neto_clasificado),
    ];
    Ok(Datos::nuevo(filas, totales))
}

fn patrimonio(db: &mut Conexion, empresa: u64, f: &Filtros<'_>) -> Result<Datos, Error> {
    type CuentaPatrimonial = (
        u64,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    );
    let texto = db.sql("CHAR", "TEXT");
    let clases = [
        "aporte",
        "retiro",
        "distribucion",
        "traspaso_resultado",
        "otro",
        "apertura",
    ];
    let mut sql = format!(
        "SELECT c.id,c.codigo,c.nombre,
        CAST(SUM(CASE WHEN a.fecha<CAST(? AS DATE) THEN {SALDO} ELSE 0 END) AS {texto})"
    );
    let mut parametros = vec![Sql::from(f.desde)];
    for clase in clases {
        write!(sql, ",CAST(SUM(CASE WHEN a.fecha>=CAST(? AS DATE) AND l.movimiento_patrimonio=? THEN {SALDO} ELSE 0 END) AS {texto})").unwrap();
        parametros.extend([Sql::from(f.desde), Sql::from(clase)]);
    }
    write!(sql, ",CAST(SUM({SALDO}) AS {texto}) {PARTIDAS} WHERE l.id_empresa=? AND a.fecha<=CAST(? AS DATE)
        AND c.clase='patrimonio' GROUP BY c.id,c.codigo,c.nombre ORDER BY c.codigo,c.id").unwrap();
    parametros.extend([empresa.into(), f.hasta.into()]);
    let cuentas: Vec<CuentaPatrimonial> = db.exec(sql, Params::Positional(parametros))?;
    let resultado: (String, String) = db.exec_first(format!("SELECT
        CAST(COALESCE(SUM(CASE WHEN a.fecha<CAST(? AS DATE) THEN {SALDO} ELSE 0 END),0) AS {texto}),
        CAST(COALESCE(SUM({SALDO}),0) AS {texto}) {PARTIDAS} WHERE l.id_empresa=? AND a.fecha<=CAST(? AS DATE)
        AND c.clase IN ('ingreso','gasto')"), (f.desde, empresa, f.hasta))?.ok_or(Error::Base)?;
    let mut importes = [0; 9];
    let mut filas = Vec::new();
    let mut metadatos = Vec::new();
    for (
        id,
        codigo,
        nombre,
        apertura,
        aporte,
        retiro,
        distribucion,
        traspaso,
        otro,
        registro,
        cierre,
    ) in cuentas
    {
        let valores = [
            centavos(&apertura)?,
            centavos(&aporte)?,
            centavos(&retiro)?,
            centavos(&distribucion)?,
            centavos(&traspaso)?,
            centavos(&otro)?,
            centavos(&registro)?,
            0,
            centavos(&cierre)?,
        ];
        for (total, valor) in importes.iter_mut().zip(valores) {
            *total += valor;
        }
        let mut fila = vec![Celda::Texto(codigo), Celda::Texto(nombre)];
        fila.extend(valores[..7].iter().copied().map(Celda::Importe));
        fila.extend([Celda::Ausente, Celda::Importe(valores[8])]);
        filas.push(fila);
        if f.json {
            metadatos.push(json!({"id": id}));
        }
    }
    let previo = centavos(&resultado.0)?;
    let posterior = centavos(&resultado.1)?;
    importes[0] += previo;
    importes[7] = posterior - previo;
    importes[8] += posterior;
    let mut fila = vec![
        Celda::Ausente,
        Celda::Texto("Resultado acumulado pendiente de traspaso".into()),
        Celda::Importe(previo),
    ];
    fila.extend((0..6).map(|_| Celda::Ausente));
    fila.extend([
        Celda::Importe(posterior - previo),
        Celda::Importe(posterior),
    ]);
    filas.push(fila);
    let totales = COLUMNAS_PATRIMONIO[2..]
        .iter()
        .copied()
        .zip(importes)
        .collect();
    Ok(Datos {
        metadatos,
        ..Datos::nuevo(filas, totales)
    })
}

fn filtro_centro(empresa: u64, f: &Filtros<'_>) -> (String, Vec<Sql>) {
    let mut sql = format!(
        "{PARTIDAS} {CENTROS} WHERE l.id_empresa=? AND a.fecha BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)"
    );
    let mut parametros = vec![empresa.into(), f.desde.into(), f.hasta.into()];
    match f.centro {
        Some(0) => sql.push_str(" AND l.id_centro_costo IS NULL"),
        Some(centro) => {
            sql.push_str(" AND l.id_centro_costo=?");
            parametros.push(centro.into());
        }
        None => {}
    }
    (sql, parametros)
}

fn paginacion(sql: &mut String, parametros: &mut Vec<Sql>, f: &Filtros<'_>) {
    if !f.csv {
        sql.push_str(" LIMIT ? OFFSET ?");
        parametros.extend([
            ((f.limite + 1) as u64).into(),
            (((f.pagina - 1) * f.limite) as u64).into(),
        ]);
    }
}

fn celdas_centro(codigo: Option<String>, centro: Option<String>) -> [Celda; 2] {
    [
        codigo.map_or(Celda::Ausente, Celda::Texto),
        centro.map_or(Celda::CentroSinAsignar, Celda::Texto),
    ]
}

fn resultados(db: &mut Conexion, empresa: u64, f: &Filtros<'_>) -> Result<Datos, Error> {
    type Resultado = (Option<String>, Option<String>, String, String, String);
    let texto = db.sql("CHAR", "TEXT");
    let (mut partidas, mut parametros) = filtro_centro(empresa, f);
    partidas.push_str(" AND c.clase IN ('ingreso','gasto')");
    let columnas = format!(
        "CAST(COALESCE(SUM(CASE WHEN c.clase='ingreso' THEN {SALDO} ELSE 0 END),0) AS {texto}),
        CAST(COALESCE(SUM(CASE WHEN c.clase='gasto' THEN -({SALDO}) ELSE 0 END),0) AS {texto}),
        CAST(COALESCE(SUM({SALDO}),0) AS {texto})"
    );
    let totales = if f.csv {
        Vec::new()
    } else {
        let (i, g, r): (String, String, String) = db
            .exec_first(
                format!("SELECT {columnas} {partidas}"),
                Params::Positional(parametros.clone()),
            )?
            .ok_or(Error::Base)?;
        vec![
            ("Ingresos", centavos(&i)?),
            ("Costos y gastos", centavos(&g)?),
            ("Resultado", centavos(&r)?),
        ]
    };
    let cantidad = if f.json {
        db.exec_first::<u64, _>(
            format!(
                "SELECT COUNT(*) FROM (
            SELECT l.id_centro_costo {partidas} GROUP BY l.id_centro_costo,cc.codigo,cc.nombre
        ) centros"
            ),
            Params::Positional(parametros.clone()),
        )?
        .ok_or(Error::Base)?
    } else {
        0
    };
    let mut sql = format!(
        "SELECT cc.codigo,cc.nombre,{columnas} {partidas}
        GROUP BY l.id_centro_costo,cc.codigo,cc.nombre
        ORDER BY CASE WHEN l.id_centro_costo IS NULL THEN 1 ELSE 0 END,cc.codigo,l.id_centro_costo"
    );
    paginacion(&mut sql, &mut parametros, f);
    let registros: Vec<Resultado> = db.exec(sql, Params::Positional(parametros))?;
    let filas = registros
        .into_iter()
        .map(|(codigo, centro, i, g, r)| {
            let mut fila = Vec::from(celdas_centro(codigo, centro));
            fila.extend([
                Celda::Importe(centavos(&i)?),
                Celda::Importe(centavos(&g)?),
                Celda::Importe(centavos(&r)?),
            ]);
            Ok(fila)
        })
        .collect::<Result<_, Error>>()?;
    Ok(Datos {
        cantidad,
        ..Datos::nuevo(filas, totales)
    })
}

fn movimientos(db: &mut Conexion, empresa: u64, f: &Filtros<'_>) -> Result<Datos, Error> {
    type Movimiento = (
        String,
        u64,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
        Option<String>,
        u64,
        u64,
        Option<String>,
    );
    let texto = db.sql("CHAR", "TEXT");
    let (partidas, mut parametros) = filtro_centro(empresa, f);
    let totales = if f.csv {
        Vec::new()
    } else {
        let (debe, haber): (String, String) = db
            .exec_first(
                format!(
                    "SELECT CAST(COALESCE(SUM(l.debe),0) AS {texto}),
            CAST(COALESCE(SUM(l.haber),0) AS {texto}) {partidas}"
                ),
                Params::Positional(parametros.clone()),
            )?
            .ok_or(Error::Base)?;
        vec![("Debe", centavos(&debe)?), ("Haber", centavos(&haber)?)]
    };
    let cantidad = if f.json {
        db.exec_first::<u64, _>(
            format!("SELECT COUNT(*) {partidas}"),
            Params::Positional(parametros.clone()),
        )?
        .ok_or(Error::Base)?
    } else {
        0
    };
    let extra = if f.json {
        api::metadatos_partida(db)
    } else {
        "NULL".into()
    };
    let mut sql = format!("SELECT CAST(a.fecha AS {texto}),a.numero,cc.codigo,cc.nombre,
        c.codigo,c.nombre,a.concepto,l.detalle,l.debe,l.haber,{extra} {partidas} ORDER BY a.fecha,a.numero,l.id");
    paginacion(&mut sql, &mut parametros, f);
    let registros: Vec<Movimiento> = db.exec(sql, Params::Positional(parametros))?;
    let mut metadatos = Vec::new();
    let filas = registros
        .into_iter()
        .map(
            |(
                fecha,
                numero,
                cod_centro,
                centro,
                codigo,
                cuenta,
                concepto,
                detalle,
                debe,
                haber,
                extra,
            )| {
                if let Some(extra) = extra {
                    metadatos.push(api::leer_metadatos(&extra)?);
                }
                let mut fila = vec![Celda::Texto(fecha), Celda::Numero(numero)];
                fila.extend(celdas_centro(cod_centro, centro));
                fila.extend([
                    Celda::Texto(codigo),
                    Celda::Texto(cuenta),
                    Celda::Texto(concepto),
                    detalle.map_or(Celda::Ausente, Celda::Texto),
                    Celda::Importe(i128::from(debe)),
                    Celda::Importe(i128::from(haber)),
                ]);
                Ok(fila)
            },
        )
        .collect::<Result<_, Error>>()?;
    Ok(Datos {
        metadatos,
        cantidad,
        ..Datos::nuevo(filas, totales)
    })
}

fn csv(reporte: Reporte, filas: &[Fila]) -> String {
    let mut contenido = String::from("\u{feff}");
    contenido.push_str(
        &reporte
            .columnas()
            .iter()
            .map(|titulo| celda_csv(titulo))
            .collect::<Vec<_>>()
            .join(";"),
    );
    contenido.push('\n');
    for fila in filas {
        for (indice, celda) in fila.iter().enumerate() {
            if indice > 0 {
                contenido.push(';');
            }
            contenido.push_str(&match celda {
                Celda::Texto(texto) => celda_csv(texto),
                Celda::Importe(importe) => decimal(*importe),
                Celda::Actividad(clave, _) => celda_csv(clave),
                Celda::Numero(numero) => numero.to_string(),
                Celda::CentroSinAsignar => celda_csv("Sin centro asignado"),
                Celda::Ausente => String::new(),
            });
        }
        contenido.push('\n');
    }
    contenido
}

fn vista(reporte: Reporte, f: &Filtros<'_>, datos: &Datos, centros: &[Centro], aviso: &str) -> String {
    let ruta = reporte.ruta();
    let (desde, hasta) = (f.desde, f.hasta);
    let centro = f
        .centro
        .map_or_else(String::new, |id| format!("&amp;id_centro_costo={id}"));
    let parametros = format!("desde={desde}&amp;hasta={hasta}{centro}");
    let mut html = format!(
        r#"<h1 class="h4">{}</h1><section class="card">
        <form action="{ruta}" method="get" class="row g-2 align-items-end m-0 p-3 border-bottom">
        <label class="col-auto">Desde<input class="form-control" type="date" name="desde" value="{desde}" required></label>
        <label class="col-auto">Hasta<input class="form-control" type="date" name="hasta" value="{hasta}" required></label>"#,
        reporte.titulo()
    );
    if reporte.usa_centro() {
        let sin_asignar = if f.centro == Some(0) { " selected" } else { "" };
        write!(html, r#"<label class="col-md-4">Centro de costos<select class="form-select" name="id_centro_costo">
            <option value="">Todos los centros</option><option value="0"{sin_asignar}>Sin centro asignado</option>"#).unwrap();
        for (id, codigo, nombre, activo) in centros {
            let seleccionado = if f.centro == Some(*id) {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{id}"{seleccionado}>{} · {}{}</option>"#,
                e(codigo),
                e(nombre),
                if *activo { "" } else { " (inactivo)" }
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    }
    write!(html, r#"<div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Consultar</button>
        <a class="btn btn-outline-secondary" href="{ruta}/exportar?{parametros}">CSV</a></div></form>
        {aviso}<dl class="row g-2 m-0 px-3 py-2 border-bottom">"#).unwrap();
    for &(etiqueta, importe) in &datos.totales {
        write!(
            html,
            r#"<div class="col-6 col-lg-3"><div class="bg-body-tertiary rounded border p-2 h-100">
            <dt class="small">{etiqueta}</dt><dd class="fw-semibold mb-0">{} USD</dd></div></div>"#,
            decimal(importe)
        )
        .unwrap();
    }
    html.push_str(r#"</dl><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead><tr>"#);
    for titulo in reporte.columnas() {
        write!(html, "<th scope=\"col\">{titulo}</th>").unwrap();
    }
    html.push_str("</tr></thead><tbody>");
    let limite = if reporte.usa_centro() {
        f.limite
    } else {
        datos.filas.len()
    };
    for fila in datos.filas.iter().take(limite) {
        html.push_str("<tr>");
        for celda in fila {
            match celda {
                Celda::Texto(valor) => write!(html, "<td>{}</td>", e(valor)),
                Celda::Importe(valor) => {
                    write!(html, "<td class=\"text-end\">{}</td>", decimal(*valor))
                }
                Celda::Actividad(_, etiqueta) => write!(html, "<td>{etiqueta}</td>"),
                Celda::Numero(numero) => write!(html, "<td>{numero}</td>"),
                Celda::CentroSinAsignar => write!(html, "<td>Sin centro asignado</td>"),
                Celda::Ausente => write!(html, "<td>—</td>"),
            }
            .unwrap();
        }
        html.push_str("</tr>");
    }
    if datos.filas.is_empty() {
        write!(
            html,
            r#"<tr><td colspan="{}">No hay movimientos para el período seleccionado.</td></tr>"#,
            reporte.columnas().len()
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    if reporte.usa_centro() && (f.pagina > 1 || datos.filas.len() > limite) {
        html.push_str(r#"<nav aria-label="Páginas del informe" class="card-footer d-flex align-items-center gap-2">"#);
        if f.pagina > 1 {
            write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="{ruta}?{parametros}&amp;per_page={limite}&amp;page={}">Anterior</a>"#, f.pagina - 1).unwrap();
        }
        write!(html, "<span>Página {}</span>", f.pagina).unwrap();
        if datos.filas.len() > limite && f.pagina < 100_000 {
            write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="{ruta}?{parametros}&amp;per_page={limite}&amp;page={}">Siguiente</a>"#, f.pagina + 1).unwrap();
        }
        html.push_str("</nav>");
    }
    html.push_str("</section>");
    html
}
