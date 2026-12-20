use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value,json};
use std::{collections::HashMap,fmt::Write};
use crate::{
    modulos::{
        configuracion::{administracion::{self,Acceso,Error,Sesion},persistencia::marca},
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion,Consulta},
    vista_acceso::escapar as e,
};
use super::{dominio::Ambito,venta};

const RUTA:&str="/ventas/facturas-recurrentes";
const PERMISO:&str="ventas.documentos.index";
const NO_ENCONTRADO:Error=Error::Estado(StatusCode::NOT_FOUND);

pub(super) fn rutas()->Router<Estado>{
    Router::new()
        .route("/ventas/facturas-recurrentes",get(listado))
        .route("/ventas/facturas-recurrentes/{recurrencia}/estado",axum::routing::post(estado_serie))
        .route("/ventas/facturas-recurrentes/borradores/{borrador}",get(revisar).post(registrar))
}

fn ambito(db:&mut Conexion,s:&Sesion)->Result<Ambito,Error>{
    Ok(Ambito{empresa:s.empresa,sucursal:s.sucursal()?,periodo:s.periodo(db)?})
}

fn frecuencia(f:&str)->&str {
    match f {"semanal"=>"Semanal","mensual"=>"Mensual","anual"=>"Anual",otro=>otro}
}

async fn listado(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let pagina=|clave:&str|q.get(clave).map_or(Some(1),|v|v.parse::<u64>().ok())
            .filter(|p|(1..=100000).contains(p)).ok_or(Error::Campo("pagina","Revisa la página."));
        let (pb,ps)=(pagina("borradores")?,pagina("series")?);
        let tipo=db.sql("CHAR","TEXT");
        let borradores:Vec<(u64,String,String,String)>=db.exec(format!("SELECT p.id,CAST(p.fecha AS {tipo}),r.frecuencia,d.numero
            FROM com_facturas_programadas p JOIN com_recurrencias r ON r.id=p.id_recurrencia JOIN com_documentos d ON d.id_empresa=r.id_empresa AND d.id=r.id_documento
            WHERE r.id_empresa=? AND r.id_sucursal=? AND p.id_documento IS NULL ORDER BY p.fecha,p.id LIMIT 21 OFFSET ?"),(a.empresa,a.sucursal,(pb-1)*20))?;
        let series:Vec<(u64,String,String,String,bool)>=db.exec(format!("SELECT r.id,d.numero,r.frecuencia,CAST(r.proxima_fecha AS {tipo}),r.activa
            FROM com_recurrencias r JOIN com_documentos d ON d.id_empresa=r.id_empresa AND d.id=r.id_documento
            WHERE r.id_empresa=? AND r.id_sucursal=? ORDER BY r.activa DESC,r.proxima_fecha,r.id LIMIT 21 OFFSET ?"),(a.empresa,a.sucursal,(ps-1)*20))?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid">
            <header class="factura-cabecera"><div><a href="/ventas/documentos">Lista de ventas</a><h1>Facturas recurrentes</h1></div><a class="btn btn-primary" href="/ventas/documentos/crear">Nueva factura</a></header>
            <section class="factura-seccion mb-3"><h2>Borradores por revisar</h2><div class="table-responsive"><table class="table"><thead><tr><th>Origen</th><th>Fecha</th><th>Frecuencia</th><th>Acción</th></tr></thead><tbody>"#);
        if borradores.is_empty(){html.push_str("<tr><td colspan=\"4\">No hay borradores pendientes.</td></tr>");}
        for (id,dia,f,numero) in borradores.iter().take(20){
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td><a class="btn btn-sm btn-outline-primary" href="/ventas/documentos/crear?borrador={id}">Revisar</a></td></tr>"#,e(numero),e(dia),e(frecuencia(f))).unwrap();
        }
        html.push_str("</tbody></table></div>");
        paginas(&mut html,pb,ps,borradores.len()>20,true);
        html.push_str(r#"</section><section class="factura-seccion"><h2>Programaciones</h2><div class="table-responsive"><table class="table"><thead><tr><th>Factura de origen</th><th>Frecuencia</th><th>Próxima fecha</th><th>Estado</th><th>Acción</th></tr></thead><tbody>"#);
        if series.is_empty(){html.push_str("<tr><td colspan=\"5\">Todavía no hay programaciones.</td></tr>");}
        for (id,numero,f,dia,activa) in series.iter().take(20){
            write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>",e(numero),e(frecuencia(f)),e(dia),if *activa{"Activa"}else{"Pausada"}).unwrap();
            if s.cuenta.permiso(PERMISO,"actualizar"){
                write!(html,r#"<form method="post" action="{RUTA}/{id}/estado"><input type="hidden" name="activa" value="{}"><button class="btn btn-outline-secondary btn-sm">{}</button></form>"#,u8::from(!activa),if *activa{"Pausar"}else{"Reanudar"}).unwrap();
            }
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div>");
        paginas(&mut html,ps,pb,series.len()>20,false);
        html.push_str("</section></div></main>");
        s.pagina(db,"Facturas recurrentes",PERMISO,&html)
    }).await
}

fn paginas(html:&mut String,pagina:u64,otra:u64,mas:bool,borradores:bool){
    let (campo,otro)=if borradores{("borradores","series")}else{("series","borradores")};
    if pagina>1 {write!(html,r#"<a class="btn btn-sm btn-outline-secondary me-2" href="{RUTA}?{campo}={}&amp;{otro}={otra}">Anterior</a>"#,pagina-1).unwrap();}
    if mas {write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?{campo}={}&amp;{otro}={otra}">Siguiente</a>"#,pagina+1).unwrap();}
}

async fn estado_serie(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>,request:Request)->Response{
    let datos=match administracion::datos(request).await{Ok(v)=>v,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let activa=match &datos["activa"]{Value::Bool(v)=>*v,Value::String(v) if v=="1"=>true,Value::String(v) if v=="0"=>false,Value::Number(v) if v.as_u64()==Some(1)=>true,Value::Number(v) if v.as_u64()==Some(0)=>false,_=>return Err(Error::Campo("activa","Selecciona el estado de la programación."))};
        crate::modulos::contabilidad::transaccion_empresa(db,a.empresa,|db|{
            if db.exec_first::<u64,_>("SELECT id FROM com_recurrencias WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",(a.empresa,a.sucursal,id))?.is_none(){return Err(NO_ENCONTRADO);}
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE com_recurrencias SET activa=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(activa,a.empresa,a.sucursal,id))?;
            Ok(())
        })?;
        Ok(if s.json{Json(json!({"data":{"id":id,"activa":activa}})).into_response()}else{Redirect::to(RUTA).into_response()})
    }).await
}

fn borrador(db:&mut Conexion,a:&Ambito,id:u64)->Result<(String,Value),Error>{
    let texto=db.sql("CHAR","TEXT");
    let (dia,datos):(String,String)=db.exec_first(format!("SELECT CAST(p.fecha AS {texto}),r.datos FROM com_facturas_programadas p
        JOIN com_recurrencias r ON r.id=p.id_recurrencia WHERE r.id_empresa=? AND r.id_sucursal=? AND p.id=? AND p.id_documento IS NULL"),
        (a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok((dia,serde_json::from_str(&datos).map_err(|_|Error::Base)?))
}

async fn revisar(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (dia,datos)=borrador(db,&a,id)?;
        let (hoy,_)=fecha(db)?;
        let cliente=administracion::entero(&datos["id_tercero"]).ok_or(Error::Base)?;
        let nombre:String=db.exec_first("SELECT CONCAT(p.nombre,' ',COALESCE(p.apellido,'')) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.id=? AND c.activo AND c.deleted_at IS NULL",(a.empresa,cliente))?
            .ok_or(Error::Campo("id_tercero","El cliente programado debe estar activo."))?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}">Facturas recurrentes</a><h1>Revisar factura programada</h1></div></header>
            <section class="factura-seccion"><h2>{}</h2><p>Fecha programada {}</p><table class="table"><thead><tr><th>Concepto</th><th>Cantidad</th><th>Precio unitario</th></tr></thead><tbody>"#,e(&nombre),e(&dia));
        for linea in datos["lineas"].as_array().ok_or(Error::Base)? {
            let valor=|k:&str|linea[k].as_str().map(str::to_owned).unwrap_or_else(||linea[k].to_string());
            write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td></tr>",e(linea["descripcion"].as_str().unwrap_or("Producto programado")),e(&valor("cantidad")),e(&valor("precio"))).unwrap();
        }
        let fecha=if dia.starts_with(&a.periodo.to_string())&&dia<=hoy{dia}else{hoy.clone()};
        write!(html,r#"</tbody></table><form method="post" action="{RUTA}/borradores/{id}" class="row g-3"><label class="col-md-5">Fecha de emisión<input type="date" name="fecha" class="form-control" value="{}" max="{}" required></label><div class="col-12"><button class="btn btn-primary">Confirmar factura</button></div></form></section></div></main>"#,e(&fecha),e(&hoy)).unwrap();
        s.pagina(db,"Revisar factura programada",PERMISO,&html)
    }).await
}

async fn registrar(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>,request:Request)->Response{
    let v=match administracion::datos(request).await{Ok(v)=>v,Err(r)=>return r};
    let fiscal=estado.fiscal;
    let proyecto=estado.raiz_proyecto.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let (_,mut datos)=borrador(db,&a,id)?;
        let (hoy,_)=fecha(db)?;
        datos["fecha"]=v["fecha"].clone();
        datos["borrador"]=json!(id);
        let guardada=venta::guardar(db,&a,s.cuenta.usuario.id,&hoy,fiscal,&datos,&proyecto).map_err(super::recepcion::compatibilidad)?;
        let destino=format!("/ventas/documentos/{}",guardada.id);
        Ok(if s.json{(StatusCode::CREATED,Json(json!({"data":{"id":guardada.id,"url":destino}}))).into_response()}else{Redirect::to(&destino).into_response()})
    }).await
}
