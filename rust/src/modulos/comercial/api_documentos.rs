//! Consultas versionadas de documentos comerciales que conservan el contrato Laravel.
use super::{
    anulacion, cobro, compra, cotizaciones, devolucion, dominio, retencion, venta,
    recepcion::compatibilidad,
    reportes_web::{codificar, decimal},
    solicitudes,
};
use crate::{
    modulos::{
        configuracion::administracion::{self, Error},
        contabilidad::api::{self, Accion},
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::collections::HashMap;

type Filtros = HashMap<String, String>;

#[derive(Clone, Copy)]
struct Registro {
    modulo: &'static str,
    tipo: &'static str,
    permiso: &'static str,
    alcance: &'static str,
}
const REGISTROS: [Registro; 12] = [
    Registro {
        modulo: "compras",
        tipo: "documentos",
        permiso: "compras.documentos.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "compras",
        tipo: "ordenes-compra",
        permiso: "compras.ordenes-compra.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "compras",
        tipo: "notas-credito",
        permiso: "compras.notas-credito.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "compras",
        tipo: "notas-debito",
        permiso: "compras.notas-debito.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "compras",
        tipo: "retenciones",
        permiso: "compras.retenciones.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "compras",
        tipo: "anulaciones",
        permiso: "compras.anulaciones.index",
        alcance: "compras:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "documentos",
        permiso: "ventas.documentos.index",
        alcance: "ventas:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "cotizaciones",
        permiso: "ventas.cotizaciones.index",
        alcance: "ventas:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "notas-credito",
        permiso: "ventas.notas-credito.index",
        alcance: "ventas:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "notas-debito",
        permiso: "ventas.notas-debito.index",
        alcance: "ventas:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "retenciones",
        permiso: "ventas.retenciones.index",
        alcance: "ventas:leer",
    },
    Registro {
        modulo: "ventas",
        tipo: "anulaciones",
        permiso: "ventas.anulaciones.index",
        alcance: "ventas:leer",
    },
];

pub(super) fn rutas() -> Router<Estado> {
    REGISTROS
        .into_iter()
        .fold(Router::new(), |r, registro| {
            let ruta = format!("/api/v1/{}/{}", registro.modulo, registro.tipo);
            r.route(&ruta, get(move |s, h, q| listar(s, h, q, registro)))
                .route(
                    &format!("{ruta}/{{registro}}"),
                    get(move |s, h, id, q| detalle(s, h, id, q, registro)),
                )
        })
        .route("/api/v1/compras/documentos", post(guardar_compra))
        .route("/api/v1/compras/documentos/{registro}/anular", post(|s,h,id,q,r| anular_factura(s,h,id,q,r,true)))
        .route("/api/v1/ventas/documentos/{registro}/anular", post(|s,h,id,q,r| anular_factura(s,h,id,q,r,false)))
        .route("/api/v1/ventas/documentos/{registro}/cobro", post(guardar_cobro))
        .route("/api/v1/compras/documentos/{registro}/devoluciones", get(seguimiento_devolucion).post(guardar_devolucion))
        .route("/api/v1/ventas/cotizaciones", post(guardar_cotizacion))
        .route("/api/v1/ventas/cotizaciones/{registro}/anular", post(anular_cotizacion))
        .route("/api/v1/compras/ordenes-compra", post(guardar_orden))
        .route("/api/v1/compras/retenciones",post(|s,h,q,r|guardar_retencion(s,h,q,r,true)))
        .route("/api/v1/ventas/retenciones",post(|s,h,q,r|guardar_retencion(s,h,q,r,false)))
        .route("/api/v1/compras/retenciones/{registro}/anular",post(|s,h,id,q,r|anular_retencion(s,h,id,q,r,true)))
        .route("/api/v1/ventas/retenciones/{registro}/anular",post(|s,h,id,q,r|anular_retencion(s,h,id,q,r,false)))
}

fn periodo(db: &mut Conexion, valor: &Value) -> Result<Option<u16>, Error> {
    if valor.is_null() {
        return Ok(None);
    }
    let (_, actual) = fecha(db)?;
    administracion::entero(valor)
        .filter(|n| (1900..=u64::from(actual) + 1).contains(n))
        .map(|n| Some(n as u16))
        .ok_or(Error::Campo("periodo", "Selecciona un período válido."))
}

fn condicion(
    registro: Registro,
    empresa: u64,
    sucursal: u64,
    periodo: Option<u16>,
) -> (String, Vec<mysql::Value>) {
    let mut sql = String::from(
        "FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo=?",
    );
    let mut parametros = vec![empresa.into(), sucursal.into(), registro.modulo.into()];
    if registro.tipo == "anulaciones" {
        sql.push_str(" AND d.tipo<>'recepciones' AND d.anulado_at IS NOT NULL");
    } else {
        sql.push_str(" AND d.tipo=?");
        parametros.push(registro.tipo.into());
    }
    if let Some(periodo) = periodo {
        sql.push_str(" AND d.fecha>=? AND d.fecha<?");
        parametros.extend([
            format!("{periodo}-01-01").into(),
            format!("{}-01-01", periodo + 1).into(),
        ]);
    }
    (sql, parametros)
}

fn proyeccion(db: &Conexion) -> String {
    let objeto = db.sql("JSON_OBJECT", "json_build_object");
    let texto = db.sql("CHAR", "TEXT");
    let campos = [
        "id",
        "id_empresa",
        "id_sucursal",
        "modulo",
        "tipo",
        "numero",
        "id_cliente",
        "id_proveedor",
        "tercero",
        "id_documento_origen",
        "id_bodega",
        "observacion",
        "subtotal",
        "impuesto",
        "propina",
        "total",
        "id_usuario_creacion",
        "id_usuario_anulacion",
        "motivo_anulacion",
        "estado_aprobacion",
        "id_solicitud_compra",
    ];
    let mut columnas: Vec<_> = campos.iter().map(|c| format!("'{c}',d.{c}")).collect();
    columnas.extend(
        ["fecha", "anulado_at", "created_at", "updated_at"]
            .map(|c| format!("'{c}',CAST(d.{c} AS {texto})")),
    );
    for (origen, prefijo) in [
        ("comercial.documento", "asiento"),
        ("comercial.anulacion", "asiento_reversion"),
    ] {
        for c in ["id", "numero"] {
            columnas.push(format!("'{c}_{prefijo}',(SELECT a.{c} FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='{origen}' AND a.id_origen=d.id ORDER BY a.id LIMIT 1)"));
        }
    }
    format!("CAST({objeto}({}) AS {texto})", columnas.join(","))
}

fn decimales(texto: &str, es_linea: bool) -> Result<Value, Error> {
    let mut v: Value = serde_json::from_str(texto).map_err(|_| Error::Base)?;
    let campos = v.as_object_mut().ok_or(Error::Base)?;
    if !es_linea && campos.get("tipo").and_then(Value::as_str) != Some("ordenes-compra") {
        campos.remove("estado_aprobacion");
        campos.remove("id_solicitud_compra");
    }
    for (campo, escala) in [
        ("subtotal", 2),
        ("impuesto", 2),
        ("propina", 2),
        ("total", 2),
        ("precio", 4),
        ("tasa", 2),
        ("base_retencion", 2),
        ("porcentaje_retencion", 2),
        ("cantidad", 3),
    ] {
        if let Some(valor) = campos.get_mut(campo)
            && !valor.is_null()
        {
            let n = administracion::entero(valor).ok_or(Error::Base)?;
            *valor = json!(decimal(i128::from(n), escala));
        }
    }
    Ok(v)
}

async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<Filtros>,
    registro: Registro,
) -> Response {
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Leer,registro.alcance,move|db,c|{
        let a=solicitudes::ambito_api(db,&c,&json!(q))?;
        let periodo=periodo(db,&json!(q)["periodo"])?;
        let f=super::http::filtros(&q).filter(|f|f.q.chars().count()<=120&&f.pagina<=100_000).ok_or(Error::Campo("filtros","Revisa la búsqueda y el rango de fechas."))?;
        let (mut sql,mut p)=condicion(registro,a.empresa,a.sucursal,periodo);
        for (condicion,fecha) in [(" AND d.fecha>=?",f.desde),(" AND d.fecha<=?",f.hasta)] {if let Some(fecha)=fecha{sql.push_str(condicion);p.push(fecha.into());}}
        if !f.q.is_empty() {
            sql.push_str(" AND (LOWER(d.numero) LIKE LOWER(?) OR LOWER(d.tercero) LIKE LOWER(?)");let patron=format!("%{}%",f.q);p.extend([(&patron).into(),(&patron).into()]);
            if registro.modulo=="compras"&&registro.tipo=="documentos" {
                let sin_guiones=f.q.replace('-',"");
                if f.q.len()==17&&sin_guiones.len()==15&&sin_guiones.bytes().all(|b|b.is_ascii_digit()) {sql.push_str(" OR (LENGTH(d.numero)=49 AND SUBSTR(d.numero,9,2)='01' AND SUBSTR(d.numero,24,1) IN ('1','2') AND SUBSTR(d.numero,25,15)=?)");p.push(sin_guiones.into());}
                if f.q.len()==49&&f.q.bytes().all(|b|b.is_ascii_digit()){let clave=db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.clave_acceso'))","d.datos_factura->>'clave_acceso'");sql.push_str(&format!(" OR {clave}=?"));p.push(f.q.into());}
            }
            sql.push(')');
        }
        let proyeccion=proyeccion(db);let orden=if registro.tipo=="anulaciones"{"d.anulado_at DESC"}else{"d.fecha DESC"};
        let (total,filas)=db.lectura(|db|->Result<_,Error>{
            let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {sql}"),mysql::Params::Positional(p.clone()))?.unwrap_or(0);
            let filas:Vec<String>=db.exec(format!("SELECT {proyeccion} {sql} ORDER BY {orden},d.id DESC LIMIT {} OFFSET {}",f.por_pagina,(f.pagina-1)*f.por_pagina),mysql::Params::Positional(p))?;
            Ok((total,filas))
        })?;
        let filas=filas.iter().map(|f|decimales(f,false)).collect::<Result<Vec<_>,_>>()?;
        let ruta=format!("{}/api/v1/{}/{}",c.origen,registro.modulo,registro.tipo);
        let mut parametros:Vec<_>=q.iter().filter(|(k,_)|k.as_str()!="page").collect();parametros.sort_by_key(|(k,_)|*k);
        let consulta=parametros.into_iter().map(|(k,v)|format!("{}={}&",codificar(k),codificar(v))).collect::<String>();
        Ok(Json(api::paginado(f.pagina,f.por_pagina,total,&ruta,&consulta,filas)).into_response())
    }).await
}

fn documento(
    db: &mut Conexion,
    registro: Registro,
    empresa: u64,
    sucursal: u64,
    p: Option<u16>,
    id: u64,
    detalle: bool,
) -> Result<Value, Error> {
    let (sql, mut parametros) = condicion(registro, empresa, sucursal, p);
    parametros.push(id.into());
    let proyeccion = proyeccion(db);
    let texto = db.sql("CHAR", "TEXT");
    let (fila, fiscal): (String, Option<String>) = db
        .exec_first(
            format!("SELECT {proyeccion},CAST(d.datos_factura AS {texto}) {sql} AND d.id=?"),
            mysql::Params::Positional(parametros),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let mut v = decimales(&fila, false)?;
    let objeto = db.sql("JSON_OBJECT", "json_build_object");
    let campos = [
        "id",
        "id_empresa",
        "id_documento",
        "id_producto",
        "id_operacion",
        "id_operacion_reversa",
        "descripcion",
        "tipo_retencion",
        "codigo_retencion",
        "base_retencion",
        "porcentaje_retencion",
        "cantidad",
        "precio",
        "tasa",
        "subtotal",
        "impuesto",
        "total",
        "id_bodega",
        "id_linea_orden",
        "id_linea_recepcion",
    ];
    let columnas = campos.map(|c| format!("'{c}',l.{c}")).join(",");
    let lineas:Vec<String>=db.exec(format!("SELECT CAST({objeto}({columnas},'nombre_bodega',b.nombre) AS {texto}) FROM com_lineas l LEFT JOIN inv_bodegas b ON b.id_empresa=l.id_empresa AND b.id=l.id_bodega WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id"),(empresa,id))?;
    v["lineas"] = json!(
        lineas
            .iter()
            .map(|l| decimales(l, true))
            .collect::<Result<Vec<_>, _>>()?
    );
    v["numero_origen"] = json!(if let Some(origen) =
        administracion::entero(&v["id_documento_origen"])
    {
        db.exec_first::<String,_>("SELECT numero FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo=? AND id=?",(empresa,sucursal,registro.modulo,origen))?
    } else {
        None
    });
    if detalle {
        if let Some(fiscal) = fiscal {
            let fiscal: Value = serde_json::from_str(&fiscal).map_err(|_| Error::Base)?;
            for campo in [
                "clave_acceso",
                "ambiente",
                "forma_pago",
                "plazo_dias",
                "informacion_adicional",
                "pagos",
                "fuente_compra",
                "estado_retencion",
                "recibida_sri",
            ] {
                if let Some(valor) = fiscal.get(campo) {
                    v[campo] = valor.clone();
                }
            }
            if registro.modulo == "compras"
                && registro.tipo == "documentos"
                && let Some(cotejo) = fiscal.get("cotejo").filter(|v| v.is_object())
            {
                let filas:Vec<(u64,Option<u64>,String,u64,u64,u64)>=db.exec("SELECT l.id_documento,l.id_linea_orden,l.descripcion,a.cantidad,a.subtotal,a.impuesto FROM com_aplicaciones_recepcion a JOIN com_lineas l ON l.id_empresa=a.id_empresa AND l.id=a.id_linea_recepcion WHERE a.id_empresa=? AND a.id_factura=? ORDER BY l.id_documento,l.id",(empresa,id))?;
                let mut cotejo = cotejo.clone();
                cotejo["aplicaciones"]=json!(filas.into_iter().map(|(id,linea,descripcion,cantidad,base,iva)|json!({"id_recepcion":id,"id_linea_orden":linea,"descripcion":descripcion,"cantidad":decimal(cantidad.into(),3),"subtotal":decimal(base.into(),2),"impuesto":decimal(iva.into(),2)})).collect::<Vec<_>>());
                v["cotejo"] = cotejo;
            }
        }
    }
    Ok(v)
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Filtros>,
    registro: Registro,
) -> Response {
    api::ejecutar_con_alcance(
        estado,
        headers,
        registro.permiso,
        Accion::Leer,
        registro.alcance,
        move |db, c| {
            let a = solicitudes::ambito_api(db, &c, &json!(q))?;
            let periodo = periodo(db, &json!(q)["periodo"])?;
            let id = super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let datos =
                db.lectura(|db| documento(db, registro, a.empresa, a.sucursal, periodo, id, true))?;
            Ok(Json(json!({"data":datos})).into_response())
        },
    )
    .await
}

async fn guardar_orden(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<Filtros>,
    request: Request,
) -> Response {
    let mut entrada = match api::documento(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    for campo in ["id_sucursal", "periodo"] {
        if entrada[campo].is_null()
            && let Some(v) = q.get(campo)
        {
            entrada[campo] = json!(v);
        }
    }
    let registro = REGISTROS[1];
    api::ejecutar_con_alcance(
        estado,
        headers,
        registro.permiso,
        Accion::Escribir,
        "compras:escribir",
        move |db, c| {
            let a = solicitudes::ambito_api(db, &c, &entrada)?;
            let fecha = entrada["fecha"]
                .as_str()
                .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
                .ok_or(Error::Campo("fecha", "Selecciona una fecha válida."))?;
            let p =
                periodo(db, &entrada["periodo"])?.unwrap_or_else(|| fecha[..4].parse().unwrap());
            let ambito = dominio::Ambito {
                empresa: a.empresa,
                sucursal: a.sucursal,
                periodo: p,
            };
            let (id, _) = compra::guardar_orden(db, &ambito, c.usuario, &c.cuenta.nombre, &entrada)
                .map_err(compatibilidad)?;
            let datos = documento(db, registro, a.empresa, a.sucursal, Some(p), id, false)?;
            Ok((
                StatusCode::CREATED,
                [(
                    header::LOCATION,
                    format!("{}/api/v1/compras/ordenes-compra/{id}", c.origen),
                )],
                Json(json!({"data":datos})),
            )
                .into_response())
        },
    )
    .await
}

async fn guardar_retencion(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<Filtros>,request:Request,compra:bool)->Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=if compra {REGISTROS[4]} else {REGISTROS[10]};
    let alcance=if compra {"compras:escribir"} else {"ventas:escribir"};
    let fiscal=venta::Fiscal{inicio:estado.inicio_retencion,..estado.fiscal};
    let proyecto=estado.raiz_proyecto.clone();
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Escribir,alcance,move|db,c|{
        let a=solicitudes::ambito_api(db,&c,&entrada)?;
        let (hoy,_)=fecha(db)?;
        let fecha_documento=entrada["fecha"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Selecciona una fecha válida."))?;
        let p=periodo(db,&entrada["periodo"])?.unwrap_or_else(||fecha_documento[..4].parse().unwrap());
        let ambito=dominio::Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:p};
        let id=if compra {retencion::guardar(db,&ambito,c.usuario,&hoy,fiscal,&entrada,&proyecto).map_err(compatibilidad)?.id} else {retencion::guardar_recibida(db,&ambito,c.usuario,&hoy,&entrada).map_err(compatibilidad)?};
        let datos=documento(db,registro,a.empresa,a.sucursal,Some(p),id,false)?;
        Ok((StatusCode::CREATED,[(header::LOCATION,format!("{}/api/v1/{}/retenciones/{id}",c.origen,registro.modulo))],Json(json!({"data":datos}))).into_response())
    }).await
}

fn completar_contexto(mut entrada:Value,q:&Filtros)->Value {
    for campo in ["id_sucursal","periodo"] {if entrada[campo].is_null()&&let Some(v)=q.get(campo){entrada[campo]=json!(v);}}
    entrada
}

async fn guardar_compra(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<Filtros>,request:Request) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=REGISTROS[0];
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Escribir,"compras:escribir",move |db,c| {
        let a=solicitudes::ambito_api(db,&c,&entrada)?;
        let fecha=entrada["fecha"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Selecciona una fecha válida."))?;
        if entrada["numero"].as_str().is_none_or(|n|n.trim().is_empty()) {return Err(Error::Campo("numero","Indica el número de la factura del proveedor."));}
        let p=periodo(db,&entrada["periodo"])?.unwrap_or_else(||fecha[..4].parse().unwrap());
        let ambito=dominio::Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:p};
        let guardada=compra::guardar_api(db,&ambito,c.usuario,&entrada).map_err(compatibilidad)?;
        let datos=documento(db,registro,a.empresa,a.sucursal,Some(p),guardada.id,false)?;
        Ok(api::registro(datos,Some((c.origen,"/compras/documentos",guardada.id))))
    }).await
}

async fn guardar_cotizacion(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<Filtros>,request:Request) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=REGISTROS[7];
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Escribir,"ventas:escribir",move |db,c| {
        let a=solicitudes::ambito_api(db,&c,&entrada)?;
        let fecha=entrada["fecha"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Selecciona una fecha válida."))?;
        let p=periodo(db,&entrada["periodo"])?.unwrap_or_else(||fecha[..4].parse().unwrap());
        let ambito=dominio::Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:p};
        let id=cotizaciones::guardar(db,&ambito,c.usuario,&entrada).map_err(compatibilidad)?;
        let datos=documento(db,registro,a.empresa,a.sucursal,Some(p),id,false)?;
        Ok(api::registro(datos,Some((c.origen,cotizaciones::RUTA,id))))
    }).await
}

async fn anular_cotizacion(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>,request:Request) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=REGISTROS[7];
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Actualizar,"ventas:escribir",move |db,c| {
        let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ambito=ambito_factura(db,&c,&entrada,registro,id)?;
        cotizaciones::anular(db,&ambito,c.usuario,id,&entrada).map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let datos=documento(db,REGISTROS[11],ambito.empresa,ambito.sucursal,Some(ambito.periodo),id,false)?;
        Ok(api::registro(datos,None))
    }).await
}

fn ambito_factura(db:&mut Conexion,c:&api::Contexto<'_>,entrada:&Value,registro:Registro,id:u64) -> Result<dominio::Ambito,Error> {
    let a=solicitudes::ambito_api(db,c,entrada)?;
    let texto=db.sql("CHAR","TEXT");
    let fecha_documento:String=db.exec_first(format!("SELECT CAST(fecha AS {texto}) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo=? AND tipo=?"),
        (a.empresa,a.sucursal,id,registro.modulo,registro.tipo))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let p=periodo(db,&entrada["periodo"])?.unwrap_or_else(||fecha_documento[..4].parse().unwrap());
    Ok(dominio::Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:p})
}

async fn anular_factura(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>,request:Request,es_compra:bool) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=if es_compra { REGISTROS[0] } else { REGISTROS[6] };
    let alcance=if es_compra {"compras:escribir"} else {"ventas:escribir"};
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Actualizar,alcance,move |db,c| {
        let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ambito=ambito_factura(db,&c,&entrada,registro,id)?;
        let (hoy,_)=fecha(db)?;
        let resultado=if es_compra {anulacion::anular_compra(db,&ambito,c.usuario,&hoy,id,&entrada)} else {anulacion::anular_venta(db,&ambito,c.usuario,&hoy,id,&entrada)};
        resultado.map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let anulaciones=if es_compra { REGISTROS[5] } else { REGISTROS[11] };
        let datos=documento(db,anulaciones,ambito.empresa,ambito.sucursal,Some(ambito.periodo),id,false)?;
        Ok(api::registro(datos,None))
    }).await
}

async fn guardar_cobro(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>,request:Request) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=REGISTROS[6];
    api::ejecutar_con_requisitos(estado,headers,registro.permiso,Accion::Leer,vec!["ventas:cobrar"],
        vec![(registro.permiso,Accion::Actualizar),("caja-bancos.movimientos.index",Accion::Escribir)],move |db,c| {
        let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ambito=ambito_factura(db,&c,&entrada,registro,id)?;
        let (hoy,_)=fecha(db)?;
        cobro::guardar(db,&ambito,id,c.usuario,&hoy,&entrada).map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        Ok(Json(json!({"message":"Cobro registrado en Caja y bancos."})).into_response())
    }).await
}

async fn seguimiento_devolucion(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>) -> Response {
    api::ejecutar_con_alcance(estado,headers,REGISTROS[0].permiso,Accion::Leer,"compras:leer",move |db,c| {
        let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ambito=ambito_factura(db,&c,&json!(q),REGISTROS[0],id)?;
        let pagina=q.get("page").map_or(Some(1),|p|p.parse::<u64>().ok()).filter(|p|(1..=100_000).contains(p)).ok_or(Error::Campo("page","Selecciona una página válida."))?;
        let mut datos=devolucion::seguimiento(db,&ambito,id,pagina).map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        datos["factura"]["id"]=json!(id);
        for linea in datos["lineas"].as_array_mut().ok_or(Error::Base)? {
            for campo in ["id_linea_recepcion","id_recepcion"] {
                linea[campo]=json!(administracion::entero(&linea[campo]).ok_or(Error::Base)?);
            }
        }
        let total=datos["notas"]["total"].as_u64().ok_or(Error::Base)?;
        let mut notas=datos["notas"]["data"].as_array().ok_or(Error::Base)?.clone();
        for nota in &mut notas {nota["id"]=json!(administracion::entero(&nota["id"]).ok_or(Error::Base)?);}
        let ruta=format!("{}/api/v1/compras/documentos/{id}/devoluciones",c.origen);
        let filtros=format!("id_sucursal={}&",ambito.sucursal);
        datos["notas"]=api::paginado(pagina,25,total,&ruta,&filtros,notas);
        Ok(api::registro(datos,None))
    }).await
}

async fn guardar_devolucion(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>,request:Request) -> Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    api::ejecutar_con_requisitos(estado,headers,REGISTROS[0].permiso,Accion::Leer,vec!["compras:leer","compras:escribir"],
        vec![(REGISTROS[2].permiso,Accion::Escribir),("inventarios.movimientos.index",Accion::Escribir)],move |db,c| {
        let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let ambito=ambito_factura(db,&c,&entrada,REGISTROS[0],id)?;
        let (hoy,_)=fecha(db)?;
        let guardada=devolucion::guardar(db,&ambito,c.usuario,&hoy,id,&entrada).map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        Ok((StatusCode::CREATED,Json(json!({"data":{"id":guardada.id,"id_factura":id,"fecha":hoy,"total":decimal(guardada.total.into(),2)}}))).into_response())
    }).await
}

async fn anular_retencion(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>,Query(q):Query<Filtros>,request:Request,compra:bool)->Response {
    let entrada=match api::documento(request).await {Ok(v)=>completar_contexto(v,&q),Err(r)=>return r};
    let registro=if compra {REGISTROS[4]} else {REGISTROS[10]};let alcance=if compra {"compras:escribir"} else {"ventas:escribir"};
    api::ejecutar_con_alcance(estado,headers,registro.permiso,Accion::Actualizar,alcance,move|db,c| {
        let a=solicitudes::ambito_api(db,&c,&entrada)?;let id=super::http::id_documento(&id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let texto=db.sql("CHAR","TEXT");let fecha_documento:String=db.exec_first(format!("SELECT CAST(fecha AS {texto}) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo=? AND tipo='retenciones'"),(a.empresa,a.sucursal,id,registro.modulo))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let p=periodo(db,&entrada["periodo"])?.unwrap_or_else(||fecha_documento[..4].parse().unwrap());let (hoy,_)=fecha(db)?;let ambito=dominio::Ambito{empresa:a.empresa,sucursal:a.sucursal,periodo:p};
        let resultado=if compra {anulacion::anular_retencion_compra(db,&ambito,c.usuario,&hoy,id,&entrada)}else{anulacion::anular_retencion_recibida(db,&ambito,c.usuario,&hoy,id,&entrada)};
        resultado.map_err(compatibilidad)?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let datos=documento(db,registro,a.empresa,a.sucursal,Some(p),id,false)?;
        Ok(Json(json!({"data":datos})).into_response())
    }).await
}
