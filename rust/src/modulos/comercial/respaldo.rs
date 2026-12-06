use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{
    compra::{Error, campo},
    dominio::Ambito,
};
use crate::{
    modulos::configuracion::persistencia::marca,
    persistencia::{Conexion, Consulta},
};

const LIMITE: usize = 10 * 1024 * 1024;

pub(super) fn guardar(
    db: &mut Conexion,
    raiz: &Path,
    ambito: &Ambito,
    documento: u64,
    datos: &Value,
) -> Result<(), Error> {
    let archivo = datos["archivo"]
        .as_str()
        .filter(|archivo| archivo.len() <= LIMITE.div_ceil(3) * 4)
        .ok_or_else(|| campo("archivo", "Selecciona un archivo de hasta 10 MB."))?;
    let bytes = STANDARD
        .decode(archivo)
        .ok()
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= LIMITE)
        .ok_or_else(|| campo("archivo", "Selecciona un archivo válido de hasta 10 MB."))?;
    let (extension, mime) = if bytes.starts_with(b"%PDF-") {
        ("pdf", "application/pdf")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        ("jpg", "image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("png", "image/png")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ("webp", "image/webp")
    } else {
        return Err(campo("archivo", "Elige un archivo PDF, JPG, PNG o WebP."));
    };
    let mut aleatorio = [0u8; 24];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| Error::Conflicto("No se pudo preparar el archivo privado."))?;
    let nombre = aleatorio
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let carpeta = format!("compras/respaldo/{}", ambito.empresa);
    let ruta = format!("{carpeta}/{nombre}.{extension}");
    let mut nuevo = None;
    let resultado = db.escritura(|db| {
        let fila: Option<(u64,Option<String>)> = db.exec_first("SELECT id,datos_factura FROM com_documentos
            WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='documentos'
            AND fecha BETWEEN ? AND ? FOR UPDATE",(ambito.empresa,ambito.sucursal,documento,
            format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some((_, fiscal)) = fila else { return Err(Error::Conflicto("La compra ya no está disponible en el período seleccionado.")); };
        let mut fiscal: Value = serde_json::from_str(fiscal.as_deref().unwrap_or("{}"))
            .map_err(|_| campo("archivo","Revisa los datos fiscales de la factura."))?;
        if fiscal.is_null() { fiscal = json!({}); }
        let fiscal = fiscal.as_object_mut().ok_or_else(|| campo("archivo","Revisa los datos fiscales de la factura."))?;
        if fiscal.get("respaldo_compra").is_some_and(|valor| !valor.is_null() && valor != &json!({})) {
            return Err(Error::Conflicto("Esta compra ya tiene un archivo de respaldo."));
        }
        let almacenamiento = |_| Error::Conflicto("No se pudo guardar el archivo en el almacenamiento privado.");
        fs::create_dir_all(raiz.join(&carpeta)).map_err(almacenamiento)?;
        let raiz = raiz.canonicalize().map_err(almacenamiento)?;
        let destino = raiz.join(&carpeta).canonicalize().map_err(almacenamiento)?;
        if !destino.starts_with(&raiz) { return Err(Error::Conflicto("El directorio de archivos de la compra no está disponible.")); }
        let path = destino.join(format!("{nombre}.{extension}"));
        let mut salida = OpenOptions::new().write(true).create_new(true).open(&path).map_err(almacenamiento)?;
        nuevo = Some(path);
        salida.write_all(&bytes).and_then(|()| salida.sync_all()).map_err(almacenamiento)?;
        fiscal.insert("respaldo_compra".to_owned(),json!({"ruta":ruta,"mime":mime}));
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
            (Value::Object(fiscal.clone()).to_string(),ambito.empresa,documento))?;
        Ok(())
    });
    if resultado.is_err()
        && let Some(ruta) = nuevo
    {
        let _ = fs::remove_file(ruta);
    }
    resultado
}

pub(super) fn respuesta(
    raiz: &Path,
    empresa: u64,
    documento: u64,
    respaldo: &Value,
    descargar: bool,
) -> Result<Response, StatusCode> {
    let ruta = respaldo["ruta"].as_str().ok_or(StatusCode::NOT_FOUND)?;
    let carpeta = format!("compras/respaldo/{empresa}");
    let nombre = ruta
        .strip_prefix(&format!("{carpeta}/"))
        .filter(|nombre| {
            !nombre.is_empty()
                && nombre
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        })
        .ok_or(StatusCode::NOT_FOUND)?;
    let (extension, mime) = match nombre
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("pdf") => ("pdf", "application/pdf"),
        Some("jpg" | "jpeg") => ("jpg", "image/jpeg"),
        Some("png") => ("png", "image/png"),
        Some("webp") => ("webp", "image/webp"),
        _ => return Err(StatusCode::NOT_FOUND),
    };
    let raiz = raiz.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let carpeta = raiz
        .join(carpeta)
        .canonicalize()
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let archivo = carpeta
        .join(nombre)
        .canonicalize()
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !carpeta.starts_with(&raiz) || archivo.parent() != Some(carpeta.as_path()) {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut contenido = Vec::new();
    File::open(archivo)
        .and_then(|archivo| archivo.take(LIMITE as u64 + 1).read_to_end(&mut contenido))
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if contenido.len() > LIMITE {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let disposicion = if descargar { "attachment" } else { "inline" };
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("{disposicion}; filename=compra-{documento}.{extension}"),
            ),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        contenido,
    )
        .into_response())
}
