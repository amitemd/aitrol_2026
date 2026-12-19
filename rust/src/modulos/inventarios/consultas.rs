use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::{Params, Value};

use super::{
    Acceso, Error, Estado, MOVIMIENTOS, PERMISO, administracion, contexto,
    traslados::Contexto,
    vista::{cantidad, fecha, filtro_id, pagina, tipo, url},
};
use crate::{
    modulos::selectores,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const EXISTENCIAS: &str = "/inventarios/existencias";
pub const KARDEX: &str = "/inventarios/kardex";
pub const REPORTES: &str = "/inventarios/reportes";
const CLAVE_EXISTENCIAS: &str = "inventarios.existencias.index";
const CLAVE_KARDEX: &str = "inventarios.kardex.index";
const CLAVE_REPORTES: &str = "inventarios.reportes.index";
pub(super) const STOCK: &str = "FROM inv_existencias x
    JOIN inv_productos p ON p.id_empresa=x.id_empresa AND p.id=x.id_producto
    JOIN inv_bodegas b ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega
    WHERE x.id_empresa=? AND b.id_sucursal=?";
pub(super) const KARDEX_SQL: &str = "FROM inv_kardex x
    JOIN inv_productos p ON p.id_empresa=x.id_empresa AND p.id=x.id_producto
    JOIN inv_bodegas b ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega
    JOIN inv_operaciones o ON o.id_empresa=x.id_empresa AND o.id=x.id_operacion
    WHERE x.id_empresa=? AND b.id_sucursal=?";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(EXISTENCIAS, get(existencias))
        .route(KARDEX, get(kardex))
        .route(REPORTES, get(reportes))
        .route("/inventarios/reportes/exportar", get(exportar))
        .route("/inventarios/existencias/opciones/{catalogo}", get(|State(estado), headers, Path(catalogo), Query(q)|
            opciones_filtro(estado, headers, CLAVE_EXISTENCIAS, catalogo, q)))
        .route("/inventarios/kardex/opciones/{catalogo}", get(|State(estado), headers, Path(catalogo), Query(q)|
            opciones_filtro(estado, headers, CLAVE_KARDEX, catalogo, q)))
        .route("/inventarios/reportes/opciones/{catalogo}", get(|State(estado), headers, Path(catalogo), Query(q)|
            opciones_filtro(estado, headers, CLAVE_REPORTES, catalogo, q)))
        .route("/inventarios/ajustes/opciones/{catalogo}", get(|State(estado), headers, Path(catalogo), Query(q)|
            opciones_filtro(estado, headers, "inventarios.ajustes.index", catalogo, q)))
}

async fn opciones_filtro(estado: Estado, headers: HeaderMap, permiso: &'static str, catalogo: String,
    q: HashMap<String,String>) -> Response {
    let acceso=if permiso=="inventarios.ajustes.index"{Acceso::OperativoAlguno(permiso,&["leer","escribir"])}else{Acceso::Operativo(permiso,"leer")};
    administracion::ejecutar(estado,headers,acceso,false,move |db,sesion| {
        let ambito = contexto(&sesion)?;
        if !matches!(catalogo.as_str(),"productos" | "bodegas") {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        let Some((patron,salto,inicial)) = selectores::consulta(&q) else {
            return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));
        };
        let filas: Vec<(u64,String)> = if catalogo == "productos" {
            db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND tipo_producto='producto'
                AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo_barras) LIKE ? ESCAPE '!')
                ORDER BY nombre,id LIMIT 21 OFFSET ?",(ambito.empresa,&patron,&patron,&patron,salto))?
        } else {
            db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=?
                AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
                (ambito.empresa,ambito.sucursal,&patron,&patron,salto))?
        };
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

pub(super) fn campos_filtro(db: &mut Conexion, ambito: Contexto, ruta: &str, producto: Option<u64>, bodega: Option<u64>,
    toda_empresa: bool) -> Result<String, Error> {
    let mut campos = String::new();
    let alcance = if toda_empresa { "?toda_empresa=1" } else { "" };
    for (campo,etiqueta,catalogo,id) in [("id_producto","Producto","productos",producto),("id_bodega","Bodega","bodegas",bodega)] {
        write!(campos,r#"<div class="col-md"><label class="form-label" for="filtro-{campo}">{etiqueta}</label>
            <select id="filtro-{campo}" name="{campo}" class="form-select" data-select2-url="{ruta}/opciones/{catalogo}{}"
                data-select2-min="0" data-select2-placeholder="Todos"><option value=""></option>"#,
            if catalogo=="bodegas" { alcance } else { "" }).unwrap();
        if let Some(id) = id {
            let nombre: Option<String> = if catalogo == "productos" {
                db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND id=?", (ambito.empresa,id))?
            } else {
                db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id=? AND (? OR id_sucursal=?)",
                    (ambito.empresa,id,toda_empresa,ambito.sucursal))?
            };
            let nombre = nombre.unwrap_or_else(|| format!("{etiqueta} #{id}"));
            write!(campos,r#"<option value="{id}" selected>{}</option>"#,e(&nombre)).unwrap();
        }
        campos.push_str("</select></div>");
    }
    Ok(campos)
}

struct Filtros<'a> {
    consulta: &'a HashMap<String, String>,
    q: &'a str,
    producto: Option<u64>,
    bodega: Option<u64>,
    minimo: bool,
    pagina: u64,
    filas: u64,
}

impl<'a> Filtros<'a> {
    fn nuevo(consulta: &'a HashMap<String, String>) -> Result<Self, Error> {
        let q = consulta.get("q").map(|q| q.trim()).unwrap_or_default();
        if q.chars().count() > 120 || q.contains('\0') {
            return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
        }
        let minimo = match consulta.get("bajo_minimo").map(String::as_str) {
            None | Some("" | "0" | "false") => false,
            Some("1" | "true") => true,
            _ => return Err(Error::Campo("bajo_minimo", "Selecciona un filtro válido.")),
        };
        let filas = consulta
            .get("per_page")
            .map(|valor| {
                valor
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=100).contains(n))
                    .ok_or(Error::Campo("per_page", "Selecciona entre 1 y 100 filas."))
            })
            .transpose()?
            .unwrap_or(25);
        Ok(Self {
            consulta,
            q,
            minimo,
            pagina: pagina(consulta)?,
            filas,
            producto: filtro_id(consulta, "id_producto")?,
            bodega: filtro_id(consulta, "id_bodega")?,
        })
    }

    fn preparar(&self, origen: &str, contexto: Contexto) -> (String, Vec<Value>) {
        let mut sql = origen.to_owned();
        let mut params = vec![contexto.empresa.into(), contexto.sucursal.into()];
        for (id, operador) in [
            (self.producto, " AND x.id_producto=?"),
            (self.bodega, " AND x.id_bodega=?"),
        ] {
            if let Some(id) = id {
                sql.push_str(operador);
                params.push(id.into());
            }
        }
        if !self.q.is_empty() {
            sql.push_str(" AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(b.nombre) LIKE ? ESCAPE '!')");
            let patron = format!(
                "%{}%",
                self.q
                    .to_lowercase()
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_")
            );
            params.extend([patron.clone().into(), patron.clone().into(), patron.into()]);
        }
        (sql, params)
    }

    fn paginar(&self, params: &mut Vec<Value>) {
        params.extend([
            Value::from(self.filas + 1),
            Value::from((self.pagina - 1) * self.filas),
        ]);
    }

    fn enlace(&self, omitir: &[&str]) -> String {
        let mut pares: Vec<_> = self
            .consulta
            .iter()
            .filter(|(k, _)| !omitir.contains(&k.as_str()))
            .collect();
        pares.sort_unstable_by_key(|(clave, _)| *clave);
        pares
            .into_iter()
            .map(|(k, v)| format!("{}={}", url(k), url(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

async fn existencias(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    inventario(estado, headers, q, false).await
}

async fn reportes(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    inventario(estado, headers, q, true).await
}

type Existencia = (String, String, String, String, u64, u64, u64);

fn stock(
    db: &mut Conexion,
    contexto: Contexto,
    filtros: &Filtros<'_>,
    exportar: bool,
) -> Result<Vec<Existencia>, Error> {
    let (mut sql, mut params) = filtros.preparar(STOCK, contexto);
    if filtros.minimo {
        sql.push_str(" AND x.cantidad<=p.stock_minimo");
    }
    sql.push_str(" ORDER BY p.nombre,b.nombre,x.id");
    if !exportar {
        sql.push_str(" LIMIT ? OFFSET ?");
        filtros.paginar(&mut params);
    }
    Ok(db.exec(format!("SELECT p.codigo,p.nombre,b.nombre,p.unidad,x.cantidad,p.stock_minimo,x.costo_promedio {sql}"),
        Params::Positional(params))?)
}

fn valor(unidades: u64, costo: u64) -> String {
    let valor = u128::from(unidades) * u128::from(costo);
    format!("{}.{:07}", valor / 10_000_000, valor % 10_000_000)
}

const COLUMNAS_STOCK: [&str; 8] = [
    "Código",
    "Producto",
    "Bodega",
    "Unidad",
    "Existencia",
    "Stock mínimo",
    "Costo promedio",
    "Valor de existencia",
];

async fn inventario(
    estado: Estado,
    headers: HeaderMap,
    q: HashMap<String, String>,
    reporte: bool,
) -> Response {
    let (ruta, titulo, permiso) = if reporte {
        (REPORTES, "Reportes de inventario", CLAVE_REPORTES)
    } else {
        (EXISTENCIAS, "Existencias por bodega", CLAVE_EXISTENCIAS)
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),false,move |db,sesion| {
        let filtros=Filtros::nuevo(&q)?;
        let ambito=contexto(&sesion)?;
        let filas=stock(db,ambito,&filtros,false)?;
        let mas=filas.len()>filtros.filas as usize;
        let selectores=campos_filtro(db,ambito,ruta,filtros.producto,filtros.bodega,false)?;
        let mut html=encabezado(titulo,ruta,&filtros,None,&selectores);
        if reporte {
            let consulta=e(&filtros.enlace(&["page","per_page"]));
            write!(html,r#"<a class="btn btn-outline-primary mb-3" href="{REPORTES}/exportar?{consulta}">Exportar CSV</a>"#).unwrap();
            if sesion.cuenta.permiso("compras.reportes.index", "leer") {
                html.push_str(r#" <a class="btn btn-outline-primary mb-3" href="/inventarios/reportes/reposicion">Reposición sugerida</a> <a class="btn btn-outline-primary mb-3" href="/inventarios/reposicion">Reposición planificada</a>"#);
            }
        }
        tabla(&mut html,&COLUMNAS_STOCK,filas.is_empty());
        for (codigo,producto,bodega,unidad,unidades,minimo,costo) in filas.into_iter().take(filtros.filas as usize) {
            let bajo=if unidades<=minimo { r#" <span class="badge text-bg-warning">En mínimo</span>"# } else { "" };
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}{bajo}</td>
                <td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
                e(&codigo),e(&producto),e(&bodega),e(&unidad),cantidad(unidades,1000,3),cantidad(minimo,1000,3),
                cantidad(costo,10000,4),valor(unidades,costo)).unwrap();
        }
        pie(&mut html,ruta,&filtros,mas);
        sesion.pagina(db,titulo,permiso,&html)
    }).await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE_REPORTES, "leer"),
        false,
        move |db, sesion| {
            csv_stock(db,contexto(&sesion)?,&q)
        },
    )
    .await
}

pub(super) fn csv_stock(db:&mut Conexion,ambito:Contexto,q:&HashMap<String,String>)->Result<Response,Error>{
            let filtros = Filtros::nuevo(q)?;
            let filas = stock(db, ambito, &filtros, true)?;
            let mut csv = format!("\u{feff}{}\r\n", COLUMNAS_STOCK.join(";"));
            for (codigo, producto, bodega, unidad, unidades, minimo, costo) in filas {
                writeln!(
                    csv,
                    "{};{};{};{};{};{};{};{}\r",
                    celda_csv(&codigo),
                    celda_csv(&producto),
                    celda_csv(&bodega),
                    celda_csv(&unidad),
                    cantidad(unidades, 1000, 3),
                    cantidad(minimo, 1000, 3),
                    cantidad(costo, 10000, 4),
                    valor(unidades, costo)
                )
                .unwrap();
            }
            Ok((
                [
                    (header::CONTENT_TYPE, "text/csv; charset=UTF-8"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"inventario-existencias.csv\"",
                    ),
                    (header::CACHE_CONTROL, "private, no-store"),
                ],
                csv,
            )
                .into_response())
}

fn celda_csv(texto: &str) -> String {
    let prefijo = if texto
        .trim_start_matches(|c: char| c.is_ascii_whitespace())
        .starts_with(['=', '+', '-', '@'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefijo}{}\"", texto.replace('"', "\"\""))
}

async fn kardex(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CLAVE_KARDEX,"leer"),false,move |db,sesion| {
        let filtros=Filtros::nuevo(&q)?;
        let periodo=sesion.periodo(db)?;
        let inicio=format!("{periodo}-01-01");
        let fin=format!("{periodo}-12-31");
        let desde=fecha(&q,"desde",&inicio)?;
        let hasta=fecha(&q,"hasta",&fin)?;
        if q.contains_key("desde") && q.contains_key("hasta") && hasta<desde {
            return Err(Error::Campo("hasta","La fecha final debe ser igual o posterior a la inicial."));
        }
        let ambito=contexto(&sesion)?;
        let (mut sql,mut params)=filtros.preparar(KARDEX_SQL,ambito);
        sql.push_str(" AND CAST(o.created_at AS DATE) BETWEEN CAST(? AS DATE) AND CAST(? AS DATE) ORDER BY x.id DESC LIMIT ? OFFSET ?");
        params.extend([Value::from(desde.max(&inicio)),Value::from(hasta.min(&fin))]);
        filtros.paginar(&mut params);
        type Fila=(u64,String,String,String,String,i64,u64,u64,u64,Option<u64>);
        let filas: Vec<Fila>=db.exec(format!("SELECT o.id,o.created_at,o.tipo,CONCAT(p.codigo,' · ',p.nombre),b.nombre,x.variacion,
           x.saldo_anterior,x.saldo,x.costo_promedio,o.id_traslado_original {sql}"),Params::Positional(params))?;
        let mas=filas.len()>filtros.filas as usize;
        let puede_ver=sesion.cuenta.permiso(PERMISO,"leer");
        let selectores=campos_filtro(db,ambito,KARDEX,filtros.producto,filtros.bodega,false)?;
        let mut html=encabezado("Kárdex",KARDEX,&filtros,Some((desde,hasta)),&selectores);
        tabla(&mut html,&["Movimiento","Fecha","Producto","Bodega","Variación","Saldo anterior","Saldo","Costo promedio"],filas.is_empty());
        for (id,fecha,movimiento,producto,bodega,variacion,anterior,saldo,costo,original) in filas.into_iter().take(filtros.filas as usize) {
            let texto=format!("{} #{id}",e(tipo(&movimiento,original)));
            let referencia=if puede_ver { format!(r#"<a href="{MOVIMIENTOS}/{id}">{texto}</a>"#) } else { texto };
            write!(html,r#"<tr><td>{referencia}</td><td>{}</td><td>{}</td><td>{}</td>
                <td class="text-end">{}{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
                e(&fecha),e(&producto),e(&bodega),if variacion<0 {"−"} else {"+"},cantidad(variacion.unsigned_abs(),1000,3),
                cantidad(anterior,1000,3),cantidad(saldo,1000,3),cantidad(costo,10000,4)).unwrap();
        }
        pie(&mut html,KARDEX,&filtros,mas);
        sesion.pagina(db,"Kárdex",CLAVE_KARDEX,&html)
    }).await
}

fn encabezado(
    titulo: &str,
    ruta: &str,
    filtros: &Filtros<'_>,
    fechas: Option<(&str, &str)>,
    selectores: &str,
) -> String {
    let mut html = format!(
        r#"<div class="container-fluid py-3"><h1 class="h3">{titulo}</h1><section class="card mb-3"><div class="card-body">
        <form method="get" action="{ruta}" class="row g-2 align-items-end"><label class="col-auto flex-grow-1">
        Buscar<input name="q" type="search" maxlength="120" class="form-control" value="{}" placeholder="Código, producto o bodega"></label>"#,
        e(filtros.q)
    );
    html.push_str(selectores);
    if let Some((desde, hasta)) = fechas {
        write!(html,r#"<label class="col-auto">Desde<input class="form-control" name="desde" type="date" value="{}"></label>
            <label class="col-auto">Hasta<input class="form-control" name="hasta" type="date" value="{}"></label>"#,e(desde),e(hasta)).unwrap();
    } else {
        let checked = if filtros.minimo { " checked" } else { "" };
        write!(html,r#"<label class="col-auto form-check m-2"><input type="checkbox" class="form-check-input" name="bajo_minimo" value="1"{checked}>
            En mínimo o por debajo</label>"#).unwrap();
    }
    write!(html,r#"<div class="col-auto"><button class="btn btn-primary">Filtrar</button> <a class="btn btn-outline-secondary" href="{ruta}">Limpiar</a>
        </div></form></div></section>"#).unwrap();
    html
}

fn tabla(html: &mut String, columnas: &[&str], vacia: bool) {
    html.push_str(r#"<section class="card"><div class="table-responsive"><table class="table table-hover mb-0"><thead><tr>"#);
    for columna in columnas {
        write!(html, r#"<th scope="col">{columna}</th>"#).unwrap();
    }
    html.push_str("</tr></thead><tbody>");
    if vacia {
        write!(html,r#"<tr><td colspan="{}" class="text-body-secondary text-center py-4">No hay registros para estos filtros.</td></tr>"#,columnas.len()).unwrap();
    }
}

fn pie(html: &mut String, ruta: &str, filtros: &Filtros<'_>, mas: bool) {
    html.push_str("</tbody></table></div>");
    if filtros.pagina > 1 || mas {
        let consulta = e(&filtros.enlace(&["page"]));
        html.push_str(r#"<nav aria-label="Páginas" class="card-footer d-flex gap-2">"#);
        for (mostrar, pagina, etiqueta) in [
            (filtros.pagina > 1, filtros.pagina - 1, "Anterior"),
            (mas, filtros.pagina + 1, "Siguiente"),
        ] {
            if mostrar {
                write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{ruta}?page={pagina}&amp;{consulta}">{etiqueta}</a>"#).unwrap();
            }
        }
        html.push_str("</nav>");
    }
    html.push_str("</section></div>");
}
