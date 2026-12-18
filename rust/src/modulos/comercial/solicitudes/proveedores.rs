//! Evaluación de proveedores a partir de órdenes, recepciones y facturas vigentes.
use super::super::reportes_web::{codificar, decimal, enlaces};
use super::*;
use crate::persistencia::Consulta;

const RUTA: &str = "/compras/reportes/proveedores";
const PERMISO: &str = "compras.reportes.index";
const LIMITE: u64 = 25;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(web))
        .route("/api/v1/compras/reportes/proveedores", get(api_proveedores))
}

struct Filtro<'a> {
    periodo: u16,
    q: &'a str,
    pagina: u64,
}

impl<'a> Filtro<'a> {
    fn nuevo(periodo: u16, filtros: &'a Filtros) -> Result<Self, Error> {
        let q = filtros.get("q").map_or("", |q| q.trim());
        let pagina = filtros
            .get("page")
            .map_or(Some(1), |p| p.parse::<u64>().ok())
            .filter(|p| (1..=100_000).contains(p))
            .ok_or(Error::Campo("page", "Selecciona una página válida."))?;
        if q.chars().count() > 120 {
            return Err(Error::Campo("q", "Usa hasta 120 caracteres."));
        }
        Ok(Self { periodo, q, pagina })
    }
}

#[derive(Default)]
struct Indicadores {
    ordenes: u64,
    ordenado: u64,
    facturas: u64,
    facturado: u64,
    recepcionables: u64,
    completas: u64,
    parciales: u64,
    dias: u64,
    con_plazo: u64,
}

impl Indicadores {
    fn sin_recepcion(&self) -> u64 {
        self.recepcionables - self.completas - self.parciales
    }

    fn porcentaje(&self) -> Option<String> {
        (self.recepcionables > 0).then(|| {
            let total = i128::from(self.recepcionables);
            decimal((i128::from(self.completas) * 10000 + total / 2) / total, 2)
        })
    }

    fn plazo(&self) -> Option<String> {
        (self.con_plazo > 0).then(|| {
            let total = i128::from(self.con_plazo);
            decimal((i128::from(self.dias) * 10 + total / 2) / total, 1)
        })
    }

    fn presentar(&self) -> Value {
        json!({"ordenes":self.ordenes,"importe_ordenado":decimal(self.ordenado.into(),2),
            "facturas":self.facturas,"importe_facturado_bruto":decimal(self.facturado.into(),2),
            "ordenes_recepcionables":self.recepcionables,"recepciones_completas":self.completas,
            "recepciones_parciales":self.parciales,"sin_recepcion":self.sin_recepcion(),
            "ordenes_sin_recepcion_fisica":self.ordenes-self.recepcionables,
            "porcentaje_completas":self.porcentaje(),"dias_promedio_primera_recepcion":self.plazo(),
            "ordenes_con_plazo_medido":self.con_plazo})
    }
}

type Medidas = (u64, u64, u64, u64, u64, u64, u64, u64, u64);
impl From<Medidas> for Indicadores {
    fn from(
        (
            ordenes,
            ordenado,
            facturas,
            facturado,
            recepcionables,
            completas,
            parciales,
            dias,
            con_plazo,
        ): Medidas,
    ) -> Self {
        Self {
            ordenes,
            ordenado,
            facturas,
            facturado,
            recepcionables,
            completas,
            parciales,
            dias,
            con_plazo,
        }
    }
}

struct Proveedor {
    id: Option<u64>,
    nombre: String,
    identificacion: String,
    medidas: Indicadores,
}

struct Reporte {
    proveedores: Vec<Proveedor>,
    total: u64,
    resumen: Indicadores,
}

fn consulta(db: &Conexion) -> String {
    let entero = db.sql("SIGNED", "BIGINT");
    let intervalo = db.sql("DATEDIFF(r.primera,o.fecha)", "(r.primera-o.fecha)");
    format!("WITH cfg AS (SELECT CAST(? AS {entero}) empresa, CAST(? AS {entero}) sucursal, CAST(? AS DATE) desde, CAST(? AS DATE) hasta),
        documentos AS (
            SELECT d.id,d.id_empresa,d.id_proveedor,COALESCE(p.nombre,d.tercero) nombre,COALESCE(p.identificacion,'') identificacion,
                d.tipo,d.fecha,d.total,d.estado_aprobacion
            FROM com_documentos d CROSS JOIN cfg
            LEFT JOIN erp_proveedores p ON p.id_empresa=d.id_empresa AND p.id=d.id_proveedor
            WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras' AND d.anulado_at IS NULL
                AND d.tipo IN ('ordenes-compra','recepciones','documentos')
        ), ordenes AS (
            SELECT d.* FROM documentos d CROSS JOIN cfg WHERE d.tipo='ordenes-compra'
                AND d.fecha>=cfg.desde AND d.fecha<cfg.hasta AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada')
        ), recibidas AS (
            SELECT l.id_linea_orden,SUM(l.cantidad) cantidad,MIN(d.fecha) primera
            FROM documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
            JOIN com_lineas lo ON lo.id_empresa=l.id_empresa AND lo.id=l.id_linea_orden
            JOIN ordenes o ON o.id_empresa=lo.id_empresa AND o.id=lo.id_documento
            WHERE d.tipo='recepciones' GROUP BY l.id_linea_orden
        ), recepcion_orden AS (
            SELECT o.id,COUNT(*) lineas,
                SUM(CASE WHEN COALESCE(r.cantidad,0)>=l.cantidad THEN 1 ELSE 0 END) completas,
                SUM(CASE WHEN COALESCE(r.cantidad,0)>0 THEN 1 ELSE 0 END) iniciadas,MIN(r.primera) primera
            FROM ordenes o JOIN com_lineas l ON l.id_empresa=o.id_empresa AND l.id_documento=o.id
            LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto
            LEFT JOIN recibidas r ON r.id_linea_orden=l.id
            WHERE p.tipo_producto='producto' OR r.id_linea_orden IS NOT NULL
            GROUP BY o.id
        ), movimientos AS (
            SELECT o.id_proveedor,o.nombre,o.identificacion,1 ordenes,o.total ordenado,0 facturas,0 facturado,
                CASE WHEN r.id IS NOT NULL THEN 1 ELSE 0 END recepcionables,
                CASE WHEN r.completas=r.lineas THEN 1 ELSE 0 END completas,
                CASE WHEN r.iniciadas>0 AND r.completas<r.lineas THEN 1 ELSE 0 END parciales,
                CASE WHEN r.primera>=o.fecha THEN {intervalo} ELSE 0 END dias,
                CASE WHEN r.primera>=o.fecha THEN 1 ELSE 0 END con_plazo
            FROM ordenes o LEFT JOIN recepcion_orden r ON r.id=o.id
            UNION ALL
            SELECT d.id_proveedor,d.nombre,d.identificacion,0,0,1,d.total,0,0,0,0,0
            FROM documentos d CROSS JOIN cfg WHERE d.tipo='documentos' AND d.fecha>=cfg.desde AND d.fecha<cfg.hasta
        ), resumen AS (
            SELECT id_proveedor,nombre,identificacion,SUM(ordenes) ordenes,SUM(ordenado) ordenado,SUM(facturas) facturas,SUM(facturado) facturado,
                SUM(recepcionables) recepcionables,SUM(completas) completas,SUM(parciales) parciales,SUM(dias) dias,SUM(con_plazo) con_plazo
            FROM movimientos WHERE LOWER(nombre) LIKE ? OR LOWER(identificacion) LIKE ? GROUP BY id_proveedor,nombre,identificacion
        )")
}

fn consultar(db: &mut Conexion, a: Ambito, f: &Filtro<'_>) -> Result<Reporte, Error> {
    let desde = format!("{}-01-01", f.periodo);
    let hasta = format!("{}-01-01", f.periodo + 1);
    let patron = format!("%{}%", f.q.to_lowercase().replace(['%', '_', '\\'], " "));
    let parametros = (a.empresa, a.sucursal, &desde, &hasta, &patron, &patron);
    let sql = consulta(db);
    let entero = db.sql("SIGNED", "BIGINT");
    let campos = [
        "ordenes",
        "ordenado",
        "facturas",
        "facturado",
        "recepcionables",
        "completas",
        "parciales",
        "dias",
        "con_plazo",
    ];
    let acumulados = campos
        .map(|c| format!("CAST(COALESCE(SUM({c}),0) AS {entero})"))
        .join(",");
    let columnas = campos.map(|c| format!("CAST({c} AS {entero})")).join(",");
    let inicio = (f.pagina - 1) * LIMITE;
    db.lectura(|db| {
        let (total,ordenes,ordenado,facturas,facturado,recepcionables,completas,parciales,dias,con_plazo): (u64,u64,u64,u64,u64,u64,u64,u64,u64,u64) = db.exec_first(format!("{sql} SELECT COUNT(*),{acumulados} FROM resumen"),parametros)?.ok_or(Error::Base)?;
        let resumen = (ordenes,ordenado,facturas,facturado,recepcionables,completas,parciales,dias,con_plazo).into();
        type Fila = (Option<u64>,String,String,u64,u64,u64,u64,u64,u64,u64,u64,u64);
        let filas: Vec<Fila> = db.exec(format!("{sql} SELECT id_proveedor,nombre,identificacion,{columnas} FROM resumen ORDER BY facturado DESC,ordenado DESC,nombre,id_proveedor LIMIT {LIMITE} OFFSET {inicio}"),parametros)?;
        let proveedores = filas.into_iter().map(|(id,nombre,identificacion,ordenes,ordenado,facturas,facturado,recepcionables,completas,parciales,dias,con_plazo)| Proveedor {
            id,nombre,identificacion,medidas:(ordenes,ordenado,facturas,facturado,recepcionables,completas,parciales,dias,con_plazo).into()
        }).collect();
        Ok(Reporte {proveedores,total,resumen})
    })
}

fn renderizar(reporte: &Reporte, f: &Filtro<'_>) -> String {
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div><a href="/compras/reportes"><i class="bi bi-arrow-left" aria-hidden="true"></i> Reportes de compras</a><h1>Evaluación de proveedores</h1><p>Período {} · Sucursal activa</p></div></header>
        <form class="factura-seccion mb-3" method="get" action="{RUTA}"><div class="row g-2 align-items-end"><div class="col-md-6"><label class="form-label" for="evaluacion-q">Proveedor o identificación</label><input id="evaluacion-q" class="form-control" name="q" maxlength="120" value="{}"></div><div class="col-auto"><button class="btn btn-primary">Buscar</button> <a class="btn btn-outline-secondary" href="{RUTA}">Limpiar</a></div></div></form>
        <div class="row g-3 mb-3">"#,
        f.periodo,
        e(f.q)
    );
    let m = &reporte.resumen;
    for (titulo, valor, detalle) in [
        (
            "Proveedores",
            reporte.total.to_string(),
            "Con compras u órdenes vigentes",
        ),
        (
            "Valor ordenado",
            format!("USD {}", decimal(m.ordenado.into(), 2)),
            "Órdenes aprobadas o sin aprobación requerida",
        ),
        (
            "Compras facturadas",
            format!("USD {}", decimal(m.facturado.into(), 2)),
            "Total bruto de facturas vigentes",
        ),
        (
            "Órdenes recibidas por completo",
            m.porcentaje()
                .map_or_else(|| "—".into(), |p| format!("{p}%")),
            "Sobre órdenes con productos recepcionables",
        ),
    ] {
        write!(html,r#"<div class="col-12 col-sm-6 col-xl-3"><section class="factura-seccion h-100"><h2>{titulo}</h2><p class="fs-4 fw-semibold mb-1">{valor}</p><small class="text-body-secondary">{detalle}</small></section></div>"#).unwrap();
    }
    html.push_str(r#"</div><section class="card clientes-directorio"><div class="card-header"><h2 class="h6 mb-1">Desempeño por proveedor</h2><p class="small text-body-secondary mb-0">Recepciones vigentes acumuladas de órdenes emitidas en el período. Los servicios sin recepción física quedan fuera del indicador. El plazo mide días desde la orden hasta su primera recepción.</p></div>
        <div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Proveedor</th><th class="text-end">Órdenes</th><th class="text-end">Ordenado (USD)</th><th class="text-end">Facturas</th><th class="text-end">Facturado (USD)</th><th class="text-end">Completas</th><th class="text-end">Parciales</th><th class="text-end">Sin recibir</th><th class="text-end">% completas</th><th class="text-end">Días a primera recepción</th></tr></thead><tbody>"#);
    for p in &reporte.proveedores {
        let m = &p.medidas;
        let porcentaje = m
            .porcentaje()
            .map_or_else(|| "—".into(), |p| format!("{p}%"));
        write!(html,r#"<tr><th scope="row">{}<small class="fw-normal text-body-secondary d-block">{}</small></th><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{porcentaje}</td><td class="text-end">{}</td></tr>"#,
            e(&p.nombre),e(&p.identificacion),m.ordenes,decimal(m.ordenado.into(),2),m.facturas,decimal(m.facturado.into(),2),m.completas,m.parciales,m.sin_recepcion(),m.plazo().as_deref().unwrap_or("—")).unwrap();
    }
    if reporte.proveedores.is_empty() {
        html.push_str(r#"<tr><td colspan="10" class="text-center text-body-secondary p-4">Sin proveedores para esta selección.</td></tr>"#);
    }
    let navegacion = enlaces(
        RUTA,
        &format!("q={}", codificar(f.q)),
        f.pagina,
        LIMITE,
        reporte.total,
    );
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{navegacion}</div></section></div></div>"#
    )
    .unwrap();
    html
}

async fn web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<Filtros>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let f = Filtro::nuevo(s.periodo(db)?, &filtros)?;
            let reporte = consultar(db, ambito(&s)?, &f)?;
            s.pagina(
                db,
                "Evaluación de proveedores",
                PERMISO,
                &renderizar(&reporte, &f),
            )
        },
    )
    .await
}

async fn api_proveedores(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(estado, headers, PERMISO, Accion::Leer, "compras:leer", move |db,c| {
        let entrada = json!(filtros);
        let a = ambito_api(db,&c,&entrada)?;
        let (_,actual) = fecha(db)?;
        let periodo = if entrada["periodo"].is_null() {actual} else {anio(&entrada["periodo"],actual)?};
        let f = Filtro::nuevo(periodo,&filtros)?;
        let reporte = consultar(db,a,&f)?;
        let proveedores: Vec<_> = reporte.proveedores.iter().map(|p|json!({"id_proveedor":p.id,"proveedor":p.nombre,"identificacion":p.identificacion,"indicadores":p.medidas.presentar()})).collect();
        Ok(Json(json!({"periodo":periodo,"data":proveedores,"resumen":reporte.resumen.presentar(),"total":reporte.total,"current_page":f.pagina,"last_page":reporte.total.div_ceil(LIMITE).max(1)})).into_response())
    }).await
}
