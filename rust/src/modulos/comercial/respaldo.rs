use std::{fs::File, io::Read, path::Path};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::Value;

pub(super) fn respuesta(
    raiz: &Path,
    empresa: u64,
    documento: u64,
    respaldo: &Value,
    descargar: bool,
) -> Result<Response, StatusCode> {
    let ruta = respaldo["ruta"].as_str().ok_or(StatusCode::NOT_FOUND)?;
    let carpeta = format!("compras/respaldo/{empresa}");
    let nombre = ruta.strip_prefix(&format!("{carpeta}/")).filter(|nombre| {
        !nombre.is_empty() && nombre.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    }).ok_or(StatusCode::NOT_FOUND)?;
    let (extension, mime) = match nombre.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("pdf") => ("pdf", "application/pdf"),
        Some("jpg" | "jpeg") => ("jpg", "image/jpeg"),
        Some("png") => ("png", "image/png"),
        _ => return Err(StatusCode::NOT_FOUND),
    };
    let raiz = raiz.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let carpeta = raiz.join(carpeta).canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let archivo = carpeta.join(nombre).canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    if !carpeta.starts_with(&raiz) || archivo.parent() != Some(carpeta.as_path()) {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut contenido = Vec::new();
    const LIMITE: u64 = 8 * 1024 * 1024;
    File::open(archivo).and_then(|archivo| archivo.take(LIMITE + 1).read_to_end(&mut contenido))
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if contenido.len() as u64 > LIMITE {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let disposicion = if descargar { "attachment" } else { "inline" };
    Ok(([
        (header::CONTENT_TYPE, mime.to_owned()),
        (header::CONTENT_DISPOSITION, format!("{disposicion}; filename=compra-{documento}.{extension}")),
        (header::CACHE_CONTROL, "private, no-store".to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
    ], contenido).into_response())
}
