use crate::persistencia::{Conexion, Consulta};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::{
    modulos::panel::{imagenes, infraestructura::Cuenta},
    nativo::{Estado, host_valido, id_sesion},
};

pub async fn foto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(cliente): Path<u64>,
) -> Response {
    servir(estado, headers, cliente, None).await
}

pub async fn documento(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((cliente, archivo)): Path<(u64, String)>,
) -> Response {
    if !uuid(&archivo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    servir(estado, headers, cliente, Some(archivo)).await
}

pub fn uuid(valor: &str) -> bool {
    valor.len() == 36
        && valor.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

async fn servir(
    estado: Estado,
    headers: HeaderMap,
    cliente: u64,
    archivo: Option<String>,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let resultado = tokio::task::spawn_blocking(move || {
        let error = |_| StatusCode::SERVICE_UNAVAILABLE;
        let mut db = Conexion::abrir(estado.base).map_err(error)?;
        let cuenta = Cuenta::cargar(&mut db, usuario)
            .map_err(error)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let empresa = cuenta
            .empresa
            .filter(|_| cuenta.permiso("clientes.lista", "leer"))
            .ok_or(StatusCode::FORBIDDEN)?;
        let (foto, documentos): (Option<String>, Option<String>) = db.exec_first(
            "SELECT p.foto, c.documentos FROM erp_clientes c JOIN personas p ON p.id = c.id_persona
             WHERE c.id_empresa = ? AND c.id = ? AND c.deleted_at IS NULL",
            (empresa.id, cliente),
        ).map_err(error)?.ok_or(StatusCode::NOT_FOUND)?;
        let (ruta, nombre, directorio) = if let Some(id) = archivo {
            let json = documentos
                .and_then(|valor| serde_json::from_str::<serde_json::Value>(&valor).ok())
                .ok_or(StatusCode::NOT_FOUND)?;
            let documento = json
                .as_array()
                .and_then(|lista| lista.iter().find(|valor| valor["id"].as_str() == Some(&id)))
                .ok_or(StatusCode::NOT_FOUND)?;
            let ruta = documento["ruta"]
                .as_str()
                .ok_or(StatusCode::NOT_FOUND)?
                .to_owned();
            let nombre = documento["nombre"].as_str().unwrap_or("Documento");
            let nombre: String = nombre
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
                .take(180)
                .collect();
            (ruta, Some(nombre), "clientes/documentos")
        } else {
            (foto.ok_or(StatusCode::NOT_FOUND)?, None, "clientes/fotos")
        };
        let (tipo, bytes) = imagenes::leer(
            &estado.archivos_privados,
            directorio,
            &ruta,
            nombre.is_some(),
        )
        .ok_or(StatusCode::NOT_FOUND)?;
        Ok::<_, StatusCode>((tipo, bytes, nombre))
    })
    .await;
    let (tipo, bytes, nombre) = match resultado {
        Ok(Ok(valor)) => valor,
        Ok(Err(codigo)) => return codigo.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut respuesta = (
        [
            (header::CONTENT_TYPE, tipo),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response();
    if let Some(nombre) = nombre {
        let nombre: String = nombre.bytes().map(|b| format!("%{b:02X}")).collect();
        if let Ok(valor) = format!("attachment; filename*=UTF-8''{nombre}").parse() {
            respuesta
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, valor);
        }
    }
    respuesta
}
