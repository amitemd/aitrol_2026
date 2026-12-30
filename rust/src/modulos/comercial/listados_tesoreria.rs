use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::Value;

use super::{
    super::{dominio::Ambito, http::id_documento, vista::paginacion_tabla},
    importe_signado,
};
use crate::{
    modulos::{
        clientes::presentacion::menu_contextual,
        configuracion::administracion::{self, Acceso, Error, Sesion},
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[path = "api_tesoreria.rs"]
mod api_http;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seccion {
    Cuentas,
    Movimientos,
    Transferencias,
    Depositos,
    Debito,
    Credito,
    Cierres,
    Extractos,
    Conciliacion,
    Libro,
}

const PANTALLAS: &[(Seccion, &str, &str, &str, &str, &str)] = &[
    (
        Seccion::Cuentas,
        "cuentas",
        "/caja-bancos/cuentas",
        "caja-bancos.cuentas.index",
        "Cajas y cuentas bancarias",
        "bi-bank",
    ),
    (
        Seccion::Movimientos,
        "movimientos",
        "/caja-bancos/movimientos",
        "caja-bancos.movimientos.index",
        "Ingresos y egresos",
        "bi-cash-stack",
    ),
    (
        Seccion::Transferencias,
        "transferencias",
        "/caja-bancos/transferencias",
        "caja-bancos.transferencias.index",
        "Transferencias internas",
        "bi-arrow-left-right",
    ),
    (
        Seccion::Depositos,
        "depositos",
        "/caja-bancos/depositos",
        "caja-bancos.depositos.index",
        "Depósitos de caja",
        "bi-box-arrow-in-down",
    ),
    (
        Seccion::Debito,
        "notas-debito",
        "/caja-bancos/notas-debito",
        "caja-bancos.notas-debito.index",
        "Notas de débito bancarias",
        "bi-file-earmark-minus",
    ),
    (
        Seccion::Credito,
        "notas-credito",
        "/caja-bancos/notas-credito",
        "caja-bancos.notas-credito.index",
        "Notas de crédito bancarias",
        "bi-file-earmark-plus",
    ),
    (
        Seccion::Cierres,
        "cierres",
        "/caja-bancos/cierres",
        "caja-bancos.cierres.index",
        "Aperturas y cierres de caja",
        "bi-safe",
    ),
    (
        Seccion::Extractos,
        "extractos",
        "/caja-bancos/extractos",
        "caja-bancos.extractos.index",
        "Extractos bancarios",
        "bi-file-earmark-spreadsheet",
    ),
    (
        Seccion::Conciliacion,
        "conciliacion",
        "/caja-bancos/conciliacion",
        "caja-bancos.conciliacion.index",
        "Conciliación bancaria",
        "bi-check2-square",
    ),
    (
        Seccion::Libro,
        "reportes",
        "/caja-bancos/reportes",
        "caja-bancos.reportes.index",
        "Libro de caja y bancos",
        "bi-journal-text",
    ),
];

pub(crate) fn ruta_menu(clave: &str) -> Option<&'static str> {
    PANTALLAS
        .iter()
        .find(|pantalla| pantalla.3 == clave)
        .map(|pantalla| pantalla.2)
}

pub(crate) fn icono_menu(clave: &str) -> Option<&'static str> {
    PANTALLAS
        .iter()
        .find(|pantalla| pantalla.3 == clave)
        .map(|pantalla| pantalla.5)
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/caja-bancos/{seccion}",
            get(indice)
                .post(super::cuentas::crear)
                .layer(DefaultBodyLimit::max(super::cuentas::LIMITE_FORMULARIO)),
        )
        .route(
            "/caja-bancos/{seccion}/{registro}",
            get(detalle)
                .put(super::cuentas::actualizar)
                .post(super::cuentas::actualizar),
        )
        .route("/caja-bancos/{seccion}/filtros/cuentas", get(opciones))
        .route("/caja-bancos/reportes/exportar", get(exportar))
        .merge(api_http::rutas())
}

fn pantalla(
    clave: &str,
) -> Option<(
    Seccion,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    PANTALLAS
        .iter()
        .find(|p| p.1 == clave)
        .map(|p| (p.0, p.2, p.3, p.4, p.5))
}

#[derive(Clone, Copy)]
enum Formato {
    Texto,
    Dinero,
    Tipo,
}
use Formato::{Dinero as D, Texto as T, Tipo as M};
type Columna = (&'static str, &'static str, Formato);

impl Seccion {
    fn tipos(self) -> Option<&'static str> {
        match self {
            Self::Movimientos => Some("'ingreso','egreso','reversa','liquidacion_pos','reembolso_pos','contracargo_pos'"),
            Self::Transferencias => Some("'transferencia'"),
            Self::Depositos => Some("'deposito'"),
            Self::Debito => Some("'debito'"),
            Self::Credito => Some("'credito'"),
            _ => None,
        }
    }

    fn columnas(self) -> &'static [Columna] {
        match self {
            Self::Cuentas => &[
                ("Código", "c.codigo", T),
                ("Cuenta", "c.nombre", T),
                ("Tipo", "c.tipo", M),
                ("Banco", "c.banco", T),
                ("Moneda", "c.moneda", T),
                ("Saldo en libros / deuda", "CASE WHEN c.tipo='tarjeta_debito' THEN (SELECT b.saldo FROM cb_cuentas b WHERE b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id=c.id_cuenta_bancaria) ELSE c.saldo END", D),
                (
                    "Estado",
                    "CASE WHEN c.activo THEN 'Activo' ELSE 'Inactivo' END",
                    T,
                ),
            ],
            Self::Cierres => &[
                ("Caja", "c.nombre", T),
                ("Apertura", "r.created_at", T),
                ("Cierre", "r.cerrado_at", T),
                ("Saldo inicial", "r.saldo_apertura", D),
                ("Saldo al cierre", "r.saldo_cierre", D),
                ("Efectivo contado", "r.efectivo_contado", D),
                ("Diferencia", "r.diferencia", D),
                ("Moneda", "c.moneda", T),
            ],
            Self::Extractos => &[
                ("N.º", "r.id", T),
                ("Extracto", "r.nombre", T),
                ("Banco", "c.nombre", T),
                ("Importado el", "r.created_at", T),
                ("Importadas", "r.importadas", T),
                ("Duplicadas", "r.omitidas", T),
            ],
            Self::Conciliacion => &[
                ("Fecha", "r.fecha", T),
                ("Banco", "c.nombre", T),
                ("Referencia", "r.referencia", T),
                ("Descripción", "r.descripcion", T),
                ("Importe", "r.importe", D),
                ("Moneda", "c.moneda", T),
                (
                    "Estado",
                    "CASE WHEN r.id_asiento IS NULL THEN 'Pendiente' ELSE 'Conciliado' END",
                    T,
                ),
            ],
            Self::Libro => &[
                ("Fecha", "m.fecha", T),
                ("Cuenta", "CASE WHEN c.tipo='tarjeta_credito' THEN CONCAT(c.nombre,' · Deuda') WHEN m.id_tarjeta_debito IS NOT NULL THEN CONCAT(c.nombre,' · ',(SELECT t.nombre FROM cb_cuentas t WHERE t.id_empresa=m.id_empresa AND t.id=m.id_tarjeta_debito)) ELSE c.nombre END", T),
                ("Tipo", "m.tipo", M),
                ("Concepto", "m.concepto", T),
                ("Moneda", "m.moneda", T),
                ("Variación", "CASE WHEN c.tipo='tarjeta_credito' THEN -r.variacion ELSE r.variacion END", D),
                ("Saldo anterior", "r.saldo_anterior", D),
                ("Saldo", "r.saldo", D),
            ],
            _ => &[
                ("Fecha", "r.fecha", T),
                ("Tipo", "r.tipo", M),
                ("Concepto", "r.concepto", T),
                (
                    "Origen",
                    "(SELECT z.nombre FROM cb_asientos a JOIN cb_cuentas z ON z.id_empresa=a.id_empresa AND z.id=a.id_cuenta AND z.id_sucursal=r.id_sucursal WHERE a.id_empresa=r.id_empresa AND a.id_operacion=r.id AND a.variacion<0 ORDER BY a.id LIMIT 1)",
                    T,
                ),
                (
                    "Destino",
                    "(SELECT z.nombre FROM cb_asientos a JOIN cb_cuentas z ON z.id_empresa=a.id_empresa AND z.id=a.id_cuenta AND z.id_sucursal=r.id_sucursal WHERE a.id_empresa=r.id_empresa AND a.id_operacion=r.id AND a.variacion>0 ORDER BY a.id LIMIT 1)",
                    T,
                ),
                ("Importe", "r.importe", D),
                ("Moneda", "r.moneda", T),
                (
                    "Estado",
                    "CASE WHEN EXISTS(SELECT 1 FROM cb_operaciones x WHERE x.id_empresa=r.id_empresa AND x.id_sucursal=r.id_sucursal AND x.id_reversa_de=r.id) THEN 'Revertido' ELSE 'Registrado' END",
                    T,
                ),
            ],
        }
    }

    fn columnas_detalle(self) -> Vec<Columna> {
        let columnas = self.columnas();
        match self {
            Self::Cuentas => vec![
                columnas[0],
                columnas[1],
                columnas[2],
                columnas[4],
                columnas[3],
                ("Últimos dígitos", "c.ultimos_digitos", T),
                columnas[5],
                columnas[6],
            ],
            Self::Cierres => columnas[..7]
                .iter()
                .copied()
                .chain([("Observación", "r.observacion", T), columnas[7]])
                .collect(),
            Self::Extractos => vec![
                ("N.º de extracto", "r.id", T),
                ("Nombre", "r.nombre", T),
                columnas[2],
                ("Moneda", "c.moneda", T),
                columnas[3],
                ("Líneas importadas", "r.importadas", T),
                ("Líneas duplicadas", "r.omitidas", T),
            ],
            _ => columnas.to_vec(),
        }
    }

    fn referencias(self) -> &'static [&'static str] {
        match self {
            Self::Conciliacion => &[
                "(SELECT co.numero FROM cb_asientos a JOIN co_asientos co ON co.id_empresa=a.id_empresa AND co.origen='tesoreria.operacion' AND co.id_origen=a.id_operacion WHERE a.id_empresa=r.id_empresa AND a.id=r.id_asiento AND a.id_cuenta=c.id LIMIT 1)",
            ],
            Self::Libro => &[
                "(SELECT co.numero FROM co_asientos co WHERE co.id_empresa=m.id_empresa AND co.origen='tesoreria.operacion' AND co.id_origen=m.id LIMIT 1)",
            ],
            s if s.tipos().is_some() => &[
                "(SELECT co.numero FROM co_asientos co WHERE co.id_empresa=r.id_empresa AND co.origen='tesoreria.operacion' AND co.id_origen=r.id LIMIT 1)",
                "(SELECT co.numero FROM cb_operaciones x JOIN co_asientos co ON co.id_empresa=x.id_empresa AND co.origen='tesoreria.operacion' AND co.id_origen=x.id WHERE x.id_empresa=r.id_empresa AND x.id_sucursal=r.id_sucursal AND x.id_reversa_de=r.id LIMIT 1)",
            ],
            _ => &[],
        }
    }
}

struct Filtros {
    q: String,
    cuenta: Option<u64>,
    desde: Option<String>,
    hasta: Option<String>,
    estado: Option<bool>,
    extracto: Option<u64>,
    pagina: u64,
    limite: u64,
    url: String,
}

impl Filtros {
    fn leer(mut query: HashMap<String, String>, seccion: Seccion) -> Result<Self, Error> {
        const ERROR: Error = Error::Campo(
            "filtros",
            "Revisa los filtros, el rango de fechas y la página.",
        );
        let valor = |k| query.get(k).map(|s| s.trim()).filter(|s| !s.is_empty());
        let numero = |k, max| {
            valor(k)
                .map(|n| {
                    n.parse::<u64>()
                        .ok()
                        .filter(|n| (1..=max).contains(n))
                        .ok_or(ERROR)
                })
                .transpose()
        };
        let fecha = |k| {
            valor(k)
                .map(|v| {
                    aitrol::fiscal::fecha_iso_valida(v)
                        .then(|| v.to_owned())
                        .ok_or(ERROR)
                })
                .transpose()
        };
        let q = valor("q").unwrap_or_default().to_owned();
        let desde = fecha("desde")?;
        let hasta = fecha("hasta")?;
        if q.chars().count() > 120 || matches!((&desde,&hasta),(Some(a),Some(b)) if a>b) {
            return Err(ERROR);
        }
        let estado = match seccion {
            Seccion::Cuentas => valor("activo"),
            Seccion::Cierres => valor("abierta"),
            Seccion::Conciliacion => valor("conciliado"),
            _ => None,
        }
        .map(|s| match s {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(ERROR),
        })
        .transpose()?;
        let cuenta = if seccion == Seccion::Cuentas {
            None
        } else {
            numero("id_cuenta", i64::MAX as u64)?
        };
        let extracto = if seccion == Seccion::Conciliacion {
            numero("id_extracto", i64::MAX as u64)?
        } else {
            None
        };
        let pagina = numero("page", 100_000)?.unwrap_or(1);
        let limite = numero("per_page", 100)?.unwrap_or(20);
        query.retain(|k, v| {
            !v.trim().is_empty()
                && matches!(
                    k.as_str(),
                    "q" | "id_cuenta"
                        | "desde"
                        | "hasta"
                        | "activo"
                        | "conciliado"
                        | "abierta"
                        | "id_extracto"
                        | "per_page"
                )
        });
        let mut params: Vec<_> = query.into_iter().collect();
        params.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let url = params
            .iter()
            .map(|(k, v)| format!("{k}={}", codificar(v)))
            .collect::<Vec<_>>()
            .join("&");
        Ok(Self {
            q,
            cuenta,
            desde,
            hasta,
            estado,
            extracto,
            pagina,
            limite,
            url,
        })
    }
}

fn codificar(s: &str) -> String {
    let mut codificado = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            codificado.push(b as char);
        } else {
            write!(codificado, "%{b:02X}").unwrap();
        }
    }
    codificado
}

pub(super) fn ambito(db: &mut Conexion, sesion: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
        periodo: sesion.periodo(db)?,
    })
}

struct Seleccion {
    id: &'static str,
    tabla: &'static str,
    orden: &'static str,
    sql: String,
    valores: Vec<Sql>,
}

fn seleccion(
    seccion: Seccion,
    contexto: &Ambito,
    filtros: &Filtros,
    registro: Option<u64>,
) -> Seleccion {
    seleccion_periodo(seccion,contexto,filtros,registro,Some(contexto.periodo))
}

fn seleccion_periodo(seccion:Seccion,contexto:&Ambito,filtros:&Filtros,registro:Option<u64>,periodo:Option<u16>)->Seleccion {
    const CUENTA: &str = "JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta";
    let (id, tabla, origen, rama, fecha, orden, buscables) = match seccion {
        Seccion::Cuentas => (
            "c.id",
            "c",
            "cb_cuentas c",
            "c.id_empresa=? AND c.id_sucursal=?",
            None,
            "c.nombre,c.id",
            "c.codigo,c.nombre,c.banco",
        ),
        Seccion::Cierres => (
            "r.id",
            "r",
            "cb_cierres r",
            "r.id_empresa=? AND c.id_sucursal=?",
            Some("DATE(r.created_at)"),
            "r.id DESC",
            "c.codigo,c.nombre",
        ),
        Seccion::Extractos => (
            "r.id",
            "r",
            "cb_extractos r",
            "r.id_empresa=? AND c.id_sucursal=?",
            Some("DATE(r.created_at)"),
            "r.id DESC",
            "r.nombre,c.nombre",
        ),
        Seccion::Conciliacion => (
            "r.id",
            "r",
            "cb_lineas_extracto r",
            "r.id_empresa=? AND c.id_sucursal=?",
            Some("r.fecha"),
            "r.id DESC",
            "r.referencia,r.descripcion,c.nombre",
        ),
        Seccion::Libro => (
            "r.id",
            "r",
            "cb_asientos r",
            "r.id_empresa=? AND c.id_sucursal=?",
            Some("m.fecha"),
            "r.id DESC",
            "m.concepto,m.referencia,c.nombre",
        ),
        _ => (
            "r.id",
            "r",
            "cb_operaciones r",
            "r.id_empresa=? AND r.id_sucursal=?",
            Some("r.fecha"),
            "r.id DESC",
            "r.concepto,r.referencia",
        ),
    };
    let mut sql = format!("FROM {origen}");
    if tabla == "r" && seccion.tipos().is_none() {
        write!(sql, " {CUENTA}").unwrap();
    }
    if seccion == Seccion::Libro {
        sql.push_str(" JOIN cb_operaciones m ON m.id_empresa=r.id_empresa AND m.id=r.id_operacion AND m.id_sucursal=c.id_sucursal");
    }
    write!(sql, " WHERE {rama}").unwrap();
    let mut valores = vec![contexto.empresa.into(), contexto.sucursal.into()];
    if let Some(tipos) = seccion.tipos() {
        write!(sql, " AND r.tipo IN ({tipos})").unwrap();
    }
    if let Some(registro) = registro {
        write!(sql, " AND {id}=?").unwrap();
        valores.push(registro.into());
        return Seleccion {
            id,
            tabla,
            orden,
            sql,
            valores,
        };
    }
    if !filtros.q.is_empty() {
        let patron = format!(
            "%{}%",
            filtros
                .q
                .to_lowercase()
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_")
        );
        let campos = buscables
            .split(',')
            .map(|c| {
                valores.push(patron.clone().into());
                format!("LOWER({c}) LIKE ? ESCAPE '!'")
            })
            .collect::<Vec<_>>()
            .join(" OR ");
        write!(sql, " AND ({campos})").unwrap();
    }
    if let Some(cuenta) = filtros.cuenta {
        if seccion.tipos().is_some() {
            sql.push_str(" AND (r.id_tarjeta_debito=? OR EXISTS(SELECT 1 FROM cb_asientos a WHERE a.id_empresa=r.id_empresa AND a.id_operacion=r.id AND a.id_cuenta=?))");
            valores.push(cuenta.into());
        } else if seccion==Seccion::Libro {
            sql.push_str(" AND (m.id_tarjeta_debito=? OR c.id=?)");
            valores.push(cuenta.into());
        } else {
            sql.push_str(" AND c.id=?");
        }
        valores.push(cuenta.into());
    }
    if let Some(estado) = filtros.estado {
        sql.push_str(match (seccion, estado) {
            (Seccion::Cuentas, true) => " AND c.activo",
            (Seccion::Cuentas, false) => " AND NOT c.activo",
            (Seccion::Cierres, true) => " AND r.cerrado_at IS NULL",
            (Seccion::Cierres, false) => " AND r.cerrado_at IS NOT NULL",
            (_, true) => " AND r.id_asiento IS NOT NULL",
            (_, false) => " AND r.id_asiento IS NULL",
        });
    }
    if let Some(extracto) = filtros.extracto {
        sql.push_str(" AND r.id_extracto=?");
        valores.push(extracto.into());
    }
    if let Some(fecha) = fecha {
        let periodo_desde = periodo.map(|p|format!("{p:04}-01-01"));
        let periodo_hasta = periodo.map(|p|format!("{p:04}-12-31"));
        let mut desde = filtros.desde.as_deref();
        let mut hasta = filtros.hasta.as_deref();
        if seccion != Seccion::Libro && let (Some(inicio),Some(fin))=(periodo_desde.as_deref(),periodo_hasta.as_deref()) {
            desde = Some(desde.unwrap_or(inicio).max(inicio));
            hasta = Some(hasta.unwrap_or(fin).min(fin));
        }
        for (op, valor) in [(">=", desde), ("<=", hasta)] {
            if let Some(valor) = valor {
                write!(sql, " AND {fecha}{op}?").unwrap();
                valores.push(valor.into());
            }
        }
    }
    Seleccion {
        id,
        tabla,
        orden,
        sql,
        valores,
    }
}

fn datos(
    db: &mut Conexion,
    consulta: &Seleccion,
    campos: &[&str],
    auditoria: bool,
    limite: u64,
    inicio: u64,
) -> Result<Vec<(u64, Vec<Value>)>, Error> {
    let Seleccion {
        id,
        tabla,
        orden,
        sql,
        valores,
    } = consulta;
    let auditoria = if auditoria {
        let (formato, mascara, diferencia) = db
            .sql("maria", "postgres")
            .eq("maria")
            .then_some(("DATE_FORMAT", "%Y-%m-%d", "INTERVAL 5 HOUR"))
            .unwrap_or(("to_char", "YYYY-MM-DD", "INTERVAL '5 hours'"));
        format!(
            ",(SELECT u.name FROM users u WHERE u.id={tabla}.id_usuario_creacion),
            {formato}({tabla}.created_at - {diferencia},'{mascara}'),
            (SELECT u.name FROM users u WHERE u.id={tabla}.id_usuario_modificacion),
            CASE WHEN {tabla}.id_usuario_modificacion IS NULL AND {tabla}.updated_at={tabla}.created_at THEN NULL
                ELSE {formato}({tabla}.updated_at - {diferencia},'{mascara}') END"
        )
    } else {
        String::new()
    };
    let (abrir, cerrar) = if db.sql("maria", "postgres") == "maria" {
        ("JSON_ARRAY(", ")")
    } else {
        ("CAST(json_build_array(", " ) AS TEXT)")
    };
    let contenido = campos.join(",");
    let mut args = valores.clone();
    args.extend([Sql::from(limite), Sql::from(inicio)]);
    let filas:Vec<(u64,String)> = db.exec(
        format!("SELECT {id},{abrir}{contenido}{auditoria}{cerrar} {sql} ORDER BY {orden} LIMIT ? OFFSET ?"),Params::Positional(args))?;
    filas
        .into_iter()
        .map(|(id, json)| Ok((id, serde_json::from_str(&json).map_err(|_| Error::Base)?)))
        .collect()
}

type Totales = Vec<(String, String, String)>;

fn totales(db: &mut Conexion, consulta: &Seleccion) -> Result<Totales, Error> {
    let ingresos = "SUM(CASE WHEN c.tipo IN ('caja','banco') AND r.variacion > 0 THEN r.variacion ELSE 0 END)";
    let egresos = "SUM(CASE WHEN c.tipo IN ('caja','banco') AND r.variacion < 0 THEN -r.variacion ELSE 0 END)";
    let tipo = db.sql("CHAR", "TEXT");
    Ok(db.exec(
        format!(
            "SELECT m.moneda,CAST({ingresos} AS {tipo}),CAST({egresos} AS {tipo})
        {} GROUP BY m.moneda ORDER BY m.moneda",
            consulta.sql
        ),
        Params::Positional(consulta.valores.clone()),
    )?)
}

fn etiqueta_cuenta(db: &mut Conexion, contexto: &Ambito, id: u64) -> Result<Option<String>, Error> {
    Ok(db.exec_first(
        "SELECT CONCAT(codigo,' · ',nombre,' (',moneda,')')
        FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=?",
        (contexto.empresa, contexto.sucursal, id),
    )?)
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some((seccion, ruta, permiso, titulo, icono)) = pantalla(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(permiso, "leer"),
        false,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            let filtros = Filtros::leer(query.clone(), seccion)?;
            if let Some(recarga) = sesion.recarga_listado(permiso, ruta, &query) {
                return Ok(recarga);
            }
            let (filas, cantidad, resumen, cuenta) = db.lectura::<_, Error>(|db| {
                let consulta = seleccion(seccion, &contexto, &filtros, None);
                let cantidad = db
                    .exec_first::<u64, _>(
                        format!("SELECT COUNT(*) {}", consulta.sql),
                        Params::Positional(consulta.valores.clone()),
                    )?
                    .unwrap_or_default();
                let campos: Vec<_> = seccion
                    .columnas()
                    .iter()
                    .map(|c| c.1)
                    .chain(seccion.referencias().iter().copied())
                    .collect();
                let filas = datos(
                    db,
                    &consulta,
                    &campos,
                    seccion != Seccion::Libro,
                    filtros.limite,
                    (filtros.pagina - 1) * filtros.limite,
                )?;
                let resumen = if seccion == Seccion::Libro {
                    totales(db, &consulta)?
                } else {
                    Vec::new()
                };
                let cuenta = if let Some(id) = filtros.cuenta {
                    etiqueta_cuenta(db, &contexto, id)?
                } else {
                    None
                };
                Ok((filas, cantidad, resumen, cuenta))
            })?;
            let html = listado(
                seccion,
                ruta,
                permiso,
                titulo,
                icono,
                &filtros,
                cuenta.as_deref(),
                cantidad,
                &filas,
                &resumen,
                &sesion,
            );
            sesion.listado(db, &format!("{titulo} | Caja y bancos"), permiso, ruta, &query, html)
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some((seccion, _, permiso, _, _)) = pantalla(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if seccion == Seccion::Cuentas {
        return StatusCode::NOT_FOUND.into_response();
    }
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let sucursal=sesion.sucursal()?;
        let Some((patron,inicio,inicial))=selectores::consulta(&query) else {
            return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));
        };
        let filtro=match seccion {Seccion::Cierres=>"AND tipo='caja'",Seccion::Extractos|Seccion::Conciliacion=>"AND tipo='banco'",_=>""};
        let filas:Vec<(u64,String)>=db.exec(format!("SELECT id,CONCAT(codigo,' · ',nombre,' (',moneda,')')
            FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=?
            {filtro}
            AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(banco) LIKE ? ESCAPE '!')
            ORDER BY nombre,id LIMIT 21 OFFSET ?"), (sesion.empresa,sucursal,&patron,&patron,&patron,inicio))?;
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
) -> Response {
    let Some((seccion, ruta, permiso, _, _)) = pantalla(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(id) = id_documento(&id).filter(|_| seccion != Seccion::Libro) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let contexto=ambito(db,&sesion)?;
        let html=if let Some(tipos)=seccion.tipos() {
            super::detalle_operacion(db,&contexto,id,tipos,ruta)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?
        } else {
            let filtros=Filtros::leer(HashMap::new(),seccion)?;
            let consulta=seleccion(seccion,&contexto,&filtros,Some(id));
            let mut columnas=seccion.columnas_detalle();
            if seccion==Seccion::Cuentas {
                let cuenta=super::cuentas::cuenta(db,&contexto,id,false)?;
                match cuenta.tipo.as_str() {
                    "tarjeta_debito"|"adquirente"=>columnas.push(("Cuenta bancaria vinculada","(SELECT CONCAT(b.codigo,' · ',b.nombre) FROM cb_cuentas b WHERE b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id=c.id_cuenta_bancaria)",T)),
                    "tarjeta_credito"=>columnas.extend([
                        ("Cuenta contable de deuda","(SELECT CONCAT(p.codigo,' · ',p.nombre) FROM co_cuentas p WHERE p.id_empresa=c.id_empresa AND p.id=c.id_cuenta_pasivo)",T),
                        ("Cupo de crédito","c.limite_credito",D),
                        ("Cupo disponible","CASE WHEN c.limite_credito IS NOT NULL THEN CASE WHEN c.limite_credito>=c.saldo THEN c.limite_credito-c.saldo ELSE 0 END END",D),
                    ]),
                    _=>{}
                }
            }
            let campos:Vec<_>=columnas.iter().map(|c|c.1).collect();
            let Some((_,fila))=datos(db,&consulta,&campos,false,1,0)?.pop() else {return Err(Error::Estado(StatusCode::NOT_FOUND));};
            let mut html=String::from(r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
                <h1 class="card-header fs-5">Detalle del registro</h1><div class="card-body"><dl class="row">"#);
            for (columna,valor) in columnas.into_iter().zip(&fila) {
                write!(html,r#"<dt class="col-sm-5">{}</dt><dd class="col-sm-7">{}</dd>"#,columna.0,valor_visible(seccion,columna.0,columna.2,valor)).unwrap();
            }
            html.push_str("</dl>");
            if seccion==Seccion::Cierres {
                html.push_str(&super::super::pos::detalle_conciliaciones(db,&contexto,id,sesion.cuenta.permiso("ventas.documentos.index","leer"))?);
            }
            write!(html,r#"</div><div class="card-footer text-end"><a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cerrar</a></div></section></div></div>"#).unwrap();
            html
        };
        sesion.pagina(db,"Detalle de Caja y bancos",permiso,&html)
    }).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo("caja-bancos.reportes.index","leer"),false,move |db,sesion| {
        let contexto=ambito(db,&sesion)?;
        let filtros=Filtros::leer(query,Seccion::Libro)?;
        exportar_csv(db,&contexto,&filtros)
    }).await
}

fn exportar_csv(db:&mut Conexion,contexto:&Ambito,filtros:&Filtros)->Result<Response,Error> {
        let mut consulta=seleccion(Seccion::Libro,contexto,filtros,None);
        let columnas=["m.fecha",Seccion::Libro.columnas()[1].1,"m.tipo","m.concepto","m.referencia","m.moneda",Seccion::Libro.columnas()[5].1,"r.saldo_anterior","r.saldo"];
        let mut salida=String::from("\u{feff}Fecha;Cuenta;Tipo;Concepto;Referencia;Moneda;Variación;Saldo anterior;Saldo\r\n");
        db.lectura::<_,Error>(|db| {
            let sql=consulta.sql.clone();
            let mut ultimo=None;
            loop {
                if let Some(id)=ultimo {
                    consulta.sql=format!("{sql} AND r.id < ?");
                    consulta.valores.push(Sql::from(id));
                }
                let filas=datos(db,&consulta,&columnas,false,500,0)?;
                if ultimo.is_some() {consulta.valores.pop();}
                for (_,fila) in &filas {
                    for (i,v) in fila.iter().enumerate() {
                        if i>0 {salida.push(';');}
                        let valor=match i {
                            2=>presentar(M,v),
                            6..=8=>presentar(D,v),
                            _ if v.is_null()=>String::new(),
                            _=>presentar(T,v),
                        };
                        if matches!(i,1|3|4) {salida.push_str(&celda_csv(&valor));}
                        else {salida.push_str(&valor);}
                    }
                    salida.push_str("\r\n");
                }
                if filas.len()<500 {break;}
                ultimo=filas.last().map(|f|f.0);
            }
            Ok(())
        })?;
        Ok(([(header::CONTENT_TYPE,"text/csv; charset=UTF-8"),
            (header::CONTENT_DISPOSITION,"attachment; filename=libro-caja-bancos.csv"),
            (header::CACHE_CONTROL,"private, no-store")],salida).into_response())
}

fn celda_csv(valor: &str) -> String {
    let formula = valor
        .trim_start_matches(|c: char| c <= ' ')
        .starts_with(['=', '+', '-', '@'])
        || valor.starts_with(['\t', '\n', '\r']);
    let prefijo = if formula { "'" } else { "" };
    format!("\"{prefijo}{}\"", valor.replace('"', "\"\""))
}

fn presentar(formato: Formato, valor: &Value) -> String {
    if valor.is_null() {
        return "—".into();
    }
    match formato {
        D => valor
            .as_i64()
            .map(importe_signado)
            .unwrap_or_else(|| "—".into()),
        M => nombre_tipo(valor.as_str().unwrap_or_default()).into(),
        T => valor
            .as_str()
            .map_or_else(|| valor.to_string(), |s| s.into()),
    }
}

pub(super) fn nombre_tipo(tipo: &str) -> &str {
    match tipo {
        "ingreso" => "Ingreso",
        "egreso" => "Egreso",
        "reversa" => "Reversión",
        "transferencia" => "Transferencia",
        "deposito" => "Depósito de caja",
        "debito" => "Débito bancario",
        "credito" => "Crédito bancario",
        "caja" => "Caja",
        "banco" => "Banco",
        "tarjeta_credito" => "Tarjeta de crédito",
        "adquirente" => "Adquirente POS",
        "liquidacion_pos" => "Liquidación POS",
        "reembolso_pos" => "Reembolso de adquirente",
        "contracargo_pos" => "Contracargo POS",
        "tarjeta_debito" => "Tarjeta de débito",
        otro => otro,
    }
}

fn listado(
    seccion: Seccion,
    ruta: &str,
    permiso: &str,
    titulo: &str,
    icono: &str,
    f: &Filtros,
    cuenta: Option<&str>,
    total: u64,
    filas: &[(u64, Vec<Value>)],
    resumen: &Totales,
    sesion: &Sesion,
) -> String {
    let columnas = seccion.columnas();
    let libro = seccion == Seccion::Libro;
    let editar = sesion.cuenta.permiso(permiso, "actualizar");
    let ver_lineas = sesion
        .cuenta
        .permiso("caja-bancos.conciliacion.index", "leer");
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">Caja y bancos</p></div></div>"#
    );
    let alta = match seccion {
        Seccion::Cuentas => Some("Nueva cuenta"),
        Seccion::Cierres => Some("Abrir caja"),
        Seccion::Extractos => Some("Importar extracto"),
        _ => super::operaciones::alta(ruta.trim_start_matches("/caja-bancos/")),
    };
    if let Some(alta) = alta
        && sesion.cuenta.permiso(permiso, "escribir")
    {
        write!(html,r#"<a class="btn btn-primary listado-cabecera-alta" href="{ruta}/crear" data-ajax-open="{alta}" aria-label="{alta}">
            <i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">{alta}</span></a>"#).unwrap();
    }
    html.push_str("</div>");
    if seccion == Seccion::Cuentas && sesion.cuenta.usuario.administrador {
        html.push_str(r#"<div class="container-fluid mt-2">
            <div class="d-flex flex-wrap gap-2"><a class="btn btn-sm btn-outline-primary" href="/caja-bancos/saldos-iniciales"><i class="bi bi-bank me-1"></i> Saldos iniciales de bancos</a>
            <a class="btn btn-sm btn-outline-primary" href="/caja-bancos/cajas/saldos-iniciales"><i class="bi bi-cash-stack me-1"></i> Saldos iniciales de cajas</a>
            <a class="btn btn-sm btn-outline-primary" href="/caja-bancos/obligaciones-bancarias/saldos-iniciales"><i class="bi bi-credit-card me-1"></i> Obligaciones bancarias</a>
            <a class="btn btn-sm btn-outline-secondary" href="/configuracion/importaciones">Importaciones</a></div></div>"#);
    }
    write!(html,r#"</div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
        <form action="{ruta}" data-ajax-search method="GET" class="row g-2 align-items-end m-0 p-3 border-bottom" role="search">
        <div class="col-12 col-sm-4 col-lg-3"><label for="cb-q" class="form-label">Buscar</label>
        <input id="cb-q" name="q" class="form-control" maxlength="120" value="{}"></div>"#,e(&f.q)).unwrap();
    if matches!(seccion, Seccion::Cuentas | Seccion::Conciliacion | Seccion::Cierres) {
        let (campo, true_text, false_text) = if seccion == Seccion::Cuentas {
            ("activo", "Activo", "Inactivo")
        } else if seccion == Seccion::Cierres {
            ("abierta", "Abierta", "Cerrada")
        } else {
            ("conciliado", "Conciliado", "Pendiente")
        };
        let (si, no) = (
            if f.estado == Some(true) {
                " selected"
            } else {
                ""
            },
            if f.estado == Some(false) {
                " selected"
            } else {
                ""
            },
        );
        write!(html,r#"<div class="col-6 col-sm-3 col-lg-2"><label for="cb-estado" class="form-label">Estado</label>
            <select id="cb-estado" name="{campo}" class="form-select"><option value="">Todos</option>
            <option value="1"{si}>{true_text}</option><option value="0"{no}>{false_text}</option></select></div>"#).unwrap();
    }
    if seccion == Seccion::Conciliacion {
        write!(html,r#"<div class="col-6 col-sm-3 col-lg-2"><label for="cb-extracto" class="form-label">N.º de extracto</label>
            <input id="cb-extracto" name="id_extracto" type="number" min="1" class="form-control" value="{}"></div>"#,
            f.extracto.map_or_else(String::new,|n|n.to_string())).unwrap();
    }
    if seccion != Seccion::Cuentas {
        write!(html,r#"<div class="col-6 col-sm-4 col-lg-3"><label for="cb-filtro-cuenta" class="form-label">Cuenta</label>
            <select id="cb-filtro-cuenta" name="id_cuenta" class="form-select" data-select2-url="{ruta}/filtros/cuentas"
                data-select2-min="0" data-select2-placeholder="Todas las cuentas"><option value="">Todas las cuentas</option>"#).unwrap();
        if let Some(id) = f.cuenta {
            write!(
                html,
                r#"<option value="{id}" selected>{}</option>"#,
                e(cuenta.unwrap_or("Cuenta no disponible"))
            )
            .unwrap();
        }
        html.push_str("</select></div>");
        for (campo, nombre, valor) in [
            ("desde", "Desde", f.desde.as_deref()),
            ("hasta", "Hasta", f.hasta.as_deref()),
        ] {
            write!(html,r#"<div class="col-6 col-sm-auto"><label for="cb-{campo}" class="form-label">{nombre}</label>
                <input id="cb-{campo}" name="{campo}" type="date" class="form-control" value="{}"></div>"#,e(valor.unwrap_or_default())).unwrap();
        }
    }
    if f.limite != 20 {
        write!(
            html,
            r#"<input type="hidden" name="per_page" value="{}">"#,
            f.limite
        )
        .unwrap();
    }
    html.push_str(r#"<div class="col-auto d-flex flex-wrap gap-2"><button class="btn btn-outline-primary">Filtrar</button>"#);
    if !f.url.is_empty() {
        write!(
            html,
            r#"<a href="{ruta}" data-ajax-list-link class="btn btn-outline-secondary">Limpiar</a>"#
        )
        .unwrap();
    }
    if libro {
        write!(html,r#"<a href="{ruta}/exportar?{}" class="btn btn-outline-primary"><i class="bi bi-download me-1" aria-hidden="true"></i>Exportar CSV</a>"#,e(&f.url)).unwrap();
    }
    html.push_str("</div></form>");
    if !resumen.is_empty() {
        html.push_str(r#"<div class="row g-2 m-0 p-3 border-bottom">"#);
        for (moneda, entradas, salidas) in resumen {
            write!(html,r#"<div class="col-sm-6 col-lg-4"><dl class="row rounded border bg-body-tertiary m-0 px-2 py-3">
                <dt class="col-7">Entradas {}</dt><dd class="col-5 text-end">{}</dd>
                <dt class="col-7">Salidas {}</dt><dd class="col-5 text-end mb-0">{}</dd></dl></div>"#,
                e(moneda),total_decimal(entradas),e(moneda),total_decimal(salidas)).unwrap();
        }
        html.push_str(r#"<div class="col-12 small text-body-secondary">Resumen de movimientos de caja y bancos.</div></div>"#);
    }
    write!(html,r#"<div class="px-3 py-2 small text-body-secondary border-bottom">{total} {}</div>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <caption class="visually-hidden">{titulo}</caption><thead class="clientes-tabla-cabecera"><tr>"#,
        if total==1 {"registro"} else {"registros"}).unwrap();
    for (titulo, _, _) in columnas {
        write!(html, "<th scope=\"col\">{titulo}</th>").unwrap();
    }
    if !libro {
        html.push_str(r#"<th scope="col" class="text-nowrap">Creado por</th><th scope="col" class="text-nowrap">Creado el</th>
            <th scope="col" class="text-nowrap">Modificado por</th><th scope="col" class="text-nowrap">Modificado el</th><th scope="col" class="text-end">Acciones</th>"#);
    }
    html.push_str("</tr></thead><tbody>");
    if filas.is_empty() {
        write!(html,r#"<tr><td colspan="{}" class="text-center clientes-vacio">
            <span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi {icono}"></i></span>
            <p class="fw-semibold mb-0">{}</p></td></tr>"#,columnas.len()+if libro {0}else{5},
            if f.url.is_empty() {"Todavía no hay registros"} else {"No hay resultados con estos filtros"}).unwrap();
    }
    for (id, fila) in filas {
        html.push_str("<tr>");
        let (valores, adicionales) = fila.split_at(columnas.len());
        let (referencias, auditoria) = adicionales.split_at(seccion.referencias().len());
        for ((titulo, _, formato), valor) in columnas.iter().zip(valores) {
            write!(
                html,
                "<td>{}",
                valor_visible(seccion, titulo, *formato, valor)
            )
            .unwrap();
            if matches!(*titulo, "Concepto" | "Referencia") {
                super::referencias_contables(
                    &mut html,
                    referencias.first().and_then(Value::as_u64),
                    referencias.get(1).and_then(Value::as_u64),
                );
            }
            html.push_str("</td>");
        }
        for (indice, valor) in auditoria.iter().enumerate() {
            let celda = if indice % 2 == 0 {
                e(&presentar(T, valor))
            } else {
                fecha_auditoria(valor)
            };
            write!(html, r#"<td class="text-nowrap">{celda}</td>"#).unwrap();
        }
        if !libro {
            acciones_fila(&mut html, seccion, ruta, *id, valores, editar, ver_lineas);
        }
        html.push_str("</tr>");
    }
    let consulta = if f.url.is_empty() {
        String::new()
    } else {
        format!("{}&amp;", e(&f.url))
    };
    let paginas = paginacion_tabla(f.pagina, total, f.limite, filas.len(), |pagina| {
        format!("{ruta}?{consulta}page={pagina}")
    });
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{paginas}</div></div></div></div>"#
    )
    .unwrap();
    html
}

fn acciones_fila(
    html: &mut String,
    seccion: Seccion,
    ruta: &str,
    id: u64,
    fila: &[Value],
    editar: bool,
    ver_lineas: bool,
) {
    let menu = match (seccion, editar) {
        (Seccion::Cuentas, _) if fila.get(2).and_then(Value::as_str)==Some("adquirente") => format!(r#"<a class="dropdown-item d-flex gap-2 align-items-center" href="/ventas/punto-de-venta/adquirentes/{id}/liquidaciones"><i class="bi bi-credit-card" aria-hidden="true"></i>Liquidaciones POS</a>"#),
        (Seccion::Extractos, _) if ver_lineas => format!(
            r#"<a class="dropdown-item d-flex gap-2 align-items-center"
            href="/caja-bancos/conciliacion?id_extracto={id}" data-workspace-link="caja-bancos.conciliacion.index"
            data-workspace-label="Conciliación bancaria"><i class="bi bi-list-ul" aria-hidden="true"></i>Ver líneas</a>"#
        ),
        _ => {
            let accion = match (seccion, editar) {
                (Seccion::Cuentas, true) => Some(("editar", "Editar", "bi-pencil")),
                (Seccion::Cierres, true) if fila.get(2).is_some_and(Value::is_null) => {
                    Some(("cerrar", "Cerrar caja", "bi-lock"))
                }
                (Seccion::Conciliacion, true)
                    if fila.last().and_then(Value::as_str) == Some("Conciliado") =>
                {
                    Some(("desconciliar", "Desconciliar", "bi-unlock"))
                }
                (Seccion::Conciliacion, true) => {
                    Some(("conciliar", "Conciliar", "bi-check2-square"))
                }
                (seccion, true)
                    if seccion.tipos().is_some()
                        && !matches!(fila.get(1).and_then(Value::as_str),Some("reversa"|"liquidacion_pos"|"reembolso_pos"|"contracargo_pos"))
                        && fila.last().and_then(Value::as_str) == Some("Registrado") =>
                {
                    Some(("revertir", "Revertir", "bi-arrow-counterclockwise"))
                }
                _ => None,
            };
            accion.map_or_else(String::new, |(accion, etiqueta, icono)| format!(r#"<a class="dropdown-item d-flex gap-2 align-items-center"
                href="{ruta}/{id}/{accion}" data-ajax-open="{etiqueta}"><i class="bi {icono}" aria-hidden="true"></i>{etiqueta}</a>"#))
        }
    };
    let clave = ruta.trim_start_matches("/caja-bancos/");
    let menu = menu_contextual(&format!("acciones-caja-bancos-{clave}-{id}"), &menu);
    write!(html,r#"<td class="text-end text-nowrap"><div class="d-inline-flex gap-1 align-items-center">
        <a href="{ruta}/{id}" class="btn btn-sm btn-outline-secondary accion-fila-icono"
        data-ajax-open="Ver detalle" title="Ver detalle" aria-label="Ver detalle"><i class="bi bi-eye" aria-hidden="true"></i></a>
        {menu}</div></td>"#).unwrap();
}

fn valor_visible(seccion: Seccion, titulo: &str, formato: Formato, valor: &Value) -> String {
    if titulo == "Estado" {
        return estado_visible(valor.as_str().unwrap_or("-"));
    }
    if seccion == Seccion::Cierres && titulo == "Cierre" && valor.is_null() {
        return estado_visible("Abierta");
    }
    e(&presentar(formato, valor))
}

pub(super) fn estado_visible(estado: &str) -> String {
    let color = match estado {
        "Activo" | "Conciliado" | "Registrado" | "Abierta" => "success",
        "Inactivo" | "Revertido" => "secondary",
        "Pendiente" => "warning",
        _ => return e(estado),
    };
    format!(r#"<span class="badge rounded-pill text-bg-{color}">{estado}</span>"#)
}

fn total_decimal(valor: &str) -> String {
    let Ok(valor) = valor.parse::<u128>() else {
        return "—".into();
    };
    format!("{}.{:02}", valor / 100, valor % 100)
}

fn fecha_auditoria(valor: &Value) -> String {
    let Some(fecha) = valor
        .as_str()
        .filter(|s| aitrol::fiscal::fecha_iso_valida(s))
    else {
        return "-".into();
    };
    format!(
        r#"<time datetime="{fecha}">{}/{}/{}</time>"#,
        &fecha[8..10],
        &fecha[5..7],
        &fecha[..4]
    )
}

#[cfg(test)]
mod pruebas_vista {
    use serde_json::json;

    use super::*;

    #[test]
    fn las_acciones_de_fila_requieren_permiso_y_respetan_el_estado() {
        let acciones = |seccion, ruta, datos: Vec<Value>, editar, lineas| {
            let mut html = String::new();
            acciones_fila(&mut html, seccion, ruta, 42, &datos, editar, lineas);
            html
        };
        let cierres = "/caja-bancos/cierres";
        let abierto = vec![Value::Null; 3];
        assert!(
            acciones(Seccion::Cierres, cierres, abierto.clone(), true, false)
                .contains("/42/cerrar")
        );
        assert!(!acciones(Seccion::Cierres, cierres, abierto, false, false).contains("popover"));
        assert!(
            !acciones(
                Seccion::Cierres,
                cierres,
                vec![Value::Null, Value::Null, json!("2026-12-06")],
                true,
                false
            )
            .contains("/42/cerrar")
        );
        let conciliacion = "/caja-bancos/conciliacion";
        assert!(
            acciones(
                Seccion::Conciliacion,
                conciliacion,
                vec![json!("Conciliado")],
                true,
                false
            )
            .contains("/42/desconciliar")
        );
        assert!(
            acciones(
                Seccion::Conciliacion,
                conciliacion,
                vec![json!("Pendiente")],
                true,
                false
            )
            .contains("/42/conciliar")
        );
        assert!(
            acciones(
                Seccion::Extractos,
                "/caja-bancos/extractos",
                vec![],
                false,
                true
            )
            .contains("?id_extracto=42")
        );
        assert!(
            !acciones(
                Seccion::Extractos,
                "/caja-bancos/extractos",
                vec![],
                false,
                false
            )
            .contains("Ver líneas")
        );
    }
}
