use std::{
    io::Read,
    path::{Component, Path, PathBuf},
};

use crate::persistencia::{Conexion, Consulta};
use axum::{
    body::Body,
    extract::{Path as Parametros, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::nativo::{Estado, host_valido, id_sesion};

use super::infraestructura::Cuenta;

pub async fn perfil(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    imagen(estado, headers, None).await
}

pub async fn producto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Parametros(ids): Parametros<(u64, u64)>,
) -> Response {
    imagen(estado, headers, Some(ids)).await
}

async fn imagen(estado: Estado, headers: HeaderMap, producto: Option<(u64, u64)>) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(id) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let base = estado.base.clone();
    let consulta = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let Some(cuenta) = Cuenta::cargar(&mut db, id)? else { return Ok(None); };
        let Some(empresa) = cuenta.empresa else { return Ok(None); };
        match producto {
            Some((producto, imagen)) if !empresa.configuracion_inicial_pendiente
                && cuenta.permiso("inventarios.productos.index", "leer") => {
                let ruta: Option<String> = db.exec_first(
                    "SELECT ruta FROM inv_producto_imagenes WHERE id_empresa = ? AND id_producto = ? AND id = ?",
                    (empresa.id, producto, imagen),
                )?;
                Ok::<_, mysql::Error>(ruta.map(|ruta| (format!("inventarios/{}/productos", empresa.id), ruta)))
            }
            Some(_) => Ok(None),
            None => Ok(cuenta.foto.map(|ruta| ("usuarios/fotos".into(), ruta))),
        }
    }).await;
    let (directorio, ruta) = match consulta {
        Ok(Ok(Some(ruta))) => ruta,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let raiz = estado.archivos_privados;
    let Ok(Some((tipo, cuerpo))) =
        tokio::task::spawn_blocking(move || leer(&raiz, &directorio, &ruta, false)).await
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, tipo),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Body::from(cuerpo),
    )
        .into_response()
}

pub(crate) fn leer(
    raiz: &Path,
    directorio: &str,
    ruta: &str,
    pdf: bool,
) -> Option<(&'static str, Vec<u8>)> {
    let esperado = ruta_segura(raiz, directorio, ruta)?;
    const LIMITE: u64 = 10 * 1024 * 1024;
    let mut archivo = std::fs::File::open(esperado).ok()?.take(LIMITE + 1);
    let mut bytes = Vec::new();
    archivo.read_to_end(&mut bytes).ok()?;
    if bytes.len() > LIMITE as usize {
        return None;
    }
    let tipo = tipo(&bytes, pdf)?;
    Some((tipo, bytes))
}

pub(crate) fn ruta_segura(raiz: &Path, directorio: &str, ruta: &str) -> Option<PathBuf> {
    let directorio = Path::new(directorio);
    let ruta = Path::new(ruta);
    let archivo = ruta.strip_prefix(directorio).ok()?;
    let mut componentes = archivo.components();
    if !matches!(componentes.next(), Some(Component::Normal(_))) || componentes.next().is_some() {
        return None;
    }
    let raiz = std::fs::canonicalize(raiz).ok()?;
    let esperado = raiz.join(directorio).join(archivo);
    if std::fs::canonicalize(&esperado).ok()? != esperado {
        return None;
    }
    Some(esperado)
}

pub(crate) fn tipo(bytes: &[u8], pdf: bool) -> Option<&'static str> {
    Some(match bytes {
        [b'%', b'P', b'D', b'F', b'-', ..] if pdf => "application/pdf",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [137, 80, 78, 71, 13, 10, 26, 10, ..] => "image/png",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        _ => return None,
    })
}
