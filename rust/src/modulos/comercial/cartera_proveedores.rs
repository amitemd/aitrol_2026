use std::{collections::{BTreeMap, HashMap}, fmt::Write};
use mysql::{Params, Value};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;

use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error},
        contabilidad::api::{self,Accion},
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    cobro, dominio::Ambito, http::id_documento, recepcion::compatibilidad, tesoreria::operaciones,
    vista::paginacion_tabla,
};

pub(in crate::modulos) const CUENTAS: &str = "proveedores.reportes.cuentas-por-pagar";
pub(in crate::modulos) const COMPRAS: &str = "compras.documentos.index";
const CARTERA: &str = "/proveedores/reportes/cuentas-por-pagar";
const MOVIMIENTOS: &str = "caja-bancos.movimientos.index";
const POR_PAGINA: u64 = 25;

#[derive(Clone, Copy)]
enum Vista {
    Pendientes,
    Vencidos,
    Saldos,
    Edad,
    Comprobantes,
}

const VISTAS: [(&str, &str, &str, Vista); 5] = [
    (
        "proveedores.reportes.cuentas-por-pagar",
        "/proveedores/reportes/cuentas-por-pagar",
        "Cuentas por pagar",
        Vista::Pendientes,
    ),
    (
        "proveedores.reportes.pagos-vencidos",
        "/proveedores/reportes/pagos-vencidos",
        "Pagos vencidos",
        Vista::Vencidos,
    ),
    (
        "proveedores.reportes.saldos-por-proveedor",
        "/proveedores/reportes/saldos-por-proveedor",
        "Saldos por proveedor",
        Vista::Saldos,
    ),
    (
        "proveedores.reportes.antiguedad-de-saldos",
        "/proveedores/reportes/antiguedad-de-saldos",
        "Antigüedad de saldos",
        Vista::Edad,
    ),
    (
        "proveedores.documentos.comprobantes-de-pago",
        "/proveedores/documentos/comprobantes-de-pago",
        "Comprobantes de pago",
        Vista::Comprobantes,
    ),
];

pub(crate) fn ruta_menu(permiso: &str) -> Option<&'static str> {
    VISTAS
        .iter()
        .find(|(clave, _, _, _)| *clave == permiso)
        .map(|(_, ruta, _, _)| *ruta)
}

pub(super) fn rutas() -> Router<Estado> {
    VISTAS.into_iter().fold(Router::new(), |router, (permiso, ruta_reporte, titulo, vista)| {
        router.route(ruta_reporte, get(move |State(estado): State<Estado>, headers: HeaderMap,
            Query(filtros): Query<HashMap<String, String>>| {
            reporte(estado, headers, (permiso, ruta_reporte, titulo, vista), filtros)
        }))
    })
    .route("/proveedores/{id}/estado-de-cuenta", get(estado_de_cuenta))
    .route("/proveedores/{id}/compras", get(compras_proveedor))
    .route("/proveedores/pagos/{factura}/crear", get(formulario_pago))
    .route("/proveedores/pagos/{factura}", post(guardar_pago).layer(DefaultBodyLimit::max(8 * 1024)))
    .merge(rutas_api())
}

fn rutas_api()->Router<Estado>{
    Router::new()
        .route("/api/v1/proveedores/reportes/cuentas-por-pagar",get(|e,h,q|reporte_api(e,h,q,VISTAS[0])))
        .route("/api/v1/proveedores/reportes/pagos-vencidos",get(|e,h,q|reporte_api(e,h,q,VISTAS[1])))
        .route("/api/v1/proveedores/reportes/saldos-por-proveedor",get(|e,h,q|reporte_api(e,h,q,VISTAS[2])))
        .route("/api/v1/proveedores/reportes/antiguedad-de-saldos",get(|e,h,q|reporte_api(e,h,q,VISTAS[3])))
        .route("/api/v1/proveedores/documentos/comprobantes-de-pago",get(|e,h,q|reporte_api(e,h,q,VISTAS[4])))
        .route("/api/v1/proveedores/pagos/{factura}",post(guardar_pago_api))
}

async fn reporte_api(State(estado):State<Estado>,headers:HeaderMap,Query(filtros):Query<HashMap<String,String>>,(permiso,ruta,_,vista):(&'static str,&'static str,&'static str,Vista))->Response{
    api::ejecutar_con_alcance(estado,headers,permiso,Accion::Leer,"proveedores:leer",move|db,c|{
        let (hoy,periodo)=fecha(db)?;
        let corte=filtros.get("corte").filter(|v|!v.is_empty()).map_or(hoy.as_str(),String::as_str);
        if !super::http::fecha_valida(corte)||corte>hoy.as_str(){return Err(Error::Campo("corte","Selecciona una fecha de corte hasta hoy."));}
        let pagina=pagina_valida(&filtros)?;
        let q=filtros.get("q").map_or("",|v|v.trim());
        if q.chars().count()>160{return Err(Error::Campo("q","La búsqueda admite hasta 160 caracteres."));}
        let ambito=Ambito{empresa:c.empresa,sucursal:c.sucursal(db,&json!(filtros.get("id_sucursal")))?,periodo};
        let (total,datos,totales)=db.lectura::<_,Error>(|db|{
            if matches!(vista,Vista::Comprobantes){let (total,datos)=comprobantes_api(db,&ambito,corte,pagina)?;Ok((total,datos,None))}
            else{let (total,datos,totales)=cartera_api(db,&ambito,vista,corte,q,pagina)?;Ok((total,datos,Some(totales)))}
        })?;
        let filtros_pagina=filtros.iter().filter(|(k,_)|k.as_str()!="page").map(|(k,v)|format!("{}={}&",super::codificar_consulta(k),super::codificar_consulta(v))).collect::<String>();
        let resultados=api::paginado(pagina,POR_PAGINA,total,&format!("{}/api/v1{ruta}",c.origen),&filtros_pagina,datos);
        let mut salida=json!({"corte":corte,"resultados":resultados});
        if let Some(totales)=totales{salida["totales"]=totales;}
        Ok(Json(salida).into_response())
    }).await
}

fn cartera_api(db:&mut Conexion,ambito:&Ambito,vista:Vista,corte:&str,q:&str,pagina:u64)->Result<(u64,Vec<serde_json::Value>,serde_json::Value),Error>{
    let agrupado=matches!(vista,Vista::Saldos|Vista::Edad);
    let vencido=if matches!(vista,Vista::Vencidos){"WHERE dias>0"}else{""};
    let entero=db.sql("SIGNED","BIGINT");let texto=db.sql("CHAR","TEXT");
    let consulta=format!("{} , filas AS (SELECT * FROM saldos {vencido})",facturas(db));
    let patron=(!q.is_empty()).then(||selectores::patron(q));
    let params=(ambito.empresa,ambito.sucursal,corte,patron.as_deref());
    let (pendiente,vencido,a_favor):(i64,i64,i64)=db.exec_first(format!("{consulta} SELECT CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}),
        CAST(COALESCE(SUM(CASE WHEN dias>0 THEN GREATEST(saldo,0) ELSE 0 END),0) AS {entero}),CAST(COALESCE(SUM(GREATEST(-saldo,0)),0) AS {entero}) FROM filas"),params)?.ok_or(Error::Base)?;
    let totales=json!({"pendiente":pendiente,"vencido":vencido,"a_favor":a_favor});
    let salto=(pagina-1)*POR_PAGINA;
    let parametros=(ambito.empresa,ambito.sucursal,corte,patron.as_deref(),salto);
    if agrupado{
        let total=db.exec_first::<u64,_>(format!("{consulta} SELECT COUNT(*) FROM (SELECT id_proveedor,proveedor FROM filas WHERE saldo>0 GROUP BY id_proveedor,proveedor) g"),params)?.unwrap_or(0);
        let tramos=["dias<=0","dias BETWEEN 1 AND 30","dias BETWEEN 31 AND 60","dias BETWEEN 61 AND 90","dias>90"].map(|condicion|format!("CAST(SUM(CASE WHEN {condicion} THEN saldo ELSE 0 END) AS {entero})"));
        type Grupo=(Option<u64>,String,i64,i64,i64,i64,i64,i64);
        let filas:Vec<Grupo>=db.exec(format!("{consulta} SELECT id_proveedor,proveedor,CAST(SUM(saldo) AS {entero}),{} FROM filas WHERE saldo>0 GROUP BY id_proveedor,proveedor ORDER BY SUM(saldo) DESC,proveedor,id_proveedor LIMIT {POR_PAGINA} OFFSET ?",tramos.join(",")),parametros)?;
        let datos=filas.into_iter().map(|(id,tercero,pendiente,vigente,dias_1_30,dias_31_60,dias_61_90,dias_91)|{
            if matches!(vista,Vista::Edad){json!({"id_proveedor":id,"tercero":tercero,"pendiente":pendiente,"vigente":vigente,"dias_1_30":dias_1_30,"dias_31_60":dias_31_60,"dias_61_90":dias_61_90,"dias_91":dias_91})}
            else{json!({"id_proveedor":id,"tercero":tercero,"pendiente":pendiente})}
        }).collect();
        return Ok((total,datos,totales));
    }
    let total=db.exec_first::<u64,_>(format!("{consulta} SELECT COUNT(*) FROM filas WHERE saldo>0"),params)?.unwrap_or(0);
    type FacturaApi=(u64,Option<u64>,String,String,String,String,i64,i64,i64,i64,u64);
    let filas:Vec<FacturaApi>=db.exec(format!("{consulta} SELECT f.id,f.id_proveedor,f.proveedor,f.numero,CAST(f.fecha AS {texto}),CAST(f.vence AS {texto}),f.importe,CAST(f.ajuste AS {entero}),CAST(f.pagado AS {entero}),CAST(f.saldo AS {entero}),
        (SELECT a.id FROM co_asientos a WHERE a.id_empresa=cfg.empresa AND a.id_origen=f.id AND a.origen='comercial.documento' AND a.fecha<=cfg.corte ORDER BY a.id LIMIT 1)
        FROM filas f CROSS JOIN cfg WHERE f.saldo>0 ORDER BY f.vence,f.id LIMIT {POR_PAGINA} OFFSET ?"),parametros)?;
    let datos=filas.into_iter().map(|(id,id_proveedor,tercero,numero,fecha,vencimiento,total,ajustes,pagado,saldo,id_asiento)|json!({"id":id,"id_proveedor":id_proveedor,"tercero":tercero,"numero":numero,"fecha":fecha,"vencimiento":vencimiento,"total":total,"ajustes":ajustes,"pagado":pagado,"saldo":saldo,"id_asiento":id_asiento})).collect();
    Ok((total,datos,totales))
}

fn comprobantes_api(db:&mut Conexion,ambito:&Ambito,corte:&str,pagina:u64)->Result<(u64,Vec<serde_json::Value>),Error>{
    let texto=db.sql("CHAR","TEXT");
    let base="FROM cb_operaciones p JOIN com_documentos c ON c.id_empresa=p.id_empresa AND c.id_sucursal=p.id_sucursal AND c.id=p.id_factura_compra AND c.modulo='compras' AND c.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones') WHERE p.id_empresa=? AND p.id_sucursal=? AND p.tipo='egreso' AND p.fecha<=? AND p.id_reversa_de IS NULL";
    let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {base}"),(ambito.empresa,ambito.sucursal,corte))?.unwrap_or(0);
    type Comprobante=(u64,String,u64,Option<String>,u64,String,String,Option<u64>);
    let filas:Vec<Comprobante>=db.exec(format!("SELECT p.id,CAST(p.fecha AS {texto}),p.importe,p.referencia,p.id_factura_compra,c.numero,c.tercero,
        (SELECT r.id FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_sucursal=p.id_sucursal AND r.id_reversa_de=p.id AND r.fecha<=? LIMIT 1)
        {base} ORDER BY p.fecha DESC,p.id DESC LIMIT {POR_PAGINA} OFFSET ?"),(corte,ambito.empresa,ambito.sucursal,corte,(pagina-1)*POR_PAGINA))?;
    Ok((total,filas.into_iter().map(|(id,fecha,importe,referencia,id_factura_compra,numero,tercero,id_reversa)|json!({"id":id,"fecha":fecha,"importe":importe,"referencia":referencia,"id_factura_compra":id_factura_compra,"numero":numero,"tercero":tercero,"id_reversa":id_reversa})).collect()))
}

async fn guardar_pago_api(State(estado):State<Estado>,Path(id):Path<String>,Query(q):Query<HashMap<String,String>>,req:Request)->Response{
    let Some(id)=id_documento(&id)else{return StatusCode::NOT_FOUND.into_response()};
    let headers=req.headers().clone();let datos=match api::documento(req).await{Ok(datos)=>datos,Err(error)=>return error};
    api::ejecutar_con_requisitos(estado,headers,CUENTAS,Accion::Leer,vec!["proveedores:pagar"],vec![(MOVIMIENTOS,Accion::Escribir)],move|db,c|{
        let (hoy,periodo)=fecha(db)?;
        let seleccion=if datos["id_sucursal"].is_null(){json!(q.get("id_sucursal"))}else{datos["id_sucursal"].clone()};
        let ambito=Ambito{empresa:c.empresa,sucursal:c.sucursal(db,&seleccion)?,periodo};
        let (pago,nuevo)=operaciones::pagar_factura(db,&ambito,c.usuario,id,&hoy,&datos)?;
        let texto=db.sql("CHAR","TEXT");
        let (fecha,importe,referencia,reversion):(String,u64,Option<String>,Option<u64>)=db.exec_first(format!("SELECT CAST(p.fecha AS {texto}),p.importe,p.referencia,(SELECT r.id FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_sucursal=p.id_sucursal AND r.id_reversa_de=p.id LIMIT 1) FROM cb_operaciones p WHERE p.id_empresa=? AND p.id_sucursal=? AND p.id=?"),(c.empresa,ambito.sucursal,pago))?.ok_or(Error::Base)?;
        Ok((if nuevo{StatusCode::CREATED}else{StatusCode::OK},Json(json!({"message":"Pago registrado en Caja y bancos.","data":{"id":pago,"id_factura_compra":id,"fecha":fecha,"importe_centavos":importe,"referencia":referencia,"id_reversion":reversion}}))).into_response())
    }).await
}

fn contexto(db: &mut Conexion, sesion: &administracion::Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
        periodo: sesion.periodo(db)?,
    })
}

pub(in crate::modulos) fn facturas(db: &Conexion) -> String {
    facturas_filtradas(db, None)
}

fn facturas_filtradas(db: &Conexion, marcas: Option<&str>) -> String {
    let documentos = marcas.map(|m| format!("AND (d.id IN ({m}) OR d.id_documento_origen IN ({m}))")).unwrap_or_default();
    let egresos = marcas.map(|m| format!("AND p.id_factura_compra IN ({m})")).unwrap_or_default();
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let fin = db.sql(
        "DATE_ADD(cfg.corte, INTERVAL 29 HOUR)",
        "cfg.corte + INTERVAL '29 hours'",
    );
    let vence = db.sql(
        "DATE_ADD(d.fecha, INTERVAL COALESCE(CAST(NULLIF(JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.plazo_dias')),'null') AS SIGNED),0) DAY)",
        "d.fecha + COALESCE(NULLIF(d.datos_factura->>'plazo_dias','null')::integer,0)",
    );
    let dias = db.sql("DATEDIFF(cfg.corte,b.vence)", "cfg.corte - b.vence");
    format!("WITH cfg AS (
      SELECT CAST(? AS {entero}) empresa,CAST(? AS {entero}) sucursal,CAST(? AS DATE) corte,CAST(? AS {texto}) patron
    ), contabilizados AS (
      SELECT d.id,d.tipo,d.id_documento_origen,d.fecha,d.id_proveedor,d.numero,d.tercero,d.datos_factura,
        CAST(d.total AS {entero}) importe
      FROM com_documentos d CROSS JOIN cfg
      WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras'
        AND d.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones','notas-debito','notas-credito','retenciones') {documentos}
        AND d.fecha<=cfg.corte AND (d.anulado_at IS NULL OR d.anulado_at>={fin})
        AND EXISTS (SELECT 1 FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.id_origen=d.id
          AND a.origen='comercial.documento' AND a.fecha<=cfg.corte)
    ), ajustes AS (
      SELECT id_documento_origen factura,SUM(CASE WHEN tipo='notas-debito' THEN importe ELSE -importe END) total
      FROM contabilizados WHERE tipo IN ('notas-debito','notas-credito','retenciones') GROUP BY id_documento_origen
    ), pagos AS (
      SELECT p.id_factura_compra factura,SUM(p.importe) total
      FROM cb_operaciones p CROSS JOIN cfg
      WHERE p.id_empresa=cfg.empresa AND p.id_sucursal=cfg.sucursal AND p.tipo='egreso'
        AND p.fecha<=cfg.corte AND p.id_factura_compra IS NOT NULL AND p.id_reversa_de IS NULL {egresos}
        AND NOT EXISTS (SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_sucursal=p.id_sucursal
          AND r.id_reversa_de=p.id AND r.fecha<=cfg.corte)
      GROUP BY p.id_factura_compra
    ), base AS (
      SELECT d.id,d.id_proveedor,d.numero,d.tipo,d.fecha,{vence} vence,
        COALESCE(p.nombre,d.tercero) proveedor,d.importe,COALESCE(a.total,0) ajuste,COALESCE(o.total,0) pagado,
        d.importe+COALESCE(a.total,0)-COALESCE(o.total,0) saldo
      FROM contabilizados d CROSS JOIN cfg
      LEFT JOIN erp_proveedores p ON p.id_empresa=cfg.empresa AND p.id=d.id_proveedor
      LEFT JOIN ajustes a ON a.factura=d.id LEFT JOIN pagos o ON o.factura=d.id
      WHERE d.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones') AND (cfg.patron IS NULL OR LOWER(d.numero) LIKE cfg.patron ESCAPE '!'
        OR LOWER(d.tercero) LIKE cfg.patron ESCAPE '!' OR LOWER(p.nombre) LIKE cfg.patron ESCAPE '!'
        OR LOWER(p.identificacion) LIKE cfg.patron ESCAPE '!')
    ), saldos AS (SELECT b.*,{dias} dias FROM base b CROSS JOIN cfg) ")
}

pub(super) struct PagoCompra {
    pub proveedor: Option<u64>,
    pub vence: Option<String>,
    pub ajuste: Option<i64>,
    pub pagado: Option<i64>,
    pub saldo: Option<i64>,
    pub estado: (&'static str, &'static str),
    pub vencida: bool,
}

fn estado_pago(saldo: i64, pagado: i64) -> (&'static str, &'static str) {
    match saldo {
        ..0 => ("Saldo a favor", "text-bg-info"),
        0 if pagado > 0 => ("Pagada", "text-bg-success"),
        0 => ("Sin saldo pendiente", "text-bg-secondary"),
        _ if pagado > 0 => ("Pago parcial", "text-bg-primary"),
        _ => ("Pendiente", "text-bg-warning"),
    }
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn los_ajustes_no_equivalen_a_pagos() {
        for (saldo, pago, esperado) in [
            (10_000, 0, "Pendiente"), (6_500, 3_500, "Pago parcial"),
            (0, 10_000, "Pagada"), (0, 0, "Sin saldo pendiente"), (-100, 0, "Saldo a favor"),
        ] {
            assert_eq!(super::estado_pago(saldo, pago).0, esperado);
        }
    }
}

// El mismo corte y los mismos ajustes de la cartera, en una consulta por página.
pub(super) fn resumenes(db: &mut Conexion, ambito: &Ambito, corte: &str, ids: &[u64]) -> mysql::Result<BTreeMap<u64, PagoCompra>> {
    if ids.is_empty() { return Ok(BTreeMap::new()); }
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let marcas = vec!["?"; ids.len()].join(",");
    let mut params = vec![Value::from(ambito.empresa), ambito.sucursal.into(), corte.into(), Value::NULL];
    for _ in 0..4 {
        params.extend(ids.iter().copied().map(Value::from));
    }
    let consulta = facturas_filtradas(db, Some(&marcas));
    type Fila = (u64, Option<u64>, bool, bool, Option<String>, Option<i64>, Option<i64>, Option<i64>);
    let filas: Vec<Fila> = db.exec(format!("{consulta}
        SELECT d.id,p.id,d.anulado_at IS NOT NULL,d.fecha>cfg.corte,CAST(s.vence AS {texto}),
          CAST(s.ajuste AS {entero}),CAST(s.pagado AS {entero}),CAST(s.saldo AS {entero})
        FROM com_documentos d CROSS JOIN cfg LEFT JOIN saldos s ON s.id=d.id
        LEFT JOIN erp_proveedores p ON p.id=d.id_proveedor AND p.id_empresa=d.id_empresa AND p.deleted_at IS NULL
        WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.modulo='compras'
          AND d.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones') AND d.id IN ({marcas})"), Params::Positional(params))?;
    Ok(filas.into_iter().map(|(id, proveedor, anulada, futura, vence, ajuste, pagado, saldo)| {
        let estado = match (anulada, futura, saldo, pagado) {
            (true, ..) => ("Anulada", "text-bg-secondary"),
            (_, true, ..) => ("Fecha futura", "text-bg-secondary"),
            (_, _, Some(s), Some(p)) => estado_pago(s, p),
            _ => ("Sin contabilizar", "text-bg-secondary"),
        };
        let vencida = saldo.is_some_and(|s| s > 0) && vence.as_deref().is_some_and(|v| v < corte);
        (id, PagoCompra { proveedor, vence, ajuste, pagado, saldo, estado, vencida })
    }).collect())
}

pub(super) const COLUMNAS_PAGO: &str = r#"<th class="text-end">Pagado</th><th class="text-end">Saldo</th><th>Estado de pago</th>"#;

pub(super) fn celdas_pago(html: &mut String, pago: Option<&PagoCompra>) {
    if let Some(pago) = pago && let (Some(pagado), Some(saldo)) = (pago.pagado, pago.saldo) {
        celda_importe(html, pagado);
        write!(html, r#"<td class="text-end text-nowrap">{}"#, dinero(saldo)).unwrap();
        if let Some(ajuste) = pago.ajuste.filter(|v| *v != 0) {
            write!(html, r#"<small class="d-block text-body-secondary">Ajustes {}</small>"#, dinero(ajuste)).unwrap();
        }
        html.push_str("</td>");
    } else {
        html.push_str(r#"<td class="text-end">—</td><td class="text-end">—</td>"#);
    }
    if let Some(pago) = pago {
        celda_estado(html, pago.estado, pago.vencida);
    } else {
        html.push_str("<td>Sin información</td>");
    }
}

fn celda_estado(html: &mut String, (estado, clase): (&str, &str), vencida: bool) {
    write!(html, r#"<td><span class="badge rounded-pill {clase}">{estado}</span>"#).unwrap();
    if vencida { html.push_str(r#"<small class="d-block text-danger fw-semibold">Vencida</small>"#); }
    html.push_str("</td>");
}

pub(in crate::modulos) fn enlace_cuenta(html: &mut String, proveedor: Option<u64>, corte: Option<&str>) {
    if let Some(id) = proveedor {
        let filtro = corte.map(|c| format!("?corte={}", e(c))).unwrap_or_default();
        write!(html, r#"<a class="d-block small fw-normal" href="/proveedores/{id}/estado-de-cuenta{filtro}" data-workspace-link="proveedores.estado-cuenta.{id}" data-workspace-label="Estado de cuenta" data-workspace-forward><i class="bi bi-wallet2 me-1" aria-hidden="true"></i>Estado de cuenta</a>"#).unwrap();
    }
}

fn numero_compra(numero: &str) -> String {
    e(aitrol::fiscal::numero_de_compra(numero).as_deref().unwrap_or(numero))
}

// La reversión tiene otro responsable, fecha y asiento. Se conserva junto al egreso original.
pub(super) fn movimientos_pago(
    db: &mut Conexion, ambito: &Ambito, cuenta: &crate::modulos::panel::infraestructura::Cuenta,
    corte: &str, facturas: &[u64], en_modal: bool,
) -> mysql::Result<BTreeMap<u64, Vec<String>>> {
    let mut resultado = BTreeMap::<u64, Vec<String>>::new();
    if facturas.is_empty() || !cuenta.permiso(CUENTAS, "leer")
        || !cuenta.permiso("proveedores.documentos.comprobantes-de-pago", "leer") {
        return Ok(resultado);
    }
    let texto = db.sql("CHAR", "TEXT");
    let marcas = vec!["?"; facturas.len()].join(",");
    let mut params = vec![Value::from(corte), ambito.empresa.into(), ambito.sucursal.into(), corte.into(), corte.into()];
    params.extend(facturas.iter().copied().map(Value::from));
    type Fila = (u64, u64, u64, String, u64, String, Option<String>, Option<u64>, Option<u64>);
    let filas: Vec<Fila> = db.exec(format!(
        "SELECT p.id_factura_compra,p.id,m.id,CAST(m.fecha AS {texto}),m.importe,
          CASE WHEN m.id=p.id THEN COALESCE(m.referencia,'') ELSE m.concepto END,u.name,a.id,a.numero
         FROM cb_operaciones p JOIN cb_operaciones m ON m.id_empresa=p.id_empresa AND m.id_sucursal=p.id_sucursal
           AND (m.id=p.id OR m.id_reversa_de=p.id)
         LEFT JOIN users u ON u.id=m.id_usuario_creacion AND u.id_empresa=m.id_empresa
         LEFT JOIN co_asientos a ON a.id_empresa=m.id_empresa AND a.origen='tesoreria.operacion' AND a.id_origen=m.id AND a.fecha<=?
         WHERE p.id_empresa=? AND p.id_sucursal=? AND p.tipo='egreso' AND p.id_reversa_de IS NULL AND p.fecha<=? AND m.fecha<=?
           AND p.id_factura_compra IN ({marcas}) ORDER BY p.fecha DESC,p.id DESC,m.id"), Params::Positional(params))?;
    let apertura = if en_modal { "data-ajax-modal-page" } else { r#"data-ajax-open="Detalle del movimiento""# };
    for (factura, original, id, fecha, monto, referencia, responsable, asiento, numero) in filas {
        let pagos = resultado.entry(factura).or_default();
        if id == original { pagos.push(String::new()); }
        let Some(html) = pagos.last_mut() else { continue };
        let (tipo, clase) = if id == original { ("Pago", "") } else { ("Reversión", " text-danger") };
        write!(html, r#"<div class="border-top py-1{clase}"><strong>{tipo} #{id} · USD {}</strong> · {} · {}<span class="d-block">{}"#,
            dinero(monto as i64), e(&fecha), e(&referencia), e(responsable.as_deref().unwrap_or("Sin responsable registrado"))).unwrap();
        if cuenta.permiso(MOVIMIENTOS, "leer") {
            write!(html, r#" · <a href="/caja-bancos/movimientos/{id}" {apertura}>Ver movimiento</a>"#).unwrap();
        }
        if cuenta.permiso("contabilidad.asientos.index", "leer") {
            if let (Some(a), Some(n)) = (asiento, numero) {
                write!(html, r#" · <a href="/contabilidad/asientos/{a}" {apertura}>Asiento N.º {n}</a>"#).unwrap();
            } else {
                html.push_str(" · Sin asiento al corte");
            }
        }
        html.push_str("</span></div>");
    }
    Ok(resultado)
}

fn datos_proveedor(db: &mut Conexion, sesion: &administracion::Sesion, id: u64) -> Result<String, Error> {
    if !sesion.cuenta.permiso("proveedores.lista", "leer") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    db.exec_first("SELECT nombre FROM erp_proveedores WHERE id_empresa=? AND id=? AND deleted_at IS NULL", (sesion.empresa, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn pagina_valida(filtros: &HashMap<String, String>) -> Result<u64, Error> {
    filtros.get("page").map_or(Ok(1), |v| v.parse()).ok()
        .filter(|p| (1..=100_000).contains(p)).ok_or(Error::Campo("page", "Selecciona una página válida."))
}

async fn estado_de_cuenta(
    State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    administracion::ejecutar(estado, headers, Acceso::Operativo(CUENTAS, "leer"), false, move |db, sesion| {
        let proveedor = datos_proveedor(db, &sesion, id)?;
        let ambito = contexto(db, &sesion)?;
        let (hoy, _) = fecha(db)?;
        let corte = filtros.get("corte").filter(|v| !v.is_empty()).map_or(hoy.as_str(), String::as_str);
        if !super::http::fecha_valida(corte) || corte > hoy.as_str() {
            return Err(Error::Campo("corte", "Selecciona una fecha de corte hasta hoy."));
        }
        let pagina = pagina_valida(&filtros)?;
        let entero = db.sql("SIGNED", "BIGINT");
        let texto = db.sql("CHAR", "TEXT");
        let consulta = format!("{} , del_proveedor AS (SELECT * FROM saldos WHERE id_proveedor=?)", facturas(db));
        let params = (ambito.empresa, ambito.sucursal, corte, None::<&str>, id);
        let pendientes = match filtros.get("pendientes").map(String::as_str) {
            None | Some("0") => false,
            Some("1") => true,
            _ => return Err(Error::Campo("pendientes", "Selecciona todas las facturas o solo las que tienen deuda.")),
        };
        let (contar, filtro, seleccion) = if pendientes {
            ("COUNT(CASE WHEN saldo>0 THEN 1 END)", "WHERE saldo>0 ORDER BY vence,", " selected")
        } else {
            ("COUNT(*)", "ORDER BY", "")
        };
        let (total, saldo, vencido, pagado, credito): (u64,i64,i64,i64,i64) = db.exec_first(format!("{consulta}
            SELECT {contar}, CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}),
            CAST(COALESCE(SUM(CASE WHEN dias>0 THEN GREATEST(saldo,0) ELSE 0 END),0) AS {entero}),
            CAST(COALESCE(SUM(pagado),0) AS {entero}),CAST(COALESCE(SUM(GREATEST(-saldo,0)),0) AS {entero}) FROM del_proveedor"), params)?.ok_or(Error::Base)?;
        let filas: Vec<(u64,String,String,String,String,i64,i64,i64,i64)> = db.exec(format!("{consulta}
            SELECT id,numero,tipo,CAST(fecha AS {texto}),CAST(vence AS {texto}),importe,CAST(ajuste AS {entero}),
            CAST(pagado AS {entero}),CAST(saldo AS {entero}) FROM del_proveedor {filtro} fecha DESC,id DESC LIMIT {POR_PAGINA} OFFSET ?"),
            (ambito.empresa, ambito.sucursal, corte, None::<String>, id, (pagina-1)*POR_PAGINA))?;
        let puede_ver_compras = sesion.cuenta.permiso(COMPRAS, "leer");
        let ids: Vec<_> = filas.iter().map(|f| f.0).collect();
        let abonos = movimientos_pago(db, &ambito, &sesion.cuenta, corte, &ids, false)?;
        let puede_pagar = corte == hoy && sesion.cuenta.permiso(MOVIMIENTOS, "escribir");
        let ruta = format!("/proveedores/{id}/estado-de-cuenta");
        let mut html = encabezado("Estado de cuenta del proveedor", "bi-wallet2");
        let compras = if puede_ver_compras { format!(r#"<a class="btn btn-outline-primary" href="/proveedores/{id}/compras">Ver compras del proveedor</a>"#) } else { String::new() };
        write!(html, r#"<section class="card" data-ajax-list><div class="card-body"><div class="d-flex flex-wrap gap-2 justify-content-between align-items-center mb-3">
            <div><h2 class="h5 mb-1">{}</h2><p class="small text-body-secondary mb-0">Facturas contabilizadas de la sucursal activa</p></div><div class="d-flex flex-wrap gap-2">{compras}
            <a class="btn btn-outline-secondary" href="/proveedores">Proveedores</a></div></div>
            <form class="row g-2 align-items-end mb-3" method="get" action="{ruta}" data-ajax-search>{}
            <div class="col-sm-auto"><label for="cuenta-pendientes" class="form-label">Facturas</label>
            <select class="form-select" id="cuenta-pendientes" name="pendientes"><option value="0">Todas</option>
            <option value="1"{seleccion}>Solo con deuda</option></select></div>
            <div class="col-sm-auto"><button class="btn btn-outline-primary">Consultar</button></div></form>
            <div class="row g-2">"#, e(&proveedor), campo_corte(corte, &hoy)).unwrap();
        for (titulo, importe) in [("Pendiente", saldo), ("De lo pendiente, vencido", vencido), ("Pagado", pagado), ("A favor de la empresa", credito)] {
            write!(html, r#"<div class="col-sm-6 col-xl-3"><div class="border rounded p-3"><span class="text-body-secondary small">{titulo}</span><strong class="d-block">USD {}</strong></div></div>"#, dinero(importe)).unwrap();
        }
        html.push_str("</div>");
        if puede_ver_compras {
            let fin = db.sql("DATE_ADD(cfg.corte, INTERVAL 29 HOUR)", "cfg.corte + INTERVAL '29 hours'");
            let (cantidad, bruto): (u64, i64) = db.exec_first(format!("{}
                SELECT COUNT(*),CAST(COALESCE(SUM(d.total),0) AS {entero}) FROM com_documentos d CROSS JOIN cfg
                WHERE d.id_empresa=cfg.empresa AND d.id_sucursal=cfg.sucursal AND d.id_proveedor=?
                AND d.modulo='compras' AND d.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones') AND d.fecha<=cfg.corte
                AND (d.anulado_at IS NULL OR d.anulado_at>={fin})
                AND NOT EXISTS (SELECT 1 FROM contabilizados c WHERE c.id=d.id)", facturas(db)), params)?.ok_or(Error::Base)?;
            if cantidad > 0 {
                write!(html, r#"<p class="alert alert-warning mt-3 mb-0">Compras sin contabilizar al corte: {cantidad} por USD {}. Se excluyen de los saldos.</p>"#, dinero(bruto)).unwrap();
            }
        }
        write!(html, r#"</div><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
            <th>Factura</th><th>Emisión</th><th>Vencimiento</th><th class="text-end">Facturado</th><th class="text-end">Ajustes y retenciones</th>{COLUMNAS_PAGO}<th>Acciones</th></tr></thead><tbody>"#).unwrap();
        for (factura, numero, tipo, emision, vence, importe, ajuste, abono, saldo) in &filas {
            write!(html, "<tr><th scope=\"row\">{}", numero_compra(numero)).unwrap();
            if let Some(pagos) = abonos.get(factura) {
                write!(html, r#"<details class="small fw-normal mt-1"><summary class="text-primary">Ver pagos ({})</summary>{}</details>"#, pagos.len(), pagos.concat()).unwrap();
            }
            write!(html, "</th><td>{}</td><td>{}</td>", e(emision), e(vence)).unwrap();
            for valor in [importe, ajuste, abono, saldo] { celda_importe(&mut html, *valor); }
            celda_estado(&mut html, estado_pago(*saldo, *abono), *saldo > 0 && vence.as_str() < corte);
            html.push_str(r#"<td><div class="d-flex flex-wrap gap-1">"#);
            if tipo=="liquidaciones" && sesion.cuenta.permiso("proveedores.documentos.liquidaciones-de-compra","leer") {
                write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/proveedores/documentos/liquidaciones-de-compra/{factura}">Ver liquidación</a>"#).unwrap();
            } else if tipo!="liquidaciones" && puede_ver_compras && emision.starts_with(&ambito.periodo.to_string()) {
                if numero.starts_with("SALDO-") || numero.starts_with("IMP-") {
                    write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/compras/importaciones/documento/{factura}">Ver documento</a>"#).unwrap();
                } else {
                    enlace_compra(&mut html, *factura);
                    write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="/compras/documentos/{factura}/trazabilidad" data-ajax-open="Trazabilidad de la compra">Trazabilidad</a>"#).unwrap();
                }
            }
            if puede_pagar && *saldo > 0 {
                write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="/proveedores/pagos/{factura}/crear" data-ajax-open="Registrar pago" data-ajax-icono="bi-cash-stack">Registrar pago</a>"#).unwrap();
            }
            html.push_str("</div></td></tr>");
        }
        if filas.is_empty() {
            sin_filas(&mut html, 9, if pendientes { "No hay deudas pendientes al corte." } else { "Sin facturas contabilizadas para este proveedor y corte." });
        }
        pie(&mut html, &ruta, corte, "", pagina, total, filas.len(), pendientes);
        sesion.pagina(db, "Estado de cuenta del proveedor", CUENTAS, &html)
    }).await
}

fn enlace_compra(html: &mut String, id: u64) {
    write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="/compras/documentos/{id}" data-ajax-open="Detalle de compra">Ver compra</a>"#).unwrap();
}

async fn compras_proveedor(
    State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<String>, Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let Some(id) = id_documento(&id) else { return StatusCode::NOT_FOUND.into_response(); };
    administracion::ejecutar(estado, headers, Acceso::Operativo(COMPRAS, "leer"), false, move |db, sesion| {
        let proveedor = datos_proveedor(db, &sesion, id)?;
        let ambito = contexto(db, &sesion)?;
        let pagina = pagina_valida(&filtros)?;
        let texto = db.sql("CHAR", "TEXT");
        let base = "FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_proveedor=? AND modulo='compras'
            AND tipo IN ('documentos','liquidaciones') AND fecha>=? AND fecha<=?";
        let desde = format!("{}-01-01", ambito.periodo);
        let hasta = format!("{}-12-31", ambito.periodo);
        let total: u64 = db.exec_first(format!("SELECT COUNT(*) {base}"), (ambito.empresa,ambito.sucursal,id,&desde,&hasta))?.unwrap_or(0);
        let filas: Vec<(u64,String,String,String,u64,bool)> = db.exec(format!("SELECT id,numero,tipo,CAST(fecha AS {texto}),total,anulado_at IS NOT NULL
            {base} ORDER BY fecha DESC,id DESC LIMIT {POR_PAGINA} OFFSET ?"),
            (ambito.empresa,ambito.sucursal,id,&desde,&hasta,(pagina-1)*POR_PAGINA))?;
        let mut html = encabezado("Compras del proveedor", "bi-bag-check");
        let ver_pagos = sesion.cuenta.permiso(CUENTAS, "leer");
        let pagos = if ver_pagos {
            let ids: Vec<_> = filas.iter().map(|f| f.0).collect();
            let (hoy, _) = fecha(db)?;
            resumenes(db, &ambito, &hoy, &ids)?
        } else { BTreeMap::new() };
        let columnas = if ver_pagos { COLUMNAS_PAGO } else { "" };
        let estado_cuenta = if ver_pagos {
            format!(r#"<a class="btn btn-outline-primary" href="/proveedores/{id}/estado-de-cuenta">Estado de cuenta</a>"#)
        } else { String::new() };
        write!(html, r#"<section class="card" data-ajax-list><div class="card-body d-flex flex-wrap gap-2 justify-content-between align-items-center"><div>
            <h2 class="h5 mb-1">{}</h2><p class="small text-body-secondary mb-0">Sucursal activa · Período {}</p></div>
            <div class="d-flex flex-wrap gap-2">{estado_cuenta}<a class="btn btn-outline-secondary" href="/proveedores">Proveedores</a></div></div>
            <div class="table-responsive"><table class="table align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
            <th>Factura</th><th>Fecha</th><th>Estado</th><th class="text-end">Total (USD)</th>{columnas}<th>Acciones</th></tr></thead><tbody>"#, e(&proveedor), ambito.periodo).unwrap();
        for (factura,numero,tipo,fecha,total,anulada) in &filas {
            let estado = if *anulada { "Anulada" } else { "Vigente" };
            write!(html, r#"<tr><th scope="row">{}</th><td>{}</td><td>{estado}</td><td class="text-end">{}</td>"#,
                numero_compra(numero), e(fecha), super::http::moneda(*total)).unwrap();
            if ver_pagos { celdas_pago(&mut html, pagos.get(factura)); }
            html.push_str("<td>");
            if tipo=="liquidaciones" {
                if sesion.cuenta.permiso("proveedores.documentos.liquidaciones-de-compra","leer") {write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/proveedores/documentos/liquidaciones-de-compra/{factura}">Ver liquidación</a>"#).unwrap();}
            } else {
                enlace_compra(&mut html, *factura);
            }
            html.push_str("</td></tr>");
        }
        if filas.is_empty() { sin_filas(&mut html, if ver_pagos { 8 } else { 5 }, "Sin compras registradas para este proveedor en la sucursal y período activos."); }
        let nav = paginacion_tabla(pagina,total,POR_PAGINA,filas.len(), |p| format!("/proveedores/{id}/compras?page={p}"));
        write!(html, r#"</tbody></table></div><div class="card-footer">{nav}</div></section></div></div>"#).unwrap();
        sesion.pagina(db, "Compras del proveedor", COMPRAS, &html)
    }).await
}

pub(in crate::modulos) fn saldo_pendiente(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    corte: &str,
) -> mysql::Result<i64> {
    let entero = db.sql("SIGNED", "BIGINT");
    let consulta = facturas(db);
    Ok(db
        .exec_first(
            format!(
                "{consulta}SELECT CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}) FROM saldos"
            ),
            (empresa, sucursal, corte, None::<String>),
        )?
        .unwrap_or(0))
}

pub(super) struct Factura {
    pub(super) numero: String,
    proveedor: String,
    pub(super) fecha: String,
    pub(super) saldo: i64,
}

pub(super) fn factura(
    db: &mut Conexion,
    ambito: &Ambito,
    id: u64,
    corte: &str,
) -> Result<Factura, Error> {
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let consulta = facturas(db);
    let fila: Option<(String, String, String, i64)> = db.exec_first(
        format!("{consulta} SELECT numero,proveedor,CAST(fecha AS {texto}),CAST(saldo AS {entero}) FROM saldos WHERE id=?"),
        (ambito.empresa, ambito.sucursal, corte, None::<String>, id),
    )?;
    fila.map(|(numero, proveedor, fecha, saldo)| Factura {
        numero,
        proveedor,
        fecha,
        saldo,
    })
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn reporte(
    estado: Estado,
    headers: HeaderMap,
    (permiso, ruta, titulo, vista): (&'static str, &'static str, &'static str, Vista),
    filtros: HashMap<String, String>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(permiso, "leer"),
        false,
        move |db, sesion| {
            let ambito = contexto(db, &sesion)?;
            let (hoy, _) = fecha(db)?;
            let corte = filtros
                .get("corte")
                .filter(|v| !v.is_empty())
                .map_or(hoy.as_str(), String::as_str);
            if !super::http::fecha_valida(corte) || corte > hoy.as_str() {
                return Err(Error::Campo(
                    "corte",
                    "Selecciona una fecha de corte hasta hoy.",
                ));
            }
            let pagina: u64 = filtros
                .get("page")
                .map_or(Ok(1), |v| v.parse())
                .ok()
                .filter(|p| (1..=100_000).contains(p))
                .ok_or(Error::Campo("page", "Selecciona una página válida."))?;
            let q = filtros.get("q").map_or("", |v| v.trim());
            if q.chars().count() > 160 {
                return Err(Error::Campo(
                    "q",
                    "La búsqueda admite hasta 160 caracteres.",
                ));
            }
            let puede_pagar = corte == hoy
                && sesion.cuenta.permiso(CUENTAS, "leer")
                && sesion.cuenta.permiso(MOVIMIENTOS, "escribir");
            let contenido = if matches!(vista, Vista::Comprobantes) {
                comprobantes(db, &ambito, (ruta, titulo), corte, &hoy, pagina)?
            } else {
                listado(
                    db,
                    &ambito,
                    (ruta, titulo, vista),
                    corte,
                    &hoy,
                    q,
                    pagina,
                    puede_pagar,
                    sesion.cuenta.permiso(CUENTAS, "leer") && sesion.cuenta.permiso("proveedores.lista", "leer"),
                )?
            };
            sesion.pagina(db, titulo, permiso, &contenido)
        },
    )
    .await
}

fn listado(
    db: &mut Conexion,
    ambito: &Ambito,
    (ruta, titulo, vista): (&str, &str, Vista),
    corte: &str,
    hoy: &str,
    q: &str,
    pagina: u64,
    puede_pagar: bool,
    ver_cuenta: bool,
) -> Result<String, Error> {
    let agrupado = matches!(vista, Vista::Saldos | Vista::Edad);
    let edad = matches!(vista, Vista::Edad);
    let vencido = if matches!(vista, Vista::Vencidos) {
        "WHERE dias>0"
    } else {
        ""
    };
    let entero = db.sql("SIGNED", "BIGINT");
    let texto = db.sql("CHAR", "TEXT");
    let consulta = format!(
        "{} , filas AS (SELECT * FROM saldos {vencido})",
        facturas(db)
    );
    let patron = (!q.is_empty()).then(|| selectores::patron(q));
    let params = (ambito.empresa, ambito.sucursal, corte, patron.as_deref());
    let (pendiente, mora, a_favor): (i64,i64,i64) = db.exec_first(format!("{consulta} SELECT
       CAST(COALESCE(SUM(GREATEST(saldo,0)),0) AS {entero}),CAST(COALESCE(SUM(CASE WHEN dias>0 THEN GREATEST(saldo,0) ELSE 0 END),0) AS {entero}),
       CAST(COALESCE(SUM(GREATEST(-saldo,0)),0) AS {entero}) FROM filas"), params)?.ok_or(Error::Base)?;
    let mut html = encabezado(titulo, "bi-receipt");
    write!(html, r#"<section class="card" data-ajax-list><div class="card-body"><form method="get" action="{ruta}" data-ajax-search class="row g-3 align-items-end mb-3">
      <div class="col-sm"><label for="proveedor-cartera-busqueda" class="form-label">Proveedor o factura</label>
      <input id="proveedor-cartera-busqueda" class="form-control" name="q" type="search" value="{}" maxlength="160"></div>
      {}<div class="col-sm-auto"><button class="btn btn-outline-primary">Consultar</button></div></form>
      <p class="mb-0">Pendiente <strong>USD {}</strong><span class="ms-3">Vencido <strong>USD {}</strong></span>"#,
      e(q), campo_corte(corte,hoy), dinero(pendiente), dinero(mora)).unwrap();
    if a_favor > 0 {
        write!(
            html,
            r#"<span class="ms-3">A favor de la empresa <strong>USD {}</strong></span>"#,
            dinero(a_favor)
        )
        .unwrap();
    }
    html.push_str(r#"</p></div><div class="table-responsive"><table class="table align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th scope="col">Proveedor</th>"#);
    if !agrupado {
        html.push_str("<th scope=\"col\">Factura</th><th scope=\"col\">Vencimiento</th>");
    }
    if edad {
        for tramo in [
            "Por vencer",
            "1–30 días",
            "31–60 días",
            "61–90 días",
            "Más de 90 días",
        ] {
            write!(html, r#"<th scope="col" class="text-end">{tramo}</th>"#).unwrap();
        }
    }
    html.push_str(r#"<th scope="col" class="text-end">Pendiente (USD)</th>"#);
    if !agrupado {
        html.push_str(r#"<th scope="col"><span class="visually-hidden">Acciones</span></th>"#);
    }
    html.push_str("</tr></thead><tbody>");
    let salto = (pagina - 1) * POR_PAGINA;
    let (empresa, sucursal, corte_sql, patron_sql) = params;
    let (total, cantidad) = if agrupado {
        let total = db.exec_first(format!("{consulta} SELECT COUNT(*) FROM (SELECT id_proveedor,proveedor FROM filas WHERE saldo>0 GROUP BY id_proveedor,proveedor) g"),params)?.unwrap_or(0);
        let sumas = [
            "dias<=0",
            "dias BETWEEN 1 AND 30",
            "dias BETWEEN 31 AND 60",
            "dias BETWEEN 61 AND 90",
            "dias>90",
        ]
        .map(|p| format!("CAST(SUM(CASE WHEN {p} THEN saldo ELSE 0 END) AS {entero})"));
        let filas: Vec<(Option<u64>, String, i64, i64, i64, i64, i64, i64)> = db.exec(
            format!(
                "{consulta} SELECT id_proveedor,proveedor,
           CAST(SUM(saldo) AS {entero}),{} FROM filas WHERE saldo>0 GROUP BY id_proveedor,proveedor
           ORDER BY SUM(saldo) DESC,proveedor,id_proveedor LIMIT {POR_PAGINA} OFFSET ?",
                sumas.join(",")
            ),
            (empresa, sucursal, corte_sql, patron_sql, salto),
        )?;
        for (id_proveedor, proveedor, saldo, a, b, c, d, e1) in &filas {
            write!(html, "<tr><th scope=\"row\">{}", e(proveedor)).unwrap();
            if ver_cuenta { enlace_cuenta(&mut html, *id_proveedor, Some(corte)); }
            html.push_str("</th>");
            if edad {
                for importe in [a, b, c, d, e1] {
                    celda_importe(&mut html, *importe);
                }
            }
            celda_importe(&mut html, *saldo);
            html.push_str("</tr>");
        }
        (total, filas.len())
    } else {
        let total = db
            .exec_first(
                format!("{consulta} SELECT COUNT(*) FROM filas WHERE saldo>0"),
                params,
            )?
            .unwrap_or(0);
        let filas: Vec<(u64,Option<u64>,String,String,String,i64)> = db.exec(format!("{consulta} SELECT id,id_proveedor,proveedor,numero,CAST(vence AS {texto}),
           CAST(saldo AS {entero}) FROM filas WHERE saldo>0 ORDER BY vence,id LIMIT {POR_PAGINA} OFFSET ?"),
           (empresa,sucursal,corte_sql,patron_sql,salto))?;
        for (id, id_proveedor, proveedor, numero, vence, saldo) in &filas {
            write!(html, "<tr><th scope=\"row\">{}", e(proveedor)).unwrap();
            if ver_cuenta { enlace_cuenta(&mut html, *id_proveedor, Some(corte)); }
            write!(
                html,
                "</th><td>{}</td><td>{}</td>",
                numero_compra(numero),
                e(vence)
            )
            .unwrap();
            celda_importe(&mut html, *saldo);
            let pagar = if puede_pagar {
                format!(
                    r#"<a class="btn btn-sm btn-outline-primary" href="/proveedores/pagos/{id}/crear" data-ajax-open="Registrar pago" data-ajax-icono="bi-cash-stack">Registrar pago</a>"#
                )
            } else {
                String::new()
            };
            write!(html, r#"<td class="text-end">{pagar}</td></tr>"#).unwrap();
        }
        (total, filas.len())
    };
    if cantidad == 0 {
        sin_filas(
            &mut html,
            if edad {
                7
            } else if agrupado {
                2
            } else {
                5
            },
            "No hay facturas pendientes para esta consulta.",
        );
    }
    pie(&mut html, ruta, corte, q, pagina, total, cantidad, false);
    Ok(html)
}

fn comprobantes(
    db: &mut Conexion,
    ambito: &Ambito,
    (ruta, titulo): (&str, &str),
    corte: &str,
    hoy: &str,
    pagina: u64,
) -> Result<String, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let base = "FROM cb_operaciones p JOIN com_documentos c ON c.id_empresa=p.id_empresa AND c.id_sucursal=p.id_sucursal
        AND c.id=p.id_factura_compra AND c.modulo='compras' AND c.tipo IN ('documentos','saldos-iniciales','facturas-importacion','liquidaciones')
        WHERE p.id_empresa=? AND p.id_sucursal=? AND p.tipo='egreso' AND p.fecha<=? AND p.id_reversa_de IS NULL";
    let total = db
        .exec_first(
            format!("SELECT COUNT(*) {base}"),
            (ambito.empresa, ambito.sucursal, corte),
        )?
        .unwrap_or(0);
    let filas: Vec<(String,String,String,String,u64,bool)> = db.exec(format!("SELECT CAST(p.fecha AS {texto}),c.tercero,c.numero,
        COALESCE(p.referencia,''),p.importe,EXISTS (SELECT 1 FROM cb_operaciones r
          WHERE r.id_empresa=p.id_empresa AND r.id_sucursal=p.id_sucursal AND r.id_reversa_de=p.id AND r.fecha<=?)
        {base} ORDER BY p.fecha DESC,p.id DESC LIMIT {POR_PAGINA} OFFSET ?"),
        (corte,ambito.empresa,ambito.sucursal,corte,(pagina-1)*POR_PAGINA))?;
    let mut html = encabezado(titulo, "bi-receipt-cutoff");
    write!(html,r#"<section class="card" data-ajax-list><div class="card-body"><form method="get" action="{ruta}" class="row g-2 align-items-end" data-ajax-search>
      {}<div class="col-sm-auto"><button class="btn btn-outline-primary">Consultar</button></div></form></div>
      <div class="table-responsive"><table class="table align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th scope="col">Fecha</th>
      <th scope="col">Proveedor</th><th scope="col">Factura</th><th scope="col">Referencia</th><th scope="col" class="text-end">Importe (USD)</th><th scope="col">Estado</th></tr></thead><tbody>"#,campo_corte(corte,hoy)).unwrap();
    for (fecha, proveedor, numero, referencia, importe, revertido) in &filas {
        write!(html,r#"<tr><td>{}</td><th scope="row">{}</th><td>{}</td><td>{}</td><td class="text-end">{}</td><td>{}</td></tr>"#,
            e(fecha),e(proveedor),numero_compra(numero),e(referencia),super::http::moneda(*importe), if *revertido {"Revertido"} else {"Registrado"}).unwrap();
    }
    if filas.is_empty() {
        write!(
            html,
            r#"<tr><td colspan="6">{}</td></tr>"#,
            super::vista::documentos_vacios("bi-receipt-cutoff", corte != hoy)
        )
        .unwrap();
    }
    pie(&mut html, ruta, corte, "", pagina, total, filas.len(), false);
    Ok(html)
}

fn campo_corte(corte: &str, hoy: &str) -> String {
    format!(
        r#"<div class="col-sm-auto"><label for="proveedor-cartera-corte" class="form-label">Corte</label>
      <input id="proveedor-cartera-corte" class="form-control" name="corte" type="date" value="{}" max="{}"></div>"#,
        e(corte),
        e(hoy)
    )
}

fn encabezado(titulo: &str, icono: &str) -> String {
    format!(
        r#"<div class="app-content-header"><div class="container-fluid"><div class="d-flex gap-3 align-items-center">
      <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span><div><h1 class="fs-3 mb-0">{titulo}</h1>
      <p class="text-body-secondary mb-0">Proveedores</p></div></div></div></div><div class="app-content"><div class="container-fluid">"#
    )
}

pub(super) fn dinero(valor: i64) -> String {
    let monto = super::http::moneda(valor.unsigned_abs());
    if valor < 0 {
        format!("-{monto}")
    } else {
        monto
    }
}

fn celda_importe(html: &mut String, importe: i64) {
    write!(html, r#"<td class="text-end">{}</td>"#, dinero(importe)).unwrap();
}

fn sin_filas(html: &mut String, n: u8, texto: &str) {
    write!(
        html,
        r#"<tr><td colspan="{n}" class="text-center text-body-secondary py-4">{texto}</td></tr>"#
    )
    .unwrap();
}

fn pie(
    html: &mut String,
    ruta: &str,
    corte: &str,
    q: &str,
    pagina: u64,
    total: u64,
    cantidad: usize,
    pendientes: bool,
) {
    let q = super::codificar_busqueda(q);
    let filtro = if pendientes { "&amp;pendientes=1" } else { "" };
    let paginacion = paginacion_tabla(pagina, total, POR_PAGINA, cantidad, |p| {
        format!("{ruta}?corte={corte}&amp;q={q}{filtro}&amp;page={p}")
    });
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{paginacion}</div></section></div></div>"#
    )
    .unwrap();
}

async fn formulario_pago(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CUENTAS,"leer"),false,move |db,sesion| {
        if !sesion.cuenta.permiso(MOVIMIENTOS,"escribir") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let ambito = contexto(db,&sesion)?;
        let (hoy,_) = fecha(db)?;
        let factura = factura(db,&ambito,id,&hoy)?;
        let titulo = "Registrar pago a proveedor";
        let clave = cobro::clave_nueva().map_err(compatibilidad)?;
        let saldo = dinero(factura.saldo.max(0));
        let mut html = encabezado(titulo,"bi-cash-stack");
        write!(html,r#"<form method="post" action="/proveedores/pagos/{id}" class="card" data-ajax-form data-ajax-urlencoded>
          <input type="hidden" name="clave_operacion" value="{clave}"><div class="card-body"><p>{} · {}</p><p>Saldo por pagar <strong>USD {saldo}</strong></p>"#,
          e(&factura.proveedor),numero_compra(&factura.numero)).unwrap();
        let confirmar = if factura.saldo > 0 {
            write!(html,r#"<div class="row g-3"><div class="col-md-6"><label for="pago-cuenta" class="form-label">Medio de pago</label>
              <select id="pago-cuenta" name="id_cuenta" class="form-select" data-select2-url="/caja-bancos/movimientos/opciones/pagos?moneda=USD" data-select2-min="0" required><option value="">Seleccionar cuenta o tarjeta</option></select></div>
              <div class="col-md-6"><label for="pago-fecha" class="form-label">Fecha</label><input id="pago-fecha" name="fecha" type="date" class="form-control" min="{}" max="{hoy}" value="{hoy}" required></div>
              <div class="col-md-6"><label for="pago-importe" class="form-label">Importe (USD)</label><input id="pago-importe" name="importe" type="number" min="0.01" step="0.01" max="{saldo}" class="form-control" required></div>
              <div class="col-md-6"><label for="pago-referencia" class="form-label">Referencia</label><input id="pago-referencia" name="referencia" class="form-control" maxlength="120" required></div></div>"#,e(&factura.fecha)).unwrap();
            r#"<button type="submit" class="btn btn-primary">Confirmar pago</button>"#
        } else { "" };
        write!(html,r#"</div><div class="card-footer d-flex justify-content-end gap-2"><a class="btn btn-outline-secondary" href="{CARTERA}" data-ajax-close>Volver a cartera</a>{confirmar}</div></form></div></div>"#).unwrap();
        sesion.pagina(db,titulo,CUENTAS,&html)
    }).await
}

async fn guardar_pago(
    State(estado): State<Estado>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = req.headers().clone();
    let datos = match administracion::datos(req).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(CUENTAS,"leer"),true,move |db,sesion| {
        if !sesion.cuenta.permiso(MOVIMIENTOS,"escribir") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let ambito = contexto(db,&sesion)?;
        let (hoy,_) = fecha(db)?;
        let (pago,nuevo) = operaciones::pagar_factura(db,&ambito,sesion.cuenta.usuario.id,id,&hoy,&datos)?;
        if !sesion.json { return Ok(Redirect::to(CARTERA).into_response()); }
        let estado = if nuevo { StatusCode::CREATED } else { StatusCode::OK };
        Ok((estado,Json(json!({"message":"Pago registrado en Caja y bancos.","data":{"id":pago,"id_factura_compra":id}}))).into_response())
    }).await
}
