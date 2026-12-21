//! Reposición planificada por sucursal, con demanda histórica y órdenes de compra.
use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra, dominio::Ambito},
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const RUTA: &str = "/inventarios/reposicion";
const MENU: &str = "inventarios.reposicion.index";
const PERMISO: &str = "inventarios.reportes.index";
const COMPRAS: &str = "compras.reportes.index";
const PRODUCTOS: &str = "inventarios.productos.index";
const ORDEN: &str = "compras.ordenes-compra.index";
const SQL: &str =
    include_str!("../../../../packages/modules/inventarios/database/reposicion-planificada.sql");
fn sql_plan(db:&mut Conexion)->String{
    let disponible=super::wms::disponibilidad_en_bodega(db,"x.id_empresa","x.id_producto","x.id_bodega","x.cantidad");
    SQL.replacen("SUM(x.cantidad)",&format!("SUM({disponible})"),1)
}
const COLUMNAS: &str = "SELECT id_producto,CONCAT(codigo,' · ',nombre,' (',unidad,')'),id_proveedor,minimo,maximo,seguridad,plazo_dias,multiplo,existencia,consumo,confirmadas,por_aprobar FROM plan";
const MAXIMO: u64 = 1_000_000_000;
type Filtros = HashMap<String, String>;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(listado))
        .route("/inventarios/reposicion/reglas/crear", get(nueva))
        .route("/inventarios/reposicion/reglas/{producto}", get(editar))
        .route("/inventarios/reposicion/reglas", post(guardar_regla))
        .route("/inventarios/reposicion/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/reposicion/{producto}/orden",
            get(preparar_orden).post(generar_orden),
        )
}

type Fila = (
    u64,
    String,
    Option<u64>,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
);
struct Plan {
    id_producto: u64,
    producto: String,
    proveedor: Option<u64>,
    consumo: u64,
    plazo: u64,
    seguridad: u64,
    demanda: u64,
    punto: u64,
    objetivo: u64,
    existencia: u64,
    confirmadas: u64,
    por_aprobar: u64,
    proyectada: i64,
    multiplo: u64,
    sugerida: u64,
}
impl Plan {
    fn calcular(
        (
            id_producto,
            producto,
            proveedor,
            minimo,
            maximo,
            seguridad,
            plazo,
            multiplo,
            existencia,
            consumo,
            confirmadas,
            por_aprobar,
        ): Fila,
        dias: u64,
    ) -> Self {
        let demanda = (consumo / dias) * plazo + ((consumo % dias) * plazo).div_ceil(dias);
        let punto = minimo.max(seguridad + demanda);
        let objetivo = maximo.max(punto);
        let posicion = existencia + confirmadas;
        let faltante = if posicion < punto {
            objetivo
                .saturating_sub(posicion)
                .saturating_sub(por_aprobar)
        } else {
            0
        };
        let multiplo = multiplo.max(1);
        let sugerida = faltante.div_ceil(multiplo) * multiplo;
        Self {
            id_producto,
            producto,
            proveedor,
            consumo,
            plazo,
            seguridad,
            demanda,
            punto,
            objetivo,
            existencia,
            confirmadas,
            por_aprobar,
            proyectada: posicion as i64 - demanda as i64,
            multiplo,
            sugerida,
        }
    }
    fn json(&self) -> Value {
        json!({"id_producto":self.id_producto,"producto":self.producto,"id_proveedor":self.proveedor,"consumo":self.consumo,"plazo_dias":self.plazo,"seguridad":self.seguridad,"demanda_plazo":self.demanda,"punto_pedido":self.punto,"objetivo":self.objetivo,"existencia":self.existencia,"confirmadas":self.confirmadas,"por_aprobar":self.por_aprobar,"proyectada":self.proyectada,"multiplo":self.multiplo,"sugerida":self.sugerida})
    }
}
struct Producto {
    id: u64,
    codigo: String,
    nombre: String,
    minimo: u64,
    costo_reposicion: Option<u64>,
    costo_referencia: Option<u64>,
    iva: Option<String>,
}
struct Regla {
    id: u64,
    proveedor: Option<u64>,
    minimo: u64,
    maximo: u64,
    seguridad: u64,
    plazo: u64,
    multiplo: u64,
    activa: bool,
}

fn ambito(s: &Sesion) -> Result<(u64, u64), Error> {
    Ok((s.empresa, s.sucursal()?))
}
fn permiso(s: &Sesion, accion: Option<(&str, &str)>) -> Result<(), Error> {
    if !s.cuenta.permiso(COMPRAS, "leer")
        || accion.is_some_and(|(opcion, accion)| !s.cuenta.permiso(opcion, accion))
    {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}
fn autorizar_orden(s: &Sesion) -> Result<(), Error> {
    permiso(s, Some((ORDEN, "leer")))?;
    permiso(s, Some((ORDEN, "escribir")))
}
fn historial(valor: Option<u64>) -> Result<u64, Error> {
    let dias = valor.unwrap_or(30);
    if matches!(dias, 30 | 60 | 90) {
        Ok(dias)
    } else {
        Err(Error::Campo(
            "dias",
            "Selecciona 30, 60 o 90 días de historial.",
        ))
    }
}
fn patron(q: &str) -> String {
    format!(
        "%{}%",
        q.trim()
            .to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    )
}
fn parametros(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    q: &str,
    dias: u64,
    estado: &str,
) -> Result<Vec<mysql::Value>, Error> {
    let hoy = fecha(db)?.0;
    let sql = db.sql(
        "SELECT CAST(DATE_SUB(CAST(? AS DATE),INTERVAL ? DAY) AS CHAR)",
        "SELECT CAST(CAST(? AS DATE)-CAST(? AS INTEGER) AS TEXT)",
    );
    let desde: String = db.exec_first(sql, (&hoy, dias))?.ok_or(Error::Base)?;
    let p = patron(q);
    Ok(vec![
        empresa.into(),
        sucursal.into(),
        empresa.into(),
        sucursal.into(),
        format!("{desde} 00:00:00").into(),
        format!("{hoy} 00:00:00").into(),
        empresa.into(),
        sucursal.into(),
        empresa.into(),
        sucursal.into(),
        sucursal.into(),
        empresa.into(),
        estado.into(),
        estado.into(),
        p.clone().into(),
        p.into(),
    ])
}
fn calcular_plan(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    producto: u64,
    dias: u64,
) -> Result<Plan, Error> {
    let mut parametros = parametros(db, empresa, sucursal, "", dias, "activas")?;
    parametros.push(producto.into());
    let sql=sql_plan(db);
    db.exec_first::<Fila, _>(
        format!("{sql} {COLUMNAS} WHERE id_producto=?"),
        mysql::Params::Positional(parametros),
    )?
    .map(|f| Plan::calcular(f, dias))
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}
fn producto(db: &mut Conexion, empresa: u64, id: u64) -> Result<Producto, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let fila:Option<(u64,String,String,u64,Option<u64>,Option<u64>,Option<String>)>=db.exec_first(format!("SELECT id,codigo,nombre,stock_minimo,costo_reposicion,costo_unitario_referencia,CAST(iva_codigo AS {texto}) FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto'"),(empresa,id))?;
    fila.map(
        |(id, codigo, nombre, minimo, costo_reposicion, costo_referencia, iva)| Producto {
            id,
            codigo,
            nombre,
            minimo,
            costo_reposicion,
            costo_referencia,
            iva,
        },
    )
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}
fn regla(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    id_producto: u64,
) -> Result<Option<Regla>, Error> {
    let fila:Option<(u64,Option<u64>,u64,u64,u64,u64,u64,bool)>=db.exec_first("SELECT id,id_proveedor,minimo,maximo,seguridad,plazo_dias,multiplo,activa FROM inv_reglas_reposicion WHERE id_empresa=? AND id_sucursal=? AND id_producto=?",(empresa,sucursal,id_producto))?;
    Ok(fila.map(
        |(id, proveedor, minimo, maximo, seguridad, plazo, multiplo, activa)| Regla {
            id,
            proveedor,
            minimo,
            maximo,
            seguridad,
            plazo,
            multiplo,
            activa,
        },
    ))
}
fn proveedor(db: &mut Conexion, empresa: u64, id: u64) -> Result<(u64, String), Error> {
    db.exec_first("SELECT id,CONCAT(identificacion,' · ',nombre) FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(empresa,id))?.ok_or(Error::Campo("id_proveedor","Selecciona un proveedor activo de la empresa."))
}
fn unidades(
    v: &Value,
    campo: &'static str,
    escala: u32,
    minimo: u64,
    maximo: u64,
) -> Result<u64, Error> {
    compra::numero(v.get(campo), escala)
        .filter(|n| (*n >= minimo) && (*n <= maximo))
        .ok_or(Error::Campo(campo, "Ingresa una cantidad válida."))
}
fn cantidad(n: u64) -> String {
    super::vista::cantidad(n, 1000, 3)
}
fn clave_operacion() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Base)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<Filtros>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        permiso(&s,None)?;let (empresa,sucursal)=ambito(&s)?;
        let q=f.get("q").map_or("",String::as_str);if q.chars().count()>120{return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let dias=historial(f.get("dias").map(|v|v.parse::<u64>().unwrap_or(0)))?;
        let estado_reglas=f.get("estado").map_or("activas",String::as_str);
        if !matches!(estado_reglas,"activas"|"inactivas"){return Err(Error::Campo("estado","Selecciona un estado válido."));}
        let pagina=f.get("page").and_then(|v|v.parse::<u64>().ok()).unwrap_or(1).clamp(1,100000);
        let mut params=parametros(db,empresa,sucursal,q,dias,estado_reglas)?;
        let sql=sql_plan(db);
        let total:u64=db.exec_first(format!("{sql} SELECT COUNT(*) FROM plan"),mysql::Params::Positional(params.clone()))?.unwrap_or(0);
        params.push(((pagina-1)*25).into());
        let filas:Vec<Fila>=db.exec(format!("{sql} {COLUMNAS} ORDER BY nombre,id_producto LIMIT 25 OFFSET ?"),mysql::Params::Positional(params))?;
        let planes:Vec<_>=filas.into_iter().map(|f|{let mut plan=Plan::calcular(f,dias);if estado_reglas=="inactivas"{plan.sugerida=0;}plan}).collect();
        if s.json{return Ok(Json(json!({"data":planes.iter().map(Plan::json).collect::<Vec<_>>(),"total":total,"dias_historial":dias,"estado":estado_reglas})).into_response());}
        let html=render_listado(&planes,q,dias,pagina,total,estado_reglas,s.cuenta.permiso(PRODUCTOS,"actualizar"),autorizar_orden(&s).is_ok());
        s.pagina(db,"Reposición planificada",MENU,&html)
    }).await
}
async fn nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    configurar(estado, headers, None).await
}
async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    configurar(estado, headers, Some(id)).await
}
async fn configurar(estado: Estado, headers: HeaderMap, id: Option<u64>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        permiso(&s,Some((PRODUCTOS,"actualizar")))?;let (empresa,sucursal)=ambito(&s)?;
        let producto=id.map(|id|producto(db,empresa,id)).transpose()?;
        let regla=if let Some(p)=&producto{regla(db,empresa,sucursal,p.id)?}else{None};
        let prov=if let Some(id)=regla.as_ref().and_then(|r|r.proveedor){db.exec_first::<(u64,String),_>("SELECT id,CONCAT(identificacion,' · ',nombre) FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(empresa,id))?}else{None};
        s.pagina(db,"Regla de reposición",MENU,&render_regla(producto.as_ref(),regla.as_ref(),prov.as_ref()))
    }).await
}
async fn guardar_regla(State(estado): State<Estado>, headers: HeaderMap, r: Request) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),true,move|db,s|{
        permiso(&s,Some((PRODUCTOS,"actualizar")))?;let (empresa,sucursal)=ambito(&s)?;
        let id=administracion::entero(&v["id_producto"]).filter(|id|*id>0).ok_or(Error::Campo("id_producto","Selecciona un producto inventariable."))?;
        let prov=if v["id_proveedor"].is_null()||v["id_proveedor"].as_str().is_some_and(|v|v.trim().is_empty()){None}else{Some(administracion::entero(&v["id_proveedor"]).filter(|id|*id>0).ok_or(Error::Campo("id_proveedor","Selecciona un proveedor."))?)};
        let minimo=unidades(&v,"minimo",3,0,MAXIMO)?;let maximo=unidades(&v,"maximo",3,0,MAXIMO)?;let seguridad=unidades(&v,"seguridad",3,0,MAXIMO)?;let multiplo=unidades(&v,"multiplo",3,1,MAXIMO)?;
        if maximo<minimo.max(seguridad){return Err(Error::Campo("maximo","El máximo debe ser igual o mayor al mínimo y al stock de seguridad."));}
        let plazo=administracion::entero(&v["plazo_dias"]).filter(|n|*n<=365).ok_or(Error::Campo("plazo_dias","Indica un plazo entre 0 y 365 días."))?;
        let activa=administracion::bandera(&v["activa"]).ok_or(Error::Campo("activa","Selecciona el estado de la regla."))?;
        let regla_id=transaccion_empresa(db,empresa,|db|{
            producto(db,empresa,id)?;if let Some(p)=prov{proveedor(db,empresa,p)?;}
            if let Some(r)=regla(db,empresa,sucursal,id)?{
                db.exec_drop("UPDATE inv_reglas_reposicion SET id_proveedor=?,minimo=?,maximo=?,seguridad=?,plazo_dias=?,multiplo=?,activa=?,actualizado_por=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?",(prov,minimo,maximo,seguridad,plazo,multiplo,activa,s.cuenta.usuario.id,empresa,sucursal,r.id))?;Ok(r.id)
            }else{
                Ok(insertar_id(db,"INSERT INTO inv_reglas_reposicion (id_empresa,id_sucursal,id_producto,id_proveedor,minimo,maximo,seguridad,plazo_dias,multiplo,activa,creado_por,actualizado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(empresa,sucursal,id,prov,minimo,maximo,seguridad,plazo,multiplo,activa,s.cuenta.usuario.id,s.cuenta.usuario.id))?)
            }
        })?;
        Ok(if s.json{Json(json!({"data":{"id":regla_id}})).into_response()}else{Redirect::to(RUTA).into_response()})
    }).await
}
async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(f): Query<Filtros>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        permiso(&s,Some((PRODUCTOS,"actualizar")))?;
        let sql=match catalogo.as_str(){"productos"=>"SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND activo AND tipo_producto='producto' AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!')","proveedores"=>"SELECT id,CONCAT(identificacion,' · ',nombre) FROM erp_proveedores WHERE id_empresa=? AND activo AND deleted_at IS NULL AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(identificacion) LIKE ? ESCAPE '!')",_=>return Err(Error::Estado(StatusCode::NOT_FOUND))};
        let q=f.get("q").map_or("",String::as_str);if q.chars().count()>120{return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let p=patron(q);let pagina=f.get("page").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,100000);
        let filas:Vec<(u64,String)>=db.exec(format!("{sql} ORDER BY nombre,id LIMIT 21 OFFSET ?"),(s.empresa,&p,&p,(pagina-1)*20))?;
        Ok(Json(json!({"results":filas.iter().take(20).map(|(id,texto)|json!({"id":id,"text":texto})).collect::<Vec<_>>(),"pagination":{"more":filas.len()>20}})).into_response())
    }).await
}
async fn preparar_orden(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(f): Query<Filtros>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            autorizar_orden(&s)?;
            let (empresa, sucursal) = ambito(&s)?;
            let dias = historial(f.get("dias").map(|v| v.parse::<u64>().unwrap_or(0)))?;
            let plan = calcular_plan(db, empresa, sucursal, id, dias)?;
            if plan.sugerida == 0 {
                return Err(Error::Conflicto(
                    "La planificación actual no requiere una orden adicional.",
                ));
            }
            let producto = producto(db, empresa, id)?;
            let (_, proveedor) = proveedor(db, empresa, plan.proveedor.unwrap_or(0))?;
            if s.json {
                return Ok(Json(json!({"data":plan.json()})).into_response());
            }
            let periodo = s.periodo(db)?;
            let (hoy, anio) = fecha(db)?;
            let emision = if periodo == anio {
                hoy
            } else {
                format!("{periodo}-01-01")
            };
            s.pagina(
                db,
                "Nueva orden de reposición",
                MENU,
                &render_orden(
                    &plan,
                    &producto,
                    &proveedor,
                    dias,
                    periodo,
                    &emision,
                    &clave_operacion()?,
                ),
            )
        },
    )
    .await
}
async fn generar_orden(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),true,move|db,s|{
        autorizar_orden(&s)?;let (empresa,sucursal)=ambito(&s)?;let periodo=s.periodo(db)?;
        let clave=administracion::opcional(&v["clave_operacion"],"clave_operacion",32)?.filter(|c|c.len()==32&&c.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))).ok_or(Error::Campo("clave_operacion","Referencia de operación inválida."))?;
        let emision=administracion::opcional(&v["fecha"],"fecha",10)?.filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Indica una fecha válida."))?;
        let dias=historial(Some(administracion::entero(&v["dias_historial"]).unwrap_or(0)))?;
        let cantidad=unidades(&v,"cantidad",3,1,MAXIMO)?;let precio=unidades(&v,"precio",4,1,MAXIMO)?;
        let tasa=if v["tasa"].is_null()||v["tasa"].as_str().is_some_and(|v|v.trim().is_empty()){0}else{unidades(&v,"tasa",2,0,10000)?};
        let (orden,creada)=transaccion_empresa(db,empresa,|db|{
            producto(db,empresa,id)?;let regla=regla(db,empresa,sucursal,id)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let previa:Option<(u64,u64,u64)>=db.exec_first("SELECT id_orden,id_regla,id_sucursal FROM inv_ordenes_reposicion WHERE id_empresa=? AND clave_operacion=?",(empresa,clave))?;
            if let Some((orden,r,sucursal_anterior))=previa{if r!=regla.id||sucursal_anterior!=sucursal{return Err(Error::Conflicto("La referencia de operación ya está en uso."));}return Ok((orden,false));}
            if !regla.activa{return Err(Error::Conflicto("La regla de reposición está inactiva."));}
            let (proveedor,_)=proveedor(db,empresa,regla.proveedor.unwrap_or(0))?;
            let plan=calcular_plan(db,empresa,sucursal,id,dias)?;
            if cantidad>plan.sugerida||cantidad%plan.multiplo!=0{return Err(Error::Campo("cantidad","La cantidad debe respetar el múltiplo y la sugerencia actual. Revisa la planificación."));}
            let secuencia:u64=db.exec_first("SELECT COUNT(*)+1 FROM inv_ordenes_reposicion WHERE id_empresa=? AND id_regla=?",(empresa,regla.id))?.unwrap_or(1);
            let datos=json!({"numero":format!("RP-{}-{secuencia:03}",regla.id),"id_tercero":proveedor,"fecha":emision,"observacion":"Reposición planificada de inventario","lineas":[{"id_producto":id,"cantidad":super::vista::cantidad(cantidad,1000,3),"precio":super::vista::cantidad(precio,10000,4),"tasa":super::vista::cantidad(tasa,100,2)}]});
            let (orden,_)=compra::guardar_orden_en_transaccion(db,&Ambito{empresa,sucursal,periodo},s.cuenta.usuario.id,&s.cuenta.nombre,&datos,None).map_err(compatibilidad_contable)?;
            db.exec_drop("INSERT INTO inv_ordenes_reposicion (id_orden,id_empresa,id_sucursal,id_regla,clave_operacion,dias_historial,cantidad_sugerida) VALUES (?,?,?,?,?,?,?)",(orden,empresa,sucursal,regla.id,clave,dias,plan.sugerida))?;
            Ok((orden,true))
        })?;
        Ok(if s.json{(if creada{StatusCode::CREATED}else{StatusCode::OK},Json(json!({"data":{"id":orden}}))).into_response()}else{Redirect::to(&format!("/compras/ordenes-compra/{orden}")).into_response()})
    }).await
}

fn render_listado(
    planes: &[Plan],
    q: &str,
    dias: u64,
    pagina: u64,
    total: u64,
    estado: &str,
    editar: bool,
    comprar: bool,
) -> String {
    let alta = if editar {
        format!(
            r#"<a class="btn btn-primary" href="{RUTA}/reglas/crear"><i class="bi bi-plus-lg"></i> Configurar regla</a>"#
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap align-items-center justify-content-between gap-3"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-graph-up-arrow"></i></span><div><h1 class="mb-0 fs-3 fw-semibold">Reposición planificada</h1><p class="mb-0 text-body-secondary">Inventarios · Sucursal activa</p></div></div>{alta}</div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio"><form method="get" action="{RUTA}" class="row g-2 align-items-end m-0 p-3 border-bottom"><div class="col-md-5"><label for="rep-q" class="form-label">Buscar producto</label><input id="rep-q" name="q" type="search" class="form-control" value="{}" maxlength="120" placeholder="Código o nombre"></div><div class="col-md-3"><label for="rep-dias" class="form-label">Historial de consumo</label><select name="dias" id="rep-dias" class="form-select">"#,
        e(q)
    );
    for opcion in [30, 60, 90] {
        write!(
            html,
            r#"<option value="{opcion}" {}>{opcion} días</option>"#,
            if dias == opcion { "selected" } else { "" }
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-md-2"><label for="rep-estado" class="form-label">Reglas</label><select id="rep-estado" name="estado" class="form-select"><option value="activas" {}>Activas</option><option value="inactivas" {}>Inactivas</option></select></div><div class="col-auto"><button class="btn btn-outline-primary">Calcular</button> <a class="btn btn-outline-secondary" href="/inventarios/reportes">Reportes de inventario</a></div></form><div class="px-3 py-2 small text-body-secondary border-bottom">La sugerencia considera salidas de inventario de los últimos {dias} días completos, plazo, seguridad y órdenes abiertas. Los pedidos pendientes de aprobación reducen la cantidad a solicitar.</div><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Producto</th><th class="text-end">Consumo</th><th class="text-end">Plazo (días)</th><th class="text-end">Seguridad</th><th class="text-end">Punto de pedido</th><th class="text-end">Objetivo</th><th class="text-end">Existencia</th><th class="text-end">Por recibir</th><th class="text-end">Por aprobar</th><th class="text-end">Sugerencia</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,if estado=="activas"{"selected"}else{""},if estado=="inactivas"{"selected"}else{""}).unwrap();
    for p in planes {
        write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end"><span class="badge {}">{}</span></td><td class="text-end text-nowrap">"#,e(&p.producto),cantidad(p.consumo),p.plazo,cantidad(p.seguridad),cantidad(p.punto),cantidad(p.objetivo),cantidad(p.existencia),cantidad(p.confirmadas),cantidad(p.por_aprobar),if estado=="inactivas"{"text-bg-secondary"}else if p.sugerida>0{"text-bg-warning"}else{"text-bg-success"},if estado=="inactivas"{"Inactiva".to_owned()}else{cantidad(p.sugerida)}).unwrap();
        if editar {
            write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}/reglas/{}" title="Editar regla" aria-label="Editar regla"><i class="bi bi-sliders"></i></a> "#,p.id_producto).unwrap();
        }
        if comprar && p.sugerida > 0 && p.proveedor.is_some() {
            write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}/{}/orden?dias={dias}" title="Preparar orden de compra" aria-label="Preparar orden de compra"><i class="bi bi-cart-plus"></i></a>"#,p.id_producto).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if planes.is_empty() {
        html.push_str(r#"<tr><td colspan="11" class="text-center p-5 text-body-secondary">No hay productos para esta consulta.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    html.push_str(&crate::modulos::comercial::paginacion_tabla(
        pagina,
        total,
        25,
        planes.len(),
        |p| {
            format!(
                "{RUTA}?q={}&amp;dias={dias}&amp;estado={estado}&amp;page={p}",
                crate::modulos::comercial::codificar_consulta(q)
            )
        },
    ));
    html.push_str("</div></div></div>");
    html
}

fn render_regla(
    producto: Option<&Producto>,
    regla: Option<&Regla>,
    proveedor: Option<&(u64, String)>,
) -> String {
    let titulo = if regla.is_some() {
        "Editar regla de reposición"
    } else {
        "Nueva regla de reposición"
    };
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Reposición planificada</a><h1>{titulo}</h1><p>Sucursal activa</p></div></header><form method="post" action="{RUTA}/reglas" class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-box-seam"></i> Producto y proveedor preferido</h2><div class="row g-3"><div class="col-md-6"><label for="rep-producto" class="form-label">Producto inventariable</label><select id="rep-producto" name="id_producto" class="form-select" data-select2-url="{RUTA}/opciones/productos" data-select2-min="0" data-select2-placeholder="Buscar producto" required><option value=""></option>"#
    );
    if let Some(p) = producto {
        write!(
            html,
            r#"<option value="{}" selected>{} · {}</option>"#,
            p.id,
            e(&p.codigo),
            e(&p.nombre)
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-md-6"><label for="rep-proveedor" class="form-label">Proveedor preferido</label><select id="rep-proveedor" name="id_proveedor" class="form-select" data-select2-url="/comercial/terceros/reposicion" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar proveedor"><option value=""></option>"#).unwrap();
    if let Some((id, nombre)) = proveedor {
        write!(
            html,
            r#"<option value="{id}" selected>{}</option>"#,
            e(nombre)
        )
        .unwrap();
    }
    html.push_str(r#"</select><small class="text-body-secondary">Se utiliza para generar la orden sugerida.</small></div></div></section><section class="factura-seccion"><h2><i class="bi bi-sliders"></i> Política de abastecimiento</h2><div class="row g-3">"#);
    let minimo = producto.map_or(0, |p| p.minimo);
    for (campo, etiqueta, valor, min) in [
        (
            "minimo",
            "Mínimo de existencias",
            regla.map_or(minimo, |r| r.minimo),
            "0",
        ),
        (
            "maximo",
            "Objetivo de reposición",
            regla.map_or(minimo, |r| r.maximo),
            "0",
        ),
        (
            "seguridad",
            "Stock de seguridad",
            regla.map_or(0, |r| r.seguridad),
            "0",
        ),
        (
            "multiplo",
            "Múltiplo del pedido",
            regla.map_or(1, |r| r.multiplo),
            "0.001",
        ),
    ] {
        write!(html,r#"<div class="col-md-6"><label for="rep-{campo}" class="form-label">{etiqueta}</label><input type="number" class="form-control" id="rep-{campo}" name="{campo}" min="{min}" max="1000000" step="0.001" value="{}" required></div>"#,cantidad(valor)).unwrap();
    }
    let activa = regla.is_none_or(|r| r.activa);
    write!(html,r#"<div class="col-md-6"><label for="rep-plazo" class="form-label">Plazo de abastecimiento (días)</label><input id="rep-plazo" name="plazo_dias" type="number" min="0" max="365" step="1" class="form-control" value="{}" required></div><div class="col-md-6"><label for="rep-activa" class="form-label">Estado de la regla</label><select id="rep-activa" name="activa" class="form-select"><option value="1" {}>Activa</option><option value="0" {}>Inactiva</option></select></div></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Cálculo de reposición</h2><p>El punto de pedido considera el mínimo configurado, el consumo durante el plazo y el stock de seguridad. El objetivo se ajusta al múltiplo de compra.</p><button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle"></i> Guardar regla</button></section></aside></form></div></main>"#,regla.map_or(0,|r|r.plazo),if activa{"selected"}else{""},if activa{""}else{"selected"}).unwrap();
    html
}

fn render_orden(
    plan: &Plan,
    producto: &Producto,
    proveedor: &str,
    dias: u64,
    periodo: u16,
    fecha: &str,
    clave: &str,
) -> String {
    let maximo = plan.sugerida.min(MAXIMO) / plan.multiplo * plan.multiplo;
    let precio = producto
        .costo_reposicion
        .filter(|c| *c > 0)
        .or(producto.costo_referencia)
        .unwrap_or(0);
    let tasa = match producto.iva.as_deref() {
        Some("2") => 12,
        Some("3") => 14,
        Some("4") => 15,
        Some("5") => 5,
        Some("10") => 13,
        _ => 0,
    };
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}?dias={dias}"><i class="bi bi-arrow-left"></i> Reposición planificada</a><h1>Nueva orden de reposición</h1><p>Período {periodo} · USD</p></div></header><form method="post" action="{RUTA}/{}/orden" class="factura-distribucion"><input type="hidden" name="clave_operacion" value="{clave}"><input type="hidden" name="dias_historial" value="{dias}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-truck"></i> Proveedor y producto</h2><div class="row g-3"><div class="col-md-6"><label class="form-label" for="rep-proveedor">Proveedor preferido</label><input id="rep-proveedor" class="form-control" value="{}" readonly></div><div class="col-md-6"><label class="form-label" for="rep-producto">Producto</label><input id="rep-producto" class="form-control" value="{} · {}" readonly></div><div class="col-md-6"><label class="form-label" for="rep-fecha">Fecha de orden</label><input id="rep-fecha" name="fecha" type="date" class="form-control" value="{fecha}" min="{periodo}-01-01" max="{periodo}-12-31" required></div></div></section><section class="factura-seccion"><h2><i class="bi bi-box-seam"></i> Cantidad y precio</h2><div class="row g-3"><div class="col-md-4"><label for="rep-cantidad" class="form-label">Cantidad a pedir</label><input id="rep-cantidad" name="cantidad" type="number" min="{}" max="{}" step="{}" value="{}" class="form-control" required></div><div class="col-md-4"><label class="form-label" for="rep-precio">Precio unitario USD</label><input id="rep-precio" name="precio" type="number" min="0.0001" max="100000" step="0.0001" value="{}" class="form-control" required><small class="text-body-secondary">Verifica el precio acordado con el proveedor.</small></div><div class="col-md-4"><label class="form-label" for="rep-tasa">Impuesto (%)</label><input id="rep-tasa" name="tasa" type="number" min="0" max="100" step="0.01" value="{tasa}" class="form-control"></div></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Plan de abastecimiento</h2><dl class="factura-totales"><div><dt>Existencia</dt><dd>{}</dd></div><div><dt>Por recibir</dt><dd>{}</dd></div><div><dt>Por aprobar</dt><dd>{}</dd></div><div><dt>Demanda durante plazo</dt><dd>{}</dd></div><div class="factura-total"><dt>Sugerencia actual</dt><dd>{}</dd></div></dl><button class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> Generar orden de compra</button></section></aside></form></div></main>"#,
        producto.id,
        e(proveedor),
        e(&producto.codigo),
        e(&producto.nombre),
        cantidad(plan.multiplo),
        cantidad(maximo),
        cantidad(plan.multiplo),
        cantidad(maximo),
        super::vista::cantidad(precio, 10000, 4),
        cantidad(plan.existencia),
        cantidad(plan.confirmadas),
        cantidad(plan.por_aprobar),
        cantidad(plan.demanda),
        cantidad(plan.sugerida)
    )
}
