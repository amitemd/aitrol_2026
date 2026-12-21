//! Reposición al mínimo con compras aprobadas pendientes de recibir.
use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use super::vista::cantidad;
use crate::{
    modulos::{
        comercial::codificar_consulta,
        configuracion::administracion::{self, Acceso, Error},
        contabilidad::api::{self, Accion},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

const RUTA: &str = "/inventarios/reportes/reposicion";
const PERMISO: &str = "inventarios.reportes.index";
const COMPRAS: &str = "compras.reportes.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(RUTA, get(web)).route(
        "/api/v1/inventarios/reportes/reposicion",
        get(api_reposicion),
    )
}

struct Reposicion {
    producto: u64,
    codigo: String,
    nombre: String,
    unidad: String,
    minimo: u64,
    existencia: u64,
    pendiente: u64,
}

impl Reposicion {
    fn sugerida(&self) -> u64 {
        self.minimo
            .saturating_sub(self.existencia.saturating_add(self.pendiente))
    }

    fn presentar(&self) -> Value {
        let mostrar = |valor| cantidad(valor, 1000, 3);
        json!({"id_producto":self.producto,"codigo":self.codigo,"nombre":self.nombre,"unidad":self.unidad,
            "stock_minimo":mostrar(self.minimo),"existencia":mostrar(self.existencia),"pendiente_recepcion":mostrar(self.pendiente),"cantidad_sugerida":mostrar(self.sugerida())})
    }
}

fn listar(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    q: &str,
    pagina: u64,
) -> Result<(Vec<Reposicion>, u64), Error> {
    if q.chars().count() > 120 {
        return Err(Error::Campo("q", "Usa hasta 120 caracteres."));
    }
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let disponible=super::wms::disponibilidad_en_bodega(db,"x.id_empresa","x.id_producto","x.id_bodega","x.cantidad");
    let consulta = format!("WITH cfg AS (SELECT CAST(? AS {entero}) empresa, CAST(? AS {entero}) sucursal, LOWER(CAST(? AS {texto})) patron),
        stock AS (SELECT x.id_producto, SUM({disponible}) cantidad FROM inv_existencias x JOIN inv_bodegas b ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega CROSS JOIN cfg
            WHERE x.id_empresa=cfg.empresa AND b.id_sucursal=cfg.sucursal AND b.activo GROUP BY x.id_producto),
        recibidas AS (SELECT l.id_linea_orden, SUM(l.cantidad) cantidad FROM com_documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id CROSS JOIN cfg
            WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras' AND d.tipo='recepciones' AND d.anulado_at IS NULL AND l.id_linea_orden IS NOT NULL GROUP BY l.id_linea_orden),
        proximas AS (SELECT l.id_producto,SUM(GREATEST(CAST(l.cantidad AS {entero})-COALESCE(r.cantidad,0),0)) cantidad FROM com_documentos d
            JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id LEFT JOIN recibidas r ON r.id_linea_orden=l.id CROSS JOIN cfg
            WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras' AND d.tipo='ordenes-compra' AND d.anulado_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM com_importaciones_compra i WHERE i.id_empresa=d.id_empresa AND i.id_orden=d.id AND i.estado='liquidada')
            AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada') AND l.id_producto IS NOT NULL GROUP BY l.id_producto),
        pendientes AS (SELECT p.id,p.codigo,p.nombre,p.unidad,p.stock_minimo,CAST(COALESCE(s.cantidad,0) AS {entero}) existencia,CAST(COALESCE(c.cantidad,0) AS {entero}) pendiente
            FROM inv_productos p CROSS JOIN cfg LEFT JOIN stock s ON s.id_producto=p.id LEFT JOIN proximas c ON c.id_producto=p.id
            WHERE p.id_empresa=cfg.empresa AND p.activo AND p.tipo_producto='producto' AND p.stock_minimo>0
            AND COALESCE(s.cantidad,0)<p.stock_minimo AND (LOWER(p.codigo) LIKE cfg.patron ESCAPE '!' OR LOWER(p.nombre) LIKE cfg.patron ESCAPE '!'))");
    let patron = format!(
        "%{}%",
        q.trim()
            .to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    let total = db
        .exec_first(
            format!("{consulta} SELECT COUNT(*) FROM pendientes"),
            (empresa, sucursal, &patron),
        )?
        .unwrap_or(0);
    type Fila = (u64, String, String, String, u64, u64, u64);
    let filas: Vec<Fila> = db.exec(format!("{consulta} SELECT id,codigo,nombre,unidad,stock_minimo,existencia,pendiente FROM pendientes ORDER BY (stock_minimo-existencia) DESC,nombre,id LIMIT 25 OFFSET ?"),(empresa,sucursal,&patron,(pagina-1)*25))?;
    Ok((
        filas
            .into_iter()
            .map(
                |(producto, codigo, nombre, unidad, minimo, existencia, pendiente)| Reposicion {
                    producto,
                    codigo,
                    nombre,
                    unidad,
                    minimo,
                    existencia,
                    pendiente,
                },
            )
            .collect(),
        total,
    ))
}

fn pagina(filtros: &HashMap<String, String>) -> u64 {
    filtros
        .get("page")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .clamp(1, 100_000)
}

async fn web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move |db,s| {
        if !s.cuenta.permiso(COMPRAS,"leer") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let q=filtros.get("q").map_or("",String::as_str);let p=pagina(&filtros);
        let(filas,total)=listar(db,s.empresa,s.sucursal()?,q,p)?;
        let mut html=format!(r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between flex-wrap gap-2"><h1 class="h3">Reposición sugerida</h1><a class="btn btn-outline-secondary" href="/inventarios/reportes">Reportes de inventario</a></div></div><div class="app-content"><div class="container-fluid"><section class="card"><form class="card-header d-flex gap-2 align-items-end" method="get"><label>Producto<input class="form-control" name="q" maxlength="120" value="{}"></label><button class="btn btn-primary">Buscar</button></form><div class="card-body"><p class="mb-2">El mínimo de la ficha se aplica a la sucursal activa. La sugerencia descuenta las existencias y las órdenes aprobadas pendientes de recibir.</p>"#,escapar(q));
        if s.cuenta.permiso("compras.ordenes-compra.index","leer") && s.cuenta.permiso("compras.ordenes-compra.index","escribir") { html.push_str(r#"<a class="btn btn-outline-primary" href="/compras/presupuestos">Preparar solicitud de compra</a>"#); }
        html.push_str(r#"</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Producto</th><th>Unidad</th><th class="text-end">Mínimo</th><th class="text-end">Disponible</th><th class="text-end">Por recibir</th><th class="text-end">Sugerencia de compra</th></tr></thead><tbody>"#);
        let longitud=filas.len();
        for f in filas { let mostrar=|valor|cantidad(valor,1000,3);write!(html,r#"<tr><td>{} · {}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end fw-semibold">{}</td></tr>"#,escapar(&f.codigo),escapar(&f.nombre),escapar(&f.unidad),mostrar(f.minimo),mostrar(f.existencia),mostrar(f.pendiente),mostrar(f.sugerida())).unwrap(); }
        if total==0 { html.push_str("<tr><td colspan=\"6\" class=\"text-center text-body-secondary\">No hay productos por debajo del mínimo.</td></tr>"); }
        html.push_str("</tbody></table></div></section>");
        html.push_str(&crate::modulos::comercial::paginacion_tabla(p,total,25,longitud,|n|format!("{RUTA}?q={}&amp;page={n}",codificar_consulta(q))));
        html.push_str("</div></div>");s.pagina(db,"Reposición sugerida",PERMISO,&html)
    }).await
}

async fn api_reposicion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    api::ejecutar_con_requisitos(
        estado,
        headers,
        PERMISO,
        Accion::Leer,
        vec!["inventarios:leer", "compras:leer"],
        vec![(COMPRAS, Accion::Leer)],
        move |db, c| {
            let sucursales = c.cuenta.sucursales(db)?;
            let sucursal = if let Some(id) = filtros.get("id_sucursal") {
                id.parse::<u64>().ok()
            } else if sucursales.len() == 1 {
                Some(sucursales[0].id)
            } else {
                None
            };
            let sucursal = sucursal
                .filter(|id| sucursales.iter().any(|s| s.id == *id))
                .ok_or(Error::Campo(
                    "id_sucursal",
                    "Selecciona una sucursal de tu empresa.",
                ))?;
            let q = filtros.get("q").map_or("", String::as_str);
            let p = pagina(&filtros);
            let (filas, total) = listar(db, c.empresa, sucursal, q, p)?;
            let ruta = format!("{}/api/v1{RUTA}", c.origen);
            let consulta = format!("id_sucursal={sucursal}&q={}&", codificar_consulta(q));
            Ok(Json(api::paginado(
                p,
                25,
                total,
                &ruta,
                &consulta,
                filas.iter().map(Reposicion::presentar).collect(),
            ))
            .into_response())
        },
    )
    .await
}
