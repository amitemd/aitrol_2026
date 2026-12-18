//! Indicadores de abastecimiento para el ejercicio y la sucursal activos.
use super::*;
use crate::persistencia::Consulta;

const RUTA: &str = "/compras/seguimiento";
const REPORTES: &str = "compras.reportes.index";
const ESTADOS_ORDEN: [(&str, &str); 5] = [
    ("pendiente", "Pendientes de aprobación"),
    ("aprobada", "Aprobadas"),
    ("no_requerida", "Sin política de aprobación aplicable"),
    ("rechazada", "Rechazadas"),
    ("anulada", "Anuladas"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(web))
        .route("/api/v1/compras/seguimiento", get(api_seguimiento))
}

type TotalesEstado = Vec<(String, u64, u64)>;

struct Seguimiento {
    monto: u64,
    solicitudes: TotalesEstado,
    ordenes: TotalesEstado,
    pendientes: Option<(u64, u64)>,
}

impl Seguimiento {
    fn solicitudes_estado(&self, estado: &str) -> (u64, u64) {
        self.solicitudes
            .iter()
            .find(|(clave, _, _)| clave == estado)
            .map_or((0, 0), |(_, cantidad, total)| (*cantidad, *total))
    }

    fn saldo(&self) -> i128 {
        i128::from(self.monto)
            - i128::from(self.solicitudes_estado("reservada").1)
            - i128::from(self.solicitudes_estado("convertida").1)
    }

    fn presentar(&self, periodo: u16) -> Value {
        let dec = datos::decimal;
        let mapa = |filas: &TotalesEstado| {
            filas
                .iter()
                .map(|(clave, cantidad, total)| {
                    (
                        clave.clone(),
                        json!({"cantidad":cantidad,"total":dec(*total,2)}),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
        };
        let solicitudes = datos::ESTADOS
            .iter()
            .map(|(clave, _)| {
                let (cantidad, total) = self.solicitudes_estado(clave);
                (
                    (*clave).to_owned(),
                    json!({"cantidad":cantidad,"total":dec(total,2)}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let mut ordenes = mapa(&self.ordenes);
        for (estado, _) in ESTADOS_ORDEN {
            ordenes
                .entry(estado.to_owned())
                .or_insert_with(|| json!({"cantidad":0,"total":"0.00"}));
        }
        json!({"periodo":periodo,"presupuesto":{"monto":dec(self.monto,2),"reservado":dec(self.solicitudes_estado("reservada").1,2),"comprometido":dec(self.solicitudes_estado("convertida").1,2),"saldo":super::super::reportes_web::decimal(self.saldo(),2)},
            "solicitudes":solicitudes,"ordenes":ordenes,"pendientes_acumulados":self.pendientes.map(|(recibir,facturar)|json!({"por_recibir":recibir,"por_facturar":facturar}))})
    }
}

fn consultar(
    db: &mut Conexion,
    a: Ambito,
    periodo: u16,
    ver_reportes: bool,
) -> Result<Seguimiento, Error> {
    db.lectura(|db| {
        let entero=db.sql("UNSIGNED","BIGINT");
        let monto=db.exec_first(format!("SELECT CAST(COALESCE(SUM(monto),0) AS {entero}) FROM com_presupuestos_compra WHERE id_empresa=? AND id_sucursal=? AND anio=?"),(a.empresa,a.sucursal,periodo))?.unwrap_or(0);
        let solicitudes=db.exec(format!("SELECT s.estado,COUNT(*),CAST(COALESCE(SUM(s.total),0) AS {entero}) FROM com_solicitudes_compra s
            JOIN com_presupuestos_compra p ON p.id=s.id_presupuesto AND p.id_empresa=s.id_empresa AND p.id_sucursal=s.id_sucursal
            WHERE s.id_empresa=? AND s.id_sucursal=? AND p.anio=? GROUP BY s.estado"),(a.empresa,a.sucursal,periodo))?;
        let inicio=format!("{periodo}-01-01");let fin=format!("{}-01-01",periodo+1);
        let ordenes=db.exec(format!("SELECT estado,COUNT(*),CAST(COALESCE(SUM(total),0) AS {entero}) FROM (
            SELECT CASE WHEN anulado_at IS NOT NULL THEN 'anulada' ELSE COALESCE(estado_aprobacion,'no_requerida') END estado,total
            FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras' AND tipo='ordenes-compra' AND fecha>=? AND fecha<?
            ) documentos GROUP BY estado"),(a.empresa,a.sucursal,inicio,fin))?;
        let pendientes=ver_reportes.then(||super::super::ordenes_pendientes(db,a.empresa,a.sucursal)).transpose()?;
        Ok(Seguimiento {monto,solicitudes,ordenes,pendientes})
    })
}

fn resumen_estado(
    html: &mut String,
    titulo: &str,
    estados: &[(&str, &str)],
    totales: &TotalesEstado,
) {
    write!(html,r#"<section class="card clientes-directorio h-100"><div class="card-header"><h2 class="h6 mb-0">{titulo}</h2></div><div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Estado</th><th class="text-end">Documentos</th><th class="text-end">Total USD</th></tr></thead><tbody>"#).unwrap();
    for (clave, etiqueta) in estados {
        let (cantidad, total) = totales
            .iter()
            .find(|(estado, _, _)| estado == clave)
            .map_or((0, 0), |(_, cantidad, total)| (*cantidad, *total));
        write!(html,r#"<tr><th scope="row">{etiqueta}</th><td class="text-end">{cantidad}</td><td class="text-end">{}</td></tr>"#,datos::decimal(total,2)).unwrap();
    }
    html.push_str("</tbody></table></div></section>");
}

fn renderizar(datos: &Seguimiento, periodo: u16) -> String {
    let (por_aprobar, monto_pendiente) = datos.solicitudes_estado("pendiente");
    let dec = datos::decimal;
    let saldo = super::super::reportes_web::decimal(datos.saldo(), 2);
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div><a href="/compras/ordenes-compra"><i class="bi bi-arrow-left" aria-hidden="true"></i> Órdenes de compra</a><h1>Seguimiento de abastecimiento</h1><p>Período {periodo} · Sucursal activa · USD</p></div><div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary" href="/compras/presupuestos?anio={periodo}">Presupuestos</a><a class="btn btn-outline-primary" href="/compras/solicitudes">Solicitudes</a><a class="btn btn-outline-primary" href="/compras/ordenes-compra">Órdenes</a></div></header>
        <div class="row g-3 mb-3">"#
    );
    for (titulo, valor, detalle) in [
        (
            "Presupuesto registrado",
            format!("USD {}", dec(datos.monto, 2)),
            "Centros de costo del ejercicio",
        ),
        (
            "Saldo presupuestario",
            format!("USD {saldo}"),
            "Presupuesto menos reservas y compromisos",
        ),
        (
            "Reservado",
            format!("USD {}", dec(datos.solicitudes_estado("reservada").1, 2)),
            "Solicitudes aprobadas",
        ),
        (
            "Por revisar",
            por_aprobar.to_string(),
            "Solicitudes pendientes de aprobación",
        ),
    ] {
        write!(html,r#"<div class="col-12 col-sm-6 col-xl-3"><section class="factura-seccion h-100"><h2>{titulo}</h2><p class="fs-4 fw-semibold mb-1">{valor}</p><small class="text-body-secondary">{detalle}</small></section></div>"#).unwrap();
    }
    html.push_str(r#"</div><div class="row g-3 mb-3"><div class="col-xl-6">"#);
    resumen_estado(
        &mut html,
        "Solicitudes del ejercicio",
        &datos::ESTADOS,
        &datos.solicitudes,
    );
    html.push_str(r#"</div><div class="col-xl-6">"#);
    resumen_estado(
        &mut html,
        "Órdenes del ejercicio",
        &ESTADOS_ORDEN,
        &datos.ordenes,
    );
    html.push_str("</div></div>");
    write!(html,r#"<section class="factura-seccion mb-3"><h2><i class="bi bi-wallet2" aria-hidden="true"></i> Control presupuestario</h2><dl class="factura-totales mb-0"><div><dt>Solicitudes pendientes de revisión (aún sin reservar)</dt><dd>USD {}</dd></div><div><dt>Compromisos convertidos a orden</dt><dd>USD {}</dd></div></dl></section>"#,dec(monto_pendiente,2),dec(datos.solicitudes_estado("convertida").1,2)).unwrap();
    if let Some((recibir, facturar)) = datos.pendientes {
        write!(html,r#"<section class="factura-seccion"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-truck" aria-hidden="true"></i> Pendientes operativos acumulados</h2><a class="btn btn-outline-primary btn-sm" href="/compras/reportes/proveedores"><i class="bi bi-bar-chart-line me-1" aria-hidden="true"></i>Evaluación de proveedores</a></div><p class="small text-body-secondary">Órdenes vigentes de todos los ejercicios en la sucursal.</p><div class="row g-3"><div class="col-sm-6"><a class="btn btn-outline-primary w-100 text-start" href="/compras/reportes/pendientes?estado=por-recibir"><strong class="d-block fs-5">{recibir}</strong>Órdenes por recibir</a></div><div class="col-sm-6"><a class="btn btn-outline-primary w-100 text-start" href="/compras/reportes/pendientes?estado=por-facturar"><strong class="d-block fs-5">{facturar}</strong>Órdenes con recepción por facturar</a></div></div></section>"#).unwrap();
    }
    html.push_str("</div></div>");
    html
}

async fn web(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(ORDEN, "leer"),
        false,
        move |db, s| {
            let periodo = s.periodo(db)?;
            let datos = consultar(db, ambito(&s)?, periodo, s.cuenta.permiso(REPORTES, "leer"))?;
            s.pagina(
                db,
                "Seguimiento de abastecimiento",
                ORDEN,
                &renderizar(&datos, periodo),
            )
        },
    )
    .await
}

async fn api_seguimiento(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(
        estado,
        headers,
        ORDEN,
        Accion::Leer,
        "compras:leer",
        move |db, c| {
            let entrada = json!(filtros);
            let ambito = ambito_api(db, &c, &entrada)?;
            let (_, actual) = fecha(db)?;
            let periodo = if entrada["periodo"].is_null() {
                actual
            } else {
                anio(&entrada["periodo"], actual)?
            };
            let resultado = consultar(db, ambito, periodo, c.cuenta.permiso(REPORTES, "leer"))?;
            Ok(Json(json!({"data":resultado.presentar(periodo)})).into_response())
        },
    )
    .await
}
