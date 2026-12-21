use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    routing::post,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{MENU, NO_ENCONTRADO, RUTA, ambito};
use crate::{
    modulos::{
        comercial::dominio::Ambito,
        configuracion::{
            administracion::{self, Acceso, Error, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

pub(in crate::modulos::comercial::fabricacion) type Ejecucion =
    (u64, String, u64, Option<String>, Option<String>);
pub(in crate::modulos::comercial::fabricacion) type Evento =
    (u64, u64, String, u64, Option<String>, String, String);

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(
        "/inventarios/fabricacion/ordenes/{orden}/operaciones/{operacion}/{accion}",
        post(registrar),
    )
}

fn segundos_transcurridos(db: &impl Consulta) -> &'static str {
    db.sql("GREATEST(TIMESTAMPDIFF(SECOND,ultimo_inicio,UTC_TIMESTAMP()),0)",
        "CAST(GREATEST(EXTRACT(EPOCH FROM ((CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-ultimo_inicio)),0) AS bigint)")
}

pub(in crate::modulos::comercial::fabricacion) fn detalle(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<(Vec<Ejecucion>, Vec<Evento>), Error> {
    let local_inicio = db.sql(
        "CAST(inicio_real-INTERVAL 5 HOUR AS CHAR)",
        "CAST(inicio_real-INTERVAL '5 hours' AS TEXT)",
    );
    let local_fin = db.sql(
        "CAST(fin_real-INTERVAL 5 HOUR AS CHAR)",
        "CAST(fin_real-INTERVAL '5 hours' AS TEXT)",
    );
    let duracion = segundos_transcurridos(db);
    let estados=db.exec(format!("SELECT id,estado,segundos_reales+CASE WHEN estado='ejecutando' THEN {duracion} ELSE 0 END,{local_inicio},{local_fin}
        FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? ORDER BY secuencia"),(a.empresa,orden))?;
    let local_evento = db.sql(
        "CAST(e.registrado_at-INTERVAL 5 HOUR AS CHAR)",
        "CAST(e.registrado_at-INTERVAL '5 hours' AS TEXT)",
    );
    let eventos = db.exec(
        format!(
            "SELECT e.id,e.id_operacion,e.tipo,e.segundos,e.motivo,u.name,{local_evento}
        FROM inv_fabricacion_eventos_operacion e JOIN users u ON u.id=e.id_usuario
        WHERE e.id_empresa=? AND e.id_orden=? ORDER BY e.id DESC"
        ),
        (a.empresa, orden),
    )?;
    Ok((estados, eventos))
}

async fn registrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((orden, operacion, accion)): Path<(u64, u64, String)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"actualizar"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let evento=operar(db,&a,s.cuenta.usuario.id,orden,operacion,&accion,&d)?;
        let ruta=format!("{RUTA}/ordenes/{orden}");
        if s.json{Ok(Json(json!({"data":{"id":orden,"operacion":operacion,"evento":evento,"url":ruta},"message":"Operación de fabricación registrada."})).into_response())}
        else{Ok(Redirect::to(&ruta).into_response())}
    }).await
}

fn operar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    orden: u64,
    operacion: u64,
    accion: &str,
    d: &Value,
) -> Result<u64, Error> {
    if !matches!(accion, "iniciar" | "pausar" | "reanudar" | "completar") {
        return Err(NO_ENCONTRADO);
    }
    let clave = opcional(&d["clave_operacion"], "clave_operacion", 36)?
        .filter(|c| uuid_valido(c))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario para registrar la operación.",
        ))?;
    let motivo = opcional(&d["motivo"], "motivo", 250)?;
    let huella = format!(
        "{:x}",
        Sha256::digest(
            json!([orden, operacion, accion, motivo])
                .to_string()
                .as_bytes()
        )
    );
    transaccion_empresa(db, a.empresa, |db| {
        let o = super::super::datos::orden(db, a, orden, true)?;
        if let Some((anterior,id_orden,id_operacion,h))=db.exec_first::<(u64,u64,u64,String),_>(
            "SELECT id,id_orden,id_operacion,huella FROM inv_fabricacion_eventos_operacion WHERE id_empresa=? AND clave_operacion=?",
            (a.empresa,clave))?{
            return if id_orden==orden&&id_operacion==operacion&&h==huella{Ok(anterior)}
                else{Err(Error::Conflicto("La referencia ya corresponde a otra actuación."))};
        }
        if o.estado != "planificada" {
            return Err(Error::Conflicto(
                "La orden ya no admite ejecución de operaciones.",
            ));
        }
        let (centro, secuencia, estado): (u64, u64, String) = db
            .exec_first(
                "SELECT id_centro,secuencia,estado FROM inv_fabricacion_ruta_orden
            WHERE id_empresa=? AND id_orden=? AND id=? FOR UPDATE",
                (a.empresa, orden, operacion),
            )?
            .ok_or(NO_ENCONTRADO)?;
        let nuevo = match (estado.as_str(), accion) {
            ("pendiente", "iniciar") | ("pausada", "reanudar") => "ejecutando",
            ("ejecutando", "pausar") => "pausada",
            ("ejecutando", "completar") => "completada",
            _ => {
                return Err(Error::Conflicto(
                    "La actuación no corresponde al estado actual de la operación.",
                ));
            }
        };
        if nuevo == "ejecutando" {
            if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND secuencia<? AND estado<>'completada' LIMIT 1",
                (a.empresa,orden,secuencia))?.is_some(){
                return Err(Error::Conflicto("Completa las operaciones anteriores antes de iniciar esta operación."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_centros WHERE id_empresa=? AND id=? AND activo FOR UPDATE",(a.empresa,centro))?.is_none(){
                return Err(Error::Conflicto("El centro de trabajo está inactivo."));
            }
            if db.exec_first::<u64,_>("SELECT p.id FROM inv_fabricacion_ruta_orden p JOIN inv_fabricacion_ordenes o ON o.id_empresa=p.id_empresa AND o.id=p.id_orden
                WHERE p.id_empresa=? AND o.id_sucursal=? AND p.id_centro=? AND p.estado='ejecutando' AND o.estado='planificada' LIMIT 1",
                (a.empresa,a.sucursal,centro))?.is_some(){
                return Err(Error::Conflicto("El centro está ejecutando otra operación. Pausa o completa esa operación."));
            }
        }
        let segundos = if estado == "ejecutando" {
            let duracion = segundos_transcurridos(db);
            db.exec_first::<u64,_>(format!("SELECT {duracion} FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id=? AND ultimo_inicio IS NOT NULL"),(a.empresa,operacion))?
                .ok_or(Error::Base)?
        } else {
            0
        };
        let ahora = marca(db);
        db.exec_drop(
            &format!(
                "UPDATE inv_fabricacion_ruta_orden SET estado=?,segundos_reales=segundos_reales+?,
            inicio_real=CASE WHEN ?='iniciar' THEN {ahora} ELSE inicio_real END,
            ultimo_inicio=CASE WHEN ?='ejecutando' THEN {ahora} ELSE NULL END,
            fin_real=CASE WHEN ?='completada' THEN {ahora} ELSE fin_real END
            WHERE id_empresa=? AND id_orden=? AND id=?"
            ),
            (
                nuevo, segundos, accion, nuevo, nuevo, a.empresa, orden, operacion,
            ),
        )?;
        Ok(insertar_id(
            db,
            &format!(
                "INSERT INTO inv_fabricacion_eventos_operacion(id_empresa,id_orden,id_centro,id_operacion,tipo,motivo,segundos,clave_operacion,huella,id_usuario,registrado_at) VALUES (?,?,?,?,?,?,?,?,?,?,{ahora})"
            ),
            (
                a.empresa, orden, centro, operacion, accion, motivo, segundos, clave, huella,
                usuario,
            ),
        )?)
    })
}
