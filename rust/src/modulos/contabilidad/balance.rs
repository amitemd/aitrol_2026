use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use super::{api, reportes_periodo::filas_situacion};
use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const RUTA_BALANCE: &str = "/contabilidad/reportes/balance-financiero";
const CLAVE: &str = "contabilidad.reportes.balance-financiero";
const TITULO: &str = "Estado de situación financiera";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_BALANCE, get(reporte))
        .route(
            "/contabilidad/reportes/balance-financiero/exportar",
            get(exportar),
        )
        .route(
            "/api/v1/contabilidad/reportes/balance-financiero",
            get(reporte_api),
        )
        .route(
            "/api/v1/contabilidad/reportes/balance-financiero/exportar",
            get(exportar_api),
        )
}

async fn reporte_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, q, false).await
}

async fn exportar_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    atender_api(estado, headers, q, true).await
}

async fn atender_api(
    estado: Estado,
    headers: HeaderMap,
    q: HashMap<String, String>,
    exportar: bool,
) -> Response {
    api::leer(estado, headers, CLAVE, move |db, empresa, origen| {
        let f = api::Filtros::leer(db, &q)?;
        db.lectura(|db| {
            let cuentas = consultar(db, empresa, &f.hasta)?;
            if exportar {
                return Ok(api::descargar_csv(RUTA_BALANCE, csv(&cuentas)));
            }
            let balance = Balance::nuevo(&cuentas)?;
            let (total, datos) = filas_situacion(db, empresa, &f)?;
            let datos = f.pagina_json(origen, RUTA_BALANCE, total, datos);
            let claves = [
                "activos",
                "pasivos",
                "patrimonio_registrado",
                "resultado_acumulado",
                "patrimonio",
                "pasivo_patrimonio",
                "diferencia",
            ];
            let mut respuesta = api::respuesta_reporte(
                datos,
                None,
                &f.hasta,
                false,
                claves.into_iter().zip(balance.montos),
            );
            respuesta["control"] = super::control::consultar(db, empresa, &f.hasta)?.json();
            let indicadores = [
                "liquidez_corriente",
                "prueba_acida",
                "liquidez_inmediata",
                "capital_trabajo",
                "endeudamiento",
                "endeudamiento_patrimonial",
                "proporcion_patrimonio",
            ];
            respuesta["indicadores"] = Value::Object(
                indicadores
                    .into_iter()
                    .zip(valores_indicadores(&balance))
                    .map(|(clave, valor)| {
                        (
                            clave.to_owned(),
                            valor.map_or(Value::Null, |valor| {
                                if clave == "capital_trabajo" {
                                    json!(decimal(valor))
                                } else {
                                    json!(valor as f64 / 100.0)
                                }
                            }),
                        )
                    })
                    .collect(),
            );
            Ok(Json(respuesta).into_response())
        })
    })
    .await
}

async fn reporte(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, filtros, false).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    atender(estado, headers, filtros, true).await
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    filtros: HashMap<String, String>,
    exportar: bool,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "leer"),
        false,
        move |db, sesion| {
            let hasta = fecha_corte(db, &filtros)?;
            let (cuentas, control) = db.lectura(|db| {
                let cuentas = consultar(db, sesion.empresa, &hasta)?;
                let control = if exportar { None } else { Some(super::control::consultar(db, sesion.empresa, &hasta)?) };
                Ok::<_, Error>((cuentas, control))
            })?;
            if exportar {
                return Ok((
                    [
                        (header::CONTENT_TYPE, "text/csv; charset=UTF-8"),
                        (
                            header::CONTENT_DISPOSITION,
                            "attachment; filename=\"balance-financiero.csv\"",
                        ),
                        (header::CACHE_CONTROL, "private, no-store"),
                    ],
                    csv(&cuentas),
                )
                    .into_response());
            }
            let balance = Balance::nuevo(&cuentas)?;
            let empresa = db
                .exec_first::<String, _>(
                    "SELECT razon_social FROM erp_empresas WHERE id = ?",
                    (sesion.empresa,),
                )?
                .ok_or(Error::Base)?;
            let control = control.ok_or(Error::Base)?;
            let puede_ver_asientos = sesion.cuenta.permiso("contabilidad.asientos.index", "leer");
            let html = vista(&balance, &empresa, &hasta, &control.aviso(RUTA_BALANCE, "", puede_ver_asientos), &control.detalle());
            let mut respuesta = sesion.pagina(db, TITULO, CLAVE, &html)?;
            respuesta.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("private, no-store"),
            );
            Ok(respuesta)
        },
    )
    .await
}

pub(super) fn fecha_corte(
    db: &mut Conexion,
    filtros: &HashMap<String, String>,
) -> Result<String, Error> {
    let fecha = |campo| {
        let valor = filtros
            .get(campo)
            .map(|valor| valor.trim())
            .filter(|valor| !valor.is_empty());
        if valor.is_some_and(|valor| !aitrol::fiscal::fecha_iso_valida(valor)) {
            return Err(Error::Campo(campo, "Ingresa una fecha válida."));
        }
        Ok(valor)
    };
    let hasta = if let Some(hasta) = fecha("hasta")? {
        hasta.to_owned()
    } else {
        crate::modulos::panel::infraestructura::fecha(db)?.0
    };
    if fecha("desde")?.is_some_and(|desde| desde > hasta.as_str()) {
        return Err(Error::Campo(
            "hasta",
            "La fecha final debe ser igual o posterior a la inicial.",
        ));
    }
    Ok(hasta)
}

struct Cuenta {
    id: u64,
    padre: Option<u64>,
    codigo: String,
    nombre: String,
    clase: String,
    debe_menos_haber: i128,
}

impl Cuenta {
    fn importe(&self) -> i128 {
        if self.clase == "activo" {
            self.debe_menos_haber
        } else {
            -self.debe_menos_haber
        }
    }
}

fn consultar(db: &mut Conexion, empresa: u64, hasta: &str) -> Result<Vec<Cuenta>, Error> {
    let saldo = db.sql(
        "CAST(COALESCE(s.neto, 0) AS CHAR)",
        "CAST(COALESCE(s.neto, 0) AS TEXT)",
    );
    type Fila = (u64, Option<u64>, String, String, String, String);
    let filas: Vec<Fila> = db.exec(format!(
        "SELECT c.id, c.id_padre, c.codigo, c.nombre, c.clase, {saldo} FROM co_cuentas c
         LEFT JOIN (
             SELECT l.id_cuenta, SUM(CAST(l.debe AS DECIMAL(30,0)) - CAST(l.haber AS DECIMAL(30,0))) AS neto
             FROM co_lineas l
             JOIN co_asientos a ON a.id = l.id_asiento AND a.id_empresa = l.id_empresa
             WHERE l.id_empresa = ? AND a.fecha <= CAST(? AS DATE) GROUP BY l.id_cuenta
         ) s ON s.id_cuenta = c.id
         WHERE c.id_empresa = ? ORDER BY c.clase, c.codigo, c.id"), (empresa, hasta, empresa))?;
    filas
        .into_iter()
        .map(|(id, padre, codigo, nombre, clase, saldo)| {
            let debe_menos_haber = saldo.parse().map_err(|_| Error::Base)?;
            Ok(Cuenta {
                id,
                padre,
                codigo,
                nombre,
                clase,
                debe_menos_haber,
            })
        })
        .collect()
}

const SECCIONES: &[(&str, &str)] = &[
    ("activo", "Activos"),
    ("pasivo", "Pasivos"),
    ("patrimonio", "Patrimonio"),
];

struct Balance<'a> {
    montos: [i128; 7],
    saldos: HashMap<u64, i128>,
    ramas: HashMap<(&'a str, Option<u64>), Vec<&'a Cuenta>>,
    codigos: HashMap<(&'a str, &'a str), u64>,
}

impl<'a> Balance<'a> {
    fn nuevo(cuentas: &'a [Cuenta]) -> Result<Self, Error> {
        let mut totales = [0i128; 4];
        let clases: HashMap<_, _> = cuentas
            .iter()
            .map(|cuenta| (cuenta.id, cuenta.clase.as_str()))
            .collect();
        let mut ramas = HashMap::<(&str, Option<u64>), Vec<&Cuenta>>::new();
        let mut codigos = HashMap::new();
        for cuenta in cuentas {
            let clase = cuenta.clase.as_str();
            let indice = match clase {
                "activo" => 0,
                "pasivo" => 1,
                "patrimonio" => 2,
                "ingreso" | "gasto" => 3,
                _ => continue,
            };
            totales[indice] = totales[indice]
                .checked_add(cuenta.importe())
                .ok_or(Error::Base)?;
            if indice < 3 {
                let padre = cuenta.padre.filter(|id| clases.get(id) == Some(&clase));
                ramas.entry((clase, padre)).or_default().push(cuenta);
                codigos.insert((clase, cuenta.codigo.as_str()), cuenta.id);
            }
        }
        let [activo, pasivo, patrimonio_registrado, resultado] = totales;
        let patrimonio = patrimonio_registrado
            .checked_add(resultado)
            .ok_or(Error::Base)?;
        let pasivo_patrimonio = pasivo.checked_add(patrimonio).ok_or(Error::Base)?;
        let diferencia = activo.checked_sub(pasivo_patrimonio).ok_or(Error::Base)?;
        let montos = [
            activo,
            pasivo,
            patrimonio_registrado,
            resultado,
            patrimonio,
            pasivo_patrimonio,
            diferencia,
        ];
        let mut saldos = HashMap::new();
        for (clase, _) in SECCIONES {
            let mut pendientes: Vec<_> = ramas
                .get(&(*clase, None))
                .into_iter()
                .flatten()
                .copied()
                .collect();
            let mut orden = Vec::new();
            while let Some(cuenta) = pendientes.pop() {
                orden.push(cuenta);
                pendientes.extend(
                    ramas
                        .get(&(*clase, Some(cuenta.id)))
                        .into_iter()
                        .flatten()
                        .copied(),
                );
            }
            for cuenta in orden.into_iter().rev() {
                let total = ramas
                    .get(&(*clase, Some(cuenta.id)))
                    .into_iter()
                    .flatten()
                    .try_fold(cuenta.importe(), |total, hija| {
                        total.checked_add(*saldos.get(&hija.id)?)
                    })
                    .ok_or(Error::Base)?;
                saldos.insert(cuenta.id, total);
            }
        }
        Ok(Self {
            montos,
            saldos,
            ramas,
            codigos,
        })
    }

    fn grupo(&self, clase: &str, codigo: &str) -> Option<i128> {
        self.codigos
            .get(&(clase, codigo))
            .and_then(|id| self.saldos.get(id).copied())
    }
}

fn format_decimal(centavos: i128, separador: char) -> String {
    let absoluto = centavos.unsigned_abs();
    let signo = if centavos < 0 { "-" } else { "" };
    format!("{signo}{}{separador}{:02}", absoluto / 100, absoluto % 100)
}

pub(super) fn decimal(centavos: i128) -> String {
    format_decimal(centavos, '.')
}

fn importe_visible(importe: &str, tipo_saldo: &str) -> String {
    match importe.strip_prefix('-') {
        Some(magnitud) => format!(r#"{magnitud}<small class="balance-signo">{tipo_saldo}</small>"#),
        None => importe.to_owned(),
    }
}

pub(super) fn celda_csv(valor: &str) -> String {
    let formula = valor.starts_with(['\t', '\r', '\n'])
        || valor
            .trim_start_matches(|letra: char| letra <= ' ')
            .starts_with(['=', '+', '@', '-']);
    let prefijo = if formula { "'" } else { "" };
    if valor.contains([';', '"', '\r', '\n', '\t', ' ']) {
        format!("\"{prefijo}{}\"", valor.replace('"', "\"\""))
    } else {
        format!("{prefijo}{valor}")
    }
}

fn csv(cuentas: &[Cuenta]) -> String {
    let mut salida = String::from("\u{feff}Código;Cuenta;Clase;Importe\n");
    for cuenta in cuentas.iter().filter(|cuenta| {
        ["activo", "pasivo", "patrimonio"].contains(&cuenta.clase.as_str())
            && cuenta.debe_menos_haber != 0
    }) {
        writeln!(
            salida,
            "{};{};{};{}",
            celda_csv(&cuenta.codigo),
            celda_csv(&cuenta.nombre),
            cuenta.clase,
            decimal(cuenta.importe())
        )
        .unwrap();
    }
    salida
}

fn razon(numerador: Option<i128>, denominador: Option<i128>, escala: i128) -> Option<i128> {
    let denominador = denominador.filter(|valor| *valor > 0)?;
    let numerador = numerador?.checked_mul(100 * escala)?;
    let cociente = numerador / denominador;
    let residuo = (numerador % denominador).abs();
    if residuo >= denominador / 2 + denominador % 2 {
        cociente.checked_add(numerador.signum())
    } else {
        Some(cociente)
    }
}

fn vista(balance: &Balance<'_>, empresa: &str, fecha: &str, aviso: &str, control: &str) -> String {
    let mut html = format!(
        r#"<header class="app-content-header mb-2"><h1 class="h4">{TITULO}</h1></header>
        <section class="card balance-reporte" data-balance-financiero>
        <form method="get" action="{RUTA_BALANCE}" class="row g-2 align-items-end m-0 p-3 border-bottom">
        <label class="col-sm-auto">Fecha de corte<input class="form-control" type="date" name="hasta" value="{fecha}" required></label>
        <div class="col-auto d-flex flex-wrap gap-2"><button class="btn btn-outline-primary">Consultar</button>
        <a class="btn btn-outline-secondary" href="{RUTA_BALANCE}/exportar?hasta={fecha}">CSV</a>
        <button class="btn btn-outline-secondary" type="button" data-imprimir-balance>Imprimir</button></div></form>
        {aviso}<dl class="row g-2 m-0 px-3 py-2 border-bottom">"#
    );
    for (etiqueta, importe) in [
        "Activos",
        "Pasivos",
        "Patrimonio registrado",
        "Resultado acumulado pendiente de traspaso",
        "Patrimonio total",
        "Pasivo más patrimonio",
        "Diferencia",
    ]
    .into_iter()
    .zip(balance.montos)
    {
        write!(html, r#"<div class="col-6 col-md-4 col-xl-3"><div class="bg-body-tertiary rounded border p-2 h-100">
            <dt class="small text-body-secondary">{etiqueta}</dt><dd class="mb-0 fw-semibold">{}</dd></div></div>"#, importe_visible(&decimal(importe), "Negativo")).unwrap();
    }
    let fecha_mostrar = format!("{}/{}/{}", &fecha[8..], &fecha[5..7], &fecha[..4]);
    write!(html, r#"</dl>{control}<section class="balance-hoja p-3 p-lg-4" aria-label="Detalle del estado de situación financiera">
        <header class="balance-encabezado"><h2 class="d-none d-print-block h4">{TITULO}</h2><strong>{}</strong>
        <p class="small text-body-secondary mb-0">Al {fecha_mostrar} · Expresado en USD</p>
        <p class="small text-body-secondary mb-0">Valores absolutos · Los importes marcados como «Resta» disminuyen el saldo de su grupo.</p></header>
        <div class="balance-columnas"><div class="balance-columna">"#, e(empresa)).unwrap();
    for ((clase, etiqueta), total) in
        SECCIONES
            .iter()
            .zip([balance.montos[0], balance.montos[1], balance.montos[4]])
    {
        if *clase == "pasivo" {
            html.push_str(r#"</div><div class="balance-columna">"#);
        }
        write!(html, r#"<section class="balance-grupo" aria-labelledby="balance-{clase}">
            <header class="balance-grupo-titulo"><h3 id="balance-{clase}" class="h6 mb-0">{etiqueta}</h3><strong class="text-end">{}</strong></header>
            <div class="balance-fila balance-columnas-etiquetas" aria-hidden="true"><span>Código</span><span>Concepto</span><span class="text-end">Valor (USD)</span></div>"#, importe_visible(&decimal(total), if *clase == "activo" { "Saldo acreedor" } else { "Saldo deudor" })).unwrap();
        imprimir_ramas(&mut html, balance, clase);
        if *clase == "patrimonio" {
            write!(html, r#"<div class="balance-fila balance-resultado"><span>—</span><span>Resultado acumulado pendiente de traspaso</span><strong class="text-end">{}</strong></div>"#, importe_visible(&decimal(balance.montos[3]), "Resta · pérdida")).unwrap();
        }
        html.push_str("</section>");
    }
    let cuadrado = balance.montos[6] == 0;
    let clase = if cuadrado { "success" } else { "warning" };
    let mensaje = if cuadrado {
        format!(
            "Balance cuadrado · Activos {} = Pasivo más patrimonio {}",
            importe_visible(&decimal(balance.montos[0]), "Negativo"),
            importe_visible(&decimal(balance.montos[5]), "Negativo")
        )
    } else {
        format!(
            "{} por {} USD.",
            if balance.montos[6] < 0 { "El pasivo más patrimonio supera a los activos" } else { "Los activos superan al pasivo más patrimonio" },
            decimal(balance.montos[6]).trim_start_matches('-')
        )
    };
    write!(html, r#"</div></div><p class="balance-cuadre small mb-0 mt-3 text-{clase}-emphasis">{mensaje}</p></section>"#).unwrap();
    indicadores(&mut html, balance);
    html.push_str("</section>");
    html
}

fn imprimir_ramas(html: &mut String, balance: &Balance<'_>, clase: &str) {
    let Some(raices) = balance.ramas.get(&(clase, None)) else {
        html.push_str(r#"<p class="small text-body-secondary m-0 px-2 py-3">No hay cuentas para este grupo.</p>"#);
        return;
    };
    enum Item<'a> {
        Fila(&'a Cuenta, usize),
        Cierre,
    }
    let mut pila: Vec<_> = raices
        .iter()
        .rev()
        .map(|cuenta| Item::Fila(cuenta, 0))
        .collect();
    while let Some(item) = pila.pop() {
        let Item::Fila(cuenta, nivel) = item else {
            html.push_str("</details>");
            continue;
        };
        let codigo = e(&cuenta.codigo);
        let nombre = e(&cuenta.nombre);
        let importe = importe_visible(&decimal(balance.saldos[&cuenta.id]), if clase == "activo" { "Resta · acreedor" } else { "Resta · deudor" });
        let margen = nivel.min(4);
        if let Some(hijas) = balance.ramas.get(&(clase, Some(cuenta.id))) {
            let abrir = if nivel < 2 { " open" } else { "" };
            write!(html, r#"<details class="balance-rama"{abrir}><summary class="balance-fila" style="--balance-nivel: {margen}">
                <span class="balance-codigo">{codigo}</span><span>{nombre}</span><strong class="text-end">{importe}</strong></summary>"#).unwrap();
            pila.push(Item::Cierre);
            pila.extend(hijas.iter().rev().map(|hija| Item::Fila(hija, nivel + 1)));
        } else {
            write!(html, r#"<div class="balance-fila" style="--balance-nivel: {margen}">
                <span class="balance-codigo">{codigo}</span><span>{nombre}</span><span class="text-end">{importe}</span></div>"#).unwrap();
        }
    }
}

fn valores_indicadores(balance: &Balance<'_>) -> [Option<i128>; 7] {
    let activo = balance.grupo("activo", "1.01");
    let pasivo = balance.grupo("pasivo", "2.01");
    let inventario = balance.grupo("activo", "1.01.03");
    let efectivo = balance.grupo("activo", "1.01.01");
    let [activos, pasivos, _, _, patrimonio, _, _] = balance.montos;
    [
        razon(activo, pasivo, 1),
        razon(
            activo.zip(inventario).and_then(|(a, i)| a.checked_sub(i)),
            pasivo,
            1,
        ),
        razon(efectivo, pasivo, 1),
        activo.zip(pasivo).and_then(|(a, p)| a.checked_sub(p)),
        razon(Some(pasivos), Some(activos), 100),
        razon(Some(pasivos), Some(patrimonio), 1),
        razon(Some(patrimonio), Some(activos), 100),
    ]
}

fn indicadores(html: &mut String, balance: &Balance<'_>) {
    let tarjetas = [
        (
            "Liquidez corriente",
            "Activo corriente ÷ pasivo corriente",
            "veces",
        ),
        (
            "Prueba ácida",
            "(Activo corriente − inventarios) ÷ pasivo corriente",
            "veces",
        ),
        (
            "Liquidez inmediata",
            "Efectivo y equivalentes ÷ pasivo corriente",
            "veces",
        ),
        (
            "Capital de trabajo",
            "Activo corriente − pasivo corriente",
            "USD",
        ),
        ("Endeudamiento", "Pasivo total ÷ activo total", "%"),
        (
            "Pasivo sobre patrimonio",
            "Pasivo total ÷ patrimonio total",
            "veces",
        ),
        (
            "Patrimonio sobre activos",
            "Patrimonio total ÷ activo total",
            "%",
        ),
    ];
    html.push_str(r#"<section class="balance-indicadores p-3 p-lg-4 border-top"><h2 class="h5 mb-3">Indicadores financieros al corte</h2><dl class="row g-2 mb-0">"#);
    for ((etiqueta, formula, unidad), valor) in
        tarjetas.into_iter().zip(valores_indicadores(balance))
    {
        let valor = valor.map_or_else(
            || "No aplica".into(),
            |valor| {
                let separador = if unidad == "USD" { '.' } else { ',' };
                importe_visible(&format!("{} {unidad}", format_decimal(valor, separador)), "Negativo")
            },
        );
        write!(html, r#"<div class="col-12 col-sm-6 col-xl-3"><div class="border rounded bg-body-tertiary h-100 p-3">
            <dt class="small">{etiqueta}</dt><dd class="h5 my-1">{valor}</dd><dd class="small text-body-secondary mb-0">{formula}</dd></div></div>"#).unwrap();
    }
    html.push_str("</dl></section>");
}

#[cfg(test)]
pub(super) mod pruebas {
    use super::*;

    #[test]
    fn importe_absoluto_visible_con_naturaleza_y_saldo_contable_original() {
        let cuenta = |id, padre, codigo: &str, nombre: &str, clase: &str, debe_menos_haber| Cuenta {
            id, padre, codigo: codigo.into(), nombre: nombre.into(), clase: clase.into(), debe_menos_haber,
        };
        let cuentas = [
            cuenta(1, None, "1.01.01", "Efectivo", "activo", 0),
            cuenta(2, Some(1), "1.01.01.03", "Bancos nacionales", "activo", -500_000),
            cuenta(3, None, "1.01.02.05", "Cuentas por cobrar al personal", "activo", 500_000),
            cuenta(4, None, "1.01.03.01", "Inventarios", "activo", 1_000_000),
            cuenta(5, None, "3.01.01", "Capital", "patrimonio", -1_000_000),
        ];
        let balance = Balance::nuevo(&cuentas).unwrap();
        assert_eq!(balance.saldos[&2], -500_000);
        assert_eq!(balance.montos[0], 1_000_000);
        assert_eq!(balance.montos[6], 0);
        assert!(csv(&cuentas).contains("activo;-5000.00"));
        let html = vista(&balance, "Empresa de prueba", "2026-01-31", "", "");
        assert!(html.contains(r#"5000.00<small class="balance-signo">Resta · acreedor</small>"#));
        assert!(html.contains("Balance cuadrado · Activos 10000.00 = Pasivo más patrimonio 10000.00"));
        assert!(!html.contains("-5000.00"));
    }

    pub(in crate::modulos::contabilidad) fn balance_web(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        empresa: u64,
        empresa_ajena: u64,
        sesion: &str,
        periodo: u64,
        usuario: u64,
    ) {
        let cuenta = |db: &mut Conexion, codigo, nombre, clase, padre: Option<u64>| {
            db.exec_first::<u64, _>(
            "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,id_padre) VALUES (?,?,?,?,?) RETURNING id",
            (empresa,codigo,nombre,clase,padre),
        ).unwrap().unwrap()
        };
        let corriente = cuenta(db, "1.01", "Activo corriente", "activo", None);
        let efectivo = cuenta(
            db,
            "1.01.01",
            "=Efectivo ficticio",
            "activo",
            Some(corriente),
        );
        let inventario = cuenta(
            db,
            "1.01.03",
            "Inventarios de prueba",
            "activo",
            Some(corriente),
        );
        let pasivo = cuenta(db, "2.01", "Pasivo corriente", "pasivo", None);
        let patrimonio = cuenta(db, "3.01", "Patrimonio registrado", "patrimonio", None);
        let ingreso = cuenta(db, "4.01", "Ingresos de prueba", "ingreso", None);
        let asiento = |db: &mut Conexion, numero: u64, fecha, monto: u64| {
            db.exec_first::<u64, _>(
                "INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total)
             VALUES (?,?,?,CAST(? AS DATE),'Asiento ficticio',?) RETURNING id",
                (empresa, periodo, numero, fecha, monto),
            )
            .unwrap()
            .unwrap()
        };
        let apertura = asiento(db, 1, "2020-01-01", 70_000);
        let posterior = asiento(db, 2, "2020-07-01", 15_000);
        for (asiento, cuenta, debe, haber) in [
            (apertura, efectivo, 50_000_u64, 0_u64),
            (apertura, inventario, 20_000, 0),
            (apertura, pasivo, 0, 20_000),
            (apertura, patrimonio, 0, 30_000),
            (apertura, ingreso, 0, 20_000),
            (posterior, efectivo, 15_000, 0),
            (posterior, ingreso, 0, 15_000),
        ] {
            db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,?,?)",
                (empresa, asiento, cuenta, debe, haber)).unwrap();
        }
        let reporte = pedir(
            "GET",
            &format!("{RUTA_BALANCE}?hasta=2020-06-30"),
            sesion,
            "",
            200,
        );
        for esperado in [
            "Balance cuadrado · Activos 700.00 = Pasivo más patrimonio 700.00",
            "Prueba ácida",
            "3,50 veces",
            "2,50 veces",
            "500.00 USD",
            "28,57 %",
            "Patrimonio registrado",
            "/balance-financiero.css",
            "data-imprimir-balance",
            "Hay 1 asiento(s) con fecha posterior a este corte",
            "Consultar hasta el último asiento",
            "Control de operaciones contabilizables",
        ] {
            assert!(reporte.contains(esperado), "{esperado}");
        }
        assert!(!reporte.contains("Grupo contable ajeno"));
        let reporte_posterior = pedir("GET", &format!("{RUTA_BALANCE}?hasta=2020-07-01"), sesion, "", 200);
        assert!(reporte_posterior.contains("Balance cuadrado · Activos 850.00"));
        assert!(!reporte_posterior.contains("con fecha posterior a este corte"));
        let vacio = pedir(
            "GET",
            &format!("{RUTA_BALANCE}?hasta=2019-12-31"),
            sesion,
            "",
            200,
        );
        assert!(vacio.contains("Balance cuadrado · Activos 0.00") && vacio.contains("No aplica"));
        let csv = pedir(
            "GET",
            &format!("{RUTA_BALANCE}/exportar?hasta=2020-06-30"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains("attachment; filename=\"balance-financiero.csv\""));
        assert!(
            csv.contains("\"'=Efectivo ficticio\";activo;500.00")
                && !csv.contains("Ingresos de prueba")
        );
        pedir(
            "GET",
            &format!("{RUTA_BALANCE}?hasta=2020-02-30"),
            sesion,
            "",
            422,
        );
        let comprobacion = crate::modulos::contabilidad::reportes_periodo::RUTA_COMPROBACION;
        let resultados = crate::modulos::contabilidad::reportes_periodo::RUTA_RESULTADOS;
        let fechas = "?desde=2020-06-01&hasta=2020-07-01";
        let html = pedir("GET", &format!("{comprobacion}{fechas}"), sesion, "", 200);
        assert!(html.contains("150.00 USD") && html.contains("Saldo inicial"));
        let csv = pedir(
            "GET",
            &format!("{comprobacion}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains("1.01.01;\"'=Efectivo ficticio\";activo;500.00;150.00;0.00;650.00"));
        let html = pedir("GET", &format!("{resultados}{fechas}"), sesion, "", 200);
        assert!(
            html.contains("150.00 USD")
                && html.contains("Ingresos de prueba")
                && !html.contains("Inventarios de prueba")
        );
        let csv = pedir(
            "GET",
            &format!("{resultados}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains("4.01;\"Ingresos de prueba\";ingreso;150.00"));
        let diario = crate::modulos::contabilidad::libros::RUTA_DIARIO;
        let mayor = crate::modulos::contabilidad::libros::RUTA_MAYOR;
        let html = pedir(
            "GET",
            &format!("{diario}{fechas}&per_page=1"),
            sesion,
            "",
            200,
        );
        assert!(html.contains("150.00 USD") && html.contains("Siguiente"));
        let csv = pedir(
            "GET",
            &format!("{diario}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(
            csv.contains("2020-07-01;2;1.01.01;\"'=Efectivo ficticio\";")
                && !csv.contains("2020-01-01")
        );
        let html = pedir(
            "GET",
            &format!("{mayor}{fechas}&id_cuenta={efectivo}"),
            sesion,
            "",
            200,
        );
        assert!(
            html.contains("500.00 USD")
                && html.contains("650.00 USD")
                && !html.contains("Inventarios de prueba")
        );
        pedir(
            "GET",
            &format!("{mayor}{fechas}&id_cuenta=999999999999"),
            sesion,
            "",
            404,
        );
        let csv = pedir(
            "GET",
            &format!("{mayor}/exportar{fechas}&id_cuenta={efectivo}"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains(";150.00;0.00;650.00"));
        db.exec_drop(
            "UPDATE co_cuentas SET activo=FALSE WHERE id_empresa=? AND id=?",
            (empresa, efectivo),
        )
        .unwrap();
        let opciones = pedir(
            "GET",
            "/contabilidad/reportes/opciones/cuentas?q=Efectivo+ficticio",
            sesion,
            "",
            200,
        );
        assert!(opciones.contains("=Efectivo ficticio"));

        use crate::modulos::contabilidad::otros_reportes::{
            RUTA_CAJA, RUTA_MOVIMIENTOS, RUTA_PATRIMONIO, RUTA_RESULTADOS,
        };
        let fechas = "?desde=2020-06-01&hasta=2020-07-31";
        db.exec_drop(
            "UPDATE co_cuentas SET efectivo=TRUE WHERE id_empresa=? AND id=?",
            (empresa, efectivo),
        )
        .unwrap();
        db.exec_drop(
            "UPDATE co_asientos SET flujo='operacion' WHERE id_empresa=? AND id=?",
            (empresa, posterior),
        )
        .unwrap();
        let centro: u64 = db
            .exec_first(
                "INSERT INTO co_centros_costos (id_empresa,codigo,nombre,activo)
             VALUES (?,'DEMO','Centro de prueba',FALSE) RETURNING id",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let ajeno: u64 = db.exec_first(
            "INSERT INTO co_centros_costos (id_empresa,codigo,nombre)
             VALUES (?,'DEMO','Centro de otra empresa') RETURNING id",
            (empresa_ajena,),
        ).unwrap().unwrap();
        db.exec_drop(
            "UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=? AND id_cuenta=?",
            (centro, empresa, posterior, ingreso),
        ).unwrap();
        let gasto = cuenta(db, "5.01", "Gasto de prueba", "gasto", None);
        let egreso = asiento(db, 3, "2020-07-02", 3_000);
        let aporte = asiento(db, 4, "2020-07-03", 4_000);
        let traslado = asiento(db, 5, "2020-07-04", 2_000);
        for (id, flujo) in [
            (egreso, "operacion"),
            (aporte, "financiacion"),
            (traslado, "traslado"),
        ] {
            db.exec_drop(
                "UPDATE co_asientos SET flujo=? WHERE id_empresa=? AND id=?",
                (flujo, empresa, id),
            )
            .unwrap();
        }
        for (id, cuenta, debe, haber, asignado) in [
            (egreso, efectivo, 1000_u64, 0_u64, None),
            (egreso, efectivo, 0, 3000, None),
            (egreso, gasto, 2000, 0, Some(centro)),
            (aporte, efectivo, 4000, 0, None),
            (aporte, patrimonio, 0, 4000, None),
            (traslado, efectivo, 2000, 0, None),
            (traslado, inventario, 0, 2000, None),
        ] {
            db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber,id_centro_costo) VALUES (?,?,?,?,?,?)",
                (empresa, id, cuenta, debe, haber, asignado)).unwrap();
        }
        db.exec_drop(
            "UPDATE co_lineas SET movimiento_patrimonio='aporte' WHERE id_empresa=? AND id_asiento=? AND id_cuenta=?",
            (empresa, aporte, patrimonio),
        ).unwrap();
        let html = pedir("GET", &format!("{RUTA_CAJA}{fechas}"), sesion, "", 200);
        assert!(html.contains("Saldo inicial") && html.contains("500.00 USD"));
        assert!(
            html.contains("690.00 USD")
                && html.contains("190.00 USD")
                && html.contains("20.00 USD")
        );
        let csv = pedir(
            "GET",
            &format!("{RUTA_CAJA}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(
            csv.contains("operacion;150.00;20.00;130.00")
                && csv.contains("financiacion;40.00;0.00;40.00")
        );
        assert!(!csv.contains("traslado"));
        let html = pedir(
            "GET",
            &format!("{RUTA_PATRIMONIO}{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(
            html.contains("Resultado acumulado pendiente de traspaso")
                && html.contains("670.00 USD")
        );
        let csv = pedir(
            "GET",
            &format!("{RUTA_PATRIMONIO}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains(
            "3.01;\"Patrimonio registrado\";300.00;40.00;0.00;0.00;0.00;0.00;0.00;;340.00"
        ));
        assert!(csv.contains("200.00;;;;;;;130.00;330.00"));
        let html = pedir(
            "GET",
            &format!("{RUTA_RESULTADOS}{fechas}&id_centro_costo={centro}"),
            sesion,
            "",
            200,
        );
        assert!(
            html.contains("130.00 USD") && html.contains(&format!("value=\"{centro}\" selected"))
        );
        assert!(!html.contains("Centro de otra empresa"));
        let csv = pedir(
            "GET",
            &format!("{RUTA_RESULTADOS}/exportar{fechas}"),
            sesion,
            "",
            200,
        );
        assert!(csv.contains("DEMO;\"Centro de prueba\";150.00;20.00;130.00"));
        let html = pedir(
            "GET",
            &format!("{RUTA_MOVIMIENTOS}{fechas}&id_centro_costo={centro}&per_page=1"),
            sesion,
            "",
            200,
        );
        assert!(
            html.contains("Siguiente") && html.contains("150.00 USD") && html.contains("20.00 USD")
        );
        assert!(!html.contains("Gasto de prueba"));
        let html = pedir(
            "GET",
            &format!("{RUTA_MOVIMIENTOS}{fechas}&id_centro_costo={centro}&per_page=1&page=2"),
            sesion,
            "",
            200,
        );
        assert!(
            html.contains("Anterior")
                && html.contains("Gasto de prueba")
                && !html.contains("Ingresos de prueba")
        );
        let csv = pedir(
            "GET",
            &format!("{RUTA_MOVIMIENTOS}/exportar{fechas}&id_centro_costo=0&per_page=1"),
            sesion,
            "",
            200,
        );
        assert!(
            csv.contains("2020-07-01;2;;\"Sin centro asignado\"") && csv.contains("2020-07-04;5")
        );
        assert!(!csv.contains("Centro de prueba"));
        for ruta in [RUTA_RESULTADOS, RUTA_MOVIMIENTOS] {
            pedir(
                "GET",
                &format!("{ruta}{fechas}&id_centro_costo={ajeno}"),
                sesion,
                "",
                404,
            );
        }
        super::super::api::pruebas::reportes(db, pedir, empresa, usuario, centro, ajeno);
    }
}
