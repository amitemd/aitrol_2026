use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value};
use serde_json::json;

use super::{
    dominio::{Ambito, Filtros, Registro, Repositorio},
    http,
    mysql::DocumentosSql,
    vista,
};
use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error, Sesion},
    modulos::contabilidad::api::{self, Accion},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[derive(Clone, Copy)]
enum Modulo {
    Ventas,
    Compras,
}

impl Modulo {
    fn datos(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Ventas => (
                "ventas",
                "Ventas",
                "ventas.anulaciones.index",
                "ventas.reportes.index",
            ),
            Self::Compras => (
                "compras",
                "Compras",
                "compras.anulaciones.index",
                "compras.reportes.index",
            ),
        }
    }
    fn registro(self, tipo: &str) -> Option<Registro> {
        match (self, tipo) {
            (Self::Ventas, "documentos") => Some(Registro::Venta),
            (Self::Ventas, "cotizaciones") => Some(Registro::CotizacionVenta),
            (Self::Ventas, "notas-credito") => Some(Registro::NotaCreditoVenta),
            (Self::Ventas, "notas-debito") => Some(Registro::NotaDebitoVenta),
            (Self::Ventas, "retenciones") => Some(Registro::RetencionVenta),
            (Self::Compras, "documentos") => Some(Registro::Compra),
            (Self::Compras, "ordenes-compra") => Some(Registro::OrdenCompra),
            (Self::Compras, "notas-credito") => Some(Registro::NotaCreditoCompra),
            (Self::Compras, "notas-debito") => Some(Registro::NotaDebitoCompra),
            (Self::Compras, "retenciones") => Some(Registro::RetencionCompra),
            _ => None,
        }
    }
    fn tipo(self, tipo: &str) -> &str {
        match (self, tipo) {
            (Self::Ventas, "documentos") => "Lista de ventas",
            (Self::Compras, "documentos") => "Lista de compras",
            (Self::Compras, "liquidaciones") => "Liquidaciones de compra",
            (_, "cotizaciones") => "Cotizaciones",
            (_, "ordenes-compra") => "Órdenes de compra",
            (_, "notas-credito") => "Notas de crédito",
            (_, "notas-debito") => "Notas de débito",
            (_, "retenciones") => "Retenciones",
            _ => "Otros documentos",
        }
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/ventas/anulaciones",
            get(|s, h, q| listado(s, h, q, Modulo::Ventas)),
        )
        .route(
            "/compras/anulaciones",
            get(|s, h, q| listado(s, h, q, Modulo::Compras)),
        )
        .route(
            "/ventas/anulaciones/{registro}",
            get(|s, h, id| detalle(s, h, id, Modulo::Ventas)),
        )
        .route(
            "/compras/anulaciones/{registro}",
            get(|s, h, id| detalle(s, h, id, Modulo::Compras)),
        )
        .route(
            "/ventas/reportes",
            get(|s, h, q| reporte(s, h, q, Modulo::Ventas, false)),
        )
        .route(
            "/compras/reportes",
            get(|s, h, q| reporte(s, h, q, Modulo::Compras, false)),
        )
        .route(
            "/ventas/reportes/exportar",
            get(|s, h, q| reporte(s, h, q, Modulo::Ventas, true)),
        )
        .route(
            "/compras/reportes/exportar",
            get(|s, h, q| reporte(s, h, q, Modulo::Compras, true)),
        )
        .route(
            "/compras/reportes/pendientes",
            get(super::compras_pendientes::pagina),
        )
        .route("/api/v1/compras/reportes",get(|s,h,q| api_reporte(s,h,q,Modulo::Compras,false)))
        .route("/api/v1/compras/reportes/exportar",get(|s,h,q| api_reporte(s,h,q,Modulo::Compras,true)))
        .route("/api/v1/ventas/reportes",get(|s,h,q| api_reporte(s,h,q,Modulo::Ventas,false)))
        .route("/api/v1/ventas/reportes/exportar",get(|s,h,q| api_reporte(s,h,q,Modulo::Ventas,true)))
        .route("/api/v1/compras/reportes/pendientes",get(super::compras_pendientes::api_pagina))
}

fn ambito(db: &mut Conexion, sesion: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: sesion.empresa,
        sucursal: sesion.sucursal()?,
        periodo: sesion.periodo(db)?,
    })
}

fn filtros(q: &HashMap<String, String>) -> Result<Filtros<'_>, Error> {
    http::filtros(q)
        .filter(|f| f.q.chars().count() <= 120 && f.pagina <= 100_000)
        .ok_or(Error::Campo(
            "filtros",
            "Revisa la búsqueda y el rango de fechas.",
        ))
}

fn condicion(modulo: &str, a: &Ambito, f: &Filtros<'_>, por_periodo: bool) -> (String, Vec<Value>) {
    let mut sql = String::from(
        "FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo=? AND tipo <> 'recepciones'",
    );
    let mut p = vec![a.empresa.into(), a.sucursal.into(), modulo.into()];
    if por_periodo {
        sql.push_str(" AND fecha BETWEEN ? AND ?");
        p.extend([
            Value::from(format!("{:04}-01-01", a.periodo)),
            Value::from(format!("{:04}-12-31", a.periodo)),
        ]);
    }
    for (clausula, fecha) in [(" AND fecha >= ?", f.desde), (" AND fecha <= ?", f.hasta)] {
        if let Some(fecha) = fecha {
            sql.push_str(clausula);
            p.push(fecha.into());
        }
    }
    if !f.q.is_empty() {
        sql.push_str(" AND (LOWER(numero) LIKE LOWER(?) OR LOWER(tercero) LIKE LOWER(?))");
        let patron = Value::from(format!("%{}%", f.q));
        p.extend([patron.clone(), patron]);
    }
    (sql, p)
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    modulo: Modulo,
) -> Response {
    let Some(id) = http::id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (clave, _, permiso, _) = modulo.datos();
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let a = ambito(db,&sesion)?;
        let tipo = db.exec_first::<String,_>(
            "SELECT tipo FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo=? AND id=? AND anulado_at IS NOT NULL AND tipo <> 'recepciones'",
            (a.empresa,a.sucursal,clave,id))?;
        let registro = tipo.as_deref().and_then(|t| modulo.registro(t)).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let documento = DocumentosSql(db).detalle(registro,&a,id).map_err(|_| Error::Base)?
            .filter(|d| d.documento.anulado).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ruta = format!("/{clave}/anulaciones");
        let html = vista::detalle_archivo_clientes(registro,&ruta,&documento,false);
        sesion.pagina(db,"Anulaciones",permiso,&html)
    }).await
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    modulo: Modulo,
) -> Response {
    let (clave, titulo, permiso, _) = modulo.datos();
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let f = filtros(&q)?;
        let a = ambito(db,&sesion)?;
        let (mut sql,p) = condicion(clave,&a,&f,true);
        sql.push_str(" AND anulado_at IS NOT NULL");
        let n = db.exec_first::<u64,_>(format!("SELECT COUNT(*) {sql}"),Params::Positional(p.clone()))?.unwrap_or(0);
        let fecha = db.sql("DATE_FORMAT(fecha,'%Y-%m-%d')","to_char(fecha,'YYYY-MM-DD')");
        let anulada = db.sql("DATE_FORMAT(anulado_at,'%Y-%m-%d %H:%i:%s')","to_char(anulado_at,'YYYY-MM-DD HH24:MI:SS')");
        let (limite,inicio) = (f.por_pagina,(f.pagina - 1) * f.por_pagina);
        let creada = db.sql("DATE_FORMAT(created_at - INTERVAL 5 HOUR,'%d/%m/%Y')","to_char(created_at - INTERVAL '5 hours','DD/MM/YYYY')");
        let modificada = db.sql("DATE_FORMAT(updated_at - INTERVAL 5 HOUR,'%d/%m/%Y')","to_char(updated_at - INTERVAL '5 hours','DD/MM/YYYY')");
        type Fila = (u64,String,String,String,String,i64,String,Option<String>,Option<String>,Option<String>,Option<String>);
        let filas: Vec<Fila> = db.exec(format!("SELECT id,tipo,numero,tercero,{fecha},total,{anulada},
            (SELECT u.name FROM users u WHERE u.id=com_documentos.id_usuario_creacion AND u.id_empresa=com_documentos.id_empresa), {creada},
            (SELECT u.name FROM users u WHERE u.id=com_documentos.id_usuario_anulacion AND u.id_empresa=com_documentos.id_empresa),
            CASE WHEN id_usuario_anulacion IS NULL AND updated_at=created_at THEN NULL ELSE {modificada} END
            {sql} ORDER BY anulado_at DESC,id DESC LIMIT {limite} OFFSET {inicio}"),Params::Positional(p))?;
        let ids: Vec<u64> = filas.iter().map(|fila| fila.0).collect();
        let referencias = super::mysql::referencias(db,a.empresa,&ids)?;
        let puede_ver_asiento = sesion.cuenta.permiso("contabilidad.asientos.index","leer");
        let ruta = format!("/{clave}/anulaciones");
        let mut cuerpo = String::new();
        for (id,tipo,numero,tercero,fecha,total,anulada,creador,creada,editor,modificada) in filas {
            let enlace = format!(r#"{ruta}/{id}"#);
            let mut asientos = String::new();
            if let Some((asiento,reversion)) = referencias.get(&id) {
                for (referencia,texto) in [(*asiento,"Asiento"),(*reversion,"Reversión")] {
                    if let Some((asiento,numero)) = referencia {
                        let voz = format!("{texto} N.º {numero}");
                        let valor = if puede_ver_asiento { format!(r#"<a href="/contabilidad/asientos/{asiento}" data-ajax-open="{voz}">{voz}</a>"#) } else {voz};
                        write!(asientos,r#"<small class="d-block fw-normal text-body-secondary">{valor}</small>"#).unwrap();
                    }
                }
            }
            write!(cuerpo,r#"<tr><th scope="row">{numero}{asientos}<small class="d-block text-body-secondary">{tipo}</small></th>
                <td class="text-nowrap">{fecha}</td><td>{tercero}</td><td class="text-end">{total}</td>
                <td><span class="badge rounded-pill text-bg-secondary">Anulado</span><small class="d-block text-body-secondary">{anulada}</small></td>
                <td class="text-nowrap">{creador}</td><td class="text-nowrap">{creada}</td>
                <td class="text-nowrap">{editor}</td><td class="text-nowrap">{modificada}</td>
                <td class="text-end"><a class="btn btn-sm btn-outline-secondary" aria-label="Ver detalle" title="Ver detalle"
                href="{enlace}" data-ajax-open="Detalle del documento"><i class="bi bi-eye" aria-hidden="true"></i></a></td></tr>"#,
                numero=e(&numero),tipo=e(modulo.tipo(&tipo)),tercero=e(&tercero),total=decimal(total.into(),2),
                creador=e(creador.as_deref().unwrap_or("-")),creada=e(creada.as_deref().unwrap_or("-")),
                editor=e(editor.as_deref().unwrap_or("-")),modificada=e(modificada.as_deref().unwrap_or("-"))).unwrap();
        }
        if cuerpo.is_empty() { cuerpo.push_str(r#"<tr><td colspan="10" class="text-center py-4 text-body-secondary">No hay documentos para los filtros seleccionados.</td></tr>"#); }
        let cabecera = encabezado("Anulaciones",titulo,"bi-x-circle");
        let formulario = formulario(&ruta,clave,&f,false);
        let paginas = paginas(&ruta,&f,n);
        let tercero = if clave == "ventas" {"Cliente"} else {"Proveedor"};
        let html = format!(r#"{cabecera}<div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
            {formulario}<div class="px-3 py-2 small text-body-secondary border-bottom">{n} documentos</div><div class="table-responsive">
            <table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
            <th>Número</th><th>Fecha</th><th>{tercero}</th><th class="text-end">Total</th><th>Estado</th><th>Creado por</th>
            <th>Creado el</th><th>Modificado por</th><th>Modificado el</th><th class="text-end">Acciones</th></tr></thead>
            <tbody>{cuerpo}</tbody></table></div><div class="card-footer">{paginas}</div></div></div></div>"#);
        sesion.pagina(db,"Anulaciones",permiso,&html)
    }).await
}

type Resumen = (String, bool, u64, i64, i64, i64);
pub(in crate::modulos) fn tipos_neto_sql(modulo: &str) -> &'static str {
    if modulo == "compras" {
        "'documentos', 'liquidaciones', 'notas-debito', 'notas-credito'"
    } else {
        "'documentos', 'notas-debito', 'notas-credito'"
    }
}

const TOTALES: [&str; 3] = [
    "Importe neto",
    "Retenciones vigentes",
    "Neto menos retenciones",
];

fn totales(modulo: Modulo, filas: &[Resumen]) -> [i128; 3] {
    let (mut neto, mut retenciones) = (0, 0);
    for (tipo, _, _, _, _, total) in filas.iter().filter(|f| !f.1) {
        let total = i128::from(*total);
        match tipo.as_str() {
            "documentos" | "notas-debito" => neto += total,
            "liquidaciones" if matches!(modulo, Modulo::Compras) => neto += total,
            "notas-credito" => neto -= total,
            "retenciones" => retenciones += total,
            _ => {}
        }
    }
    [neto, retenciones, neto - retenciones]
}

fn consultar_reporte(db:&mut Conexion,clave:&str,a:&Ambito,f:&Filtros<'_>)->Result<Vec<Resumen>,Error> {
    let (sql,p)=condicion(clave,a,f,false);
    let aplicada=super::nota_debito::aplicada_sql(db,"com_documentos");
    let entero=db.sql("SIGNED","BIGINT");
    Ok(db.exec(format!("SELECT tipo,anulado_at IS NOT NULL AS anulado,COUNT(*),CAST(SUM(subtotal) AS {entero}),CAST(SUM(impuesto) AS {entero}),CAST(SUM(total) AS {entero}) {sql} AND (tipo<>'notas-debito' OR {aplicada}) GROUP BY tipo,anulado_at IS NOT NULL ORDER BY tipo,anulado"),Params::Positional(p))?)
}

fn csv_reporte(modulo:Modulo,filas:&[Resumen])->Response {
    let mut cuerpo=String::from("\u{feff}Tipo;Estado;Cantidad;Subtotal;Impuesto;Total\n");
    for (tipo,anulado,cantidad,base,iva,total) in filas {
        writeln!(cuerpo,"{};{};{cantidad};{};{};{}",modulo.tipo(tipo),estado_documento(*anulado),decimal((*base).into(),2),decimal((*iva).into(),2),decimal((*total).into(),2)).unwrap();
    }
    cuerpo.push('\n');
    for (etiqueta,valor) in TOTALES.into_iter().zip(totales(modulo,filas)) {writeln!(cuerpo,"{etiqueta};;;;;{}",decimal(valor,2)).unwrap();}
    let clave=modulo.datos().0;
    ([(header::CONTENT_TYPE,"text/csv; charset=utf-8".to_owned()),(header::CONTENT_DISPOSITION,format!("attachment; filename=\"reporte-{clave}.csv\""))],cuerpo).into_response()
}

async fn api_reporte(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>,modulo:Modulo,csv:bool)->Response {
    let (clave,_,_,permiso)=modulo.datos();
    let alcance=match modulo{Modulo::Compras=>"compras:leer",Modulo::Ventas=>"ventas:leer"};
    api::ejecutar_con_alcance(estado,headers,permiso,Accion::Leer,alcance,move|db,c| {
        let a=super::solicitudes::ambito_api(db,&c,&json!(q))?;
        let (_,periodo)=crate::modulos::panel::infraestructura::fecha(db)?;
        let a=Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo};
        let f=filtros(&q)?;
        let filas=consultar_reporte(db,clave,&a,&f)?;
        if csv{return Ok(csv_reporte(modulo,&filas));}
        let [neto,retenciones,neto_menos]=totales(modulo,&filas);
        let filas:Vec<_>=filas.into_iter().map(|(tipo,anulado,cantidad,base,iva,total)|json!({"tipo":tipo,"anulado":anulado,"cantidad":cantidad,"subtotal":decimal(base.into(),2),"impuesto":decimal(iva.into(),2),"total":decimal(total.into(),2)})).collect();
        Ok(Json(json!({"data":{"filas":filas,"neto":decimal(neto,2),"retenciones":decimal(retenciones,2),"neto_menos_retenciones":decimal(neto_menos,2)}})).into_response())
    }).await
}

async fn reporte(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    modulo: Modulo,
    csv: bool,
) -> Response {
    let (clave, titulo, _, permiso) = modulo.datos();
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let f = filtros(&q)?;
        let a = ambito(db,&sesion)?;
        let filas=consultar_reporte(db,clave,&a,&f)?;
        let importes = totales(modulo,&filas);
        if csv {
            return Ok(csv_reporte(modulo,&filas));
        }
        let cabecera = encabezado("Reportes",titulo,"bi-bar-chart-line");
        let formulario = formulario(&format!("/{clave}/reportes"),clave,&f,true);
        let pendientes = if clave == "compras" { r#"<div class="d-flex flex-wrap gap-2 px-3 pt-3"><a class="btn btn-outline-primary" href="/compras/reportes/pendientes"
            data-workspace-link="compras.reportes.pendientes" data-workspace-label="Compras pendientes" data-workspace-forward>Compras pendientes</a><a class="btn btn-outline-primary" href="/compras/reportes/proveedores" data-workspace-link="compras.reportes.proveedores" data-workspace-label="Evaluación de proveedores" data-workspace-forward><i class="bi bi-bar-chart-line me-1" aria-hidden="true"></i>Evaluación de proveedores</a></div>"# } else { "" };
        let mut tarjetas = String::new();
        for (etiqueta,valor) in TOTALES.into_iter().zip(importes) {
            write!(tarjetas,r#"<div class="col-sm-4"><div class="rounded border bg-body-tertiary p-3 h-100"><div class="small text-body-secondary">{etiqueta}</div><strong class="fs-5">{}</strong></div></div>"#,decimal(valor,2)).unwrap();
        }
        let mut cuerpo = String::new();
        for (tipo,anulado,cantidad,base,iva,total) in filas {
            write!(cuerpo,r#"<tr><th scope="row">{}</th><td>{}</td><td class="text-end">{cantidad}</td>
                <td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,modulo.tipo(&tipo),
                estado_documento(anulado),decimal(base.into(),2),decimal(iva.into(),2),decimal(total.into(),2)).unwrap();
        }
        if cuerpo.is_empty() { cuerpo.push_str(r#"<tr><td colspan="6" class="text-center py-4 text-body-secondary">No hay documentos para los filtros seleccionados.</td></tr>"#); }
        let html = format!(r#"{cabecera}<div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
            {formulario}<div data-workspace-resultados>{pendientes}<div class="row g-2 m-0 p-3 border-bottom">{tarjetas}</div><div class="table-responsive">
            <table class="table table-hover align-middle mb-0"><caption class="visually-hidden">Totales por tipo de documento</caption><thead class="clientes-tabla-cabecera">
            <tr><th>Tipo</th><th>Estado</th><th class="text-end">Cantidad</th><th class="text-end">Subtotal</th><th class="text-end">Impuesto</th><th class="text-end">Total</th></tr></thead>
            <tbody>{cuerpo}</tbody></table></div></div></div></div></div>"#);
        sesion.pagina(db,"Reportes",permiso,&html)
    }).await
}

fn estado_documento(anulado: bool) -> &'static str {
    if anulado { "Anulado" } else { "Vigente" }
}

pub(super) fn decimal(valor: i128, decimales: usize) -> String {
    let signo = if valor < 0 { "-" } else { "" };
    let escala = 10u128.pow(decimales as u32);
    let absoluto = valor.unsigned_abs();
    format!(
        "{signo}{}.{:0decimales$}",
        absoluto / escala,
        absoluto % escala
    )
}

pub(in crate::modulos) fn codificar(q: &str) -> String {
    q.bytes().map(|b| format!("%{b:02X}")).collect()
}

fn parametros(f: &Filtros<'_>) -> String {
    let q = codificar(f.q);
    let desde = f.desde.unwrap_or("");
    let hasta = f.hasta.unwrap_or("");
    format!("q={q}&amp;desde={desde}&amp;hasta={hasta}")
}

pub(super) fn enlaces(ruta: &str, parametros: &str, p: u64, limite: u64, total: u64) -> String {
    let mut html = String::new();
    for (mostrar, destino, etiqueta) in [
        (p > 1, p - 1, "Anterior"),
        (p * limite < total && p < 100_000, p + 1, "Siguiente"),
    ] {
        if mostrar {
            write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{ruta}?{parametros}&amp;page={destino}" data-ajax-list-link>{etiqueta}</a>"#).unwrap();
        }
    }
    format!(r#"<div class="d-flex gap-2">{html}</div>"#)
}

fn paginas(ruta: &str, f: &Filtros<'_>, total: u64) -> String {
    enlaces(
        ruta,
        &format!("{}&amp;per_page={}", parametros(f), f.por_pagina),
        f.pagina,
        f.por_pagina,
        total,
    )
}

pub(super) fn encabezado(titulo: &str, grupo: &str, icono: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi {icono}"></i></span>
        <div><h1 class="fs-3 fw-semibold mb-0">{titulo}</h1><p class="mb-0 text-body-secondary">{grupo}</p></div></div></div>"#
    )
}

fn formulario(ruta: &str, clave: &str, f: &Filtros<'_>, csv: bool) -> String {
    let q = e(f.q);
    let desde = f.desde.unwrap_or("");
    let hasta = f.hasta.unwrap_or("");
    let tercero = if clave == "ventas" {
        "cliente"
    } else {
        "proveedor"
    };
    let limpiar = if !q.is_empty() || !desde.is_empty() || !hasta.is_empty() {
        format!(
            r#"<a class="btn btn-outline-secondary" href="{ruta}" data-ajax-list-link>Limpiar</a>"#
        )
    } else {
        String::new()
    };
    let exportar = if csv {
        format!(
            r#"<a class="btn btn-outline-primary" href="{ruta}/exportar?{}"><i class="bi bi-download me-1"></i> Exportar CSV</a>"#,
            parametros(f)
        )
    } else {
        String::new()
    };
    format!(
        r#"<form method="get" action="{ruta}" class="row g-2 align-items-end m-0 p-3 border-bottom" data-ajax-search>
        <div class="col-12 col-sm-5 col-lg-4"><label class="form-label" for="com-q">Buscar</label>
        <input class="form-control" id="com-q" name="q" value="{q}" maxlength="120" placeholder="Número o {tercero}"></div>
        <div class="col-6 col-sm-3 col-lg-auto"><label class="form-label" for="com-desde">Desde</label><input class="form-control" type="date" id="com-desde" name="desde" value="{desde}"></div>
        <div class="col-6 col-sm-3 col-lg-auto"><label class="form-label" for="com-hasta">Hasta</label><input class="form-control" type="date" id="com-hasta" name="hasta" value="{hasta}"></div>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Filtrar</button>{limpiar}{exportar}</div></form>"#
    )
}

#[cfg(test)]
mod pruebas {
    use super::{Modulo, totales};

    #[test]
    fn neto_descuenta_creditos_y_retenciones_vigentes_sin_incluir_anulados() {
        let fila = |tipo: &str, anulado, total| (tipo.to_owned(), anulado, 1, 0, 0, total);
        assert_eq!(
            totales(Modulo::Ventas, &[
                fila("documentos", false, 10000),
                fila("notas-debito", false, 700),
                fila("notas-credito", false, 2000),
                fila("retenciones", false, 1000),
                fila("retenciones", true, 3000),
                fila("cotizaciones", false, 45000),
                fila("documentos", true, 99000),
            ]),
            [8700, 1000, 7700]
        );
    }

    #[test]
    fn compras_netas_incluyen_liquidaciones_vigentes() {
        let fila = |tipo: &str, anulado, total| (tipo.to_owned(), anulado, 1, 0, 0, total);
        let filas = [
            fila("documentos", false, 10000),
            fila("liquidaciones", false, 150),
            fila("liquidaciones", false, 2000),
            fila("liquidaciones", true, 90000),
            fila("notas-credito", false, 500),
            fila("notas-debito", false, 100),
            fila("ordenes-compra", false, 30000),
            fila("retenciones", false, 50),
        ];
        assert_eq!(totales(Modulo::Compras, &filas), [11750, 50, 11700]);
        assert_eq!(totales(Modulo::Ventas, &filas), [9600, 50, 9550]);
    }
}
