use super::{
    apertura,
    archivo::{self, Fila},
    documento_multipart,
};
use crate::{
    modulos::{
        activos_fijos,
        comercial::{buscar_saldo, compatibilidad_contable, compra, vincular_saldo},
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap,HashMap,HashSet}, fmt::Write};

const BASE: &str = "/configuracion/importaciones/datos";
const MENU: &str = "configuracion.importaciones.index";
const LIMITE: usize = 1000;
const MAX_ARCHIVO: usize = 4 * 1024 * 1024;
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Clase {
    Activos,
    Medicamentos,
    Clientes,
    Proveedores,
    Bancos,
    Cajas,
    Obligaciones,
    Prestamos,
    Contables,
}
impl Clase {
    const TODAS: [Self; 9] = [
        Self::Activos,
        Self::Medicamentos,
        Self::Clientes,
        Self::Proveedores,
        Self::Bancos,
        Self::Cajas,
        Self::Obligaciones,
        Self::Prestamos,
        Self::Contables,
    ];
    fn clave(self) -> &'static str {
        match self {
            Self::Activos => "activos",
            Self::Medicamentos => "medicamentos",
            Self::Clientes => "saldos-clientes",
            Self::Proveedores => "saldos-proveedores",
            Self::Bancos => "saldos-bancos",
            Self::Cajas => "saldos-cajas",
            Self::Obligaciones => "saldos-obligaciones",
            Self::Prestamos => "saldos-prestamos",
            Self::Contables => "saldos-contables",
        }
    }
    fn titulo(self) -> &'static str {
        match self {
            Self::Activos => "Activos fijos",
            Self::Medicamentos => "Medicamentos",
            Self::Clientes => "Saldos iniciales de clientes",
            Self::Proveedores => "Saldos iniciales de proveedores",
            Self::Bancos => "Saldos iniciales de bancos",
            Self::Cajas => "Saldos iniciales de cajas",
            Self::Obligaciones => "Saldos iniciales de obligaciones bancarias",
            Self::Prestamos => "Saldos iniciales de préstamos a empleados",
            Self::Contables => "Otros saldos iniciales contables",
        }
    }
    fn icono(self) -> &'static str {
        match self {
            Self::Activos => "bi-building",
            Self::Medicamentos => "bi-capsule",
            Self::Clientes => "bi-person-check",
            Self::Proveedores => "bi-truck",
            Self::Bancos => "bi-bank",
            Self::Cajas => "bi-cash-stack",
            Self::Obligaciones => "bi-bank2",
            Self::Prestamos => "bi-person-wallet",
            Self::Contables => "bi-journal-bookmark",
        }
    }
    fn ayuda(self) -> &'static str {
        match self {
            Self::Activos => {
                "Registra el valor en libros de apertura y vida útil restante, con su asiento de apertura. Usa códigos de subtipos y ubicaciones existentes. La fecha corresponde al inicio de reconocimiento en Aitrol."
            }
            Self::Medicamentos => {
                "Importa productos de la categoría MEDICAMENTOS, con principio activo, concentración, presentación, precio de venta e IVA. Indica Sí, No, el porcentaje vigente o el tratamiento de IVA. Puedes incluir existencias iniciales valorizadas; se contabilizan con fecha de hoy. Una nueva carga completa el IVA pendiente de medicamentos existentes."
            }
            Self::Clientes => {
                "Carga documentos pendientes de cobro por identificación del cliente y referencia. Se registran en cartera y contabilidad como saldos de apertura."
            }
            Self::Proveedores => {
                "Carga documentos pendientes de pago por identificación del proveedor y referencia. Se registran en cartera y contabilidad como saldos de apertura."
            }
            Self::Bancos => {
                "Registra el saldo inicial de cuentas bancarias USD activas sin movimientos anteriores y la contrapartida de patrimonio."
            }
            Self::Cajas => "Registra el efectivo existente en una caja USD activa sin movimientos anteriores.",
            Self::Obligaciones => "Registra el capital pendiente de un préstamo bancario, con acreedor, referencia, vencimiento y cuenta de pasivo. Se acredita la obligación y se debita la cuenta de patrimonio de apertura.",
            Self::Prestamos => "Registra el capital de préstamos previamente entregados que todavía deben los empleados. Se incorpora al plan de cuotas y a cuentas por cobrar, sin un nuevo desembolso de efectivo.",
            Self::Contables => "Carga otros activos, pasivos o patrimonio por cuenta auxiliar y naturaleza deudora o acreedora. Usa las aperturas específicas para los auxiliares de clientes, proveedores, bancos, inventarios y empleados.",
        }
    }
    fn columnas(self) -> &'static [&'static str] {
        match self {
            Self::Activos => &[
                "codigo",
                "nombre",
                "subtipo",
                "ubicacion",
                "fecha",
                "valor_apertura",
                "vida_util_meses",
                "valor_residual",
                "cuenta_patrimonio",
                "marca",
                "modelo",
                "serie",
                "descripcion",
            ],
            Self::Medicamentos => &[
                "codigo",
                "nombre",
                "principio_activo",
                "concentracion",
                "presentacion",
                "unidad",
                "precio_venta",
                "laboratorio",
                "cantidad_inicial",
                "costo_unitario_inicial",
                "bodega",
                "cuenta_patrimonio",
                "iva",
            ],
            Self::Clientes | Self::Proveedores => &[
                "identificacion",
                "referencia",
                "fecha",
                "importe",
                "plazo_dias",
                "cuenta_patrimonio",
            ],
            Self::Bancos => &["codigo_banco", "fecha", "importe", "cuenta_patrimonio"],
            Self::Cajas => &["codigo_caja","fecha","importe","cuenta_patrimonio"],
            Self::Obligaciones => &["acreedor","referencia","fecha","vencimiento","importe","cuenta","cuenta_patrimonio"],
            Self::Prestamos => &["codigo_empleado","referencia","fecha","importe","cuenta","cuenta_patrimonio"],
            Self::Contables => &["referencia","fecha","importe","naturaleza","cuenta","cuenta_patrimonio"],
        }
    }
    fn requeridas(self) -> &'static [&'static str] {
        match self {
            Self::Activos => &[
                "codigo",
                "nombre",
                "subtipo",
                "ubicacion",
                "fecha",
                "valor_apertura",
                "vida_util_meses",
                "cuenta_patrimonio",
            ],
            Self::Medicamentos => &[
                "codigo",
                "nombre",
                "principio_activo",
                "concentracion",
                "presentacion",
            ],
            Self::Clientes | Self::Proveedores => &[
                "identificacion",
                "referencia",
                "fecha",
                "importe",
                "cuenta_patrimonio",
            ],
            Self::Bancos => self.columnas(),
            Self::Cajas | Self::Prestamos | Self::Contables => self.columnas(),
            Self::Obligaciones => &["acreedor","referencia","fecha","importe","cuenta","cuenta_patrimonio"],
        }
    }
    fn desde(clave: &str) -> Result<Self, Error> {
        Self::TODAS
            .into_iter()
            .find(|c| c.clave() == clave)
            .ok_or(NO_ENCONTRADO)
    }
    fn ruta(self) -> String {
        format!("{BASE}/{}", self.clave())
    }
    fn saldo(self)->bool { !matches!(self,Self::Activos|Self::Medicamentos) }
    fn plantilla_excel(self)->&'static [u8]{
        match self {
            Self::Activos=>include_bytes!("../../../../../resources/plantillas-saldos/activos.xlsx"),
            Self::Medicamentos=>include_bytes!("../../../../../resources/plantillas-saldos/medicamentos.xlsx"),
            Self::Clientes=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-clientes.xlsx"),
            Self::Proveedores=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-proveedores.xlsx"),
            Self::Bancos=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-bancos.xlsx"),
            Self::Cajas=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-cajas.xlsx"),
            Self::Obligaciones=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-obligaciones.xlsx"),
            Self::Prestamos=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-prestamos.xlsx"),
            Self::Contables=>include_bytes!("../../../../../resources/plantillas-saldos/saldos-contables.xlsx"),
        }
    }
}

pub(crate) fn tarjetas(html: &mut String, saldos: bool) {
    for clase in Clase::TODAS.into_iter().filter(|clase| clase.saldo() == saldos) {
        write!(html,r#"<div class="col"><section class="card h-100"><div class="card-body d-flex flex-column align-items-start gap-2"><h2 class="h5 mb-0"><i class="bi {} me-2" aria-hidden="true"></i>{}</h2><p class="text-body-secondary">{}</p><div class="d-flex flex-wrap gap-2 mt-auto"><a href="{}" class="btn btn-outline-primary">Importar Excel</a>"#,clase.icono(),clase.titulo(),clase.ayuda(),clase.ruta()).unwrap();
        if clase.saldo(){write!(html,r#"<a href="{}/manual" class="btn btn-primary">Registrar saldo</a>"#,clase.ruta()).unwrap();}
        html.push_str("</div></div></section></div>");
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/configuracion/importaciones/datos/{clase}",
            get(inicio)
                .post(subir)
                .layer(DefaultBodyLimit::max(MAX_ARCHIVO + 64 * 1024)),
        )
        .route(
            "/configuracion/importaciones/datos/{clase}/plantilla",
            get(plantilla),
        )
        .route("/configuracion/importaciones/datos/{clase}/plantilla-excel",get(plantilla_excel))
        .route("/configuracion/importaciones/datos/{clase}/manual",get(manual).post(preparar_manual))
        .route("/configuracion/importaciones/datos/{clase}/opciones/{campo}",get(opciones_manual).post(vincular_manual))
        .route("/clientes/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-clientes/manual")}))
        .route("/proveedores/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-proveedores/manual")}))
        .route("/caja-bancos/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-bancos/manual")}))
        .route("/caja-bancos/cajas/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-cajas/manual")}))
        .route("/caja-bancos/obligaciones-bancarias/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-obligaciones/manual")}))
        .route("/rrhh/prestamos/saldos-iniciales",get(||async{Redirect::to("/configuracion/importaciones/datos/saldos-prestamos/manual")}))
        .route("/contabilidad/saldos-iniciales",get(hub))
        .route(
            "/configuracion/importaciones/datos/{clase}/{id}",
            get(revision),
        )
        .route(
            "/configuracion/importaciones/datos/{clase}/{id}/confirmar",
            post(confirmar),
        )
}

async fn hub(State(estado):State<Estado>,headers:HeaderMap)->Response{
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,move|db,s|{
        let mut html=String::from(r#"<main class="app-content py-3"><div class="container-fluid"><h1 class="h3">Saldos iniciales</h1>
            <p class="text-body-secondary">Registra los saldos pendientes a la fecha de apertura con sus cuentas y contrapartidas de patrimonio.</p><div class="row row-cols-1 row-cols-md-2 row-cols-xl-3 g-3">"#);
        tarjetas(&mut html,true);
        tarjetas(&mut html,false);
        html.push_str(r#"</div><div class="mt-3"><a class="btn btn-outline-primary" href="/configuracion/importaciones">Inventario inicial y demás importaciones</a></div></div></main>"#);
        s.pagina(db,"Saldos iniciales","contabilidad.asientos.index",&html)
    }).await
}

async fn plantilla_excel(State(estado):State<Estado>,headers:HeaderMap,Path(clave):Path<String>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,move|_,_|{
        let c=Clase::desde(&clave)?;
        let nombre=header::HeaderValue::from_str(&format!("attachment; filename=\"plantilla-{}.xlsx\"",c.clave())).map_err(|_|Error::Base)?;
        Ok(([(header::CONTENT_TYPE,header::HeaderValue::from_static("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")),
            (header::CACHE_CONTROL,header::HeaderValue::from_static("private, no-store")),(header::CONTENT_DISPOSITION,nombre)],c.plantilla_excel().to_vec()).into_response())
    }).await
}

fn etiqueta_campo(campo:&str)->&str{
    match campo {
        "identificacion"=>"Cliente o proveedor",
        "codigo_banco"=>"Cuenta bancaria",
        "codigo_caja"=>"Caja",
        "codigo_empleado"=>"Empleado",
        "cuenta_patrimonio"=>"Contrapartida de patrimonio",
        "cuenta"=>"Cuenta contable del saldo",
        "referencia"=>"Referencia única del saldo",
        "fecha"=>"Fecha de apertura",
        "importe"=>"Saldo pendiente (USD)",
        "plazo_dias"=>"Días de crédito",
        "acreedor"=>"Entidad financiera",
        "vencimiento"=>"Fecha de vencimiento",
        "naturaleza"=>"Naturaleza contable",
        otro=>otro,
    }
}

async fn manual(State(estado):State<Estado>,headers:HeaderMap,Path(clave):Path<String>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,move|db,s|{
        let c=Clase::desde(&clave)?;
        if !c.saldo(){return Err(NO_ENCONTRADO);}
        sucursal(db,&s)?;
        let ruta=c.ruta();
        let (hoy,_)=fecha(db)?;
        let mut html=cabecera(c);
        write!(html,r#"<section class="card"><div class="card-body"><h2 class="h5">Registrar un saldo inicial</h2><p class="text-body-secondary">{}</p><form method="post" action="{ruta}/manual" class="row g-3">"#,e(c.ayuda())).unwrap();
        for &campo in c.columnas(){
            let requerido=if c.requeridas().contains(&campo){"required"}else{""};
            let etiqueta = match (c, campo) {
                (Clase::Clientes, "identificacion") => "Cliente",
                (Clase::Proveedores, "identificacion") => "Proveedor",
                _ => etiqueta_campo(campo),
            };
            write!(html,r#"<label class="col-md-6"><span class="form-label d-block">{etiqueta}</span>"#).unwrap();
            match campo {
                "identificacion"=>{
                    let rol = if c == Clase::Proveedores { "proveedor" } else { "cliente" };
                    write!(html,r#"<select class="form-select" name="{campo}" data-select2-url="{ruta}/opciones/{campo}" data-tercero-vincular="{rol}" data-tercero-valor="identificacion" data-select2-min="0" data-select2-placeholder="Buscar por nombre o identificación" {requerido}><option value=""></option></select>"#).unwrap();
                }
                "codigo_banco"|"codigo_caja"|"codigo_empleado"|"cuenta"|"cuenta_patrimonio"=>{
                    write!(html,r#"<select class="form-select" name="{campo}" data-select2-url="{ruta}/opciones/{campo}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {requerido}><option value=""></option></select>"#).unwrap();
                }
                "naturaleza"=>html.push_str(r#"<select class="form-select" name="naturaleza" required><option value="">Seleccionar</option><option value="debe">Debe · saldo deudor</option><option value="haber">Haber · saldo acreedor</option></select>"#),
                "fecha"=>write!(html,r#"<input class="form-control" name="{campo}" type="date" max="{hoy}" value="{hoy}" {requerido}>"#).unwrap(),
                "vencimiento"=>html.push_str(r#"<input class="form-control" name="vencimiento" type="date">"#),
                "importe"=>html.push_str(r#"<input class="form-control" name="importe" type="number" min="0.01" max="1000000000" step="0.01" required>"#),
                "plazo_dias"=>html.push_str(r#"<input class="form-control" name="plazo_dias" type="number" min="0" max="36500" value="0">"#),
                _=>write!(html,r#"<input class="form-control" name="{campo}" {requerido} maxlength="{}">"#,if campo=="acreedor"{160}else{80}).unwrap(),
            }
            html.push_str("</label>");
        }
        write!(html,r#"<div class="col-12 d-flex flex-wrap gap-2"><button type="submit" class="btn btn-primary">Revisar y contabilizar</button><a href="{ruta}" class="btn btn-outline-secondary">Importar Excel y ver historial</a><a href="/contabilidad/saldos-iniciales" class="btn btn-outline-secondary">Todos los saldos iniciales</a></div></form></div></section></div></div>"#).unwrap();
        s.pagina(db,c.titulo(),MENU,&html)
    }).await
}

async fn opciones_manual(State(estado):State<Estado>,headers:HeaderMap,Path((clave,campo)):Path<(String,String)>,Query(q):Query<HashMap<String,String>>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,move|db,s|{
        let c=Clase::desde(&clave)?;
        if !c.saldo()||!c.columnas().contains(&campo.as_str()){return Err(NO_ENCONTRADO);}
        let suc=sucursal(db,&s)?;
        if campo == "identificacion" && matches!(c, Clase::Clientes | Clase::Proveedores) {
            return buscar_saldo(db, &s, &q, c == Clase::Proveedores);
        }
        let (patron,salto,inicial)=crate::modulos::selectores::consulta(&q).ok_or(Error::Campo("q","Revisa la búsqueda."))?;
        let (sql,por_sucursal)=match (c,campo.as_str()){
            (Clase::Bancos,"codigo_banco")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND tipo='banco' AND moneda='USD' AND activo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",true),
            (Clase::Cajas,"codigo_caja")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND tipo='caja' AND moneda='USD' AND activo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",true),
            (Clase::Prestamos,"codigo_empleado")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM rh_empleados WHERE id_empresa=? AND id_sucursal=? AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",true),
            (_,"cuenta_patrimonio")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase='patrimonio' AND auxiliar AND activo AND NOT efectivo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",false),
            (Clase::Prestamos,"cuenta")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase='activo' AND auxiliar AND activo AND NOT efectivo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",false),
            (Clase::Obligaciones,"cuenta")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase='pasivo' AND auxiliar AND activo AND NOT efectivo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",false),
            (Clase::Contables,"cuenta")=>("SELECT codigo,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND clase IN ('activo','pasivo','patrimonio') AND auxiliar AND activo AND NOT efectivo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",false),
            _=>return Err(NO_ENCONTRADO),
        };
        let mut parametros=vec![mysql::Value::from(s.empresa)];
        if por_sucursal{parametros.push(suc.into());}
        parametros.extend([patron.clone().into(),patron.into(),salto.into()]);
        let filas:Vec<(String,String)>=db.exec(sql,mysql::Params::Positional(parametros))?;
        Ok(crate::modulos::selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn vincular_manual(State(estado):State<Estado>,headers:HeaderMap,Path((clave,campo)):Path<(String,String)>,request:Request)->Response{
    let datos=match administracion::datos(request).await{Ok(v)=>v,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|db,s|{
        let c = Clase::desde(&clave)?;
        if campo != "identificacion" || !matches!(c, Clase::Clientes | Clase::Proveedores) {
            return Err(NO_ENCONTRADO);
        }
        sucursal(db, &s)?;
        vincular_saldo(db, &s, &datos, c == Clase::Proveedores)
    }).await
}

async fn preparar_manual(State(estado):State<Estado>,headers:HeaderMap,Path(clave):Path<String>,request:Request)->Response{
    let datos=match administracion::datos(request).await{Ok(v)=>v,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|db,s|{
        let c=Clase::desde(&clave)?;
        if !c.saldo(){return Err(NO_ENCONTRADO);}
        let a=Ambito{empresa:s.empresa,sucursal:sucursal(db,&s)?,usuario:s.cuenta.usuario.id};
        let fila:Fila=c.columnas().iter().filter_map(|campo|{
            datos[*campo].as_str().map(str::trim).filter(|s|!s.is_empty()).map(|valor|((*campo).to_owned(),valor.to_owned()))
        }).collect();
        let (hoy,_)=fecha(db)?;
        let ordenada:BTreeMap<_,_>=fila.iter().collect();
        let huella=format!("{:x}",Sha256::digest(serde_json::to_vec(&("manual",ordenada)).map_err(|_|Error::Base)?));
        let id=transaccion_empresa(db,a.empresa,|db|{
            if let Some(id)=db.exec_first::<u64,_>("SELECT id FROM erp_importaciones_datos WHERE id_empresa=? AND id_sucursal=? AND clase=? AND huella=?",(a.empresa,a.sucursal,c.clave(),&huella))?{return Ok(id);}
            preparar(db,a,c,&fila,&hoy)?;
            let marca=marca(db);
            Ok(insertar_id(db,&format!("INSERT INTO erp_importaciones_datos(id_empresa,id_sucursal,id_usuario,clase,archivo,huella,filas,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"),
                (a.empresa,a.sucursal,a.usuario,c.clave(),"Registro manual",&huella,serde_json::to_string(&[fila]).map_err(|_|Error::Base)?))?)
        })?;
        let ruta=format!("{}/{id}",c.ruta());
        Ok(if s.json{(StatusCode::CREATED,Json(json!({"data":{"id":id,"revision":ruta}}))).into_response()}else{Redirect::to(&ruta).into_response()})
    }).await
}

fn sucursal(db: &mut Conexion, s: &Sesion) -> Result<u64, Error> {
    s.sucursal_disponible(db)?.ok_or(Error::Conflicto(
        "Selecciona una sucursal para importar los datos.",
    ))
}
fn cabecera(clase: Clase) -> String {
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><a href="/configuracion/importaciones" class="btn btn-sm btn-outline-secondary mb-3"><i class="bi bi-arrow-left me-1"></i>Importaciones de datos</a><div class="d-flex align-items-center gap-3 mb-3"><span class="clientes-icono"><i class="bi {}"></i></span><div><h1 class="h3 mb-0">{}</h1><p class="text-body-secondary mb-0">Carga masiva de datos</p></div></div>"#,
        clase.icono(),
        clase.titulo()
    )
}

async fn inicio(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Empresa,false,move|db,s|{
        let clase=Clase::desde(&clave)?;let suc=sucursal(db,&s)?;let ruta=clase.ruta();let mut html=cabecera(clase);
        if clase.saldo(){write!(html,r#"<div class="mb-3"><a class="btn btn-primary" href="{ruta}/manual"><i class="bi bi-plus-lg me-1"></i>Registro manual</a> <a class="btn btn-outline-secondary" href="/contabilidad/saldos-iniciales">Todos los saldos iniciales</a></div>"#).unwrap();}
        write!(html,r#"<section class="card mb-4"><div class="card-body"><div class="row g-3 align-items-end"><div class="col-md-5"><h2 class="h5">1. Descargar plantilla</h2><p class="small text-body-secondary">{}</p><div class="d-flex flex-wrap gap-2"><a class="btn btn-primary" href="{ruta}/plantilla-excel"><i class="bi bi-file-earmark-excel me-1"></i>Plantilla Excel</a><a class="btn btn-outline-primary" href="{ruta}/plantilla">CSV</a></div></div><div class="col-md-7"><h2 class="h5">2. Cargar y revisar</h2><form method="post" action="{ruta}" enctype="multipart/form-data"><label class="form-label" for="archivo-datos">Archivo Excel o CSV</label><input class="form-control" id="archivo-datos" type="file" name="archivo" accept=".xlsx,.csv" required><div class="form-text">Máximo 4 MB y {LIMITE} filas. CSV UTF-8 separado por punto y coma. Usa punto decimal y fechas AAAA-MM-DD.</div><button class="btn btn-primary mt-3"><i class="bi bi-cloud-arrow-up me-1"></i>Preparar revisión</button></form></div></div></div></section><section class="card"><div class="card-header"><h2 class="h5 mb-0">Historial de cargas</h2></div><div class="table-responsive"><table class="table mb-0"><thead><tr><th>Archivo</th><th>Estado</th><th>Fecha</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,clase.ayuda()).unwrap();
        let texto=db.sql("CHAR","TEXT");let lotes:Vec<(u64,String,String,Option<String>)>=db.exec(format!("SELECT id,archivo,estado,CAST(created_at AS {texto}) FROM erp_importaciones_datos WHERE id_empresa=? AND id_sucursal=? AND clase=? ORDER BY id DESC LIMIT 30"),(s.empresa,suc,clase.clave()))?;
        if lotes.is_empty(){html.push_str(r#"<tr><td colspan="4" class="text-center text-body-secondary py-4">Todavía no hay cargas.</td></tr>"#);}
        for (id,nombre,estado,fecha) in lotes{let etiqueta=if estado=="confirmada"{"Confirmada"}else{"Preparada"};write!(html,r#"<tr><td>{}</td><td>{etiqueta}</td><td>{}</td><td class="text-end"><a href="{ruta}/{id}" class="btn btn-sm btn-outline-primary" title="Ver carga" aria-label="Ver carga"><i class="bi bi-eye"></i></a></td></tr>"#,e(&nombre),e(fecha.as_deref().unwrap_or(""))).unwrap();}
        html.push_str("</tbody></table></div></section></div></div>");s.pagina(db,clase.titulo(),MENU,&html)
    }).await
}
async fn plantilla(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, move |_, _| {
        let c = Clase::desde(&clave)?;
        Ok((
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (header::CACHE_CONTROL, "private, no-store"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"plantilla-importacion.csv\"",
                ),
            ],
            format!("\u{feff}{}\r\n", c.columnas().join(";")),
        )
            .into_response())
    })
    .await
}
async fn subir(State(estado): State<Estado>, Path(clave): Path<String>, req: Request) -> Response {
    let headers = req.headers().clone();
    let tipo = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let Ok(bytes) = to_bytes(req.into_body(), MAX_ARCHIVO + 64 * 1024).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let Some(documento) = documento_multipart(&tipo, bytes) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|db,s|{
        let clase=Clase::desde(&clave)?;let suc=sucursal(db,&s)?;
        let nombre=documento["archivo"]["nombre"].as_str().filter(|n|!n.is_empty()&&n.chars().count()<=180).ok_or(Error::Campo("archivo","Selecciona un archivo válido."))?;
        let extension=nombre.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !matches!(extension.as_str(),"csv"|"xlsx"){return Err(Error::Campo("archivo","Selecciona un archivo XLSX o CSV."));}
        let bytes=STANDARD.decode(documento["archivo"]["base64"].as_str().unwrap_or("")).map_err(|_|Error::Campo("archivo","No se pudo leer el archivo."))?;
        if bytes.is_empty()||bytes.len()>MAX_ARCHIVO{return Err(Error::Campo("archivo","El archivo está vacío o supera 4 MB."));}
        let mut filas=archivo::leer_plantilla(&bytes,extension=="xlsx",clase.requeridas(),LIMITE).map_err(|m|Error::Campo("archivo",m))?;
        if filas.is_empty(){return Err(Error::Campo("archivo","La plantilla no contiene registros."));}
        for fila in &mut filas {
            for campo in ["fecha", "vencimiento"] {
                if let Some(fecha)=super::datos::fecha(fila.get(campo).cloned()) { fila.insert(campo.into(),fecha); }
            }
        }
        let huella=format!("{:x}",Sha256::digest(&bytes));let marca=marca(db);
        let id=transaccion_empresa(db,s.empresa,|db|{
            if let Some(id)=db.exec_first::<u64,_>("SELECT id FROM erp_importaciones_datos WHERE id_empresa=? AND id_sucursal=? AND clase=? AND huella=?",(s.empresa,suc,clase.clave(),&huella))?{return Ok(id);}
            Ok(insertar_id(db,&format!("INSERT INTO erp_importaciones_datos(id_empresa,id_sucursal,id_usuario,clase,archivo,huella,filas,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"),(s.empresa,suc,s.cuenta.usuario.id,clase.clave(),nombre,&huella,serde_json::to_string(&filas).map_err(|_|Error::Base)?))?)
        })?;
        if s.json{Ok((StatusCode::CREATED,Json(json!({"data":{"id":id,"revision":format!("{}/{id}",clase.ruta())}}))).into_response())}else{Ok(Redirect::to(&format!("{}/{id}",clase.ruta())).into_response())}
    }).await
}

#[derive(Clone, Copy)]
struct Ambito {
    empresa: u64,
    sucursal: u64,
    usuario: u64,
}
struct Lote {
    archivo: String,
    estado: String,
    filas: Vec<Fila>,
    resultados: Value,
}
fn lote(db: &mut Conexion, a: Ambito, clase: Clase, id: u64, bloqueo: bool) -> Result<Lote, Error> {
    let consulta = format!(
        "SELECT archivo,estado,filas,resultados FROM erp_importaciones_datos WHERE id_empresa=? AND id_sucursal=? AND clase=? AND id=?{}",
        if bloqueo { " FOR UPDATE" } else { "" }
    );
    let (archivo, estado, filas, resultados): (String, String, String, Option<String>) = db
        .exec_first(consulta, (a.empresa, a.sucursal, clase.clave(), id))?
        .ok_or(NO_ENCONTRADO)?;
    Ok(Lote {
        archivo,
        estado,
        filas: serde_json::from_str(&filas).map_err(|_| Error::Base)?,
        resultados: resultados
            .map(|r| serde_json::from_str(&r))
            .transpose()
            .map_err(|_| Error::Base)?
            .unwrap_or(Value::Null),
    })
}
fn texto<'a>(f: &'a Fila, c: &'static str, max: usize) -> Result<&'a str, Error> {
    f.get(c)
        .map(String::as_str)
        .filter(|s| !s.is_empty() && s.chars().count() <= max && !s.contains('\0'))
        .ok_or(Error::CampoDetallado(
            c.into(),
            format!("Completa {c} (hasta {max} caracteres)."),
        ))
}
fn opcional<'a>(f: &'a Fila, c: &'static str, max: usize) -> Result<Option<&'a str>, Error> {
    if f.contains_key(c) {
        texto(f, c, max).map(Some)
    } else {
        Ok(None)
    }
}
fn monto(f: &Fila, c: &'static str, escala: u32, min: u64, max: u64) -> Result<u64, Error> {
    compra::numero(
        f.get(c)
            .map(|s| Value::String(s.replace(',', ".")))
            .as_ref(),
        escala,
    )
    .filter(|n| (min..=max).contains(n))
    .ok_or(Error::CampoDetallado(
        c.into(),
        format!("Revisa el importe o número de {c}."),
    ))
}
fn dia<'a>(f: &'a Fila, hoy: &str) -> Result<&'a str, Error> {
    let dia = texto(f, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(dia) || dia > hoy {
        return Err(Error::Campo("fecha", "Usa una fecha válida hasta hoy."));
    }
    Ok(dia)
}
fn patrimonio(db: &mut Conexion, a: Ambito, f: &Fila) -> Result<u64, Error> {
    let codigo = texto(f, "cuenta_patrimonio", 40)?;
    db.exec_first("SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo=? AND clase='patrimonio' AND auxiliar AND activo AND NOT efectivo",(a.empresa,codigo))?.ok_or(Error::Campo("cuenta_patrimonio","Selecciona el código de una cuenta auxiliar activa de patrimonio."))
}
fn reglas(db: &mut Conexion, a: Ambito, dia: &str) -> Result<(Value, Value), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=? LIMIT 1",(a.empresa,dia,dia))?.is_none(){return Err(Error::Campo("fecha","La fecha debe pertenecer a un período contable abierto."));}
    let (reglas,bancos):(String,String)=db.exec_first("SELECT reglas,tesoreria FROM co_integraciones WHERE id_empresa=? AND activa AND fecha_inicio<=?",(a.empresa,dia))?.ok_or(Error::Campo("contabilidad","Activa la integración contable para la fecha de apertura."))?;
    Ok((
        serde_json::from_str(&reglas).map_err(|_| Error::Base)?,
        serde_json::from_str(&bancos).map_err(|_| Error::Base)?,
    ))
}
fn cuenta(
    db: &mut Conexion,
    a: Ambito,
    regla: &Value,
    clase: &str,
    efectivo: bool,
) -> Result<u64, Error> {
    let id = compra::id_regla(regla).ok_or(Error::Campo(
        "contabilidad",
        "Configura la cuenta contable de esta operación.",
    ))?;
    db.exec_first("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase=? AND activo AND auxiliar AND efectivo=?",(a.empresa,id,clase,efectivo))?.ok_or(Error::Campo("contabilidad","La cuenta configurada no es auxiliar, activa o de la clase requerida."))
}
fn codigo_catalogo(db: &mut Conexion, a: Ambito, clase: &str, codigo: &str) -> Result<u64, Error> {
    db.exec_first(
        "SELECT id FROM af_catalogos WHERE id_empresa=? AND clase=? AND codigo=? AND activo",
        (a.empresa, clase, codigo),
    )?
    .ok_or(Error::Campo(
        "catalogo",
        "El subtipo o la ubicación deben existir y estar activos.",
    ))
}

#[derive(Debug)]
enum Plan {
    Activo {
        datos: Value,
        patrimonio: u64,
    },
    Medicamento {
        codigo: String,
        nombre: String,
        descripcion: String,
        categoria: u64,
        unidad: String,
        precio: u64,
        iva: Option<u64>,
        existente: Option<u64>,
        stock: Option<StockMedicamento>,
    },
    Cartera {
        cliente: bool,
        tercero: u64,
        nombre: String,
        referencia: String,
        dia: String,
        importe: u64,
        plazo: u64,
        cuenta: u64,
        patrimonio: u64,
    },
    Banco {
        id: u64,
        codigo: String,
        tipo: &'static str,
        dia: String,
        importe: u64,
        cuenta: u64,
        patrimonio: u64,
    },
    Prestamo {
        empleado:u64,
        nombre:String,
        referencia:String,
        dia:String,
        importe:u64,
        cuenta:u64,
        patrimonio:u64,
    },
    Contable {
        clase:Clase,
        referencia:String,
        acreedor:Option<String>,
        dia:String,
        vencimiento:Option<String>,
        importe:u64,
        debe:bool,
        cuenta:u64,
        patrimonio:u64,
    },
}
impl Plan {
    fn clave(&self) -> String {
        match self {
            Self::Activo { datos, .. } => datos["codigo"].as_str().unwrap_or("").to_owned(),
            Self::Medicamento { codigo, .. } | Self::Banco { codigo, .. } => codigo.clone(),
            Self::Cartera {
                tercero,
                referencia,
                ..
            } => format!("{tercero}/{referencia}"),
            Self::Prestamo{empleado,referencia,..}=>format!("{empleado}/{referencia}"),
            Self::Contable{cuenta,referencia,..}=>format!("{cuenta}/{referencia}"),
        }
    }
    fn resumen(&self) -> String {
        match self {
            Self::Activo { datos, .. } => format!(
                "{} · {}",
                datos["codigo"].as_str().unwrap_or(""),
                datos["nombre"].as_str().unwrap_or("")
            ),
            Self::Medicamento { codigo, nombre, iva, existente, .. } => {
                let estado = if existente.is_some() { " · Completar IVA" } else { "" };
                let tratamiento = iva.and_then(|codigo| crate::modulos::comercial::venta::TARIFAS.iter().find(|(c,_)| *c==codigo).map(|(_,t)| match codigo {6=>"No objeto de IVA".into(),7=>"Exento de IVA".into(),_=>format!("IVA {t}%")})).unwrap_or_else(|| "IVA pendiente".into());
                format!("{codigo} · {nombre} · {tratamiento}{estado}")
            },
            Self::Cartera {
                nombre, referencia, ..
            } => format!("{nombre} · {referencia}"),
            Self::Banco { codigo, .. } => codigo.clone(),
            Self::Prestamo{nombre,referencia,..}=>format!("{nombre} · {referencia}"),
            Self::Contable{acreedor,referencia,..}=>format!("{} · {referencia}",acreedor.as_deref().unwrap_or("Apertura contable")),
        }
    }
    fn importe(&self) -> Option<u64> {
        match self {
            Self::Activo { datos, .. } => compra::numero(datos.get("costo"), 2),
            Self::Cartera { importe, .. } | Self::Banco { importe, .. } => Some(*importe),
            Self::Prestamo{importe,..}|Self::Contable{importe,..}=>Some(*importe),
            Self::Medicamento { stock, .. } => stock
                .as_ref()
                .map(|s| (s.cantidad * s.costo + 50_000) / 100_000),
        }
    }
}
#[derive(Debug)]
struct StockMedicamento {
    bodega: u64,
    patrimonio: u64,
    cantidad: u64,
    costo: u64,
}

fn stock_medicamento(
    db: &mut Conexion,
    a: Ambito,
    f: &Fila,
    categoria: u64,
    hoy: &str,
) -> Result<Option<StockMedicamento>, Error> {
    let cantidad = if f.contains_key("cantidad_inicial") {
        monto(f, "cantidad_inicial", 3, 0, 1_000_000_000)?
    } else {
        0
    };
    if cantidad == 0 {
        return Ok(None);
    }
    let costo = monto(f, "costo_unitario_inicial", 4, 1, 1_000_000_000)?;
    if (cantidad * costo + 50_000) / 100_000 == 0 {
        return Err(Error::Campo(
            "costo_unitario_inicial",
            "El stock inicial debe tener un valor de al menos un centavo.",
        ));
    }
    let patrimonio = patrimonio(db, a, f)?;
    reglas(db, a, hoy)?;
    let bodega=db.exec_first("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND codigo=? AND activo",(a.empresa,a.sucursal,texto(f,"bodega",40)?))?.ok_or(Error::Campo("bodega","Selecciona una bodega activa de la sucursal."))?;
    let plantilla:Option<String>=db.exec_first("SELECT p.cuentas FROM inv_categorias c JOIN inv_plantillas_contables p ON p.id_empresa=c.id_empresa AND p.id=c.id_plantilla_contable WHERE c.id_empresa=? AND c.id=? AND c.activo AND p.activo",(a.empresa,categoria))?;
    let id = apertura::cuenta_inventario(plantilla.as_deref()).ok_or(Error::Campo(
        "contabilidad",
        "La categoría MEDICAMENTOS necesita una plantilla contable con cuenta de inventario.",
    ))?;
    if !apertura::cuenta_valida(db, a.empresa, id, "activo")? {
        return Err(Error::Campo(
            "contabilidad",
            "La cuenta de inventario debe ser auxiliar activa de activo.",
        ));
    }
    Ok(Some(StockMedicamento {
        bodega,
        patrimonio,
        cantidad,
        costo,
    }))
}
fn preparar(db: &mut Conexion, a: Ambito, c: Clase, f: &Fila, hoy: &str) -> Result<Plan, Error> {
    if c == Clase::Medicamentos {
        let codigo = texto(f, "codigo", 40)?.to_uppercase();
        let nombre = texto(f, "nombre", 100)?;
        let principio = texto(f, "principio_activo", 150)?;
        let concentracion = texto(f, "concentracion", 80)?;
        let presentacion = texto(f, "presentacion", 100)?;
        let tarifas = crate::modulos::comercial::venta::tarifas(db, a.empresa, hoy).map_err(|_| Error::Base)?;
        let iva = super::iva::resolver(f, &tarifas).map_err(|m| Error::Campo("iva", m))?;
        let categoria=db.exec_first("SELECT id FROM inv_categorias WHERE id_empresa=? AND UPPER(nombre)='MEDICAMENTOS' AND activo ORDER BY id LIMIT 1",(a.empresa,))?.ok_or(Error::Campo("categoria","Crea o activa primero la categoría MEDICAMENTOS en Inventarios."))?;
        let existente = db
            .exec_first::<(u64, Option<u64>, Option<u64>), _>(
                "SELECT id,iva_codigo,id_categoria FROM inv_productos WHERE id_empresa=? AND codigo=?",
                (a.empresa, &codigo),
            )?;
        let existente = match existente {
            Some((id, None, Some(cat))) if iva.is_some() && cat == categoria => Some(id),
            Some(_) => return Err(Error::Campo("codigo", "El código del medicamento ya existe. Solo se completa el IVA pendiente de medicamentos de la empresa.")),
            None => None,
        };
        let descripcion = format!(
            "Principio activo: {principio}. Concentración: {concentracion}. Presentación: {presentacion}. Laboratorio: {}",
            opcional(f, "laboratorio", 100)?.unwrap_or("Sin registrar")
        );
        let nombre = format!("{nombre} · {concentracion}");
        if nombre.chars().count() > 160 {
            return Err(Error::Campo(
                "nombre",
                "Nombre y concentración deben sumar hasta 160 caracteres.",
            ));
        }
        let stock = if existente.is_some() { None } else { stock_medicamento(db, a, f, categoria, hoy)? };
        return Ok(Plan::Medicamento {
            codigo,
            nombre,
            descripcion,
            categoria,
            unidad: opcional(f, "unidad", 60)?.unwrap_or("Unidad").to_owned(),
            precio: if f.contains_key("precio_venta") {
                monto(f, "precio_venta", 2, 0, 100_000_000_000)?
            } else {
                0
            },
            iva,
            existente,
            stock,
        });
    }
    let dia = dia(f, hoy)?;
    let patrimonio = patrimonio(db, a, f)?;
    let (reglas, bancos) = reglas(db, a, dia)?;
    if c == Clase::Activos {
        let codigo = texto(f, "codigo", 40)?.to_uppercase();
        let nombre = texto(f, "nombre", 160)?;
        let costo = monto(f, "valor_apertura", 2, 0, 100_000_000_000)?;
        let vida = monto(f, "vida_util_meses", 0, 0, 600)?;
        let residual = if f.contains_key("valor_residual") {
            monto(f, "valor_residual", 2, 0, costo)?
        } else {
            0
        };
        let subtipo = codigo_catalogo(db, a, "subtipos", texto(f, "subtipo", 40)?)?;
        let ubicacion = codigo_catalogo(db, a, "ubicaciones", texto(f, "ubicacion", 40)?)?;
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM af_activos WHERE id_empresa=? AND codigo=?",
                (a.empresa, &codigo),
            )?
            .is_some()
        {
            return Err(Error::Campo("codigo", "El código del activo ya existe."));
        }
        if costo > 0 {
            cuenta(db, a, &reglas["activo_fijo"], "activo", false)?;
        }
        return Ok(Plan::Activo {
            datos: json!({"codigo":codigo,"nombre":nombre,"id_subtipo":subtipo,"id_ubicacion":ubicacion,"fecha_adquisicion":dia,"inicio_depreciacion":dia,"vida_util_meses":vida,"costo":dinero(costo),"valor_residual":dinero(residual),"marca":opcional(f,"marca",80)?,"modelo":opcional(f,"modelo",80)?,"serie":opcional(f,"serie",100)?,"descripcion":opcional(f,"descripcion",500)?}),
            patrimonio,
        });
    }
    let importe = monto(f, "importe", 2, 1, 100_000_000_000)?;
    if matches!(c,Clase::Bancos|Clase::Cajas) {
        let (campo,tipo)=if c==Clase::Bancos{("codigo_banco","banco")}else{("codigo_caja","caja")};
        let codigo = texto(f, campo, 40)?;
        let (id,saldo):(u64,u64)=db.exec_first("SELECT id,saldo FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND codigo=? AND tipo=? AND moneda='USD' AND activo",(a.empresa,a.sucursal,codigo,tipo))?.ok_or(Error::Campo(campo,"Selecciona una cuenta USD activa de la sucursal."))?;
        if saldo != 0
            || db
                .exec_first::<u64, _>(
                    "SELECT id FROM cb_asientos WHERE id_empresa=? AND id_cuenta=? LIMIT 1",
                    (a.empresa, id),
                )?
                .is_some()
        {
            return Err(Error::Campo(
                campo,
                "La cuenta ya tiene saldo o movimientos. Revisa la apertura existente.",
            ));
        }
        let cuenta = cuenta(db, a, &bancos[id.to_string()], "activo", true)?;
        return Ok(Plan::Banco {
            id,
            codigo: codigo.into(),
            tipo,
            dia: dia.into(),
            importe,
            cuenta,
            patrimonio,
        });
    }
    if matches!(c,Clase::Prestamos|Clase::Obligaciones|Clase::Contables) {
        let referencia=texto(f,"referencia",80)?.to_uppercase();
        if referencia.chars().count()>80 {return Err(Error::Campo("referencia","La referencia admite hasta 80 caracteres."));}
        let codigo=texto(f,"cuenta",40)?;
        let (cuenta,clase_cuenta,efectivo):(u64,String,bool)=db.exec_first("SELECT id,clase,efectivo FROM co_cuentas WHERE id_empresa=? AND codigo=? AND activo AND auxiliar",(a.empresa,codigo))?
            .ok_or(Error::Campo("cuenta","Selecciona una cuenta contable auxiliar activa."))?;
        if efectivo||cuenta==patrimonio||!matches!(clase_cuenta.as_str(),"activo"|"pasivo"|"patrimonio"){
            return Err(Error::Campo("cuenta","Selecciona una cuenta de balance distinta de la contrapartida y sin manejo de efectivo."));
        }
        if ["clientes","proveedores","inventario","activo_fijo"].iter().any(|k|compra::id_regla(&reglas[*k])==Some(cuenta)){
            return Err(Error::Campo("cuenta","Usa la apertura del auxiliar de clientes, proveedores, inventarios o activos fijos para esa cuenta."));
        }
        if c==Clase::Prestamos {
            if clase_cuenta!="activo" {return Err(Error::Campo("cuenta","El préstamo a un empleado requiere una cuenta por cobrar de activo."));}
            let codigo_empleado=texto(f,"codigo_empleado",30)?;
            let (empleado,nombre):(u64,String)=db.exec_first("SELECT id,nombre FROM rh_empleados WHERE id_empresa=? AND id_sucursal=? AND codigo=?",(a.empresa,a.sucursal,codigo_empleado))?
                .ok_or(Error::Campo("codigo_empleado","El empleado debe existir en la sucursal seleccionada."))?;
            let detalle=format!("APERTURA:{referencia}");
            if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='prestamos' AND id_empleado=? AND detalle=?",(a.empresa,a.sucursal,empleado,&detalle))?.is_some(){
                return Err(Error::Campo("referencia","El préstamo inicial con esa referencia ya existe."));
            }
            return Ok(Plan::Prestamo{empleado,nombre,referencia,dia:dia.to_owned(),importe,cuenta,patrimonio});
        }
        if c==Clase::Obligaciones&&clase_cuenta!="pasivo"{
            return Err(Error::Campo("cuenta","Selecciona la cuenta de pasivo que representa la deuda bancaria."));
        }
        let debe=if c==Clase::Obligaciones{false}else{match texto(f,"naturaleza",5)?{
            "debe"=>true,"haber"=>false,_=>return Err(Error::Campo("naturaleza","Selecciona debe o haber.")),
        }};
        let acreedor=if c==Clase::Obligaciones{Some(texto(f,"acreedor",160)?.to_owned())}else{None};
        let vencimiento=opcional(f,"vencimiento",10)?.map(str::to_owned);
        if vencimiento.as_deref().is_some_and(|v|!aitrol::fiscal::fecha_iso_valida(v)){
            return Err(Error::Campo("vencimiento","Indica una fecha de vencimiento válida."));
        }
        if db.exec_first::<u64,_>("SELECT id FROM co_saldos_iniciales WHERE id_empresa=? AND id_sucursal=? AND clase=? AND id_cuenta=? AND referencia=?",(a.empresa,a.sucursal,c.clave(),cuenta,&referencia))?.is_some(){
            return Err(Error::Campo("referencia","Ya existe un saldo de apertura para esta cuenta y referencia."));
        }
        return Ok(Plan::Contable{clase:c,referencia,acreedor,dia:dia.to_owned(),vencimiento,importe,debe,cuenta,patrimonio});
    }
    let cliente = c == Clase::Clientes;
    let identificacion = texto(f, "identificacion", 30)?;
    let referencia = texto(f, "referencia", 50)?.to_uppercase();
    if referencia.chars().count() > 50 {
        return Err(Error::Campo("referencia", "La referencia admite hasta 50 caracteres."));
    }
    let (consulta, modulo, regla, clase_cuenta) = if cliente {
        (
            "SELECT c.id,TRIM(CONCAT(p.nombre,' ',COALESCE(p.apellido,''))) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND p.identificacion=? AND c.activo AND c.deleted_at IS NULL",
            "ventas",
            "clientes",
            "activo",
        )
    } else {
        (
            "SELECT id,nombre FROM erp_proveedores WHERE id_empresa=? AND identificacion=? AND activo AND deleted_at IS NULL",
            "compras",
            "proveedores",
            "pasivo",
        )
    };
    let (tercero, nombre): (u64, String) = db
        .exec_first(consulta, (a.empresa, identificacion))?
        .ok_or(Error::Campo(
            "identificacion",
            "El cliente o proveedor debe existir y estar activo en tu empresa.",
        ))?;
    let numero = format!("SALDO-{referencia}");
    if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo=? AND tipo='saldos-iniciales' AND emisor=? AND UPPER(numero)=?",(a.empresa,modulo,tercero,&numero))?.is_some(){return Err(Error::Campo("referencia","El saldo con esta referencia ya fue registrado."));}
    let cuenta = cuenta(db, a, &reglas[regla], clase_cuenta, false)?;
    let plazo = if f.contains_key("plazo_dias") {
        monto(f, "plazo_dias", 0, 0, 36500)?
    } else {
        0
    };
    Ok(Plan::Cartera {
        cliente,
        tercero,
        nombre,
        referencia,
        dia: dia.into(),
        importe,
        plazo,
        cuenta,
        patrimonio,
    })
}
fn dinero(n: u64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
fn aplicar(db: &mut Conexion, a: Ambito, p: Plan, lote: u64) -> Result<u64, Error> {
    let marca = marca(db);
    match p {
        Plan::Activo { datos, patrimonio } => {
            activos_fijos::importar_bien(db, a.empresa, a.sucursal, a.usuario, &datos, patrimonio)
        }
        Plan::Medicamento {
            codigo,
            nombre,
            descripcion,
            categoria,
            unidad,
            precio,
            iva,
            existente,
            stock,
        } => {
            if let Some(id) = existente {
                db.exec_drop(&format!("UPDATE inv_productos SET iva_codigo=?,id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id=? AND iva_codigo IS NULL"), (iva,a.usuario,a.empresa,id))?;
                return Ok(id);
            }
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO inv_productos(id_empresa,codigo,nombre,descripcion,id_categoria,categoria,unidad,tipo_producto,precio_venta,iva_codigo,activo,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,'MEDICAMENTOS',?,'producto',?,?,TRUE,?,{marca},{marca})"
                ),
                (
                    a.empresa,
                    &codigo,
                    nombre,
                    descripcion,
                    categoria,
                    unidad,
                    precio,
                    iva,
                    a.usuario,
                ),
            )?;
            if let Some(stock) = stock {
                let seleccion = apertura::Seleccion {
                    bodega: stock.bodega,
                    cuenta: stock.patrimonio,
                };
                let convertir = |error: apertura::Error| match error {
                    apertura::Error::Datos(m) => Error::Campo("stock", m),
                    apertura::Error::Base => Error::Base,
                };
                let apertura = apertura::validar(db, a.empresa, seleccion).map_err(convertir)?;
                apertura::registrar(
                    db,
                    a.empresa,
                    a.usuario,
                    &apertura,
                    id,
                    categoria,
                    &codigo,
                    &format!("medicamentos/{lote}/{id}"),
                    1,
                    stock.cantidad as i64,
                    stock.costo as i64,
                )
                .map_err(convertir)?;
            }
            Ok(id)
        }
        Plan::Cartera {
            cliente,
            tercero,
            nombre,
            referencia,
            dia,
            importe,
            plazo,
            cuenta,
            patrimonio,
        } => {
            let modulo = if cliente { "ventas" } else { "compras" };
            let numero = format!("SALDO-{referencia}");
            let observacion = format!("Saldo inicial · carga {lote} · {referencia}");
            let (id_cliente, id_proveedor) = if cliente {
                (Some(tercero), None)
            } else {
                (None, Some(tercero))
            };
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,emisor,fecha,id_cliente,id_proveedor,tercero,observacion,subtotal,impuesto,total,datos_factura,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,'saldos-iniciales',?,?,?,?,?,?,?, ?,0,?,?,?,{marca},{marca})"
                ),
                mysql::Params::Positional(vec![
                    a.empresa.into(),
                    a.sucursal.into(),
                    modulo.into(),
                    numero.as_str().into(),
                    tercero.into(),
                    dia.as_str().into(),
                    id_cliente.into(),
                    id_proveedor.into(),
                    nombre.into(),
                    observacion.as_str().into(),
                    importe.into(),
                    importe.into(),
                    json!({"plazo_dias":plazo,"referencia_apertura":referencia})
                        .to_string()
                        .into(),
                    a.usuario.into(),
                ]),
            )?;
            let (debe, haber) = if cliente {
                (cuenta, patrimonio)
            } else {
                (patrimonio, cuenta)
            };
            compra::asiento_operativo(
                db,
                a.empresa,
                a.usuario,
                id,
                &dia,
                &observacion,
                vec![(debe, importe, 0), (haber, 0, importe)],
                "comercial.documento",
                &[],
                Some("apertura"),
                false,
            )
            .map_err(compatibilidad_contable)?;
            Ok(id)
        }
        Plan::Banco {
            id: cuenta_banco,
            codigo,
            tipo,
            dia,
            importe,
            cuenta,
            patrimonio,
        } => {
            let concepto = format!("Saldo inicial {tipo} · {codigo}");
            let referencia = format!("importacion-datos/{lote}/{cuenta_banco}");
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO cb_operaciones(id_empresa,id_sucursal,tipo,fecha,moneda,importe,concepto,referencia,flujo_contable,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'ingreso',?,'USD',?,?,?,'apertura',?,{marca},{marca})"
                ),
                (
                    a.empresa,
                    a.sucursal,
                    &dia,
                    importe,
                    &concepto,
                    &referencia,
                    a.usuario,
                ),
            )?;
            db.exec_drop("INSERT INTO cb_asientos(id_empresa,id_operacion,id_cuenta,variacion,saldo_anterior,saldo) VALUES (?,?,?,?,0,?)",(a.empresa,id,cuenta_banco,importe,importe))?;
            db.exec_drop(&format!("UPDATE cb_cuentas SET saldo=?,id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(importe,a.usuario,a.empresa,a.sucursal,cuenta_banco))?;
            compra::asiento_operativo(
                db,
                a.empresa,
                a.usuario,
                id,
                &dia,
                &concepto,
                vec![(cuenta, importe, 0), (patrimonio, 0, importe)],
                "tesoreria.operacion",
                &[cuenta],
                Some("apertura"),
                false,
            )
            .map_err(compatibilidad_contable)?;
            Ok(id)
        }
        Plan::Prestamo{empleado,nombre,referencia,dia,importe,cuenta,patrimonio}=>{
            let titulo=format!("Saldo inicial préstamo · {referencia}");
            let detalle=format!("APERTURA:{referencia}");
            let id=insertar_id(db,&format!("INSERT INTO rh_procesos (id_empresa,id_sucursal,creado_por,id_empleado,seccion,tipo,titulo,estado,inicio,importe,detalle,resuelto_por,resuelto_at,created_at,updated_at)
                VALUES (?,?,?,?,'prestamos','prestamo',?,'aprobado',CAST(? AS DATE),?,?,?,{marca},{marca},{marca})"),
                (a.empresa,a.sucursal,a.usuario,empleado,&titulo,&dia,importe,&detalle,a.usuario))?;
            compra::asiento_operativo(db,a.empresa,a.usuario,id,&dia,&format!("Saldo inicial de préstamo · {nombre} · {referencia}"),
                vec![(cuenta,importe,0),(patrimonio,0,importe)],"rrhh.prestamo",&[],Some("apertura"),false).map_err(compatibilidad_contable)?;
            Ok(id)
        }
        Plan::Contable{clase,referencia,acreedor,dia,vencimiento,importe,debe,cuenta,patrimonio}=>{
            let id=insertar_id(db,&format!("INSERT INTO co_saldos_iniciales (id_empresa,id_sucursal,id_importacion,id_cuenta,id_contrapartida,clase,referencia,acreedor,fecha,vencimiento,naturaleza,importe,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,?,CAST(? AS DATE),CAST(? AS DATE),?,?,{marca},{marca})"),
                (a.empresa,a.sucursal,lote,cuenta,patrimonio,clase.clave(),&referencia,&acreedor,&dia,vencimiento.as_deref(),if debe{"debe"}else{"haber"},importe))?;
            let (deudora,acreedora)=if debe{(cuenta,patrimonio)}else{(patrimonio,cuenta)};
            let concepto=if let Some(acreedor)=acreedor{format!("Apertura obligación bancaria · {acreedor} · {referencia}")}else{format!("Saldo inicial contable · {referencia}")};
            let asiento=compra::asiento_operativo(db,a.empresa,a.usuario,id,&dia,&concepto,
                vec![(deudora,importe,0),(acreedora,0,importe)],"contabilidad.apertura",&[],Some("apertura"),false)
                .map_err(compatibilidad_contable)?;
            db.exec_drop(&format!("UPDATE co_saldos_iniciales SET id_asiento=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(asiento,a.empresa,id))?;
            Ok(asiento)
        }
    }
}
fn mensaje(error: Error) -> String {
    match error {
        Error::Campo(_, m) | Error::CampoAnidado(_, m) | Error::Conflicto(m) => m.into(),
        Error::CampoDetallado(_, m) => m,
        Error::Estado(_) => "Registro no disponible.".into(),
        Error::Base => "No fue posible completar la validación en la base de datos.".into(),
    }
}
fn analizar(
    db: &mut Conexion,
    a: Ambito,
    c: Clase,
    filas: &[Fila],
    hoy: &str,
) -> Vec<Result<Plan, String>> {
    let mut claves = HashSet::new();
    filas
        .iter()
        .map(|fila| {
            let plan = preparar(db, a, c, fila, hoy).map_err(mensaje)?;
            if !claves.insert(plan.clave()) {
                return Err("Registro repetido dentro del archivo.".into());
            }
            Ok(plan)
        })
        .collect()
}
fn render_revision(
    db: &mut Conexion,
    s: &Sesion,
    a: Ambito,
    c: Clase,
    id: u64,
    error: Option<&str>,
) -> Result<Response, Error> {
    let lote = lote(db, a, c, id, false)?;
    let (hoy, _) = fecha(db)?;
    let ruta = c.ruta();
    let mut html = cabecera(c);
    write!(html,r#"<section class="card mb-3"><div class="card-body"><h2 class="h5">3. Revisar carga</h2><p class="mb-0">{} · {} filas</p></div></section>"#,e(&lote.archivo),lote.filas.len()).unwrap();
    if let Some(error) = error {
        write!(
            html,
            r#"<div class="alert alert-danger" role="alert">{}</div>"#,
            e(error)
        )
        .unwrap();
    }
    if lote.estado == "confirmada" {
        let n = lote.resultados.as_array().map_or(0, Vec::len);
        write!(html,r#"<div class="alert alert-success">Carga confirmada. Se registraron {n} filas.</div><section class="card"><div class="table-responsive"><table class="table mb-0"><thead><tr><th>Fila</th><th>Registro</th><th class="text-end">Acciones</th></tr></thead><tbody>"#).unwrap();
        if let Some(resultados)=lote.resultados.as_array() {
            for registro in resultados {
                let id=registro["id"].as_u64().unwrap_or(0);
                let enlace=match c {
                    Clase::Activos=>format!("/activos-fijos/activos/{id}"),
                    Clase::Medicamentos=>format!("/inventarios/productos/{id}"),
                    Clase::Clientes=>"/clientes/reportes/cuentas-por-cobrar".into(),
                    Clase::Proveedores=>format!("/compras/importaciones/documento/{id}"),
                    Clase::Bancos=>format!("/caja-bancos/movimientos/{id}"),
                    Clase::Cajas=>format!("/caja-bancos/movimientos/{id}"),
                    Clase::Prestamos=>format!("/rrhh/prestamos/{id}/cuotas"),
                    Clase::Obligaciones|Clase::Contables=>format!("/contabilidad/asientos/{id}"),
                };
                write!(html,r#"<tr><td>{}</td><td>{}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{enlace}" title="Consultar registro" aria-label="Consultar registro"><i class="bi bi-eye" aria-hidden="true"></i></a></td></tr>"#,registro["fila"].as_u64().unwrap_or(0),e(registro["registro"].as_str().unwrap_or(""))).unwrap();
            }
        }
        write!(html,r#"</tbody></table></div><div class="card-footer"><a class="btn btn-primary" href="{ruta}">Volver al historial</a></div></section></div></div>"#).unwrap();
        return s.pagina(db, c.titulo(), MENU, &html);
    }
    let planes = analizar(db, a, c, &lote.filas, &hoy);
    let errores = planes.iter().filter(|p| p.is_err()).count();
    let total: u128 = planes
        .iter()
        .filter_map(|p| p.as_ref().ok().and_then(Plan::importe))
        .map(u128::from)
        .sum();
    write!(html,r#"<section class="card"><div class="card-header d-flex align-items-center justify-content-between flex-wrap gap-2"><div><strong>{} válidas</strong> · <span class="{}">{errores} con errores</span></div>"#,planes.len()-errores,if errores>0{"text-danger"}else{"text-success"}).unwrap();
    if c != Clase::Medicamentos || total > 0 {
        write!(
            html,
            "<strong>Total USD {}.{:02}</strong>",
            total / 100,
            total % 100
        )
        .unwrap();
    }
    html.push_str(r#"</div><div class="table-responsive" style="max-height:34rem"><table class="table align-middle mb-0"><thead class="sticky-top"><tr><th>Fila de datos</th><th>Registro</th><th>Fecha</th><th>Cuenta de apertura</th><th class="text-end">Importe USD</th><th>Validación</th></tr></thead><tbody>"#);
    for (indice, plan) in planes.iter().enumerate() {
        let (registro, importe, estado) = match plan {
            Ok(p) => (
                p.resumen(),
                p.importe().map(dinero).unwrap_or_else(|| "—".into()),
                "Válida".to_owned(),
            ),
            Err(m) => (
                lote.filas[indice]
                    .get("codigo")
                    .or_else(|| lote.filas[indice].get("identificacion"))
                    .or_else(|| lote.filas[indice].get("codigo_banco"))
                    .cloned()
                    .unwrap_or_default(),
                "—".into(),
                m.clone(),
            ),
        };
        let fila=&lote.filas[indice];
        let fecha=fila.get("fecha").map_or_else(||if c==Clase::Medicamentos&&fila.contains_key("cantidad_inicial"){hoy.as_str()}else{"—"},String::as_str);
        write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{importe}</td><td class="{}">{}</td></tr>"#,indice+1,e(&registro),e(fecha),e(fila.get("cuenta_patrimonio").map_or("—",String::as_str)),if plan.is_err(){"text-danger"}else{"text-success"},e(&estado)).unwrap();
    }
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex flex-wrap justify-content-between align-items-center gap-2"><a href="{ruta}" class="btn btn-outline-secondary">Volver</a><form method="post" action="{ruta}/{id}/confirmar"><button class="btn btn-primary" {}><i class="bi bi-check2-circle me-1"></i>Confirmar importación</button></form></div></section><p class="form-text mt-2">Se registrará toda la carga en una única transacción. Corrige las filas con errores y vuelve a cargar el archivo.</p></div></div>"#,if errores>0{"disabled"}else{""}).unwrap();
    s.pagina(db, c.titulo(), MENU, &html)
}
async fn revision(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, u64)>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, move |db, s| {
        let c = Clase::desde(&clave)?;
        let a = Ambito {
            empresa: s.empresa,
            sucursal: sucursal(db, &s)?,
            usuario: s.cuenta.usuario.id,
        };
        render_revision(db, &s, a, c, id, None)
    })
    .await
}
async fn confirmar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, u64)>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|db,s|{
    let c=Clase::desde(&clave)?;let a=Ambito{empresa:s.empresa,sucursal:sucursal(db,&s)?,usuario:s.cuenta.usuario.id};let (hoy,_)=fecha(db)?;
    let resultado=transaccion_empresa(db,a.empresa,|db|{let lote=lote(db,a,c,id,true)?;if lote.estado=="confirmada"{return Ok(lote.resultados);}
        let planes=analizar(db,a,c,&lote.filas,&hoy);let mut preparados=Vec::new();for (i,p) in planes.into_iter().enumerate(){preparados.push(p.map_err(|m|Error::CampoDetallado("archivo".into(),format!("Fila {}: {m}",i+1)))?);}
        let mut resultados=Vec::new();for (i,p) in preparados.into_iter().enumerate(){let resumen=p.resumen();let registrado=aplicar(db,a,p,id).map_err(|err|Error::CampoDetallado("archivo".into(),format!("Fila {}: {}",i+1,mensaje(err))))?;resultados.push(json!({"fila":i+1,"id":registrado,"registro":resumen}));}
        let marca=marca(db);db.exec_drop(&format!("UPDATE erp_importaciones_datos SET estado='confirmada',resultados=?,confirmada_at={marca},updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(serde_json::to_string(&resultados).map_err(|_|Error::Base)?,a.empresa,a.sucursal,id))?;Ok(json!(resultados))});
    match resultado{Ok(resultados)=>if s.json{Ok(Json(json!({"data":resultados})).into_response())}else{Ok(Redirect::to(&format!("{}/{id}",c.ruta())).into_response())},Err(error)=>if s.json{Err(error)}else{render_revision(db,&s,a,c,id,Some(&mensaje(error)))}}
}).await
}

#[cfg(test)]
mod pruebas_plantillas {
    use super::*;

    #[test]
    fn todas_las_plantillas_excel_tienen_los_encabezados_de_carga() {
        for clase in Clase::TODAS {
            let filas=archivo::leer_plantilla(clase.plantilla_excel(),true,clase.requeridas(),LIMITE)
                .unwrap_or_else(|error|panic!("{}: {error}",clase.clave()));
            assert!(filas.is_empty(),"La plantilla {} debe venir sin datos de ejemplo.",clase.clave());
        }
    }
}
