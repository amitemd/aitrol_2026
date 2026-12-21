//! Acuerdos marco por proveedor con liberaciones parciales de órdenes de compra.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write,
};

use axum::{
    Json, Router,
    extract::{FromRequest, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    compra, dominio::Ambito, http::formulario_a_documento, recepcion::compatibilidad,
    xml_compra::decimal,
};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::{Estado, datos_web},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const RUTA: &str = "/compras/acuerdos";
const PERMISO: &str = "compras.ordenes-compra.index";
const MENU: &str = "compras.acuerdos.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(listado).post(crear))
        .route("/compras/acuerdos/crear", get(nueva))
        .route("/compras/acuerdos/{id}", get(detalle))
        .route("/compras/acuerdos/{id}/activar", post(activar))
        .route("/compras/acuerdos/{id}/cerrar", post(cerrar))
        .route("/compras/acuerdos/{id}/liberar", post(liberar))
}

#[derive(Debug)]
struct Acuerdo {
    id: u64,
    proveedor_id: u64,
    numero: String,
    proveedor: String,
    desde: String,
    hasta: String,
    estado: String,
    observacion: Option<String>,
    motivo: Option<String>,
}
type FilaAcuerdo = (
    u64,
    u64,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);
impl From<FilaAcuerdo> for Acuerdo {
    fn from(
        (id,proveedor_id,numero,proveedor,desde,hasta,estado,observacion,motivo): FilaAcuerdo,
    ) -> Self {
        Self {
            id,
            proveedor_id,
            numero,
            proveedor,
            desde,
            hasta,
            estado,
            observacion,
            motivo,
        }
    }
}
impl Acuerdo {
    fn json(&self) -> Value {
        json!({"id":self.id,"id_proveedor":self.proveedor_id,"numero":self.numero,"proveedor":self.proveedor,"vigente_desde":self.desde,"vigente_hasta":self.hasta,"estado":self.estado,"observacion":self.observacion,"motivo_cierre":self.motivo})
    }
    fn vigente(&self, hoy: &str) -> bool {
        self.estado == "activo" && self.desde.as_str() <= hoy && self.hasta.as_str() >= hoy
    }
    fn etiqueta(&self, hoy: &str) -> &str {
        match self.estado.as_str() {
            "borrador" => "Borrador",
            "cerrado" => "Cerrado",
            _ if self.hasta.as_str() < hoy => "Vencido",
            _ if self.desde.as_str() > hoy => "Vigencia futura",
            _ => "Activo",
        }
    }
}
struct Linea {
    id: u64,
    producto: u64,
    descripcion: String,
    cantidad: u64,
    precio: u64,
    tasa: u64,
    comprometida: u64,
}
impl Linea {
    fn disponible(&self) -> u64 {
        self.cantidad.saturating_sub(self.comprometida)
    }
    fn json(&self) -> Value {
        json!({"id":self.id,"id_producto":self.producto,"descripcion":self.descripcion,"cantidad":self.cantidad,"precio":self.precio,"tasa":self.tasa,"comprometida":self.comprometida,"disponible":self.disponible()})
    }
}
type Orden = (
    u64,
    String,
    String,
    u64,
    Option<String>,
    Option<String>,
    u64,
);

fn ambito(s: &Sesion) -> Result<(u64, u64), Error> {
    Ok((s.empresa, s.sucursal()?))
}
fn lectura(s: &Sesion) -> Result<(), Error> {
    if s.cuenta.permiso(PERMISO, "leer") {
        Ok(())
    } else {
        Err(Error::Estado(StatusCode::FORBIDDEN))
    }
}
fn requerido<'a>(v: &'a Value, campo: &'static str, max: usize) -> Result<&'a str, Error> {
    administracion::opcional(&v[campo], campo, max)?
        .ok_or(Error::Campo(campo, "Completa este campo."))
}
fn fecha_campo<'a>(v: &'a Value, campo: &'static str) -> Result<&'a str, Error> {
    let d = requerido(v, campo, 10)?;
    if aitrol::fiscal::fecha_iso_valida(d) {
        Ok(d)
    } else {
        Err(Error::Campo(campo, "Indica una fecha válida."))
    }
}
fn consulta(db: &Conexion) -> String {
    let texto = db.sql("CHAR", "TEXT");
    format!(
        "SELECT a.id,a.id_proveedor,a.numero,p.nombre,CAST(a.vigente_desde AS {texto}),CAST(a.vigente_hasta AS {texto}),a.estado,a.observacion,a.motivo_cierre FROM com_acuerdos_compra a JOIN erp_proveedores p ON p.id_empresa=a.id_empresa AND p.id=a.id_proveedor WHERE a.id_empresa=? AND a.id_sucursal=?"
    )
}
fn acuerdo(db: &mut Conexion, empresa: u64, sucursal: u64, id: u64) -> Result<Acuerdo, Error> {
    let sql = format!("{} AND a.id=?", consulta(db));
    db.exec_first::<FilaAcuerdo, _>(sql, (empresa, sucursal, id))?
        .map(Acuerdo::from)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}
fn proveedor_activo(db: &mut Conexion, empresa: u64, proveedor: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(empresa,proveedor))?.is_some(){Ok(())}else{Err(Error::Campo("id_proveedor","Selecciona un proveedor activo de la empresa."))}
}
fn lineas(db: &mut Conexion, empresa: u64, sucursal: u64, id: u64) -> Result<Vec<Linea>, Error> {
    let utilizados:Vec<(u64,u64)>=db.exec("SELECT l.id_producto,SUM(l.cantidad) FROM com_ordenes_acuerdo_compra v JOIN com_documentos d ON d.id_empresa=v.id_empresa AND d.id_sucursal=v.id_sucursal AND d.id=v.id_orden JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id WHERE v.id_empresa=? AND v.id_sucursal=? AND v.id_acuerdo=? AND d.modulo='compras' AND d.tipo='ordenes-compra' AND d.anulado_at IS NULL AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion<>'rechazada') GROUP BY l.id_producto",(empresa,sucursal,id))?;
    let cantidades: BTreeMap<u64, u64> = utilizados.into_iter().collect();
    let filas:Vec<(u64,u64,String,u64,u64,u64)>=db.exec("SELECT id,id_producto,descripcion,cantidad,precio,tasa FROM com_lineas_acuerdo_compra WHERE id_empresa=? AND id_acuerdo=? ORDER BY id",(empresa,id))?;
    Ok(filas
        .into_iter()
        .map(
            |(id, producto, descripcion, cantidad, precio, tasa)| Linea {
                id,
                producto,
                descripcion,
                cantidad,
                precio,
                tasa,
                comprometida: cantidades.get(&producto).copied().unwrap_or(0),
            },
        )
        .collect())
}
fn ordenes(db: &mut Conexion, empresa: u64, sucursal: u64, id: u64) -> Result<Vec<Orden>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT d.id,d.numero,CAST(d.fecha AS {t}),d.total,d.estado_aprobacion,CAST(d.anulado_at AS {t}),v.secuencia FROM com_ordenes_acuerdo_compra v JOIN com_documentos d ON d.id_empresa=v.id_empresa AND d.id_sucursal=v.id_sucursal AND d.id=v.id_orden WHERE v.id_empresa=? AND v.id_sucursal=? AND v.id_acuerdo=? AND d.modulo='compras' AND d.tipo='ordenes-compra' ORDER BY v.secuencia DESC"),(empresa,sucursal,id))?)
}
fn respuesta(s: &Sesion, id: u64, codigo: StatusCode) -> Response {
    if s.json {
        (codigo, Json(json!({"data":{"id":id}}))).into_response()
    } else {
        Redirect::to(&format!("{RUTA}/{id}")).into_response()
    }
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let q=f.get("q").map_or("",String::as_str).trim();
        let filtro=f.get("estado").map_or("",String::as_str);
        if q.chars().count()>120 || !matches!(filtro,""|"borrador"|"activo"|"cerrado"){return Err(Error::Campo("q","Revisa los filtros."));}
        let patron=format!("%{}%",q.to_lowercase().replace('!',"!!").replace('%',"!%").replace('_',"!_"));
        let pagina=f.get("page").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,100000);
        let filtros="AND (LOWER(a.numero) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!') AND (?='' OR a.estado=?)";
        let sql=format!("{} {filtros} ORDER BY a.id DESC LIMIT 25 OFFSET ?",consulta(db));
        let filas:Vec<FilaAcuerdo>=db.exec(sql,(empresa,sucursal,&patron,&patron,filtro,filtro,(pagina-1)*25))?;
        let total:u64=db.exec_first(format!("SELECT COUNT(*) FROM com_acuerdos_compra a JOIN erp_proveedores p ON p.id_empresa=a.id_empresa AND p.id=a.id_proveedor WHERE a.id_empresa=? AND a.id_sucursal=? {filtros}"),(empresa,sucursal,&patron,&patron,filtro,filtro))?.unwrap_or(0);
        let acuerdos:Vec<Acuerdo>=filas.into_iter().map(Acuerdo::from).collect();
        if s.json{return Ok(Json(json!({"data":acuerdos.iter().map(Acuerdo::json).collect::<Vec<_>>(),"total":total})).into_response());}
        let hoy=fecha(db)?.0;
        let html=render_lista(&acuerdos,q,filtro,pagina,total,&hoy,s.cuenta.permiso(PERMISO,"escribir"));
        s.pagina(db,"Acuerdos marco de compra",MENU,&html)
    }).await
}
async fn nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        false,
        move |db, s| {
            lectura(&s)?;
            let hoy = fecha(db)?.0;
            let sql = db.sql(
                "SELECT CAST(DATE_ADD(CAST(? AS DATE),INTERVAL 1 YEAR) AS CHAR)",
                "SELECT CAST(CAST(CAST(? AS DATE)+INTERVAL '1 year' AS DATE) AS TEXT)",
            );
            let hasta: String = db.exec_first(sql, (&hoy,))?.ok_or(Error::Base)?;
            s.pagina(
                db,
                "Nuevo acuerdo marco",
                MENU,
                &render_formulario(&hoy, &hasta),
            )
        },
    )
    .await
}
async fn crear(State(estado): State<Estado>, headers: HeaderMap, r: Request) -> Response {
    let v = if r
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.split(';').next() == Some("application/json"))
    {
        match Json::<Value>::from_request(r, &()).await {
            Ok(Json(v)) => v,
            Err(err) => return err.into_response(),
        }
    } else {
        match datos_web(r).await.and_then(formulario_a_documento) {
            Ok(v) => v,
            Err(err) => return err,
        }
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        lectura(&s)?;
        let (empresa,sucursal)=ambito(&s)?;
        let numero=requerido(&v,"numero",60)?.to_uppercase();
        let proveedor=administracion::entero(&v["id_proveedor"]).filter(|id|*id>0).ok_or(Error::Campo("id_proveedor","Selecciona un proveedor."))?;
        let desde=fecha_campo(&v,"vigente_desde")?;
        let hasta=fecha_campo(&v,"vigente_hasta")?;
        if numero.chars().count()>60 || hasta<desde{return Err(Error::Campo("vigente_hasta","Revisa el número y la vigencia del acuerdo."));}
        let observacion=administracion::opcional(&v["observacion"],"observacion",500)?;
        let id=transaccion_empresa(db,empresa,|db|{
            proveedor_activo(db,empresa,proveedor)?;
            if db.exec_first::<u64,_>("SELECT id FROM com_acuerdos_compra WHERE id_empresa=? AND numero=?",(empresa,&numero))?.is_some(){return Err(Error::Campo("numero","El número del acuerdo debe ser único en la empresa."));}
            let lineas=compra::preparar_lineas_sin_descuento(db,empresa,v.as_object().ok_or(Error::Campo("lineas","Completa las líneas del acuerdo."))?).map_err(compatibilidad)?;
            let mut productos=BTreeSet::new();
            for l in &lineas{if !l.producto.is_some_and(|id|productos.insert(id)){return Err(Error::Campo("lineas","Selecciona un producto distinto para cada línea."));}}
            let id=insertar_id(db,"INSERT INTO com_acuerdos_compra (id_empresa,id_sucursal,id_proveedor,numero,vigente_desde,vigente_hasta,observacion,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(empresa,sucursal,proveedor,&numero,desde,hasta,observacion,s.cuenta.usuario.id))?;
            for l in lineas{db.exec_drop("INSERT INTO com_lineas_acuerdo_compra (id_empresa,id_acuerdo,id_producto,descripcion,cantidad,precio,tasa) VALUES (?,?,?,?,?,?,?)",(empresa,id,l.producto,l.descripcion,l.cantidad,l.precio,l.tasa))?;}
            Ok(id)
        })?;
        Ok(respuesta(&s,id,StatusCode::CREATED))
    }).await
}
async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let acuerdo=acuerdo(db,empresa,sucursal,id)?;
        let lineas=lineas(db,empresa,sucursal,id)?;
        let ordenes=ordenes(db,empresa,sucursal,id)?;
        if s.json{return Ok(Json(json!({"data":{"acuerdo":acuerdo.json(),"lineas":lineas.iter().map(Linea::json).collect::<Vec<_>>(),"ordenes":ordenes.iter().map(|(id,numero,fecha,total,estado,anulado,secuencia)|json!({"id":id,"numero":numero,"fecha":fecha,"total":total,"estado_aprobacion":estado,"anulado_at":anulado,"secuencia":secuencia})).collect::<Vec<_>>()}})).into_response());}
        let hoy=fecha(db)?.0;
        let periodo=s.periodo(db)?;
        let mut bytes=[0u8;16];getrandom::fill(&mut bytes).map_err(|_|Error::Base)?;
        let clave=bytes.iter().map(|b|format!("{b:02x}")).collect::<String>();
        let html=render_detalle(&acuerdo,&lineas,&ordenes,&hoy,periodo,&clave,s.cuenta.permiso(PERMISO,"escribir"),s.cuenta.permiso(PERMISO,"actualizar"));
        s.pagina(db,"Acuerdo marco",MENU,&html)
    }).await
}
async fn activar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        lectura(&s)?;let (empresa,sucursal)=ambito(&s)?;
        transaccion_empresa(db,empresa,|db|{
            let a=acuerdo(db,empresa,sucursal,id)?;
            if a.estado!="borrador" || a.hasta<fecha(db)?.0{return Err(Error::Conflicto("Solo se puede activar un borrador con vigencia pendiente."));}
            proveedor_activo(db,empresa,a.proveedor_id)?;
            db.exec_drop("UPDATE com_acuerdos_compra SET estado='activo',activado_por=?,activado_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?",(s.cuenta.usuario.id,empresa,sucursal,id))?;Ok(())
        })?;Ok(respuesta(&s,id,StatusCode::OK))
    }).await
}
async fn cerrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        lectura(&s)?;let (empresa,sucursal)=ambito(&s)?;let motivo=requerido(&v,"motivo",500)?;
        transaccion_empresa(db,empresa,|db|{
            if acuerdo(db,empresa,sucursal,id)?.estado=="cerrado"{return Err(Error::Conflicto("El acuerdo ya está cerrado."));}
            db.exec_drop("UPDATE com_acuerdos_compra SET estado='cerrado',cerrado_por=?,cerrado_at=CURRENT_TIMESTAMP,motivo_cierre=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?",(s.cuenta.usuario.id,motivo,empresa,sucursal,id))?;Ok(())
        })?;Ok(respuesta(&s,id,StatusCode::OK))
    }).await
}
async fn liberar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        lectura(&s)?;let (empresa,sucursal)=ambito(&s)?;let periodo=s.periodo(db)?;
        let clave=requerido(&v,"clave_operacion",32)?;
        if clave.len()!=32 || !clave.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){return Err(Error::Campo("clave_operacion","Referencia de operación inválida."));}
        let emision=fecha_campo(&v,"fecha")?;
        let cantidades=v["cantidades"].as_object().filter(|m|(1..=100).contains(&m.len())).ok_or(Error::Campo("cantidades","Indica las cantidades a pedir."))?;
        let (orden,creada)=transaccion_empresa(db,empresa,|db|{
            let a=acuerdo(db,empresa,sucursal,id)?;
            let reintento:Option<(u64,u64,u64)>=db.exec_first("SELECT id_orden,id_acuerdo,id_sucursal FROM com_ordenes_acuerdo_compra WHERE id_empresa=? AND clave_operacion=?",(empresa,clave))?;
            if let Some((orden,acuerdo,sucursal_anterior))=reintento{if acuerdo!=id||sucursal_anterior!=sucursal{return Err(Error::Conflicto("La referencia de operación ya está en uso."));}return Ok((orden,false));}
            let hoy=fecha(db)?.0;
            if !a.vigente(&hoy){return Err(Error::Conflicto("El acuerdo debe estar activo y vigente."));}
            if emision<a.desde.as_str()||emision>a.hasta.as_str(){return Err(Error::Campo("fecha","La orden debe emitirse dentro de la vigencia del acuerdo."));}
            let catalogo:BTreeMap<u64,Linea>=lineas(db,empresa,sucursal,id)?.into_iter().map(|l|(l.id,l)).collect();
            let mut pedido=Vec::new();
            for (clave, valor) in cantidades {
                let identificador=clave.parse::<u64>().ok().filter(|n|n.to_string()==*clave).ok_or(Error::Campo("cantidades","Revisa las líneas del acuerdo."))?;
                let linea=catalogo.get(&identificador).ok_or(Error::Campo("cantidades","La línea no pertenece al acuerdo."))?;
                let cantidad=if valor.is_null()||valor.as_str().is_some_and(|s|s.trim().is_empty()){0}else{compra::numero(Some(valor),3).filter(|c|*c<=1_000_000_000).ok_or(Error::Campo("cantidades","Ingresa cantidades válidas."))?};
                if cantidad>linea.disponible(){return Err(Error::Campo("cantidades","La cantidad solicitada supera el saldo disponible."));}
                if cantidad>0{pedido.push(json!({"id_producto":linea.producto,"descripcion":linea.descripcion,"cantidad":decimal(cantidad,3),"precio":decimal(linea.precio,4),"tasa":decimal(linea.tasa,2)}));}
            }
            if pedido.is_empty(){return Err(Error::Campo("cantidades","Indica al menos una cantidad mayor que cero."));}
            let secuencia:u64=db.exec_first("SELECT COALESCE(MAX(secuencia),0)+1 FROM com_ordenes_acuerdo_compra WHERE id_empresa=? AND id_sucursal=? AND id_acuerdo=?",(empresa,sucursal,id))?.unwrap_or(1);
            let datos=json!({"numero":format!("AC-{id}-{secuencia:03}"),"id_tercero":a.proveedor_id,"fecha":emision,"observacion":format!("Acuerdo marco {}",a.numero),"lineas":pedido});
            let (orden,_)=compra::guardar_orden_en_transaccion(db,&Ambito{empresa,sucursal,periodo},s.cuenta.usuario.id,&s.cuenta.nombre,&datos,None).map_err(compatibilidad)?;
            db.exec_drop("INSERT INTO com_ordenes_acuerdo_compra (id_orden,id_empresa,id_sucursal,id_acuerdo,clave_operacion,secuencia) VALUES (?,?,?,?,?,?)",(orden,empresa,sucursal,id,clave,secuencia))?;
            Ok((orden,true))
        })?;
        Ok(if s.json{(if creada{StatusCode::CREATED}else{StatusCode::OK},Json(json!({"data":{"id":orden,"id_acuerdo":id}}))).into_response()}else{Redirect::to(&format!("{RUTA}/{id}")).into_response()})
    }).await
}

fn render_lista(
    acuerdos: &[Acuerdo],
    q: &str,
    estado: &str,
    pagina: u64,
    total: u64,
    hoy: &str,
    crear: bool,
) -> String {
    let alta = if crear {
        format!(
            r#"<a class="btn btn-primary" href="{RUTA}/crear"><i class="bi bi-plus-lg"></i> Nuevo acuerdo</a>"#
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap align-items-center justify-content-between gap-3"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-file-earmark-check"></i></span><div><h1 class="mb-0 fs-3 fw-semibold">Acuerdos marco de compra</h1><p class="mb-0 text-body-secondary">Compras</p></div></div>{alta}</div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio"><form action="{RUTA}" class="row g-2 align-items-end m-0 p-3 border-bottom"><div class="col-md-5"><label class="form-label" for="acuerdo-q">Buscar</label><input class="form-control" id="acuerdo-q" name="q" value="{}" placeholder="Número o proveedor" maxlength="120"></div><div class="col-md-3"><label class="form-label" for="acuerdo-estado">Estado</label><select id="acuerdo-estado" name="estado" class="form-select">"#,
        e(q)
    );
    for (valor, nombre) in [
        ("", "Todos"),
        ("borrador", "Borrador"),
        ("activo", "Activo"),
        ("cerrado", "Cerrado"),
    ] {
        write!(
            html,
            r#"<option value="{valor}" {}>{nombre}</option>"#,
            if estado == valor { "selected" } else { "" }
        )
        .unwrap();
    }
    html.push_str(r#"</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button> <a class="btn btn-outline-secondary" href="/compras/ordenes-compra">Órdenes de compra</a></div></form><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Proveedor</th><th>Desde</th><th>Hasta</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
    for a in acuerdos {
        write!(html,r#"<tr><td><strong>{}</strong></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{}" title="Ver acuerdo" aria-label="Ver acuerdo"><i class="bi bi-eye"></i></a></td></tr>"#,e(&a.numero),e(&a.proveedor),e(&a.desde),e(&a.hasta),a.etiqueta(hoy),a.id).unwrap();
    }
    if acuerdos.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center text-body-secondary p-5">Todavía no hay acuerdos para esta consulta.</td></tr>"#);
    }
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>{total} registros</small><div class="d-flex gap-2">"#).unwrap();
    let q = super::codificar_consulta(q);
    if pagina > 1 {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?q={q}&amp;estado={estado}&amp;page={}">Anterior</a>"#,pagina-1).unwrap();
    }
    if pagina * 25 < total {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?q={q}&amp;estado={estado}&amp;page={}">Siguiente</a>"#,pagina+1).unwrap();
    }
    html.push_str("</div></div></div></div></div>");
    html
}

fn render_formulario(hoy: &str, hasta: &str) -> String {
    let fila = |i: &str| {
        format!(
            r#"<fieldset class="rounded border p-3" data-comercial-linea><legend class="visually-hidden">Línea del acuerdo</legend><div class="row g-2"><div class="col-md-6"><label class="form-label" for="ac-{i}-producto">Producto o servicio</label><select id="ac-{i}-producto" name="lineas[{i}][id_producto]" class="form-select" data-select2-url="/compras/ordenes-compra/opciones/productos" data-select2-min="0" data-select2-placeholder="Seleccionar producto" required><option></option></select></div><div class="col-md-6"><label class="form-label" for="ac-{i}-concepto">Concepto</label><input class="form-control" id="ac-{i}-concepto" name="lineas[{i}][descripcion]" maxlength="255"></div><div class="col-sm"><label class="form-label" for="ac-{i}-cantidad">Cantidad contratada</label><input class="form-control" id="ac-{i}-cantidad" name="lineas[{i}][cantidad]" type="number" min="0.001" max="1000000" step="0.001" value="1" required></div><div class="col-sm"><label class="form-label" for="ac-{i}-precio">Precio unitario</label><input class="form-control" id="ac-{i}-precio" name="lineas[{i}][precio]" type="number" min="0.0001" max="100000" step="0.0001" required></div><div class="col-sm"><label class="form-label" for="ac-{i}-tasa">Impuesto (%)</label><input class="form-control" id="ac-{i}-tasa" name="lineas[{i}][tasa]" type="number" min="0" max="100" step="0.01" value="0"></div><div class="col-auto align-self-end"><button class="btn btn-outline-danger" type="button" data-comercial-quitar aria-label="Quitar línea"><i class="bi bi-trash3"></i></button></div></div></fieldset>"#
        )
    };
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Acuerdos marco de compra</a><h1>Nuevo acuerdo marco</h1><p>Vigencia de cantidades y precios pactados · USD</p></div></header><form method="post" action="{RUTA}" class="factura-distribucion" data-comercial-documento data-compras-resumen><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-truck"></i> Proveedor y condiciones</h2><div class="row g-3"><div class="col-md-7"><label class="form-label" for="ac-proveedor">Proveedor</label><select class="form-select" id="ac-proveedor" name="id_proveedor" data-select2-url="/comercial/terceros/orden-compra" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar proveedor" required><option></option></select></div><div class="col-md-5"><label class="form-label" for="ac-numero">Número o referencia del acuerdo</label><input class="form-control" id="ac-numero" name="numero" maxlength="60" required></div><div class="col-md-6"><label class="form-label" for="ac-desde">Vigente desde</label><input class="form-control" id="ac-desde" name="vigente_desde" type="date" value="{hoy}" required></div><div class="col-md-6"><label class="form-label" for="ac-hasta">Vigente hasta</label><input class="form-control" id="ac-hasta" name="vigente_hasta" type="date" value="{hasta}" required></div></div></section><section class="factura-seccion factura-detalle"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-box-seam"></i> Cantidades y precios contratados</h2><button type="button" class="btn btn-sm btn-outline-primary" data-comercial-agregar><i class="bi bi-plus-lg"></i> Agregar línea</button></div><div class="d-grid gap-2" data-comercial-lineas>{}</div><template data-comercial-plantilla>{}</template></section><section class="factura-seccion"><label for="ac-observacion" class="form-label">Condiciones comerciales</label><textarea id="ac-observacion" name="observacion" class="form-control" rows="3" maxlength="500"></textarea></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator"></i> Compromiso máximo estimado</h2><dl class="factura-totales" aria-live="polite"><div><dt>Subtotal</dt><dd data-compras-subtotal>$0,00</dd></div><div><dt>Impuesto</dt><dd data-compras-impuesto>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-compras-total>$0,00</dd></div></dl><p class="text-body-secondary small">Las órdenes se generarán después de activar el acuerdo.</p><button class="btn btn-primary w-100">Guardar borrador</button></section></aside></form></div></main>"#,
        fila("0"),
        fila("__INDICE__")
    )
}

fn render_detalle(
    a: &Acuerdo,
    lineas: &[Linea],
    ordenes: &[Orden],
    hoy: &str,
    periodo: u16,
    clave: &str,
    escribir: bool,
    actualizar: bool,
) -> String {
    let id = a.id;
    let inicio_periodo = format!("{periodo}-01-01");
    let fin_periodo = format!("{periodo}-12-31");
    let liberar =
        a.vigente(hoy) && escribir && hoy >= inicio_periodo.as_str() && hoy <= fin_periodo.as_str();
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Acuerdos marco de compra</a><h1>{}</h1><p>{} · {}</p></div></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Vigencia y condiciones</h2><dl class="row mb-0"><dt class="col-sm-3">Proveedor</dt><dd class="col-sm-9">{}</dd><dt class="col-sm-3">Vigencia</dt><dd class="col-sm-9">{} a {}</dd><dt class="col-sm-3">Condiciones</dt><dd class="col-sm-9">{}</dd>"#,
        e(&a.numero),
        e(&a.proveedor),
        a.etiqueta(hoy),
        e(&a.proveedor),
        e(&a.desde),
        e(&a.hasta),
        e(a.observacion.as_deref().unwrap_or("—"))
    );
    if let Some(motivo) = &a.motivo {
        write!(
            html,
            r#"<dt class="col-sm-3">Motivo de cierre</dt><dd class="col-sm-9">{}</dd>"#,
            e(motivo)
        )
        .unwrap();
    }
    html.push_str("</dl></section><section class=\"factura-seccion\"><h2>Cantidades contratadas y utilizadas</h2>");
    if liberar {
        write!(html,r#"<form method="post" action="{RUTA}/{id}/liberar"><input type="hidden" name="clave_operacion" value="{clave}">"#).unwrap();
    }
    html.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Producto o servicio</th><th class="text-end">Precio USD</th><th class="text-end">Contratado</th><th class="text-end">Comprometido</th><th class="text-end">Disponible</th>"#);
    if liberar {
        html.push_str("<th>Cantidad a pedir</th>");
    }
    html.push_str("</tr></thead><tbody>");
    for l in lineas {
        write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end fw-semibold">{}</td>"#,e(&l.descripcion),decimal(l.precio,4),decimal(l.cantidad,3),decimal(l.comprometida,3),decimal(l.disponible(),3)).unwrap();
        if liberar {
            write!(html,r#"<td><input type="number" name="cantidades[{}]" aria-label="Cantidad a pedir de {}" class="form-control" min="0" max="{}" step="0.001" value="0"></td>"#,l.id,e(&l.descripcion),decimal(l.disponible(),3)).unwrap();
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div>");
    if liberar {
        write!(html,r#"<div class="row g-2 align-items-end"><div class="col-md-4"><label class="form-label" for="ac-fecha">Fecha de orden</label><input id="ac-fecha" class="form-control" name="fecha" type="date" min="{}" max="{}" value="{hoy}" required></div><div class="col-auto"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Generar orden de compra</button></div></div></form>"#,a.desde.as_str().max(inicio_periodo.as_str()),a.hasta.as_str().min(fin_periodo.as_str())).unwrap();
    }
    html.push_str(r#"</section><section class="factura-seccion"><h2>Órdenes generadas</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Número</th><th>Fecha</th><th>Estado</th><th class="text-end">Total USD</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
    for (orden, numero, fecha, total, estado, anulado, _) in ordenes {
        let estado = if anulado.is_some() {
            "Anulada"
        } else {
            match estado.as_deref() {
                Some("pendiente") => "Pendiente",
                Some("aprobada") => "Aprobada",
                Some("rechazada") => "Rechazada",
                _ => "Vigente",
            }
        };
        write!(html,r#"<tr><td>{}</td><td>{}</td><td>{estado}</td><td class="text-end">{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="/compras/ordenes-compra/{orden}" title="Ver orden" aria-label="Ver orden"><i class="bi bi-eye"></i></a></td></tr>"#,e(numero),e(fecha),decimal(*total,2)).unwrap();
    }
    if ordenes.is_empty() {
        html.push_str(
            r#"<tr><td colspan="5" class="text-body-secondary">Sin órdenes generadas.</td></tr>"#,
        );
    }
    write!(html,r#"</tbody></table></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Estado del acuerdo</h2><p class="fw-semibold">{}</p>"#,a.etiqueta(hoy)).unwrap();
    if actualizar && a.estado == "borrador" && a.hasta.as_str() >= hoy {
        write!(html,r#"<form method="post" action="{RUTA}/{id}/activar" class="mb-3"><button class="btn btn-primary w-100">Activar acuerdo</button></form>"#).unwrap();
    }
    if actualizar && a.estado != "cerrado" {
        write!(html,r#"<form method="post" action="{RUTA}/{id}/cerrar"><label class="form-label" for="ac-motivo">Motivo de cierre</label><textarea id="ac-motivo" name="motivo" class="form-control mb-2" maxlength="500" required></textarea><button class="btn btn-outline-danger w-100">Cerrar acuerdo</button></form>"#).unwrap();
    }
    html.push_str("</section></aside></div></div></main>");
    html
}
