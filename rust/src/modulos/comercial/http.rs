use crate::persistencia::Conexion;
use aitrol::accesos::{ContextoAutorizado, Credencial, SucursalActiva};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use std::collections::HashMap;

use super::{
    aplicacion,
    dominio::{Filtros, Registro},
    mysql as persistencia, vista,
};
use crate::{
    modulos::panel::{infraestructura as panel, presentacion::shell},
    nativo::{Estado, host_valido, id_sesion, idioma},
};

pub fn rutas() -> axum::Router<Estado> {
    [
        ("/ventas/documentos", Registro::Venta),
        ("/compras/documentos", Registro::Compra),
        ("/ventas/retenciones", Registro::RetencionVenta),
        ("/compras/retenciones", Registro::RetencionCompra),
    ]
    .into_iter()
    .fold(axum::Router::new(), |router, (ruta, registro)| {
        router
            .route(
                ruta,
                axum::routing::get(
                    move |State(estado): State<Estado>,
                          headers: HeaderMap,
                          Query(q): Query<HashMap<String, String>>| {
                        atender(estado, headers, registro, ruta, Peticion::Listado(q))
                    },
                ),
            )
            .route(
                &format!("{ruta}/{{id}}"),
                axum::routing::get(
                    move |State(estado): State<Estado>,
                          headers: HeaderMap,
                          Path(id): Path<String>| async move {
                        let Some(id) = id_documento(&id) else {
                            return StatusCode::NOT_FOUND.into_response();
                        };
                        atender(estado, headers, registro, ruta, Peticion::Detalle(id)).await
                    },
                ),
            )
    })
}

enum Peticion {
    Listado(HashMap<String, String>),
    Detalle(u64),
}

fn id_documento(id: &str) -> Option<u64> {
    if id.is_empty()
        || id.len() > 18
        || id.starts_with('0')
        || !id.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    id.parse().ok()
}

async fn atender(
    estado: Estado,
    headers: HeaderMap,
    registro: Registro,
    ruta: &'static str,
    peticion: Peticion,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let seleccion = estado.contexto(&headers);
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let error_db = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(base).map_err(error_db)?;
        let cuenta = panel::Cuenta::cargar(&mut db, id)
            .map_err(error_db)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta.empresa.ok_or(StatusCode::FORBIDDEN)?;
        if empresa.configuracion_inicial_pendiente || !cuenta.permiso(registro.permiso(), "leer") {
            return Err(StatusCode::FORBIDDEN);
        }
        let (_, anio) = panel::fecha(&mut db).map_err(error_db)?;
        let seleccion = seleccion
            .filter(|(id, _, _)| *id == empresa.id)
            .map(|(_, s, p)| (s, p));
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(error_db)?;
        let sucursal = cabecera.sucursal.map(|id| SucursalActiva {
            id,
            id_empresa: empresa.id,
        });
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            Some(empresa),
            Credencial::SesionWeb,
            sucursal,
            registro.permiso(),
        )
        .map_err(|_| StatusCode::CONFLICT)?;
        let mut repositorio = persistencia::DocumentosSql(&mut db);
        let fallo = |error| match error {
            aplicacion::Error::SinSucursal => StatusCode::CONFLICT,
            aplicacion::Error::Almacenamiento => StatusCode::SERVICE_UNAVAILABLE,
        };
        let contenido = match peticion {
            Peticion::Listado(q) => {
                let filtros = filtros(&q).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                let pagina = aplicacion::listar(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    &filtros,
                )
                .map_err(fallo)?;
                vista::listado(registro, ruta, &filtros, &pagina)
            }
            Peticion::Detalle(id) => {
                let detalle = aplicacion::detalle(
                    &mut repositorio,
                    &contexto,
                    cabecera.periodo,
                    registro,
                    id,
                )
                .map_err(fallo)?
                .ok_or(StatusCode::NOT_FOUND)?;
                vista::detalle(registro, ruta, &detalle)
            }
        };
        Ok((cabecera, contenido))
    })
    .await;
    match resultado {
        Ok(Ok((cabecera, contenido))) => shell(
            &cabecera,
            idioma(&estado, &headers),
            registro.titulo(),
            registro.permiso(),
            &contenido,
        )
        .into_response(),
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(StatusCode::CONFLICT)) => (
            StatusCode::CONFLICT,
            "Selecciona una sucursal en el panel para continuar.",
        )
            .into_response(),
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn filtros(datos: &HashMap<String, String>) -> Option<Filtros<'_>> {
    let desde = datos
        .get("desde")
        .map(String::as_str)
        .filter(|d| !d.is_empty());
    let hasta = datos
        .get("hasta")
        .map(String::as_str)
        .filter(|d| !d.is_empty());
    if desde.into_iter().chain(hasta).any(|d| !fecha_valida(d))
        || desde.zip(hasta).is_some_and(|(d, h)| d > h)
    {
        return None;
    }
    let q = datos.get("q").map_or("", |texto| texto.trim());
    let pagina = datos
        .get("page")
        .map_or(Some(1), |v| v.parse::<u64>().ok())?;
    let por_pagina = datos
        .get("per_page")
        .map_or(Some(20), |v| v.parse::<u64>().ok())?;
    if q.chars().count() > 160
        || !(1..=1_000_000).contains(&pagina)
        || !(1..=100).contains(&por_pagina)
    {
        return None;
    }
    Some(Filtros {
        desde,
        hasta,
        q,
        pagina,
        por_pagina,
    })
}

pub(crate) fn fecha_valida(fecha: &str) -> bool {
    let [a, m, d] = fecha.split('-').collect::<Vec<_>>()[..] else {
        return false;
    };
    if [a, m, d]
        .into_iter()
        .zip([4, 2, 2])
        .any(|(texto, largo)| texto.len() != largo || !texto.bytes().all(|x| x.is_ascii_digit()))
    {
        return false;
    }
    let (a, m, d): (u16, u8, u8) = (a.parse().unwrap(), m.parse().unwrap(), d.parse().unwrap());
    let maximo = match m {
        2 => {
            28 + u8::from(a.is_multiple_of(400) || (a.is_multiple_of(4) && !a.is_multiple_of(100)))
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    a > 0 && (1..=maximo).contains(&d)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_fechas_y_limites() {
        assert!(fecha_valida("2024-02-29"));
        assert!(!fecha_valida("2026-02-29"));
        assert!(!fecha_valida("2026-11-31"));
        assert!(filtros(&HashMap::from([("page".into(), "0".into())])).is_none());
    }
}
