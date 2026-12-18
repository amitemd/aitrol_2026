use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path as Ruta, PathBuf},
};

use crate::persistencia::{Conexion, Consulta};
use axum::{
    Json,
    extract::{FromRequest, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::dominio::ErrorEscritura;
use crate::{
    modulos::panel::{imagenes, infraestructura::Cuenta},
    nativo::{Estado, datos_web, error_json, host_valido, id_sesion},
};

pub(in crate::modulos) const LIMITE_PETICION: usize = 60 * 1024 * 1024;
const MIB: usize = 1024 * 1024;

pub(in crate::modulos) struct Entrada {
    pub campos: HashMap<String, String>,
    pub adjuntos: Adjuntos,
}

#[derive(Default)]
pub(in crate::modulos) struct Adjuntos {
    foto: Option<Archivo>,
    documentos: Vec<Archivo>,
}

impl Adjuntos {
    pub(in crate::modulos) fn vacios(&self) -> bool {
        self.foto.is_none() && self.documentos.is_empty()
    }
}

pub(in crate::modulos) struct Archivo {
    pub(in crate::modulos) nombre: String,
    extension: &'static str,
    bytes: Vec<u8>,
}

pub(in crate::modulos) async fn entrada(req: Request) -> Result<Entrada, Response> {
    if !req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(';').next() == Some("application/json"))
    {
        return Ok(Entrada {
            campos: datos_web(req).await?,
            adjuntos: Adjuntos::default(),
        });
    }
    let Json(mut datos) = Json::<serde_json::Map<String, Value>>::from_request(req, &())
        .await
        .map_err(IntoResponse::into_response)?;
    let foto = datos
        .remove("foto")
        .map(|valor| archivo(&valor, true))
        .transpose()?;
    let documentos = match datos.remove("adjuntos") {
        Some(Value::Array(lista)) if lista.len() <= 5 => lista
            .iter()
            .map(|valor| archivo(valor, false))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "adjuntos",
                "Selecciona hasta cinco documentos.",
            ));
        }
        None => Vec::new(),
    };
    let campos = datos
        .into_iter()
        .filter_map(|(campo, valor)| match valor {
            Value::String(valor) => Some((campo, valor)),
            _ => None,
        })
        .collect();
    Ok(Entrada {
        campos,
        adjuntos: Adjuntos { foto, documentos },
    })
}

pub(in crate::modulos) fn archivo(datos: &Value, foto: bool) -> Result<Archivo, Response> {
    let limite = if foto { 3 * MIB } else { 8 * MIB };
    let invalido = || {
        if foto {
            error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "foto",
                "Selecciona una imagen JPG, PNG o WebP de hasta 3 MB.",
            )
        } else {
            error_json(
                StatusCode::UNPROCESSABLE_ENTITY,
                "adjuntos",
                "Selecciona documentos PDF, JPG o PNG de hasta 8 MB.",
            )
        }
    };
    let bytes = datos["base64"]
        .as_str()
        .filter(|texto| texto.len() <= limite.div_ceil(3) * 4)
        .and_then(|texto| STANDARD.decode(texto).ok())
        .filter(|bytes| bytes.len() <= limite)
        .ok_or_else(invalido)?;
    let extension = match imagenes::tipo(&bytes, !foto) {
        Some("image/jpeg") => "jpg",
        Some("image/png") => "png",
        Some("image/webp") if foto => "webp",
        Some("application/pdf") if !foto => "pdf",
        _ => return Err(invalido()),
    };
    let nombre: String = datos["nombre"]
        .as_str()
        .unwrap_or("Documento")
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .take(180)
        .collect();
    Ok(Archivo {
        nombre,
        extension,
        bytes,
    })
}

pub(in crate::modulos) fn guardar(
    db: &mut Conexion,
    raiz: &Ruta,
    empresa: u64,
    proveedor: bool,
    adjuntos: Adjuntos,
    escritura: impl FnOnce(&mut Conexion) -> Result<(u64, u64), ErrorEscritura>,
) -> Result<(), ErrorEscritura> {
    let (tabla, fotos, documentos) = carpetas(proveedor);
    let mut nuevos = Vec::new();
    let resultado = db.escritura(|db| {
        let (id, persona) = escritura(db)?;
        let anterior = if let Some(archivo) = adjuntos.foto {
            let (tabla_foto, registro) = if proveedor {
                (tabla, id)
            } else {
                ("personas", persona)
            };
            let anterior: Option<String> = db.exec_first(
                format!("SELECT COALESCE(foto,'') FROM {tabla_foto} WHERE id=? FOR UPDATE"),
                (registro,),
            )?;
            let (_, ruta) = almacenar(raiz, fotos, archivo, &mut nuevos)?;
            db.exec_drop(
                &format!("UPDATE {tabla_foto} SET foto=? WHERE id=?"),
                (ruta, registro),
            )?;
            anterior.filter(|ruta| !ruta.is_empty())
        } else {
            None
        };
        if !adjuntos.documentos.is_empty() {
            let texto = db.sql("CHAR", "TEXT");
            let anterior: String = db
                .exec_first(
                    format!(
                        "SELECT COALESCE(CAST(documentos AS {texto}),'[]') FROM {tabla}
                WHERE id_empresa=? AND id=? FOR UPDATE"
                    ),
                    (empresa, id),
                )?
                .ok_or(ErrorEscritura::NoExiste)?;
            let mut lista = serde_json::from_str::<Option<Vec<Value>>>(&anterior)
                .map_err(|_| ErrorEscritura::Almacenamiento)?
                .unwrap_or_default();
            for archivo in adjuntos.documentos {
                let nombre = archivo.nombre.clone();
                let (id, ruta) = almacenar(raiz, documentos, archivo, &mut nuevos)?;
                lista.push(json!({"id":id,"ruta":ruta,"nombre":nombre}));
            }
            db.exec_drop(
                &format!("UPDATE {tabla} SET documentos=? WHERE id_empresa=? AND id=?"),
                (json!(lista).to_string(), empresa, id),
            )?;
        }
        Ok(anterior)
    });
    match resultado {
        Ok(anterior) => {
            if let Some(ruta) = anterior.and_then(|ruta| imagenes::ruta_segura(raiz, fotos, &ruta))
            {
                let _ = fs::remove_file(ruta);
            }
            Ok(())
        }
        Err(error) => {
            for ruta in nuevos {
                let _ = fs::remove_file(ruta);
            }
            Err(error)
        }
    }
}

pub(in crate::modulos) fn almacenar(
    raiz: &Ruta,
    carpeta: &str,
    archivo: Archivo,
    nuevos: &mut Vec<PathBuf>,
) -> Result<(String, String), ErrorEscritura> {
    let error = |_| ErrorEscritura::Almacenamiento;
    fs::create_dir_all(raiz.join(carpeta)).map_err(error)?;
    let carpeta_absoluta = raiz.canonicalize().map_err(error)?.join(carpeta);
    if carpeta_absoluta.canonicalize().map_err(error)? != carpeta_absoluta {
        return Err(ErrorEscritura::Almacenamiento);
    }
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ErrorEscritura::Almacenamiento)?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let id = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let nombre = format!("{id}.{}", archivo.extension);
    let ruta = carpeta_absoluta.join(&nombre);
    let mut salida = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&ruta)
        .map_err(error)?;
    nuevos.push(ruta);
    salida
        .write_all(&archivo.bytes)
        .and_then(|()| salida.sync_all())
        .map_err(error)?;
    Ok((id, format!("{carpeta}/{nombre}")))
}

fn carpetas(proveedor: bool) -> (&'static str, &'static str, &'static str) {
    if proveedor {
        (
            "erp_proveedores",
            "proveedores/fotos",
            "proveedores/documentos",
        )
    } else {
        ("erp_clientes", "clientes/fotos", "clientes/documentos")
    }
}

pub async fn foto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(cliente): Path<u64>,
) -> Response {
    servir(estado, headers, cliente, None, false).await
}

pub async fn documento(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((cliente, archivo)): Path<(u64, String)>,
) -> Response {
    if !uuid(&archivo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    servir(estado, headers, cliente, Some(archivo), false).await
}

pub(in crate::modulos) async fn foto_proveedor(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    servir(estado, headers, id, None, true).await
}

pub(in crate::modulos) async fn documento_proveedor(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, archivo)): Path<(u64, String)>,
) -> Response {
    if !uuid(&archivo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    servir(estado, headers, id, Some(archivo), true).await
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
    proveedor: bool,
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
        let (tabla, fotos, adjuntos) = carpetas(proveedor);
        let permiso = if proveedor {
            "proveedores.lista"
        } else {
            "clientes.lista"
        };
        let empresa = cuenta
            .empresa
            .filter(|_| cuenta.permiso(permiso, "leer"))
            .ok_or(StatusCode::FORBIDDEN)?;
        let (columna, enlace) = if proveedor {
            ("c.foto", "")
        } else {
            ("p.foto", "JOIN personas p ON p.id = c.id_persona")
        };
        let (foto, documentos): (Option<String>, Option<String>) = db
            .exec_first(
                format!(
                    "SELECT {columna}, c.documentos FROM {tabla} c {enlace}
             WHERE c.id_empresa = ? AND c.id = ? AND c.deleted_at IS NULL"
                ),
                (empresa.id, cliente),
            )
            .map_err(error)?
            .ok_or(StatusCode::NOT_FOUND)?;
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
            (ruta, Some(nombre), adjuntos)
        } else {
            (foto.ok_or(StatusCode::NOT_FOUND)?, None, fotos)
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
