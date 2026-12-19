use std::{collections::HashMap, fmt::Write};

use axum::{
    Json,
    extract::{Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error},
    modulos::contabilidad::api::{self, Accion},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::reportes_web::{codificar, decimal, encabezado, enlaces};

const RUTA_PENDIENTES: &str = "/compras/reportes/pendientes";
const PERMISO: &str = "compras.reportes.index";
const ESTADOS: [(&str, &str); 3] = [
    ("todos", "Todos"),
    ("por-recibir", "Por recibir"),
    ("por-facturar", "Por facturar"),
];

pub(super) async fn api_pagina(State(estado):State<Estado>,headers:HeaderMap,Query(filtros):Query<HashMap<String,String>>)->Response {
    api::ejecutar_con_alcance(estado,headers,PERMISO,Accion::Leer,"compras:leer",move|db,c| {
        let a=super::solicitudes::ambito_api(db,&c,&json!(filtros))?;
        let estado=filtros.get("estado").map_or("todos",String::as_str);
        let q=filtros.get("q").map_or("",|valor|valor.trim());
        let pagina=filtros.get("page").map_or(Some(1),|valor|valor.parse::<u64>().ok()).filter(|n|(1..=100_000).contains(n)).ok_or(Error::Campo("page","La página no es válida."))?;
        if !ESTADOS.iter().any(|(opcion,_)|*opcion==estado)||q.chars().count()>120{return Err(Error::Campo("filtros","Revisa los filtros de compras pendientes."));}
        let patron=format!("%{q}%");let parametros=(a.empresa,a.sucursal,patron.as_str());let sql=consulta(db,estado);let entero=db.sql("SIGNED","BIGINT");let fecha=db.sql("DATE_FORMAT(fecha,'%Y-%m-%d')","to_char(fecha,'YYYY-MM-DD')");
        let (ordenes,total,base,filas)=db.lectura(|db|->Result<_,Error>{
            let (ordenes,total,base):(u64,u64,i64)=db.exec_first(format!("{sql} SELECT COUNT(DISTINCT id_orden),COUNT(*),CAST(COALESCE(SUM(base_por_facturar),0) AS {entero}) FROM pendientes"),parametros)?.ok_or(Error::Base)?;
            type Partida=(u64,u64,String,String,String,String,i64,i64,i64,i64,i64);
            let filas:Vec<Partida>=db.exec(format!("{sql} SELECT id_orden,id_linea,numero,{fecha},proveedor,descripcion,ordenada,CAST(recibida AS {entero}),CAST(por_recibir AS {entero}),CAST(por_facturar AS {entero}),CAST(base_por_facturar AS {entero}) FROM pendientes ORDER BY fecha,id_orden,id_linea LIMIT 25 OFFSET ?"),(parametros.0,parametros.1,parametros.2,(pagina-1)*25))?;
            Ok((ordenes,total,base,filas))
        })?;
        let filas=filas.into_iter().map(|(orden,linea,numero,fecha,proveedor,descripcion,ordenada,recibida,por_recibir,por_facturar,base)|json!({"id_orden":orden,"id_linea_orden":linea,"numero":numero,"fecha":fecha,"proveedor":proveedor,"descripcion":descripcion,"ordenada":decimal(ordenada.into(),3),"recibida":decimal(recibida.into(),3),"por_recibir":decimal(por_recibir.into(),3),"por_facturar":decimal(por_facturar.into(),3),"base_por_facturar":decimal(base.into(),2)})).collect();
        let ruta=format!("{}/api/v1{RUTA_PENDIENTES}",c.origen);
        let consulta=format!("id_sucursal={}&estado={estado}&q={}&",a.sucursal,codificar(q));
        Ok(Json(json!({"data":{"totales":{"ordenes":ordenes,"base_por_facturar":decimal(base.into(),2)},"filas":api::paginado(pagina,25,total,&ruta,&consulta,filas)}})).into_response())
    }).await
}

pub(super) async fn pagina(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move |db,sesion| {
        let estado = filtros.get("estado").map_or("todos",String::as_str);
        let q = filtros.get("q").map_or("",|valor| valor.trim());
        let pagina = filtros.get("page").map_or(Some(1),|valor| valor.parse::<u64>().ok())
            .filter(|n| (1..=100_000).contains(n)).ok_or(Error::Campo("page","La página no es válida."))?;
        if !ESTADOS.iter().any(|(opcion,_)| *opcion == estado) || q.chars().count() > 120 {
            return Err(Error::Campo("filtros","Revisa los filtros de compras pendientes."));
        }
        let patron = format!("%{q}%");
        let parametros = (sesion.empresa,sesion.sucursal()?,patron.as_str());
        let sql = consulta(db,estado);
        let entero = db.sql("SIGNED","BIGINT");
        let (ordenes,total,base): (u64,u64,i64) = db.exec_first(format!("{sql}
            SELECT COUNT(DISTINCT id_orden),COUNT(*),CAST(COALESCE(SUM(base_por_facturar),0) AS {entero}) FROM pendientes"),parametros)?
            .ok_or(Error::Base)?;
        let fecha = db.sql("DATE_FORMAT(fecha,'%Y-%m-%d')","to_char(fecha,'YYYY-MM-DD')");
        let inicio = (pagina - 1) * 25;
        type Partida = (u64,String,String,String,String,i64,i64,i64,i64,i64);
        let filas: Vec<Partida> = db.exec(format!("{sql}
            SELECT id_orden,numero,{fecha},proveedor,descripcion,ordenada,
                CAST(recibida AS {entero}),CAST(por_recibir AS {entero}),CAST(por_facturar AS {entero}),CAST(base_por_facturar AS {entero})
            FROM pendientes ORDER BY fecha,id_orden,id_linea LIMIT 25 OFFSET {inicio}"),parametros)?;
        let ver_orden = sesion.cuenta.permiso("compras.ordenes-compra.index","leer");
        let mut tabla = String::new();
        for (id,numero,fecha,proveedor,producto,ordenada,recibida,por_recibir,por_facturar,base) in filas {
            let numero = e(&numero);
            let orden = if ver_orden { format!(r#"<a href="/compras/ordenes-compra/{id}/recepciones">{numero}</a>"#) } else {numero};
            write!(tabla,r#"<tr><th scope="row">{orden}<small class="d-block text-body-secondary">{fecha}</small></th><td>{}</td><td>{}</td>"#,e(&proveedor),e(&producto)).unwrap();
            for (valor,decimales) in [(ordenada,3),(recibida,3),(por_recibir,3),(por_facturar,3),(base,2)] {
                write!(tabla,r#"<td class="text-end">{}</td>"#,decimal(valor.into(),decimales)).unwrap();
            }
            tabla.push_str("</tr>");
        }
        if tabla.is_empty() { tabla.push_str(r#"<tr><td colspan="8" class="text-body-secondary">No hay compras pendientes con estos filtros.</td></tr>"#); }
        let mut estados = String::new();
        for (valor,etiqueta) in ESTADOS {
            let seleccionado = if valor == estado {" selected"} else {""};
            write!(estados,r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#).unwrap();
        }
        let cabecera = encabezado("Compras pendientes","Compras","bi-clipboard-data");
        let base = decimal(base.into(),2);
        let paginas = enlaces(RUTA_PENDIENTES,&format!("q={}&amp;estado={estado}",codificar(q)),pagina,25,total);
        let q = e(q);
        let html = format!(r#"{cabecera}<div class="app-content"><div class="container-fluid"><section class="card">
            <div class="card-header"><form method="get" action="{RUTA_PENDIENTES}" class="row g-2 align-items-end">
            <div class="col-md-6"><label for="compras-pendientes-q" class="form-label">Buscar por orden, proveedor o producto</label>
            <input id="compras-pendientes-q" name="q" value="{q}" maxlength="120" class="form-control"></div>
            <div class="col-md-4"><label for="compras-pendientes-estado" class="form-label">Pendiente</label>
            <select id="compras-pendientes-estado" name="estado" class="form-select">{estados}</select></div>
            <div class="col-auto"><button class="btn btn-primary">Filtrar</button></div></form></div>
            <div class="card-body"><p class="mb-0"><strong>{ordenes}</strong> órdenes en el resultado · <strong>USD {base}</strong> recibidos por facturar</p></div>
            <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Orden</th><th>Proveedor</th><th>Producto</th>
            <th class="text-end">Ordenado</th><th class="text-end">Recibido</th><th class="text-end">Por recibir</th>
            <th class="text-end">Por facturar</th><th class="text-end">Base por facturar (USD)</th></tr></thead><tbody>{tabla}</tbody></table></div>
            <div class="card-footer">{paginas}</div></section></div></div>"#);
        sesion.pagina(db,"Compras pendientes",PERMISO,&html)
    }).await
}

pub(in crate::modulos) fn ordenes_pendientes(
    db: &mut Conexion, empresa: u64, sucursal: u64,
) -> mysql::Result<(u64, u64)> {
    let sql = consulta(db, "todos");
    Ok(db.exec_first(format!("{sql} SELECT
        COUNT(DISTINCT CASE WHEN por_recibir > 0 THEN id_orden END),
        COUNT(DISTINCT CASE WHEN por_facturar > 0 THEN id_orden END)
        FROM pendientes"), (empresa, sucursal, "%"))?.unwrap_or_default())
}

fn consulta(db: &Conexion, estado: &str) -> String {
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let filtro = match estado {
        "por-recibir" => "por_recibir > 0",
        "por-facturar" => "por_facturar > 0",
        _ => "por_recibir > 0 OR por_facturar > 0",
    };
    format!("WITH cfg AS (SELECT CAST(? AS {entero}) AS empresa, CAST(? AS {entero}) AS sucursal, LOWER(CAST(? AS {texto})) AS patron),
        documentos AS (
            SELECT d.id,d.id_empresa,d.tipo,d.numero,d.fecha,d.tercero,d.estado_aprobacion FROM com_documentos d CROSS JOIN cfg
            WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras' AND d.anulado_at IS NULL
        ), recepciones AS (
            SELECT l.id,l.id_empresa,l.id_documento,l.id_linea_orden,l.cantidad,l.subtotal
            FROM documentos d JOIN com_lineas l ON l.id_documento=d.id AND l.id_empresa=d.id_empresa
            WHERE d.tipo='recepciones' AND l.id_linea_orden IS NOT NULL
        ), completas AS (
            SELECT DISTINCT v.id_recepcion FROM com_facturas_recepciones v
            JOIN documentos f ON f.id=v.id_factura AND f.id_empresa=v.id_empresa AND f.tipo='documentos'
            WHERE NOT EXISTS (SELECT 1 FROM com_aplicaciones_recepcion a WHERE a.id_empresa=v.id_empresa AND a.id_factura=v.id_factura)
        ), aplicaciones AS (
            SELECT a.id_linea_recepcion, SUM(a.cantidad) cantidad, SUM(a.subtotal) subtotal
            FROM com_aplicaciones_recepcion a
            JOIN documentos f ON f.id=a.id_factura AND f.id_empresa=a.id_empresa AND f.tipo='documentos'
            JOIN recepciones r ON r.id=a.id_linea_recepcion AND r.id_empresa=a.id_empresa
            GROUP BY a.id_linea_recepcion
        ), recibidas AS (
            SELECT r.id_linea_orden,SUM(r.cantidad) recibida,
                SUM(CASE WHEN c.id_recepcion IS NULL THEN CAST(r.cantidad AS {entero})-COALESCE(a.cantidad,0) ELSE 0 END) por_facturar,
                SUM(CASE WHEN c.id_recepcion IS NULL THEN CAST(r.subtotal AS {entero})-COALESCE(a.subtotal,0) ELSE 0 END) base_por_facturar
            FROM recepciones r LEFT JOIN completas c ON c.id_recepcion=r.id_documento
            LEFT JOIN aplicaciones a ON a.id_linea_recepcion=r.id GROUP BY r.id_linea_orden
        ), ordenes AS (
            SELECT d.id id_orden,d.numero,d.fecha,d.tercero proveedor,l.id id_linea,l.descripcion,
                CAST(l.cantidad AS {entero}) ordenada,COALESCE(r.recibida,0) recibida,CAST(l.cantidad AS {entero})-COALESCE(r.recibida,0) por_recibir,
                COALESCE(r.por_facturar,0) por_facturar,COALESCE(r.base_por_facturar,0) base_por_facturar
            FROM documentos d JOIN com_lineas l ON l.id_documento=d.id AND l.id_empresa=d.id_empresa
            LEFT JOIN inv_productos p ON p.id=l.id_producto AND p.id_empresa=l.id_empresa
            LEFT JOIN recibidas r ON r.id_linea_orden=l.id CROSS JOIN cfg
            WHERE d.tipo='ordenes-compra' AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada')
                AND NOT EXISTS (SELECT 1 FROM com_importaciones_compra i WHERE i.id_empresa=d.id_empresa AND i.id_orden=d.id AND i.estado<>'cancelada')
                AND (p.tipo_producto='producto' OR r.id_linea_orden IS NOT NULL)
                AND (LOWER(d.numero) LIKE cfg.patron OR LOWER(d.tercero) LIKE cfg.patron OR LOWER(l.descripcion) LIKE cfg.patron)
        ), pendientes AS (SELECT * FROM ordenes WHERE {filtro})")
}
