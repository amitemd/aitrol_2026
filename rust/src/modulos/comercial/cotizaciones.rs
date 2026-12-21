use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    compra::{self, Error, campo, importe, requerido, texto},
    dominio::Ambito,
    orden,
    recepcion::compatibilidad,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso},
            persistencia::marca,
        },
        empresas::insertar_id,
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

pub(super) const RUTA: &str = "/ventas/cotizaciones";
const PERMISO: &str = "ventas.cotizaciones.index";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/ventas/cotizaciones/crear", get(nueva))
        .route("/ventas/cotizaciones/opciones/{catalogo}", get(opciones))
        .route(RUTA, post(guardar_web))
}

async fn nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        false,
        |db, sesion| {
            let periodo = sesion.periodo(db)?;
            let (hoy, anio) = fecha(db)?;
            let emision = if periodo == anio {
                hoy
            } else {
                format!("{periodo}-01-01")
            };
            sesion.pagina(
                db,
                "Nueva cotización",
                PERMISO,
                &orden::formulario_cotizacion(&emision, periodo,sesion.cuenta.permiso("proyectos.index","leer")),
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move |db,s| {
        let sql=match catalogo.as_str() {
            "terceros"=>"SELECT c.id,CONCAT(COALESCE(p.identificacion,''),' · ',TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))))
                FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL
                AND (LOWER(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!') ORDER BY p.nombre,p.apellido,c.id LIMIT 21 OFFSET ?",
            "productos"=>"SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos WHERE id_empresa=? AND activo
                AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
            _=>return Err(administracion::Error::Estado(StatusCode::NOT_FOUND)),
        };
        let (patron,salto,inicial)=selectores::consulta(&q).ok_or(administracion::Error::Campo("q","Revisa la búsqueda y la página seleccionada."))?;
        let filas:Vec<(u64,String)>=db.exec(sql,(s.empresa,&patron,&patron,salto))?;
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn guardar_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        true,
        move |db, s| {
            let ambito = Ambito {
                empresa: s.empresa,
                sucursal: s.sucursal()?,
                periodo: s.periodo(db)?,
            };
            let id = guardar(db, &ambito, s.cuenta.usuario.id, &datos).map_err(compatibilidad)?;
            let ruta = format!("{RUTA}/{id}");
            Ok(if s.json {
                (
                    StatusCode::CREATED,
                    Json(json!({"data":{"id":id,"url":ruta}})),
                )
                    .into_response()
            } else {
                Redirect::to(&ruta).into_response()
            })
        },
    )
    .await
}

pub(super) fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    datos: &Value,
) -> Result<u64, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("cotizacion", "Completa los datos de la cotización."))?;
    let numero = requerido(datos, "numero", 60)?.to_uppercase();
    if numero.chars().count() > 60 {
        return Err(campo("numero", "El número debe tener hasta 60 caracteres."));
    }
    let fecha = requerido(datos, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo(
            "fecha",
            "La fecha debe pertenecer al período activo.",
        ));
    }
    let cliente = importe(datos, "id_tercero", 0, 1, i64::MAX as u64, false)?.unwrap();
    let observacion = texto(datos, "observacion", 500)?;
    db.escritura(|db| {
        compra::bloquear_contexto(db,ambito)?;
        let empresa=ambito.empresa;
        let nombre:String=db.exec_first("SELECT TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
            WHERE c.id_empresa=? AND c.id=? AND c.activo AND c.deleted_at IS NULL FOR UPDATE",(empresa,cliente))?.ok_or_else(||campo("id_tercero","Selecciona un cliente activo de tu empresa."))?;
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo='ventas' AND tipo='cotizaciones' AND emisor=0 AND numero=?",(empresa,&numero))?.is_some(){return Err(Error::Conflicto("El número de cotización ya está registrado."));}
        let lineas=compra::preparar_lineas_sin_descuento(db,empresa,datos)?;
        let subtotal:u64=lineas.iter().map(|l|l.subtotal).sum();
        let impuesto:u64=lineas.iter().map(|l|l.impuesto).sum();
        let marca=marca(db);
        let id=insertar_id(db,&format!("INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,subtotal,impuesto,total,observacion,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,'ventas','cotizaciones',?,0,?,?,?,?,?,?,?,?,{marca},{marca})"),(empresa,ambito.sucursal,&numero,cliente,nombre,fecha,subtotal,impuesto,subtotal+impuesto,observacion,usuario))?;
        let proyecto=crate::modulos::proyectos::comercial::seleccion(datos.get("id_proyecto"))?;
        crate::modulos::proyectos::comercial::asignar(db,ambito,id,proyecto)?;
        for linea in lineas {
            db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?)",
                (empresa,id,linea.producto,linea.descripcion,linea.cantidad,linea.precio,linea.tasa,linea.subtotal,linea.impuesto,linea.subtotal+linea.impuesto))?;
        }
        Ok(id)
    })
}

pub(super) fn anular(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    id: u64,
    datos: &Value,
) -> Result<Option<bool>, Error> {
    let motivo = requerido(
        datos
            .as_object()
            .ok_or_else(|| campo("motivo", "Indica el motivo de anulación."))?,
        "motivo",
        250,
    )?;
    let empresa = ambito.empresa;
    db.escritura(|db| {
        compra::bloquear_contexto(db,ambito)?;
        let anulada:Option<bool>=db.exec_first("SELECT anulado_at IS NOT NULL FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='cotizaciones' AND fecha BETWEEN ? AND ? FOR UPDATE",
            (empresa,ambito.sucursal,id,format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some(anulada)=anulada else {return Ok(None);};
        if anulada {return Err(Error::Conflicto("La cotización ya está anulada."));}
        if db.exec_first::<u64,_>("SELECT id FROM inv_wms_pedidos WHERE id_empresa=? AND id_cotizacion=? AND estado<>'cancelado' LIMIT 1",(empresa,id))?.is_some(){return Err(Error::Conflicto("Cancela primero el saldo pendiente del pedido de almacén."));}
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND anulado_at IS NULL LIMIT 1",(empresa,id))?.is_some(){return Err(Error::Conflicto("La cotización tiene documentos vinculados vigentes."));}
        let marca=marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET anulado_at={marca},updated_at={marca},motivo_anulacion=?,id_usuario_anulacion=? WHERE id_empresa=? AND id=?"),(motivo,usuario,empresa,id))?;
        Ok(Some(false))
    })
}
