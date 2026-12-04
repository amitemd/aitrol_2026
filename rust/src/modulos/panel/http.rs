use std::collections::{HashMap, HashSet};

use axum::{
    Form, Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use serde_json::Value;

use crate::nativo::{Estado, id_sesion, origen_valido};
use crate::persistencia::{Conexion, Consulta};

use super::{
    aplicacion,
    infraestructura::{self, Cuenta, existe},
};

pub async fn contexto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Form(formulario): Form<HashMap<String, String>>,
) -> Response {
    let id = match autorizar(&estado, &headers) {
        Ok(id) => id,
        Err(error) => return error.into_response(),
    };
    let seleccion = formulario
        .get("id_sucursal")
        .and_then(|id| id.parse::<u64>().ok())
        .zip(
            formulario
                .get("periodo")
                .and_then(|p| p.parse::<u16>().ok()),
        );
    let Some((sucursal, periodo)) = seleccion else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let (_, anio) = infraestructura::fecha(&mut db)?;
        let empresa = Cuenta::cargar(&mut db, id)?.and_then(|cuenta| cuenta.empresa);
        let Some(empresa) = empresa
            .filter(|_| (1900..=anio + 1).contains(&periodo))
        else {
            return Ok(None);
        };
        let valida: Option<u64> = db.exec_first(
            "SELECT id FROM erp_sucursales WHERE id_empresa = ? AND id = ?",
            (empresa.id, sucursal),
        )?;
        Ok::<_, mysql::Error>(valida.map(|_| empresa.id))
    })
    .await;
    match resultado {
        Ok(Ok(Some(empresa))) => {
            estado.seleccionar_contexto(&headers, empresa, sucursal, periodo);
            Redirect::to("/").into_response()
        }
        Ok(Ok(None)) => StatusCode::UNPROCESSABLE_ENTITY.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub async fn preferencias(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Json(datos): Json<Value>,
) -> Response {
    let id = match autorizar(&estado, &headers) {
        Ok(id) => id,
        Err(error) => return error.into_response(),
    };
    let Some(preferencias) = aplicacion::preferencias(&datos, true) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let empresa = Cuenta::cargar(&mut db, id)?.and_then(|cuenta| cuenta.empresa);
        let Some(empresa) = empresa.filter(|e| !e.configuracion_inicial_pendiente) else {
            return Ok(StatusCode::FORBIDDEN);
        };
        if !existe(&mut db, "dashboard_preferencias", None)? {
            return Ok(StatusCode::CONFLICT);
        }
        let distribucion = preferencias["distribucion"].to_string();
        let grafico = preferencias["grafico"].as_str().expect("gráfico validado");
        let sql = db.sql(
            "INSERT INTO dashboard_preferencias (id_empresa, id_usuario, distribucion, grafico)
             VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE distribucion = VALUES(distribucion), grafico = VALUES(grafico)",
            "INSERT INTO dashboard_preferencias (id_empresa, id_usuario, distribucion, grafico)
             VALUES (?, ?, ?, ?) ON CONFLICT (id_empresa, id_usuario) DO UPDATE
             SET distribucion = EXCLUDED.distribucion, grafico = EXCLUDED.grafico",
        );
        db.exec_drop(sql, (empresa.id, id, &distribucion, grafico))?;
        Ok::<_, mysql::Error>(StatusCode::NO_CONTENT)
    })
    .await;
    estado_resultado(resultado).into_response()
}

pub async fn ordenar_menu(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Json(datos): Json<Value>,
) -> Response {
    let id = match autorizar(&estado, &headers) {
        Ok(id) => id,
        Err(error) => return error.into_response(),
    };
    let Ok(orden) = serde_json::from_value::<Vec<u64>>(datos["orden"].clone()) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, id)? else {
            return Ok(StatusCode::UNAUTHORIZED);
        };
        let Some(empresa) = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
        else {
            return Ok(StatusCode::FORBIDDEN);
        };
        if !existe(&mut db, "menu_preferencias", None)? {
            return Ok(StatusCode::CONFLICT);
        }
        let visibles: HashSet<_> = cuenta
            .menu(&mut db)?
            .iter()
            .filter(|o| o.padre.is_none())
            .map(|o| o.id)
            .collect();
        if orden.len() != visibles.len()
            || orden.iter().copied().collect::<HashSet<_>>() != visibles
        {
            return Ok(StatusCode::UNPROCESSABLE_ENTITY);
        }
        let orden = serde_json::to_string(&orden).expect("lista de IDs numéricos");
        let sql = db.sql(
            "INSERT INTO menu_preferencias (id_empresa, id_usuario, orden) VALUES (?, ?, ?)
             ON DUPLICATE KEY UPDATE orden = VALUES(orden)",
            "INSERT INTO menu_preferencias (id_empresa, id_usuario, orden) VALUES (?, ?, ?)
             ON CONFLICT (id_empresa, id_usuario) DO UPDATE SET orden = EXCLUDED.orden",
        );
        db.exec_drop(sql, (empresa.id, id, orden))?;
        Ok::<_, mysql::Error>(StatusCode::NO_CONTENT)
    })
    .await;
    estado_resultado(resultado).into_response()
}

fn autorizar(estado: &Estado, headers: &HeaderMap) -> Result<u64, StatusCode> {
    if !origen_valido(estado, headers) {
        return Err(StatusCode::FORBIDDEN);
    }
    id_sesion(estado, headers).ok_or(StatusCode::UNAUTHORIZED)
}

fn estado_resultado(
    resultado: Result<mysql::Result<StatusCode>, tokio::task::JoinError>,
) -> StatusCode {
    resultado
        .ok()
        .and_then(Result::ok)
        .unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
}
