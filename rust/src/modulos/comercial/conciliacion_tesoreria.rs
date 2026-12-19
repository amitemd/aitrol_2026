use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::json;
use std::collections::HashMap;

use super::listados::ambito;
use crate::{
    modulos::{
        comercial::{dominio::Ambito, http::id_documento},
        configuracion::administracion::{self, Acceso, Error},
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const PERMISO: &str = "caja-bancos.conciliacion.index";
const RUTA_CONCILIACION_BANCARIA: &str = "/caja-bancos/conciliacion";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const PARTIDA_INVALIDA: Error = Error::Campo(
    "id_asiento",
    "Elige un movimiento pendiente de la misma cuenta y con el mismo importe y signo.",
);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/caja-bancos/conciliacion/{registro}/candidatos",
            get(candidatos),
        )
        .route(
            "/caja-bancos/conciliacion/{registro}/{accion}",
            get(formulario)
                .post(guardar)
                .layer(DefaultBodyLimit::max(8 * 1024)),
        )
}

#[derive(Clone, Copy)]
enum Accion {
    Conciliar,
    Desconciliar,
}

impl Accion {
    fn buscar(clave: &str) -> Option<Self> {
        match clave {
            "conciliar" => Some(Self::Conciliar),
            "desconciliar" => Some(Self::Desconciliar),
            _ => None,
        }
    }
    fn etiqueta(self) -> &'static str {
        match self {
            Self::Conciliar => "Conciliar movimiento",
            Self::Desconciliar => "Desconciliar movimiento",
        }
    }
}

struct Linea {
    cuenta: u64,
    asiento: Option<u64>,
    importe: i64,
    referencia: String,
    fecha: String,
    descripcion: String,
    moneda: String,
}

fn linea(db: &mut Conexion, contexto: &Ambito, id: u64, bloquear: bool) -> Result<Linea, Error> {
    let fecha = db.sql("CAST(x.fecha AS CHAR)", "CAST(x.fecha AS TEXT)");
    let bloqueo = if bloquear { "FOR UPDATE" } else { "" };
    let r:Option<(u64,Option<u64>,i64,String,String,String,String)>=db.exec_first(
        format!("SELECT x.id_cuenta,x.id_asiento,x.importe,x.referencia,{fecha},x.descripcion,c.moneda
            FROM cb_lineas_extracto x JOIN cb_cuentas c ON c.id_empresa=x.id_empresa AND c.id=x.id_cuenta
            WHERE x.id_empresa=? AND c.id_sucursal=? AND x.id=? {bloqueo}"),
        (contexto.empresa,contexto.sucursal,id))?;
    let (cuenta, asiento, importe, referencia, fecha, descripcion, moneda) =
        r.ok_or(NO_ENCONTRADO)?;
    Ok(Linea {
        cuenta,
        asiento,
        importe,
        referencia,
        fecha,
        descripcion,
        moneda,
    })
}

fn validar(accion: Accion, linea: &Linea) -> Result<(), Error> {
    match (accion, linea.asiento) {
        (Accion::Conciliar, Some(_)) => Err(Error::Conflicto(
            "La línea del extracto ya está conciliada.",
        )),
        (Accion::Desconciliar, None) => {
            Err(Error::Conflicto("La línea del extracto está pendiente."))
        }
        _ => Ok(()),
    }
}

const PARTIDAS: &str = "FROM cb_asientos a JOIN cb_operaciones m ON m.id_empresa=a.id_empresa AND m.id=a.id_operacion AND m.id_sucursal=?
    WHERE a.id_empresa=? AND a.id_cuenta=? AND a.variacion=? AND NOT EXISTS(
        SELECT 1 FROM cb_lineas_extracto x WHERE x.id_empresa=a.id_empresa AND x.id_asiento=a.id)";

async fn candidatos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),false,move |db,sesion| {
        let contexto=ambito(db,&sesion)?;
        let linea=linea(db,&contexto,id,false)?;
        validar(Accion::Conciliar,&linea)?;
        let Some((patron,inicio,inicial))=selectores::consulta(&query) else {return Ok(selectores::respuesta(Vec::<(u64,String)>::new()))};
        let fecha=db.sql("CAST(m.fecha AS CHAR)","CAST(m.fecha AS TEXT)");
        let filas:Vec<(u64,String)>=db.exec(format!("SELECT a.id,CONCAT({fecha},' · ',m.concepto,
            CASE WHEN m.referencia IS NULL OR m.referencia='' THEN '' ELSE CONCAT(' · ',m.referencia) END)
            {PARTIDAS} AND (LOWER(m.concepto) LIKE ? ESCAPE '!' OR LOWER(m.referencia) LIKE ? ESCAPE '!')
            ORDER BY CASE WHEN UPPER(m.referencia)=? THEN 0 WHEN m.fecha=? THEN 1 ELSE 2 END,m.fecha DESC,a.id DESC LIMIT 21 OFFSET ?"),
            (contexto.sucursal,contexto.empresa,linea.cuenta,linea.importe,&patron,&patron,&linea.referencia,&linea.fecha,inicio))?;
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, clave)): Path<(String, String)>,
) -> Response {
    let (Some(id), Some(accion)) = (id_documento(&id), Accion::buscar(&clave)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),false,move |db,sesion| {
        let contexto=ambito(db,&sesion)?;
        let linea=linea(db,&contexto,id,false)?;
        validar(accion,&linea)?;
        let titulo=accion.etiqueta();
        let campos=match accion {
            Accion::Conciliar=>format!(r#"<p class="mb-0"><strong>{} · {} {}</strong><br>{}</p>
                <div class="col-12"><label for="cb-id_asiento" class="form-label">Movimiento del libro</label>
                <select class="form-select" id="cb-id_asiento" name="id_asiento" required
                data-select2-url="{RUTA_CONCILIACION_BANCARIA}/{id}/candidatos" data-select2-min="0"><option value="">Seleccionar</option></select>
                <div class="form-text">Se muestran los movimientos pendientes de la misma cuenta con importe y signo iguales.</div></div>"#,
                e(&linea.referencia), super::importe_signado(linea.importe), e(&linea.moneda), e(&linea.descripcion)),
            Accion::Desconciliar=>r#"<div class="col-12"><p class="text-body-secondary">La línea bancaria y el movimiento quedarán disponibles para una nueva conciliación.</p>
                <label for="cb-motivo" class="form-label">Motivo</label>
                <textarea class="form-control" id="cb-motivo" name="motivo" maxlength="250" rows="3" required></textarea></div>"#.into(),
        };
        let html=super::cuentas::formulario(titulo,RUTA_CONCILIACION_BANCARIA,
            &format!("{RUTA_CONCILIACION_BANCARIA}/{id}/{clave}"),&campos,"Confirmar",None);
        sesion.pagina(db,titulo,PERMISO,&html)
    }).await
}

async fn guardar(
    State(estado): State<Estado>,
    Path((id, clave)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (Some(id), Some(_)) = (id_documento(&id), Accion::buscar(&clave)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move |db,sesion| {
        let contexto=ambito(db,&sesion)?;
        guardar_conciliacion(db,&contexto,sesion.cuenta.usuario.id,id,&clave,&datos)?;
        Ok(if sesion.json {Json(json!({"message":"Cambio registrado."})).into_response()} else {Redirect::to(RUTA_CONCILIACION_BANCARIA).into_response()})
    }).await
}

pub(super) fn guardar_conciliacion(db:&mut Conexion,contexto:&Ambito,usuario:u64,id:u64,clave:&str,datos:&serde_json::Value)->Result<(),Error> {
        let accion=Accion::buscar(clave).ok_or(NO_ENCONTRADO)?;
        let (asiento,motivo)=match accion {
            Accion::Conciliar=>(Some(administracion::entero(&datos["id_asiento"]).filter(|id|(1..=i64::MAX as u64).contains(id))
                .ok_or(PARTIDA_INVALIDA)?),None),
            Accion::Desconciliar=>(None,Some(datos["motivo"].as_str().map(str::trim)
                .filter(|s|!s.is_empty() && s.chars().count()<=250 && !s.contains('\0'))
                .ok_or(Error::Campo("motivo","Indica un motivo de hasta 250 caracteres."))?)),
        };
        db.escritura::<_,Error>(|db| {
            let cuenta=linea(db,contexto,id,false)?.cuenta;
            db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE",
                (contexto.empresa,contexto.sucursal,cuenta))?.ok_or(NO_ENCONTRADO)?;
            let linea=linea(db,contexto,id,true)?;
            if linea.cuenta!=cuenta {return Err(NO_ENCONTRADO);}
            validar(accion,&linea)?;
            let (partida,evento)=if let Some(asiento)=asiento {
                db.exec_first::<u64,_>(format!("SELECT a.id {PARTIDAS} AND a.id=? FOR UPDATE"),
                    (contexto.sucursal,contexto.empresa,cuenta,linea.importe,asiento))?.ok_or(PARTIDA_INVALIDA)?;
                (asiento,"conciliar")
            } else {
                (linea.asiento.ok_or(NO_ENCONTRADO)?,"desconciliar")
            };
            db.exec_drop("UPDATE cb_lineas_extracto SET id_asiento=?,id_usuario_modificacion=?,updated_at=CURRENT_TIMESTAMP
                WHERE id_empresa=? AND id_cuenta=? AND id=?", (asiento,usuario,contexto.empresa,cuenta,id))?;
            db.exec_drop("INSERT INTO cb_conciliaciones (id_empresa,id_linea_extracto,id_asiento,accion,motivo,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)", (contexto.empresa,id,partida,evento,motivo,usuario))?;
            Ok(())
        })
}
