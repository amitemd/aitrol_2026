use std::collections::HashMap;

use crate::persistencia::{Conexion, Consulta as _};
use aitrol::accesos::{ContextoAutorizado, Credencial};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};

use crate::nativo::{Estado, host_valido, id_sesion, idioma};

use super::{
    clientes::{
        dominio::{Cliente as Registro, Filtros, Pagina},
        http::filtros,
        presentacion::{Directorio as Vista, render_ficha, render_listado},
    },
    directorios::{Consulta, Directorio, paginar},
    panel::{infraestructura as panel, presentacion::shell},
};

const VISTA: Vista = Vista {
    titulo: "Proveedores",
    singular: "proveedor",
    plural: "proveedores",
    ruta: "/proveedores",
    icono: "bi-truck",
};
const RUTA: &str = "proveedores.index";
const FICHA: &str = "Detalle de proveedor";

enum Peticion {
    Listado(Filtros),
    Ficha(u64),
}

pub async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(datos): Query<HashMap<String, String>>,
) -> Response {
    let Some(filtros) = filtros(&datos) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    responder(estado, headers, Peticion::Listado(filtros)).await
}

pub async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if id.is_empty()
        || id.len() > 18
        || id.starts_with('0')
        || !id.bytes().all(|b| b.is_ascii_digit())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    responder(estado, headers, Peticion::Ficha(id.parse().unwrap())).await
}

async fn responder(estado: Estado, headers: HeaderMap, peticion: Peticion) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let base = estado.base.clone();
    let seleccion = estado.contexto(&headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let db_error = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(base).map_err(db_error)?;
        let cuenta = panel::Cuenta::cargar(&mut db, id)
            .map_err(db_error)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let contexto = ContextoAutorizado::validar(
            cuenta.usuario,
            cuenta.empresa,
            Credencial::SesionWeb,
            None,
            RUTA,
        )
        .map_err(|_| StatusCode::FORBIDDEN)?;
        if !cuenta.permiso("proveedores.lista", "leer") {
            return Err(StatusCode::FORBIDDEN);
        }

        let (titulo, html) = match peticion {
            Peticion::Listado(filtros) => {
                let consulta = Consulta {
                    directorio: Directorio::Proveedores,
                    empresa: contexto.id_empresa(),
                    busqueda: Some(filtros.busqueda.as_str()).filter(|texto| !texto.is_empty()),
                    pagina: filtros.pagina,
                    por_pagina: filtros.por_pagina,
                };
                let (total, ids) = paginar(&mut db, &consulta).map_err(db_error)?;
                let proveedores =
                    registros(&mut db, contexto.id_empresa(), &ids).map_err(db_error)?;
                (
                    VISTA.titulo,
                    render_listado(
                        &Pagina {
                            clientes: proveedores,
                            total,
                        },
                        &filtros,
                        &VISTA,
                    ),
                )
            }
            Peticion::Ficha(id) => {
                let proveedor = registros(&mut db, contexto.id_empresa(), &[id])
                    .map_err(db_error)?
                    .pop()
                    .ok_or(StatusCode::NOT_FOUND)?;
                (FICHA, render_ficha(&proveedor, &VISTA))
            }
        };
        let (_, anio) = panel::fecha(&mut db).map_err(db_error)?;
        let seleccion = seleccion.and_then(|(empresa, sucursal, periodo)| {
            (empresa == contexto.id_empresa()).then_some((sucursal, periodo))
        });
        let cabecera = cuenta
            .cabecera(&mut db, seleccion, anio)
            .map_err(db_error)?;
        Ok((cabecera, titulo, html))
    })
    .await;
    match resultado {
        Ok(Ok((cabecera, titulo, html))) => {
            shell(&cabecera, idioma(&estado, &headers), titulo, RUTA, &html).into_response()
        }
        Ok(Err(StatusCode::UNAUTHORIZED)) => Redirect::to("/login").into_response(),
        Ok(Err(estado)) => estado.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn registros(db: &mut Conexion, empresa: u64, ids: &[u64]) -> mysql::Result<Vec<Registro>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marcas = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let creado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.created_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.created_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let actualizado = db.sql(
        "DATE_FORMAT(DATE_SUB(d.updated_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(d.updated_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let sql = format!(
        "SELECT d.id, COALESCE(NULLIF(TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))), ''), d.nombre),
            CASE d.tipo_identificacion WHEN 'cedula' THEN 1 WHEN 'ruc' THEN 2 WHEN 'pasaporte' THEN 3 ELSE 0 END,
            d.identificacion, COALESCE(p.email, d.email), COALESCE(p.telefono, d.telefono),
            COALESCE(p.direccion, d.direccion), d.activo, creador.name,
            {creado}, editor.name,
            CASE WHEN editor.id IS NULL AND d.updated_at = d.created_at THEN NULL
                ELSE {actualizado} END
         FROM erp_proveedores d
         LEFT JOIN personas p ON p.id = d.id_persona
         LEFT JOIN users creador ON creador.id = d.id_usuario_creacion AND creador.id_empresa = d.id_empresa
         LEFT JOIN users editor ON editor.id = d.id_usuario_modificacion AND editor.id_empresa = d.id_empresa
         WHERE d.id_empresa = ? AND d.deleted_at IS NULL AND d.id IN ({marcas})
         ORDER BY d.nombre, d.id"
    );
    let parametros = std::iter::once(empresa)
        .chain(ids.iter().copied())
        .map(mysql::Value::from)
        .collect();
    Ok(db
        .exec(sql, mysql::Params::Positional(parametros))?
        .into_iter()
        .map(
            |(
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            )| Registro {
                id,
                nombre,
                tipo,
                identificacion,
                correo,
                telefono,
                direccion,
                activo,
                creado_por,
                creado_el,
                modificado_por,
                modificado_el,
            },
        )
        .collect())
}
