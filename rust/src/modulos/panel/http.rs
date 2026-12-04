use std::collections::HashMap;

use axum::{
    Json,
    extract::{Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::nativo::{
    Estado, datos_web, error_json, espera_json, host_valido, id_sesion, idioma, origen_valido,
    redireccion_web,
};
use crate::persistencia::{Conexion, Consulta};

use super::{
    aplicacion,
    infraestructura::{self, Cuenta, existe},
};

pub const RUTA_CONTEXTO: &str = "/configuraciones/contexto-operativo";

pub async fn sucursal_de_trabajo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(consulta): Query<HashMap<String, String>>,
) -> Response {
    let volver = consulta
        .get("desde")
        .is_some_and(|valor| valor == "importaciones");
    mostrar_sucursal(&estado, &headers, volver, None).await
}

async fn mostrar_sucursal(
    estado: &Estado,
    headers: &HeaderMap,
    volver: bool,
    error: Option<(&'static str, u16)>,
) -> Response {
    if !host_valido(estado, headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(estado, headers) else {
        return redireccion_web("/");
    };
    let actual = estado.contexto(headers);
    let base = estado.base.clone();
    let idioma = idioma(estado, headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, usuario)? else {
            return Ok(redireccion_web("/"));
        };
        let Some(empresa) = cuenta.empresa else {
            return Ok(redireccion_web("/"));
        };
        let (_, anio) = infraestructura::fecha(&mut db)?;
        let seleccion = actual
            .filter(|(id, _, _)| *id == empresa.id)
            .map(|(_, sucursal, periodo)| (sucursal, periodo));
        let sucursales = cuenta.sucursales(&mut db)?;
        let sucursal = seleccion.filter(|(id, _)| sucursales.iter().any(|s| s.id == *id));
        if error.is_none() && (sucursal.is_some() || sucursales.len() == 1) {
            return Ok(redireccion_web("/"));
        }
        let periodo = error
            .map(|(_, periodo)| periodo)
            .or_else(|| sucursal.map(|(_, periodo)| periodo))
            .unwrap_or(anio);
        let html = super::presentacion::sucursal_de_trabajo(
            idioma,
            cuenta.nombre_empresa().unwrap_or_default(),
            sucursales.is_empty(),
            cuenta.usuario.administrador,
            empresa.configuracion_inicial_pendiente,
            volver,
            anio,
            periodo,
            error.map(|(mensaje, _)| mensaje),
        );
        let codigo = if error.is_some() {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::OK
        };
        Ok::<_, mysql::Error>((codigo, html).into_response())
    })
    .await;
    resultado
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

pub async fn contexto(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let json = espera_json(&headers);
    let Some(id) = id_sesion(&estado, &headers) else {
        return if json {
            StatusCode::UNAUTHORIZED.into_response()
        } else {
            redireccion_web("/")
        };
    };
    let datos = match datos_web(req).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    let sucursal = datos
        .get("id_sucursal")
        .and_then(|id| id.trim().parse::<u64>().ok())
        .filter(|id| *id > 0);
    let periodo = datos
        .get("periodo")
        .and_then(|anio| anio.trim().parse::<u16>().ok());
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let (_, anio) = infraestructura::fecha(&mut db)?;
        let empresa = Cuenta::cargar(&mut db, id)?.and_then(|cuenta| cuenta.empresa);
        let Some(empresa) = empresa else {
            return Ok(None);
        };
        let validacion = validar_contexto(&mut db, empresa.id, sucursal, periodo, anio)?;
        Ok::<_, mysql::Error>(Some((empresa.id, anio, validacion)))
    })
    .await;
    match resultado {
        Ok(Ok(Some((empresa, _, Ok((sucursal, periodo)))))) => {
            estado.seleccionar_contexto(&headers, empresa, sucursal, periodo);
            redireccion_web("/")
        }
        Ok(Ok(Some((_, anio, Err((campo, mensaje)))))) => {
            if json {
                error_json(StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje)
            } else {
                mostrar_sucursal(
                    &estado,
                    &headers,
                    datos.get("desde").is_some_and(|v| v == "importaciones"),
                    Some((mensaje, periodo.unwrap_or(anio))),
                )
                .await
            }
        }
        Ok(Ok(None)) => StatusCode::FORBIDDEN.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn validar_contexto(
    db: &mut impl Consulta,
    empresa: u64,
    sucursal: Option<u64>,
    periodo: Option<u16>,
    anio: u16,
) -> mysql::Result<Result<(u64, u16), (&'static str, &'static str)>> {
    let Some(sucursal) = sucursal else {
        return Ok(Err((
            "id_sucursal",
            "Selecciona una sucursal de tu empresa.",
        )));
    };
    let Some(periodo) = periodo.filter(|valor| (1900..=anio + 1).contains(valor)) else {
        return Ok(Err(("periodo", "Selecciona un año del período válido.")));
    };
    let valida: Option<u64> = db.exec_first(
        "SELECT id FROM erp_sucursales WHERE id_empresa = ? AND id = ?",
        (empresa, sucursal),
    )?;
    Ok(valida
        .map(|_| (sucursal, periodo))
        .ok_or(("id_sucursal", "Selecciona una sucursal de tu empresa.")))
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
            return Ok(StatusCode::SERVICE_UNAVAILABLE);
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
    let Some(orden) = aplicacion::orden_solicitado(&datos) else {
        return error_json(
            StatusCode::UNPROCESSABLE_ENTITY,
            "orden",
            "El orden del menú debe ser una lista de opciones válidas.",
        );
    };
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, id)? else {
            return Ok(StatusCode::UNAUTHORIZED.into_response());
        };
        let Some(empresa) = cuenta
            .empresa
            .filter(|e| !e.configuracion_inicial_pendiente)
        else {
            return Ok(StatusCode::SERVICE_UNAVAILABLE.into_response());
        };
        if !existe(&mut db, "menu_preferencias", None)? {
            return Ok(StatusCode::SERVICE_UNAVAILABLE.into_response());
        }
        let visibles: Vec<_> = cuenta
            .menu(&mut db)?
            .into_iter()
            .filter(|opcion| opcion.padre.is_none())
            .map(|opcion| opcion.id)
            .collect();
        if !orden.is_empty()
            && (orden.len() != visibles.len() || orden.iter().any(|id| !visibles.contains(id)))
        {
            return Ok(error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "orden",
                "El menú cambió. Vuelve a abrir el editor de orden.",
            ));
        }
        let lista = guardar_orden(&mut db, empresa.id, id, orden, visibles)?;
        Ok::<_, mysql::Error>(Json(json!({"orden": lista})).into_response())
    })
    .await;
    resultado
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

fn guardar_orden(
    db: &mut impl Consulta,
    empresa: u64,
    usuario: u64,
    orden: Vec<u64>,
    visibles: Vec<u64>,
) -> mysql::Result<Vec<u64>> {
    if orden.is_empty() {
        db.exec_drop(
            "DELETE FROM menu_preferencias WHERE id_empresa = ? AND id_usuario = ?",
            (empresa, usuario),
        )?;
        return Ok(visibles);
    }
    let datos = serde_json::to_string(&orden).expect("lista de IDs numéricos");
    let sql = db.sql(
        "INSERT INTO menu_preferencias (id_empresa, id_usuario, orden) VALUES (?, ?, ?)
         ON DUPLICATE KEY UPDATE orden = VALUES(orden)",
        "INSERT INTO menu_preferencias (id_empresa, id_usuario, orden) VALUES (?, ?, ?)
         ON CONFLICT (id_empresa, id_usuario) DO UPDATE SET orden = EXCLUDED.orden",
    );
    db.exec_drop(sql, (empresa, usuario, datos))?;
    Ok(orden)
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

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;
    use crate::{persistencia::Base, postgresql::Configuracion};

    #[test]
    #[ignore = "requiere el perfil PostgreSQL local de aitrol_pruebas"]
    fn contexto_y_restablecimiento_de_menu_respetan_el_limite_de_empresa() {
        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: valores
                .get("DB_SSLMODE")
                .cloned()
                .unwrap_or_else(|| "prefer".into()),
        }))
        .unwrap();
        for sql in [
            "CREATE TEMP TABLE erp_sucursales (id BIGINT PRIMARY KEY, id_empresa BIGINT NOT NULL)",
            "INSERT INTO pg_temp.erp_sucursales VALUES (101, 1), (201, 2)",
            "CREATE TEMP TABLE menu_preferencias (id_empresa BIGINT, id_usuario BIGINT, orden JSON, PRIMARY KEY (id_empresa, id_usuario))",
            "INSERT INTO pg_temp.menu_preferencias VALUES (1, 4, '[8,7]'), (2, 4, '[9,6]'), (1, 5, '[8,7]')",
        ] {
            db.exec_drop(sql, ()).unwrap();
        }

        assert_eq!(
            validar_contexto(&mut db, 1, Some(101), Some(2025), 2026).unwrap(),
            Ok((101, 2025))
        );
        assert!(matches!(
            validar_contexto(&mut db, 1, Some(201), Some(2025), 2026).unwrap(),
            Err(("id_sucursal", _))
        ));
        assert!(matches!(
            validar_contexto(&mut db, 1, Some(101), Some(2028), 2026).unwrap(),
            Err(("periodo", _))
        ));
        assert_eq!(
            guardar_orden(&mut db, 1, 4, vec![], vec![7, 8]).unwrap(),
            vec![7, 8]
        );
        assert_eq!(db.exec::<(u64,u64,String),_>("SELECT id_empresa,id_usuario,orden FROM pg_temp.menu_preferencias ORDER BY id_empresa,id_usuario", ()).unwrap(),
            vec![(1,5,"[8,7]".into()),(2,4,"[9,6]".into())]);
        assert_eq!(
            guardar_orden(&mut db, 1, 4, vec![8, 7], vec![7, 8]).unwrap(),
            vec![8, 7]
        );
        assert_eq!(db.exec_first::<String,_>("SELECT orden FROM pg_temp.menu_preferencias WHERE id_empresa = 1 AND id_usuario = 4", ()).unwrap(),
            Some("[8,7]".into()));
    }
}
