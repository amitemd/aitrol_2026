//! Gestión de oportunidades y seguimiento comercial por empresa y sucursal.
mod campanas;
mod seguimiento;
use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{FromRequest, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        comercial::{compatibilidad_contable, compra, http::formulario_a_documento},
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const RUTA: &str = "/clientes/crm";
const PERMISO: &str = "clientes.crm";
const COTIZACIONES: &str = "ventas.cotizaciones.index";
const ETAPAS: &[(&str, &str, u64)] = &[
    ("prospecto", "Prospecto", 10),
    ("calificada", "Calificada", 30),
    ("propuesta", "Propuesta", 60),
    ("negociacion", "Negociación", 80),
    ("ganada", "Ganada", 100),
    ("perdida", "Perdida", 0),
];
const TIPOS: &[(&str, &str)] = &[
    ("llamada", "Llamada"),
    ("reunion", "Reunión"),
    ("correo", "Correo"),
    ("tarea", "Tarea"),
];
const ORIGENES: &[(&str, &str)] = &[
    ("referido", "Referido"),
    ("web", "Web"),
    ("cliente", "Cliente existente"),
    ("campana", "Campaña"),
    ("otro", "Otro"),
];
const LIMITE: u64 = 25;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(listado).post(guardar))
        .route("/clientes/crm/crear", get(nueva))
        .route("/clientes/crm/agenda", get(agenda))
        .route("/clientes/crm/campanas", get(campanas::panel).post(campanas::programar))
        .route("/clientes/crm/campanas/{clave}", get(campanas::detalle))
        .route("/clientes/crm/clientes", get(clientes))
        .route("/clientes/crm/{id}", get(detalle).post(actualizar))
        .route("/clientes/crm/{id}/etapa", post(cambiar_etapa))
        .route(
            "/clientes/crm/{id}/cotizaciones/crear",
            get(nueva_cotizacion),
        )
        .route("/clientes/crm/{id}/cotizaciones", post(guardar_cotizacion))
        .route(
            "/ventas/cotizaciones/opciones/productos",
            get(productos_cotizacion),
        )
        .route("/clientes/crm/{id}/actividades", post(agendar))
        .route(
            "/clientes/crm/{id}/actividades/{actividad}/completar",
            post(completar),
        )
}

fn etapa(codigo: &str) -> Option<(&'static str, &'static str, u64)> {
    ETAPAS.iter().copied().find(|e| e.0 == codigo)
}
fn cerrada(etapa: &str) -> bool {
    matches!(etapa, "ganada" | "perdida")
}
fn dinero(centavos: u64) -> String {
    format!("{}.{:02}", centavos / 100, centavos % 100)
}
fn ponderado(centavos: u64, probabilidad: u64) -> u64 {
    ((u128::from(centavos) * u128::from(probabilidad) + 50) / 100) as u64
}
fn requerido<'a>(v: &'a Value, campo: &'static str, maximo: usize) -> Result<&'a str, Error> {
    administracion::opcional(&v[campo], campo, maximo)?
        .ok_or(Error::Campo(campo, "Completa este campo."))
}
fn id_opcional(v: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if v.is_null() || v.as_str() == Some("") {
        return Ok(None);
    }
    administracion::entero(v)
        .filter(|id| *id > 0)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}
fn fecha_opcional<'a>(v: &'a Value, campo: &'static str) -> Result<Option<&'a str>, Error> {
    let fecha = administracion::opcional(&v[campo], campo, 10)?;
    if fecha.is_some_and(|f| !aitrol::fiscal::fecha_iso_valida(f)) {
        return Err(Error::Campo(campo, "Indica una fecha válida."));
    }
    Ok(fecha)
}
fn importe(v: &Value) -> Result<u64, Error> {
    let cadena = v
        .as_str()
        .map(str::to_owned)
        .or_else(|| v.as_number().map(ToString::to_string))
        .unwrap_or_default();
    let (entero, fraccion) = cadena.split_once('.').unwrap_or((&cadena, ""));
    if entero.is_empty()
        || entero.len() > 7
        || !entero.bytes().all(|b| b.is_ascii_digit())
        || fraccion.len() > 2
        || !fraccion.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Error::Campo(
            "importe",
            "Indica un importe entre 0 y 9999999.99 con hasta dos decimales.",
        ));
    }
    Ok(entero.parse::<u64>().unwrap() * 100 + format!("{fraccion:0<2}").parse::<u64>().unwrap())
}

struct Datos<'a> {
    titulo: &'a str,
    prospecto: Option<&'a str>,
    cliente: Option<u64>,
    responsable: u64,
    contacto: Option<&'a str>,
    correo: Option<&'a str>,
    telefono: Option<&'a str>,
    origen: &'a str,
    importe: u64,
    fecha: Option<&'a str>,
    notas: Option<&'a str>,
}
fn datos<'a>(db: &mut Conexion, s: &Sesion, v: &'a Value) -> Result<Datos<'a>, Error> {
    let cliente = id_opcional(&v["id_cliente"], "id_cliente")?;
    let prospecto = administracion::opcional(&v["prospecto"], "prospecto", 160)?;
    if let Some(id) = cliente {
        if db.exec_first::<u64,_>("SELECT id FROM erp_clientes WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(s.empresa,id))?.is_none(){return Err(Error::Campo("id_cliente","Selecciona un cliente activo de tu empresa."));}
    } else if prospecto.is_none() {
        return Err(Error::Campo(
            "prospecto",
            "Indica el prospecto o vincula un cliente.",
        ));
    }
    let responsable =
        id_opcional(&v["id_responsable"], "id_responsable")?.unwrap_or(s.cuenta.usuario.id);
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM users WHERE id_empresa=? AND id=? AND activo",
            (s.empresa, responsable),
        )?
        .is_none()
    {
        return Err(Error::Campo(
            "id_responsable",
            "Selecciona un responsable activo de tu empresa.",
        ));
    }
    let correo = administracion::opcional(&v["correo"], "correo", 150)?;
    if correo.is_some_and(|c| {
        c.contains(char::is_whitespace)
            || !c.split_once('@').is_some_and(|(a, b)| {
                !a.is_empty()
                    && b.contains('.')
                    && !b.contains('@')
                    && !b.starts_with('.')
                    && !b.ends_with('.')
            })
    }) {
        return Err(Error::Campo("correo", "Indica un correo válido."));
    }
    let origen = administracion::opcional(&v["origen"], "origen", 20)?.unwrap_or("otro");
    if !ORIGENES.iter().any(|o| o.0 == origen) {
        return Err(Error::Campo("origen", "Selecciona un origen válido."));
    }
    Ok(Datos {
        titulo: requerido(v, "titulo", 120)?,
        prospecto,
        cliente,
        responsable,
        contacto: administracion::opcional(&v["contacto"], "contacto", 120)?,
        correo,
        telefono: administracion::opcional(&v["telefono"], "telefono", 40)?,
        origen,
        importe: importe(&v["importe"])?,
        fecha: fecha_opcional(v, "fecha_prevista")?,
        notas: administracion::opcional(&v["notas"], "notas", 500)?,
    })
}

fn ambito(s: &Sesion) -> Result<(u64, u64), Error> {
    Ok((s.empresa, s.sucursal()?))
}
fn vigente(db: &mut Conexion, s: &Sesion, id: u64) -> Result<(String, Option<u64>), Error> {
    let (empresa, sucursal) = ambito(s)?;
    db.exec_first("SELECT etapa,id_cliente FROM crm_oportunidades WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",(empresa,sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}
fn registrar_historial(
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    descripcion: &str,
    resultado: &str,
    hoy: &str,
) -> Result<(), Error> {
    let (empresa, sucursal) = ambito(s)?;
    db.exec_drop("INSERT INTO crm_actividades (id_empresa,id_sucursal,id_oportunidad,tipo,fecha,descripcion,resultado,completada_at,creado_por,completada_por,created_at,updated_at) VALUES (?,?,?,'etapa',?,?,?,CURRENT_TIMESTAMP,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(empresa,sucursal,id,hoy,descripcion,resultado,s.cuenta.usuario.id,s.cuenta.usuario.id))?;
    Ok(())
}
fn respuesta(s: &Sesion, id: u64, creado: bool) -> Response {
    if s.json {
        (
            if creado {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id}})),
        )
            .into_response()
    } else {
        Redirect::to(&format!("{RUTA}/{id}")).into_response()
    }
}
async fn guardar(State(estado): State<Estado>, headers: HeaderMap, r: Request) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let id=transaccion_empresa(db,empresa,|db|{
            let d=datos(db,&s,&v)?;
            let id=insertar_id(db,"INSERT INTO crm_oportunidades (id_empresa,id_sucursal,id_cliente,id_responsable,titulo,prospecto,contacto,correo,telefono,origen,importe,fecha_prevista,notas,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",mysql::Params::Positional(vec![empresa.into(),sucursal.into(),d.cliente.into(),d.responsable.into(),d.titulo.into(),d.prospecto.into(),d.contacto.into(),d.correo.into(),d.telefono.into(),d.origen.into(),d.importe.into(),d.fecha.into(),d.notas.into(),s.cuenta.usuario.id.into()]))?;
            let hoy=infraestructura::fecha(db)?.0;
            registrar_historial(db,&s,id,"Oportunidad registrada","Prospecto",&hoy)?;
            Ok(id)
        })?;
        Ok(respuesta(&s,id,true))
    }).await
}
async fn actualizar(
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
        let (empresa,sucursal)=ambito(&s)?;
        transaccion_empresa(db,empresa,|db|{
            let (actual,cliente)=vigente(db,&s,id)?;
            if cerrada(&actual){return Err(Error::Conflicto("La oportunidad ya está cerrada."));}
            let d=datos(db,&s,&v)?;
            if d.cliente != cliente && db.exec_first::<u64,_>("SELECT id_documento FROM crm_cotizaciones WHERE id_empresa=? AND id_sucursal=? AND id_oportunidad=? LIMIT 1",(empresa,sucursal,id))?.is_some(){return Err(Error::Campo("id_cliente","Conserva el cliente de la oportunidad que ya tiene cotizaciones."));}
            db.exec_drop("UPDATE crm_oportunidades SET id_cliente=?,id_responsable=?,titulo=?,prospecto=?,contacto=?,correo=?,telefono=?,origen=?,importe=?,fecha_prevista=?,notas=?,actualizado_por=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?",mysql::Params::Positional(vec![d.cliente.into(),d.responsable.into(),d.titulo.into(),d.prospecto.into(),d.contacto.into(),d.correo.into(),d.telefono.into(),d.origen.into(),d.importe.into(),d.fecha.into(),d.notas.into(),s.cuenta.usuario.id.into(),empresa.into(),sucursal.into(),id.into()]))?;
            Ok(())
        })?;
        Ok(respuesta(&s,id,false))
    }).await
}
async fn cambiar_etapa(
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
        let (empresa,sucursal)=ambito(&s)?;
        let nueva=etapa(requerido(&v,"etapa",20)?).ok_or(Error::Campo("etapa","Selecciona una etapa válida."))?;
        let anterior=requerido(&v,"etapa_anterior",20)?;
        let motivo=administracion::opcional(&v["motivo"],"motivo",250)?;
        transaccion_empresa(db,empresa,|db|{
            let (actual,cliente)=vigente(db,&s,id)?;
            if cerrada(&actual)||actual!=anterior||actual==nueva.0{return Err(Error::Conflicto("La etapa cambió o la oportunidad ya está cerrada. Actualiza la página."));}
            if nueva.0=="ganada" && db.exec_first::<u64,_>("SELECT id FROM erp_clientes WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(empresa,cliente.unwrap_or(0)))?.is_none(){return Err(Error::Campo("id_cliente","Vincula un cliente activo antes de cerrar como ganada."));}
            if nueva.0=="perdida" && motivo.is_none(){return Err(Error::Campo("motivo","Indica el motivo de pérdida."));}
            if nueva.0=="perdida"{seguimiento::sin_pedido_activo(db,&s,id)?;}
            let cierre=if cerrada(nueva.0){"CURRENT_TIMESTAMP"}else{"NULL"};
            db.exec_drop(&format!("UPDATE crm_oportunidades SET etapa=?,probabilidad=?,cerrada_at={cierre},motivo_cierre=?,actualizado_por=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?"),(nueva.0,nueva.2,if cerrada(nueva.0){motivo}else{None},s.cuenta.usuario.id,empresa,sucursal,id))?;
            let hoy=infraestructura::fecha(db)?.0;
            registrar_historial(db,&s,id,&format!("{} → {}",etapa(&actual).map_or(actual.as_str(),|e|e.1),nueva.1),motivo.unwrap_or("Etapa actualizada"),&hoy)?;
            Ok(())
        })?;
        Ok(respuesta(&s,id,false))
    }).await
}

fn autorizar_cotizacion(s: &Sesion) -> Result<(), Error> {
    if !s.cuenta.permiso(COTIZACIONES, "leer") || !s.cuenta.permiso(COTIZACIONES, "escribir") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}

fn cliente_para_cotizar(
    db: &mut Conexion,
    empresa: u64,
    etapa: &str,
    cliente: Option<u64>,
) -> Result<(u64, String), Error> {
    if cerrada(etapa) {
        return Err(Error::Conflicto("La oportunidad ya está cerrada."));
    }
    db.exec_first("SELECT c.id,TRIM(CONCAT(p.nombre,' ',COALESCE(p.apellido,''))) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.id=? AND c.activo AND c.deleted_at IS NULL", (empresa,cliente.unwrap_or(0)))?
        .ok_or(Error::Campo("id_cliente", "Vincula un cliente activo antes de crear la cotización."))
}

async fn nueva_cotizacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"actualizar"), false, move |db,s| {
        autorizar_cotizacion(&s)?;
        let (empresa,sucursal)=ambito(&s)?;
        let (titulo,etapa,cliente):(String,String,Option<u64>)=db.exec_first("SELECT titulo,etapa,id_cliente FROM crm_oportunidades WHERE id_empresa=? AND id_sucursal=? AND id=?",(empresa,sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let (_,nombre)=cliente_para_cotizar(db,empresa,&etapa,cliente)?;
        seguimiento::sin_pedido_activo(db,&s,id)?;
        let periodo=s.periodo(db)?;
        let (hoy,anio)=infraestructura::fecha(db)?;
        let fecha=if periodo==anio { hoy } else {format!("{periodo}-01-01")};
        let sql=db.sql("SELECT CAST(DATE_ADD(CAST(? AS DATE),INTERVAL 15 DAY) AS CHAR)","SELECT CAST(CAST(? AS DATE)+15 AS TEXT)");
        let vigencia:String=db.exec_first(sql,(&fecha,))?.ok_or(Error::Base)?;
        let mut bytes=[0u8;16];
        getrandom::fill(&mut bytes).map_err(|_|Error::Base)?;
        let clave=bytes.iter().map(|b|format!("{b:02x}")).collect::<String>();
        let html=formulario_cotizacion(id,&titulo,&nombre,periodo,&fecha,&vigencia,&clave);
        s.pagina(db,"Nueva cotización comercial",PERMISO,&html)
    }).await
}

async fn productos_cotizacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(COTIZACIONES,"escribir"),false,move|db,s|{
        let q=f.get("q").map_or("",String::as_str);
        if q.chars().count()>120 {return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let pagina=f.get("page").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,100000);
        let p=patron(q.trim());
        let filas:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND activo AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(s.empresa,&p,&p,(pagina-1)*20))?;
        let resultados:Vec<_>=filas.iter().take(20).map(|(id,texto)|json!({"id":id,"text":texto})).collect();
        Ok(Json(json!({"results":resultados,"pagination":{"more":filas.len()>20}})).into_response())
    }).await
}

async fn guardar_cotizacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let datos = if r
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        match Json::<Value>::from_request(r, &()).await {
            Ok(Json(v)) => v,
            Err(error) => return error.into_response(),
        }
    } else {
        match crate::nativo::datos_web(r)
            .await
            .and_then(formulario_a_documento)
        {
            Ok(v) => v,
            Err(error) => return error,
        }
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        autorizar_cotizacion(&s)?;
        let (empresa,sucursal)=ambito(&s)?;
        let periodo=s.periodo(db)?;
        let clave=requerido(&datos,"clave_operacion",32)?;
        if clave.len()!=32 || !clave.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)){return Err(Error::Campo("clave_operacion","Referencia de operación inválida."));}
        let fecha=fecha_opcional(&datos,"fecha")?.ok_or(Error::Campo("fecha","Indica la fecha de emisión."))?;
        let vigencia=fecha_opcional(&datos,"valida_hasta")?.filter(|v|*v>=fecha).ok_or(Error::Campo("valida_hasta","Indica una vigencia igual o posterior a la emisión."))?;
        let observacion=administracion::opcional(&datos["observacion"],"observacion",500)?;
        let (documento,creado)=transaccion_empresa(db,empresa,|db|{
            let (etapa,cliente)=vigente(db,&s,id)?;
            let reintento:Option<(u64,u64,u64)>=db.exec_first("SELECT id_documento,id_oportunidad,id_sucursal FROM crm_cotizaciones WHERE id_empresa=? AND clave_operacion=?",(empresa,clave))?;
            if let Some((documento,oportunidad,sucursal_anterior))=reintento {
                if oportunidad!=id || sucursal_anterior!=sucursal {return Err(Error::Conflicto("La referencia de operación ya está en uso."));}
                return Ok((documento,false));
            }
            if fecha[..4].parse()!=Ok(periodo) {return Err(Error::Campo("fecha","La fecha debe pertenecer al período activo."));}
            let (cliente,nombre)=cliente_para_cotizar(db,empresa,&etapa,cliente)?;
            seguimiento::sin_pedido_activo(db,&s,id)?;
            let lineas=compra::preparar_lineas_sin_descuento(db,empresa,datos.as_object().ok_or(Error::Campo("lineas","Revisa los datos de la cotización."))?).map_err(compatibilidad_contable)?;
            let revision:u64=db.exec_first("SELECT COALESCE(MAX(revision),0)+1 FROM crm_cotizaciones WHERE id_empresa=? AND id_sucursal=? AND id_oportunidad=?",(empresa,sucursal,id))?.unwrap_or(1);
            let numero=format!("CRM-{id}-{revision:03}");
            if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo='ventas' AND tipo='cotizaciones' AND emisor=0 AND numero=?",(empresa,&numero))?.is_some(){return Err(Error::Conflicto("El número de cotización ya existe."));}
            let subtotal:u64=lineas.iter().map(|l|l.subtotal).sum();
            let impuesto:u64=lineas.iter().map(|l|l.impuesto).sum();
            let total=subtotal+impuesto;
            let documento=insertar_id(db,"INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,id_cliente,tercero,fecha,subtotal,impuesto,total,observacion,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'ventas','cotizaciones',?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",mysql::Params::Positional(vec![empresa.into(),sucursal.into(),(&numero).into(),cliente.into(),nombre.into(),fecha.into(),subtotal.into(),impuesto.into(),total.into(),observacion.into(),s.cuenta.usuario.id.into()]))?;
            for linea in lineas {
                db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?)",(empresa,documento,linea.producto,linea.descripcion,linea.cantidad,linea.precio,linea.tasa,linea.subtotal,linea.impuesto,linea.subtotal+linea.impuesto))?;
            }
            db.exec_drop("INSERT INTO crm_cotizaciones (id_documento,id_empresa,id_sucursal,id_oportunidad,clave_operacion,valida_hasta,revision) VALUES (?,?,?,?,?,?,?)",(documento,empresa,sucursal,id,clave,vigencia,revision))?;
            let hoy=infraestructura::fecha(db)?.0;
            if matches!(etapa.as_str(),"prospecto"|"calificada") {
                db.exec_drop("UPDATE crm_oportunidades SET etapa='propuesta',probabilidad=60,actualizado_por=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id=?",(s.cuenta.usuario.id,empresa,sucursal,id))?;
                registrar_historial(db,&s,id,&format!("{} → Propuesta",super::crm::etapa(&etapa).unwrap().1),"Cotización registrada",&hoy)?;
            }
            registrar_historial(db,&s,id,&format!("Cotización {numero} registrada"),&format!("USD {}",dinero(total)),&hoy)?;
            Ok((documento,true))
        })?;
        Ok(if s.json {(if creado {StatusCode::CREATED}else{StatusCode::OK},Json(json!({"data":{"id":documento,"id_oportunidad":id}}))).into_response()}else{Redirect::to(&format!("{RUTA}/{id}")).into_response()})
    }).await
}

fn formulario_cotizacion(
    id: u64,
    titulo: &str,
    cliente: &str,
    periodo: u16,
    fecha: &str,
    vigencia: &str,
    clave: &str,
) -> String {
    let fila = |indice: &str| {
        format!(
            r#"<fieldset class="rounded border p-3" data-comercial-linea><legend class="visually-hidden">Línea de cotización</legend><div class="row g-2"><div class="col-md-6"><label class="form-label" for="cot-{indice}-producto">Producto o servicio</label><select id="cot-{indice}-producto" name="lineas[{indice}][id_producto]" class="form-select" data-select2-url="/ventas/cotizaciones/opciones/productos" data-select2-min="0" data-select2-placeholder="Seleccionar producto"><option></option></select></div><div class="col-md-6"><label for="cot-{indice}-descripcion" class="form-label">Concepto</label><input id="cot-{indice}-descripcion" class="form-control" name="lineas[{indice}][descripcion]" maxlength="255"></div><div class="col-sm"><label for="cot-{indice}-cantidad" class="form-label">Cantidad</label><input id="cot-{indice}-cantidad" name="lineas[{indice}][cantidad]" type="number" class="form-control" min="0.001" max="1000000" step="0.001" value="1" required></div><div class="col-sm"><label for="cot-{indice}-precio" class="form-label">Precio unitario</label><input id="cot-{indice}-precio" name="lineas[{indice}][precio]" type="number" class="form-control" min="0.0001" max="100000" step="0.0001" required></div><div class="col-sm"><label for="cot-{indice}-tasa" class="form-label">Impuesto (%)</label><input id="cot-{indice}-tasa" name="lineas[{indice}][tasa]" type="number" class="form-control" min="0" max="100" step="0.01" value="0"></div><div class="col-auto align-self-end"><button type="button" data-comercial-quitar class="btn btn-outline-danger" aria-label="Quitar línea"><i class="bi bi-trash3"></i></button></div></div></fieldset>"#
        )
    };
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}/{id}"><i class="bi bi-arrow-left"></i> {}</a><h1>Nueva cotización comercial</h1><p>Período {periodo} · USD</p></div></header><form class="factura-distribucion" method="post" action="{RUTA}/{id}/cotizaciones" data-comercial-documento data-compras-resumen><input type="hidden" name="clave_operacion" value="{clave}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-person"></i> Cliente y vigencia</h2><div class="row g-3"><div class="col-md-6"><label for="cot-cliente" class="form-label">Cliente</label><input id="cot-cliente" class="form-control" value="{}" readonly></div><div class="col-md-3"><label for="cot-fecha" class="form-label">Fecha de emisión</label><input id="cot-fecha" name="fecha" type="date" class="form-control" value="{fecha}" min="{periodo}-01-01" max="{periodo}-12-31" required></div><div class="col-md-3"><label for="cot-vigencia" class="form-label">Vigente hasta</label><input id="cot-vigencia" name="valida_hasta" type="date" class="form-control" value="{vigencia}" required></div></div></section><section class="factura-seccion factura-detalle"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-box-seam"></i> Productos y servicios</h2><button type="button" class="btn btn-sm btn-outline-primary" data-comercial-agregar><i class="bi bi-plus-lg"></i> Agregar línea</button></div><div class="d-grid gap-2" data-comercial-lineas>{}</div><template data-comercial-plantilla>{}</template></section><section class="factura-seccion"><label for="cot-observacion" class="form-label">Condiciones y observaciones</label><textarea id="cot-observacion" name="observacion" class="form-control" rows="3" maxlength="500"></textarea></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator"></i> Resumen de cotización</h2><dl class="factura-totales" aria-live="polite"><div><dt>Subtotal</dt><dd data-compras-subtotal>$0,00</dd></div><div><dt>Impuesto</dt><dd data-compras-impuesto>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-compras-total>$0,00</dd></div></dl><button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle"></i> Registrar cotización</button></section></aside></form></div></main>"#,
        e(titulo),
        e(cliente),
        fila("0"),
        fila("__INDICE__")
    )
}
async fn agendar(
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
        let (empresa,sucursal)=ambito(&s)?;
        let tipo=requerido(&v,"tipo",20)?;
        if !TIPOS.iter().any(|t|t.0==tipo){return Err(Error::Campo("tipo","Selecciona un tipo de actividad."));}
        let fecha=fecha_opcional(&v,"fecha")?.ok_or(Error::Campo("fecha","Indica la fecha."))?;
        let descripcion=requerido(&v,"descripcion",250)?;
        transaccion_empresa(db,empresa,|db|{
            if cerrada(&vigente(db,&s,id)?.0){return Err(Error::Conflicto("La oportunidad ya está cerrada."));}
            db.exec_drop("INSERT INTO crm_actividades (id_empresa,id_sucursal,id_oportunidad,tipo,fecha,descripcion,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(empresa,sucursal,id,tipo,fecha,descripcion,s.cuenta.usuario.id))?;
            Ok(())
        })?;
        Ok(respuesta(&s,id,true))
    }).await
}
async fn completar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, actividad)): Path<(u64, u64)>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let resultado=requerido(&v,"resultado",500)?;
        transaccion_empresa(db,empresa,|db|{
            vigente(db,&s,id)?;
            let hecho:bool=db.exec_first("SELECT completada_at IS NOT NULL FROM crm_actividades WHERE id_empresa=? AND id_sucursal=? AND id_oportunidad=? AND id=? FOR UPDATE",(empresa,sucursal,id,actividad))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if hecho{return Err(Error::Conflicto("La actividad ya se completó."));}
            db.exec_drop("UPDATE crm_actividades SET resultado=?,completada_at=CURRENT_TIMESTAMP,completada_por=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id_sucursal=? AND id_oportunidad=? AND id=?",(resultado,s.cuenta.usuario.id,empresa,sucursal,id,actividad))?;
            Ok(())
        })?;
        Ok(respuesta(&s,id,false))
    }).await
}

struct Oportunidad {
    id: u64,
    titulo: String,
    titular: String,
    responsable: String,
    etapa: String,
    importe: u64,
    probabilidad: u64,
    fecha: Option<String>,
    proxima: Option<String>,
}
impl Oportunidad {
    fn json(&self) -> Value {
        json!({"id":self.id,"titulo":self.titulo,"titular":self.titular,"responsable":self.responsable,"etapa":self.etapa,"importe":self.importe,"probabilidad":self.probabilidad,"fecha":self.fecha,"proxima":self.proxima})
    }
}
struct Resumen {
    etapa: String,
    cantidad: u64,
    importe: u64,
    ponderado: u64,
}
impl Resumen {
    fn json(&self) -> Value {
        json!({"etapa":self.etapa,"cantidad":self.cantidad,"importe":self.importe,"ponderado":self.ponderado})
    }
}
const UNION: &str = "FROM crm_oportunidades o LEFT JOIN erp_clientes c ON c.id_empresa=o.id_empresa AND c.id=o.id_cliente LEFT JOIN personas p ON p.id=c.id_persona JOIN users u ON u.id=o.id_responsable AND u.id_empresa=o.id_empresa";
fn patron(q: &str) -> String {
    format!(
        "%{}%",
        q.to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    )
}
async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let q=f.get("q").map_or("",|q|q.trim());
        let filtro=f.get("etapa").map_or("",String::as_str);
        let pagina=f.get("page").map_or(Some(1),|p|p.parse::<u64>().ok()).filter(|p|(1..=100_000).contains(p)).ok_or(Error::Campo("page","Página inválida."))?;
        if q.chars().count()>120{return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        if !filtro.is_empty()&&etapa(filtro).is_none(){return Err(Error::Campo("etapa","Etapa inválida."));}
        let texto=db.sql("CHAR","TEXT");let entero=db.sql("SIGNED","BIGINT");let p=patron(q);
        let where_sql="WHERE o.id_empresa=? AND o.id_sucursal=? AND (?='' OR o.etapa=?) AND (LOWER(o.titulo) LIKE ? ESCAPE '!' OR LOWER(COALESCE(p.nombre,o.prospecto,'')) LIKE ? ESCAPE '!')";
        let total:u64=db.exec_first(format!("SELECT COUNT(*) {UNION} {where_sql}"),(empresa,sucursal,filtro,filtro,&p,&p))?.unwrap_or(0);
        let filas:Vec<(u64,String,String,String,String,u64,u64,Option<String>,Option<String>)>=db.exec(format!("SELECT o.id,o.titulo,COALESCE(p.nombre,o.prospecto,''),u.name,o.etapa,o.importe,o.probabilidad,CAST(o.fecha_prevista AS {texto}),(SELECT CAST(MIN(a.fecha) AS {texto}) FROM crm_actividades a WHERE a.id_empresa=o.id_empresa AND a.id_sucursal=o.id_sucursal AND a.id_oportunidad=o.id AND a.completada_at IS NULL) {UNION} {where_sql} ORDER BY o.id DESC LIMIT 25 OFFSET ?"),(empresa,sucursal,filtro,filtro,&p,&p,(pagina-1)*LIMITE))?;
        let oportunidades:Vec<_>=filas.into_iter().map(|(id,titulo,titular,responsable,etapa,importe,probabilidad,fecha,proxima)|Oportunidad{id,titulo,titular,responsable,etapa,importe,probabilidad,fecha,proxima}).collect();
        let agrupadas:Vec<(String,u64,u64,u64)>=db.exec(format!("SELECT etapa,COUNT(*),CAST(SUM(importe) AS {entero}),CAST(SUM(importe*probabilidad) AS {entero}) FROM crm_oportunidades WHERE id_empresa=? AND id_sucursal=? GROUP BY etapa"),(empresa,sucursal))?;
        let resumen:Vec<_>=ETAPAS.iter().map(|&(clave,_,_)|{let (_,cantidad,importe,ponderado_total)=agrupadas.iter().find(|r|r.0==clave).cloned().unwrap_or_default();Resumen{etapa:clave.into(),cantidad,importe,ponderado:(ponderado_total+50)/100}}).collect();
        let hoy=infraestructura::fecha(db)?.0;
        let vencidas:u64=db.exec_first("SELECT COUNT(*) FROM crm_actividades a JOIN crm_oportunidades o ON o.id_empresa=a.id_empresa AND o.id_sucursal=a.id_sucursal AND o.id=a.id_oportunidad WHERE a.id_empresa=? AND a.id_sucursal=? AND a.completada_at IS NULL AND a.fecha<CAST(? AS DATE) AND o.etapa NOT IN ('ganada','perdida')",(empresa,sucursal,&hoy))?.unwrap_or(0);
        if s.json{return Ok(Json(json!({"data":oportunidades.iter().map(Oportunidad::json).collect::<Vec<_>>(),"resumen":resumen.iter().map(Resumen::json).collect::<Vec<_>>(),"actividades_vencidas":vencidas,"total":total,"page":pagina})).into_response());}
        let html=render_listado(&oportunidades,&resumen,vencidas,total,pagina,q,filtro,s.cuenta.permiso(PERMISO,"escribir"),campanas::disponible(db)?,&hoy);
        s.pagina(db,"CRM y oportunidades",PERMISO,&html)
    }).await
}

async fn agenda(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;
        let estado=f.get("estado").map_or("pendientes",String::as_str);
        let hoy=infraestructura::fecha(db)?.0;
        let pagina=f.get("page").map_or(Some(1),|p|p.parse::<u64>().ok()).filter(|p|(1..=100_000).contains(p)).ok_or(Error::Campo("page","Página inválida."))?;
        let mut params=vec![mysql::Value::from(empresa),mysql::Value::from(sucursal)];
        let condicion=match estado{
            "pendientes"=>" AND a.completada_at IS NULL AND o.etapa NOT IN ('ganada','perdida')",
            "vencidas"=>{params.push((&hoy).into());" AND a.completada_at IS NULL AND o.etapa NOT IN ('ganada','perdida') AND a.fecha<CAST(? AS DATE)"},
            "completadas"=>" AND a.completada_at IS NOT NULL", "todas"=>"", _=>return Err(Error::Campo("estado","Selecciona un estado válido.")),
        };
        let texto=db.sql("CHAR","TEXT");
        let consulta=format!("FROM crm_actividades a JOIN crm_oportunidades o ON o.id_empresa=a.id_empresa AND o.id_sucursal=a.id_sucursal AND o.id=a.id_oportunidad LEFT JOIN erp_clientes c ON c.id_empresa=o.id_empresa AND c.id=o.id_cliente LEFT JOIN personas p ON p.id=c.id_persona JOIN users u ON u.id=o.id_responsable AND u.id_empresa=o.id_empresa WHERE a.id_empresa=? AND a.id_sucursal=? AND a.tipo<>'etapa'{condicion}");
        let total:u64=db.exec_first(format!("SELECT COUNT(*) {consulta}"),mysql::Params::Positional(params.clone()))?.unwrap_or(0);
        params.push(((pagina-1)*LIMITE).into());
        type Fila=(u64,u64,String,String,String,String,String,String,bool,String);
        let filas:Vec<Fila>=db.exec(format!("SELECT a.id,o.id,o.titulo,COALESCE(p.nombre,o.prospecto,''),u.name,a.tipo,CAST(a.fecha AS {texto}),a.descripcion,a.completada_at IS NOT NULL,o.etapa {consulta} ORDER BY a.completada_at IS NOT NULL,a.fecha,a.id LIMIT 25 OFFSET ?"),mysql::Params::Positional(params))?;
        if s.json{
            let data:Vec<_>=filas.iter().map(|(id,oportunidad,titulo,titular,responsable,tipo,fecha,descripcion,completada,etapa)|json!({"id":id,"id_oportunidad":oportunidad,"titulo":titulo,"titular":titular,"responsable":responsable,"tipo":tipo,"fecha":fecha,"descripcion":descripcion,"completada":completada,"vencida":!*completada&&fecha.as_str()<hoy.as_str()&&!cerrada(etapa)})).collect();
            return Ok(Json(json!({"data":data,"total":total,"page":pagina})).into_response());
        }
        let mut html=String::from(r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center justify-content-between gap-2"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-calendar-check"></i></span><div><h1 class="fs-3 mb-0">Agenda comercial</h1><p class="text-body-secondary mb-0">Actividades de oportunidades de la sucursal</p></div></div><a class="btn btn-outline-primary" href="/clientes/crm">CRM y oportunidades</a></div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio"><form class="row g-2 align-items-end p-3" method="get" action="/clientes/crm/agenda"><div class="col-md-4"><label for="estado-agenda" class="form-label">Estado</label><select class="form-select" id="estado-agenda" name="estado">"#);
        for (clave,nombre) in [("pendientes","Pendientes"),("vencidas","Vencidas"),("completadas","Completadas"),("todas","Todas")]{write!(html,"<option value=\"{clave}\"{}>{nombre}</option>",seleccion(clave,estado)).unwrap();}
        write!(html,r#"</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button></div></form><div class="px-3 py-2 border-top small text-body-secondary">{total} actividades</div><div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Fecha</th><th>Actividad</th><th>Oportunidad</th><th>Cliente / prospecto</th><th>Responsable</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#).unwrap();
        for (_,oportunidad,titulo,titular,responsable,tipo,fecha,descripcion,completada,etapa) in &filas{
            let vencida=!*completada&&fecha.as_str()<hoy.as_str()&&!cerrada(etapa);
            let etiqueta=if *completada{"Completada"}else if vencida{"Vencida"}else{"Pendiente"};let tipo=TIPOS.iter().find(|t|t.0==tipo).map_or("Actividad",|t|t.1);
            write!(html,r#"<tr><td class="{}">{}</td><td><strong>{tipo}</strong><div class="small text-body-secondary">{}</div></td><td>{}</td><td>{}</td><td>{}</td><td>{etiqueta}</td><td><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{oportunidad}" title="Ver oportunidad" aria-label="Ver oportunidad"><i class="bi bi-eye"></i></a></td></tr>"#,if vencida{"text-danger fw-semibold"}else{""},e(fecha),e(descripcion),e(titulo),e(titular),e(responsable)).unwrap();
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="7" class="text-center text-body-secondary py-5">No hay actividades para mostrar.</td></tr>"#);}
        let paginas=total.div_ceil(LIMITE).max(1);
        write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>Página {pagina} de {paginas}</small><div class="btn-group">"#).unwrap();
        if pagina>1{write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}/agenda?estado={estado}&amp;page={}">Anterior</a>"#,pagina-1).unwrap();}
        if pagina<paginas{write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}/agenda?estado={estado}&amp;page={}">Siguiente</a>"#,pagina+1).unwrap();}
        html.push_str("</div></div></div></div></div>");
        s.pagina(db,"Agenda comercial",PERMISO,&html)
    }).await
}

fn render_listado(
    filas: &[Oportunidad],
    resumen: &[Resumen],
    vencidas: u64,
    total: u64,
    pagina: u64,
    q: &str,
    filtro: &str,
    crear: bool,
    campanas: bool,
    hoy: &str,
) -> String {
    let abiertos: u64 = resumen
        .iter()
        .filter(|r| !cerrada(&r.etapa))
        .map(|r| r.importe)
        .sum();
    let previsiones: u64 = resumen
        .iter()
        .filter(|r| !cerrada(&r.etapa))
        .map(|r| r.ponderado)
        .sum();
    let ganadas = resumen
        .iter()
        .find(|r| r.etapa == "ganada")
        .map_or(0, |r| r.cantidad);
    let mut html = String::from(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between align-items-center gap-2"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-funnel"></i></span><div><h1 class="fs-3 mb-0">CRM y oportunidades</h1><p class="text-body-secondary mb-0">Seguimiento comercial · Sucursal activa</p></div></div>"#,
    );
    html.push_str(r#"<div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary" href="/clientes/crm/agenda" data-workspace-link="clientes.crm.agenda" data-workspace-label="Agenda comercial" data-workspace-forward><i class="bi bi-calendar-check"></i> Agenda</a>"#);
    if campanas {
        html.push_str(r#"<a class="btn btn-outline-primary" href="/clientes/crm/campanas"><i class="bi bi-megaphone"></i> Campañas</a>"#);
    }
    if crear {
        html.push_str(r#"<a class="btn btn-primary" href="/clientes/crm/crear" data-workspace-link="clientes.crm.crear" data-workspace-label="Nueva oportunidad" data-workspace-forward><i class="bi bi-plus-lg"></i> Nueva oportunidad</a>"#);
    }
    html.push_str(r#"</div></div></div><div class="app-content"><div class="container-fluid"><div class="row g-2 mb-3">"#);
    for (titulo, valor) in [
        ("Pipeline abierto", format!("USD {}", dinero(abiertos))),
        (
            "Previsión ponderada",
            format!("USD {}", dinero(previsiones)),
        ),
        ("Oportunidades ganadas", ganadas.to_string()),
        ("Actividades vencidas", vencidas.to_string()),
    ] {
        let enlace = if titulo == "Actividades vencidas" {
            r#"<a class="stretched-link" href="/clientes/crm/agenda?estado=vencidas" aria-label="Ver actividades vencidas"></a>"#
        } else {
            ""
        };
        write!(html,r#"<div class="col-6 col-lg-3"><div class="card h-100 p-3 mb-0"><small class="text-body-secondary">{titulo}</small><strong class="fs-5">{valor}</strong>{enlace}</div></div>"#).unwrap();
    }
    html.push_str(r#"</div><div class="card p-3 mb-3"><h2 class="h6">Pipeline por etapa</h2><div class="row g-2">"#);
    let mayor = resumen.iter().map(|r| r.cantidad).max().unwrap_or(1).max(1);
    for r in resumen {
        let nombre = etapa(&r.etapa).unwrap().1;
        let ancho = r.cantidad.saturating_mul(100) / mayor;
        write!(html,r#"<div class="col-6 col-md-4 col-xl-2"><a class="d-block border rounded p-2 text-reset text-decoration-none" href="{RUTA}?etapa={}"><span class="small">{nombre}</span><strong class="d-block fs-5">{}</strong><div class="progress my-2" style="height:5px"><div class="progress-bar" style="width:{ancho}%"></div></div><small>USD {}</small></a></div>"#,r.etapa,r.cantidad,dinero(r.importe)).unwrap();
    }
    write!(html,r#"</div></div><div class="card clientes-directorio"><form method="get" action="{RUTA}" class="row g-2 align-items-end p-3"><div class="col-md-6"><label class="form-label" for="crm-q">Buscar</label><input class="form-control" id="crm-q" name="q" value="{}" placeholder="Oportunidad o cliente"></div><div class="col-md-3"><label class="form-label" for="crm-etapa">Etapa</label><select class="form-select" id="crm-etapa" name="etapa"><option value="">Todas</option>"#,e(q)).unwrap();
    for (clave, nombre, _) in ETAPAS {
        write!(
            html,
            "<option value=\"{clave}\"{}>{nombre}</option>",
            if *clave == filtro { " selected" } else { "" }
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-auto"><button class="btn btn-outline-primary">Filtrar</button> <a class="btn btn-outline-secondary" href="{RUTA}">Limpiar</a></div></form><div class="px-3 py-2 border-top small text-body-secondary">{total} oportunidades</div><div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Oportunidad</th><th>Cliente / prospecto</th><th>Responsable</th><th>Etapa</th><th class="text-end">Importe estimado</th><th class="text-end">Previsión</th><th>Cierre previsto</th><th>Próxima actividad</th><th>Acciones</th></tr></thead><tbody>"#).unwrap();
    for r in filas {
        let nombre = etapa(&r.etapa).map_or(r.etapa.as_str(), |e| e.1);
        let proxima = r.proxima.as_deref().unwrap_or("—");
        write!(html,r#"<tr><td><strong>{}</strong></td><td>{}</td><td>{}</td><td>{nombre}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td class="{}">{}</td><td><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{}" title="Ver oportunidad" aria-label="Ver oportunidad"><i class="bi bi-eye"></i></a></td></tr>"#,e(&r.titulo),e(&r.titular),e(&r.responsable),dinero(r.importe),dinero(ponderado(r.importe,r.probabilidad)),e(r.fecha.as_deref().unwrap_or("—")),if r.proxima.as_deref().is_some_and(|f|f<hoy)&&!cerrada(&r.etapa){"text-danger fw-semibold"}else{""},e(proxima),r.id).unwrap();
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="9" class="text-center text-body-secondary py-5">No hay oportunidades para mostrar.</td></tr>"#);
    }
    let paginas = total.div_ceil(LIMITE).max(1);
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>Página {pagina} de {paginas}</small><div class="btn-group">"#).unwrap();
    let q = crate::modulos::comercial::codificar_consulta(q);
    if pagina > 1 {
        write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}?q={q}&amp;etapa={filtro}&amp;page={}">Anterior</a>"#,pagina-1).unwrap();
    }
    if pagina < paginas {
        write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}?q={q}&amp;etapa={filtro}&amp;page={}">Siguiente</a>"#,pagina+1).unwrap();
    }
    html.push_str("</div></div></div></div></div>");
    html
}

struct Detalle {
    id: u64,
    titulo: String,
    id_cliente: Option<u64>,
    prospecto: Option<String>,
    id_responsable: u64,
    contacto: Option<String>,
    correo: Option<String>,
    telefono: Option<String>,
    origen: String,
    importe: u64,
    etapa: String,
    fecha_prevista: Option<String>,
    notas: Option<String>,
    cliente: Option<String>,
    motivo_cierre: Option<String>,
}
impl Detalle {
    fn json(&self) -> Value {
        json!({"id":self.id,"titulo":self.titulo,"id_cliente":self.id_cliente,"prospecto":self.prospecto,"id_responsable":self.id_responsable,"contacto":self.contacto,"correo":self.correo,"telefono":self.telefono,"origen":self.origen,"importe":self.importe,"etapa":self.etapa,"fecha_prevista":self.fecha_prevista,"notas":self.notas,"cliente":self.cliente,"motivo_cierre":self.motivo_cierre})
    }
}
struct Actividad {
    id: u64,
    tipo: String,
    fecha: String,
    descripcion: String,
    resultado: Option<String>,
    completada: bool,
}

struct Cotizacion {
    id: u64,
    numero: String,
    fecha: String,
    total: u64,
    valida_hasta: String,
    revision: u64,
    anulada: bool,
}
impl Cotizacion {
    fn json(&self, flujo:&seguimiento::Flujo) -> Value {
        json!({"id":self.id,"numero":self.numero,"fecha":self.fecha,"total":self.total,"valida_hasta":self.valida_hasta,"revision":self.revision,"anulada":self.anulada,
            "puede_crear_pedido":flujo.convertir==Some(self.id),"pedido":flujo.json(self.id)})
    }
}
impl Actividad {
    fn json(&self) -> Value {
        json!({"id":self.id,"tipo":self.tipo,"fecha":self.fecha,"descripcion":self.descripcion,"resultado":self.resultado,"completada":self.completada})
    }
}
fn responsables(db: &mut Conexion, empresa: u64) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec(
        "SELECT id,name FROM users WHERE id_empresa=? AND activo ORDER BY name,id",
        (empresa,),
    )?)
}
fn seleccion(clave: &str, actual: &str) -> &'static str {
    if clave == actual { " selected" } else { "" }
}
fn formulario(d: Option<&Detalle>, usuarios: &[(u64, String)], usuario: u64) -> String {
    let mut html = String::new();
    let destino = d.map_or_else(|| RUTA.to_owned(), |d| format!("{RUTA}/{}", d.id));
    let titular = d.map_or("", |d| d.titulo.as_str());
    let cliente = d.and_then(|d| d.id_cliente);
    let responsable = d.map_or(usuario, |d| d.id_responsable);
    write!(html,r#"<form method="post" action="{destino}" class="row g-3"><div class="col-md-8"><label class="form-label" for="crm-titulo">Oportunidad</label><input id="crm-titulo" name="titulo" class="form-control" maxlength="120" value="{}" required></div><div class="col-md-4"><label class="form-label" for="crm-responsable">Responsable</label><select id="crm-responsable" name="id_responsable" class="form-select" required>"#,e(titular)).unwrap();
    for (id, nombre) in usuarios {
        write!(
            html,
            "<option value=\"{id}\"{}>{}</option>",
            if *id == responsable { " selected" } else { "" },
            e(nombre)
        )
        .unwrap();
    }
    html.push_str(r#"</select></div><div class="col-md-6"><label class="form-label" for="crm-cliente">Cliente vinculado</label><select class="form-select" name="id_cliente" id="crm-cliente" data-select2-url="/comercial/terceros/crm" data-tercero-vincular="cliente" data-select2-min="0" data-select2-placeholder="Buscar cliente"><option value=""></option>"#);
    if let (Some(id), Some(nombre)) = (cliente, d.and_then(|d| d.cliente.as_deref())) {
        write!(
            html,
            "<option value=\"{id}\" selected>{}</option>",
            e(nombre)
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-md-6"><label class="form-label" for="crm-prospecto">Nombre del prospecto</label><input class="form-control" id="crm-prospecto" name="prospecto" maxlength="160" value="{}" placeholder="Si todavía no es cliente"></div>"#,e(d.and_then(|d|d.prospecto.as_deref()).unwrap_or(""))).unwrap();
    for (campo, label, valor, tipo, max) in [
        (
            "contacto",
            "Contacto",
            d.and_then(|d| d.contacto.as_deref()).unwrap_or(""),
            "text",
            120,
        ),
        (
            "correo",
            "Correo",
            d.and_then(|d| d.correo.as_deref()).unwrap_or(""),
            "email",
            150,
        ),
        (
            "telefono",
            "Teléfono",
            d.and_then(|d| d.telefono.as_deref()).unwrap_or(""),
            "text",
            40,
        ),
    ] {
        write!(html,r#"<div class="col-md-4"><label class="form-label" for="crm-{campo}">{label}</label><input class="form-control" id="crm-{campo}" name="{campo}" type="{tipo}" maxlength="{max}" value="{}"></div>"#,e(valor)).unwrap();
    }
    write!(html,r#"<div class="col-md-4"><label class="form-label" for="crm-origen">Origen</label><select id="crm-origen" name="origen" class="form-select">"#).unwrap();
    for (clave, nombre) in ORIGENES {
        write!(
            html,
            "<option value=\"{clave}\"{}>{nombre}</option>",
            seleccion(clave, d.map_or("otro", |d| d.origen.as_str()))
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-md-4"><label class="form-label" for="crm-importe">Importe estimado (USD)</label><input class="form-control" id="crm-importe" name="importe" type="number" min="0" max="9999999.99" step="0.01" value="{}" required></div><div class="col-md-4"><label class="form-label" for="crm-fecha">Cierre previsto</label><input class="form-control" id="crm-fecha" name="fecha_prevista" type="date" value="{}"></div><div class="col-12"><label class="form-label" for="crm-notas">Notas comerciales</label><input class="form-control" id="crm-notas" name="notas" maxlength="500" value="{}"></div><div class="col-12 d-flex justify-content-end gap-2"><a href="{RUTA}" class="btn btn-outline-secondary">Volver</a><button type="submit" class="btn btn-primary"><i class="bi bi-check-lg"></i> Guardar oportunidad</button></div></form>"#,dinero(d.map_or(0,|d|d.importe)),e(d.and_then(|d|d.fecha_prevista.as_deref()).unwrap_or("")),e(d.and_then(|d|d.notas.as_deref()).unwrap_or(""))).unwrap();
    html
}
async fn nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let usuarios=responsables(db,s.empresa)?;
        let html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}">← CRM y oportunidades</a><h1>Nueva oportunidad</h1><p>Registro comercial · Sucursal activa</p></div></header><section class="factura-seccion"><h2>Datos de la oportunidad</h2>{}</section></div></main>"#,formulario(None,&usuarios,s.cuenta.usuario.id));
        s.pagina(db,"Nueva oportunidad",PERMISO,&html)
    }).await
}
async fn clientes(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(f): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let q=f.get("q").map_or("",String::as_str);
        if q.chars().count()>120{return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let p=patron(q.trim());
        let filas:Vec<(u64,String,Option<String>)>=db.exec("SELECT c.id,p.nombre,p.identificacion FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL AND (LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(COALESCE(p.identificacion,'')) LIKE ? ESCAPE '!') ORDER BY p.nombre,c.id LIMIT 25",(s.empresa,&p,&p))?;
        Ok(Json(json!({"results":filas.into_iter().map(|(id,nombre,identificacion)|json!({"id":id,"text":identificacion.map_or(nombre.clone(),|i|format!("{nombre} · {i}"))})).collect::<Vec<_>>(),"pagination":{"more":false}})).into_response())
    }).await
}
async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let (empresa,sucursal)=ambito(&s)?;let texto=db.sql("CHAR","TEXT");
        type Fila=(u64,String,Option<u64>,Option<String>,u64,Option<String>,Option<String>,Option<String>,String,u64,String,Option<String>);
        let (id,titulo,id_cliente,prospecto,id_responsable,contacto,correo,telefono,origen,importe,etapa_actual,fecha_prevista):Fila=db.exec_first(format!("SELECT id,titulo,id_cliente,prospecto,id_responsable,contacto,correo,telefono,origen,importe,etapa,CAST(fecha_prevista AS {texto}) FROM crm_oportunidades WHERE id_empresa=? AND id_sucursal=? AND id=?"),(empresa,sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let (notas,cliente,motivo_cierre):(Option<String>,Option<String>,Option<String>)=db.exec_first(format!("SELECT o.notas,p.nombre,o.motivo_cierre {UNION} WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id=?"),(empresa,sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let d=Detalle{id,titulo,id_cliente,prospecto,id_responsable,contacto,correo,telefono,origen,importe,etapa:etapa_actual,fecha_prevista,notas,cliente,motivo_cierre};
        let filas:Vec<(u64,String,String,String,Option<String>,bool)>=db.exec(format!("SELECT id,tipo,CAST(fecha AS {texto}),descripcion,resultado,completada_at IS NOT NULL FROM crm_actividades WHERE id_empresa=? AND id_sucursal=? AND id_oportunidad=? ORDER BY completada_at IS NOT NULL,fecha,id DESC"),(empresa,sucursal,id))?;
        let actividades:Vec<_>=filas.into_iter().map(|(id,tipo,fecha,descripcion,resultado,completada)|Actividad{id,tipo,fecha,descripcion,resultado,completada}).collect();
        let puede_leer=s.cuenta.permiso(COTIZACIONES,"leer");
        let cotizaciones:Vec<Cotizacion>=if puede_leer {
            type FilaCotizacion=(u64,String,String,u64,String,u64,bool);
            let filas:Vec<FilaCotizacion>=db.exec(format!("SELECT d.id,d.numero,CAST(d.fecha AS {texto}),d.total,CAST(c.valida_hasta AS {texto}),c.revision,d.anulado_at IS NOT NULL FROM crm_cotizaciones c JOIN com_documentos d ON d.id_empresa=c.id_empresa AND d.id_sucursal=c.id_sucursal AND d.id=c.id_documento WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_oportunidad=? AND d.modulo='ventas' AND d.tipo='cotizaciones' ORDER BY c.revision DESC"),(empresa,sucursal,id))?;
            filas.into_iter().map(|(id,numero,fecha,total,valida_hasta,revision,anulada)|Cotizacion{id,numero,fecha,total,valida_hasta,revision,anulada}).collect()
        } else {Vec::new()};
        let hoy=infraestructura::fecha(db)?.0;
        let flujo=seguimiento::cargar(db,&s,&d,cotizaciones.first(),&hoy)?;
        if s.json{return Ok(Json(json!({"data":d.json(),"actividades":actividades.iter().map(Actividad::json).collect::<Vec<_>>(),"cotizaciones":cotizaciones.iter().map(|c|c.json(&flujo)).collect::<Vec<_>>()})).into_response());}
        let usuarios=responsables(db,empresa)?;
        let cotizaciones_html=if puede_leer {render_cotizaciones(&d,&cotizaciones,s.cuenta.permiso(PERMISO,"actualizar")&&s.cuenta.permiso(COTIZACIONES,"escribir"),&hoy,&flujo)}else{String::new()};
        let html=render_detalle(&d,&actividades,&usuarios,s.cuenta.usuario.id,s.cuenta.permiso(PERMISO,"actualizar"),&hoy,&cotizaciones_html);
        s.pagina(db,"Oportunidad comercial",PERMISO,&html)
    }).await
}
fn render_cotizaciones(d: &Detalle, cotizaciones: &[Cotizacion], crear: bool, hoy: &str, flujo:&seguimiento::Flujo) -> String {
    let mut html = String::from(
        r#"<section class="factura-seccion"><div class="factura-seccion-barra mb-3"><h2><i class="bi bi-file-earmark-text"></i> Cotizaciones vinculadas</h2>"#,
    );
    if crear && !cerrada(&d.etapa) && d.id_cliente.is_some() && !flujo.pedido_activo() {
        write!(html,r#"<a class="btn btn-outline-primary btn-sm" href="{RUTA}/{}/cotizaciones/crear"><i class="bi bi-plus-lg"></i> Nueva cotización</a>"#,d.id).unwrap();
    }
    html.push_str("</div>");
    if d.id_cliente.is_none() && !cerrada(&d.etapa) {
        html.push_str("<p class=\"text-body-secondary\">Vincula un cliente para cotizar.</p>");
    }
    if cotizaciones.is_empty() {
        html.push_str("<p class=\"text-body-secondary mb-0\">Sin cotizaciones vinculadas.</p>");
    } else {
        html.push_str(r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead><tr><th>Número</th><th>Emisión</th><th>Vigente hasta</th><th class="text-end">Total USD</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        for (indice,c) in cotizaciones.iter().enumerate() {
            let estado = if c.anulada {
                "Anulada"
            } else if indice>0 {
                "Reemplazada"
            } else if c.fecha.as_str()>hoy {
                "Próxima"
            } else if c.valida_hasta.as_str() < hoy {
                "Vencida"
            } else {
                "Vigente"
            };
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td>{estado}</td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="/ventas/cotizaciones/{}" title="Ver cotización" aria-label="Ver cotización"><i class="bi bi-eye"></i></a>{}</td></tr>"#,e(&c.numero),e(&c.fecha),e(&c.valida_hasta),dinero(c.total),c.id,flujo.accion(c.id)).unwrap();
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}
fn render_detalle(
    d: &Detalle,
    actividades: &[Actividad],
    usuarios: &[(u64, String)],
    usuario: u64,
    editar: bool,
    hoy: &str,
    cotizaciones: &str,
) -> String {
    let id = d.id;
    let (_, nombre, probabilidad) = etapa(&d.etapa).unwrap();
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}">← CRM y oportunidades</a><h1>{}</h1><p>{} · {nombre}</p></div></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Datos de la oportunidad</h2>"#,
        e(&d.titulo),
        e(d.cliente
            .as_deref()
            .or(d.prospecto.as_deref())
            .unwrap_or(""))
    );
    if editar && !cerrada(&d.etapa) {
        html.push_str(&formulario(Some(d), usuarios, usuario));
    } else {
        let responsable = usuarios
            .iter()
            .find(|u| u.0 == d.id_responsable)
            .map_or("—", |u| u.1.as_str());
        write!(html,r#"<dl class="factura-totales"><div><dt>Responsable</dt><dd>{}</dd></div><div><dt>Contacto</dt><dd>{}</dd></div><div><dt>Correo</dt><dd>{}</dd></div><div><dt>Teléfono</dt><dd>{}</dd></div><div><dt>Notas</dt><dd>{}</dd></div></dl>"#,e(responsable),e(d.contacto.as_deref().unwrap_or("—")),e(d.correo.as_deref().unwrap_or("—")),e(d.telefono.as_deref().unwrap_or("—")),e(d.notas.as_deref().unwrap_or("—"))).unwrap();
    }
    html.push_str("</section>");
    html.push_str(cotizaciones);
    html.push_str("<section class=\"factura-seccion\"><h2>Agenda e historial comercial</h2>");
    if editar && !cerrada(&d.etapa) {
        write!(html,r#"<form method="post" action="{RUTA}/{id}/actividades" class="row g-2 mb-3 align-items-end"><div class="col-md-3"><label class="form-label" for="crm-tipo">Actividad</label><select id="crm-tipo" name="tipo" class="form-select">"#).unwrap();
        for (t, n) in TIPOS {
            write!(html, "<option value=\"{t}\">{n}</option>").unwrap();
        }
        write!(html,r#"</select></div><div class="col-md-3"><label class="form-label" for="crm-actividad-fecha">Fecha</label><input type="date" id="crm-actividad-fecha" name="fecha" value="{hoy}" required class="form-control"></div><div class="col-md-4"><label class="form-label" for="crm-actividad-desc">Descripción</label><input id="crm-actividad-desc" name="descripcion" maxlength="250" required class="form-control"></div><div class="col-auto"><button class="btn btn-outline-primary"><i class="bi bi-plus"></i> Agendar</button></div></form>"#).unwrap();
    }
    if actividades.is_empty() {
        html.push_str("<p class=\"text-body-secondary\">Sin actividades.</p>");
    }
    for a in actividades {
        let tipo = TIPOS
            .iter()
            .find(|t| t.0 == a.tipo)
            .map_or("Cambio de etapa", |t| t.1);
        let estado = if a.completada {
            "Completada"
        } else if a.fecha.as_str() < hoy {
            "Vencida"
        } else {
            "Pendiente"
        };
        write!(html,r#"<div class="border rounded p-3 mb-2"><div class="d-flex justify-content-between"><strong>{tipo} · {}</strong><small class="text-body-secondary">{estado}</small></div><p class="mb-1">{}</p>"#,e(&a.fecha),e(&a.descripcion)).unwrap();
        if let Some(r) = &a.resultado {
            write!(html, "<small>{}</small>", e(r)).unwrap();
        } else if editar && !a.completada {
            write!(html,r#"<form method="post" action="{RUTA}/{id}/actividades/{}/completar" class="d-flex gap-2 mt-2"><input class="form-control" name="resultado" maxlength="500" placeholder="Resultado de la actividad" aria-label="Resultado" required><button class="btn btn-outline-success">Completar</button></form>"#,a.id).unwrap();
        }
        html.push_str("</div>");
    }
    write!(html,r#"</section></div><aside class="factura-seccion factura-resumen"><h2>Situación comercial</h2><dl class="factura-totales"><div><dt>Etapa</dt><dd>{nombre}</dd></div><div><dt>Probabilidad</dt><dd>{probabilidad}%</dd></div><div><dt>Importe estimado</dt><dd>USD {}</dd></div><div><dt>Previsión ponderada</dt><dd>USD {}</dd></div><div><dt>Cierre previsto</dt><dd>{}</dd></div></dl>"#,dinero(d.importe),dinero(ponderado(d.importe,probabilidad)),e(d.fecha_prevista.as_deref().unwrap_or("—"))).unwrap();
    if editar && !cerrada(&d.etapa) {
        write!(html,r#"<form method="post" action="{RUTA}/{id}/etapa"><input type="hidden" name="etapa_anterior" value="{}"><label class="form-label" for="crm-cambio">Cambiar etapa</label><select class="form-select mb-2" name="etapa" id="crm-cambio" required><option value="">Selecciona</option>"#,d.etapa).unwrap();
        for (k, n, _) in ETAPAS {
            if *k != d.etapa {
                write!(html, "<option value=\"{k}\">{n}</option>").unwrap();
            }
        }
        html.push_str(r#"</select><label class="form-label" for="crm-motivo">Motivo (obligatorio si se pierde)</label><input class="form-control mb-3" id="crm-motivo" name="motivo" maxlength="250"><button class="btn btn-primary w-100">Actualizar etapa</button></form>"#);
    }
    if let Some(m) = &d.motivo_cierre {
        write!(html, "<p class=\"small\">{}</p>", e(m)).unwrap();
    }
    html.push_str("</aside></div></div></main>");
    html
}
