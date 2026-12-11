use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::{
        configuracion::{administracion::Error, empresas::formato_imagen, persistencia::marca},
        panel::imagenes::ruta_segura,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const MAX_BYTES: usize = 3 * 1024 * 1024;
const MAXIMO: usize = 8;
const ERROR_IMAGEN: Error = Error::Campo(
    "imagenes",
    "Usa hasta 8 imágenes JPG, PNG o WebP de 3 MB cada una.",
);
const ERROR_ORDEN: Error = Error::Campo(
    "orden_fotos",
    "Revisa el orden y las imágenes de la galería.",
);
const ERROR_DISCO: Error =
    Error::Conflicto("No se pudo guardar la imagen en el almacenamiento privado.");

pub(super) struct Foto {
    pub id: u64,
    ruta: String,
}

impl Foto {
    pub(super) fn url(&self, producto: u64) -> String {
        format!("/inventarios/productos/{producto}/imagenes/{}", self.id)
    }
}

pub(super) fn fotos(db: &mut Conexion, empresa: u64, producto: u64) -> Result<Vec<Foto>, Error> {
    Ok(db
        .exec::<(u64, String), _>(
            "SELECT id,ruta FROM inv_producto_imagenes
        WHERE id_empresa=? AND id_producto=? ORDER BY orden,id",
            (empresa, producto),
        )?
        .into_iter()
        .map(|(id, ruta)| Foto { id, ruta })
        .collect())
}

pub(super) fn version(fotos: &[Foto]) -> String {
    let ids = fotos
        .iter()
        .map(|foto| foto.id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!("{:x}", Sha256::digest(ids))
}

pub(super) fn referencias(fotos: &[Foto], producto: u64) -> Value {
    json!(
        fotos
            .iter()
            .map(|foto| json!({"id": foto.id.to_string(), "url": foto.url(producto)}))
            .collect::<Vec<_>>()
    )
}

struct Imagen {
    extension: &'static str,
    bytes: Vec<u8>,
}

pub(super) struct Cambio {
    version: String,
    orden: Vec<String>,
    imagenes: Vec<Imagen>,
    nuevas: Vec<PathBuf>,
    retiradas: Vec<String>,
}

impl Cambio {
    pub(super) fn desde(datos: &Value) -> Result<Option<Self>, Error> {
        if datos.get("orden_fotos").is_none()
            && datos.get("version_fotos").is_none()
            && datos.get("imagenes").is_none()
        {
            return Ok(None);
        }
        let version = datos["version_fotos"]
            .as_str()
            .filter(|s| s.len() == 64)
            .ok_or(ERROR_ORDEN)?
            .to_owned();
        let orden: Vec<String> = match &datos["orden_fotos"] {
            Value::String(s) if s.len() <= 256 => serde_json::from_str(s),
            Value::Array(_) => serde_json::from_value(datos["orden_fotos"].clone()),
            _ => return Err(ERROR_ORDEN),
        }
        .map_err(|_| ERROR_ORDEN)?;
        if orden.len() > MAXIMO || orden.iter().collect::<HashSet<_>>().len() != orden.len() {
            return Err(ERROR_ORDEN);
        }
        let archivos = match &datos["imagenes"] {
            Value::Null => &[][..],
            Value::Array(a) if a.len() <= MAXIMO => a.as_slice(),
            _ => return Err(ERROR_IMAGEN),
        };
        let imagenes = archivos
            .iter()
            .map(|archivo| {
                let binario = archivo["base64"]
                    .as_str()
                    .filter(|s| s.len() <= MAX_BYTES.div_ceil(3) * 4)
                    .ok_or(ERROR_IMAGEN)?;
                let bytes = STANDARD.decode(binario).map_err(|_| ERROR_IMAGEN)?;
                if bytes.len() > MAX_BYTES {
                    return Err(ERROR_IMAGEN);
                }
                let (tipo, ancho, alto) = formato_imagen(&bytes).ok_or(ERROR_IMAGEN)?;
                if ancho == 0 || alto == 0 {
                    return Err(ERROR_IMAGEN);
                }
                let extension = match tipo {
                    "image/jpeg" => "jpg",
                    "image/png" => "png",
                    "image/webp" => "webp",
                    _ => return Err(ERROR_IMAGEN),
                };
                Ok(Imagen { extension, bytes })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Some(Self {
            version,
            orden,
            imagenes,
            nuevas: vec![],
            retiradas: vec![],
        }))
    }

    pub(super) fn aplicar(
        &mut self,
        db: &mut Conexion,
        raiz: &Path,
        empresa: u64,
        producto: u64,
    ) -> Result<(), Error> {
        let actuales = fotos(db, empresa, producto)?;
        if self.version != version(&actuales) {
            return Err(Error::Conflicto(
                "La galería cambió. Vuelve a abrir la ficha antes de guardar las imágenes.",
            ));
        }
        let existentes: HashMap<_, _> = actuales
            .iter()
            .map(|foto| (format!("e:{}", foto.id), foto))
            .collect();
        let nuevas: HashMap<_, _> = self
            .imagenes
            .iter()
            .enumerate()
            .map(|(i, foto)| (format!("n:{i}"), foto))
            .collect();
        if self
            .orden
            .iter()
            .any(|clave| !existentes.contains_key(clave) && !nuevas.contains_key(clave))
            || nuevas.keys().any(|clave| !self.orden.contains(clave))
        {
            return Err(ERROR_ORDEN);
        }
        let ahora = marca(db);
        for (posicion, clave) in self.orden.iter().enumerate() {
            if let Some(foto) = existentes.get(clave) {
                db.exec_drop(
                    &format!(
                        "UPDATE inv_producto_imagenes SET orden=?,updated_at={ahora}
                    WHERE id_empresa=? AND id_producto=? AND id=?"
                    ),
                    (posicion as u64, empresa, producto, foto.id),
                )?;
            } else if let Some(imagen) = nuevas.get(clave) {
                let (ruta, destino) = escribir(raiz, empresa, imagen)?;
                self.nuevas.push(destino);
                db.exec_drop(&format!("INSERT INTO inv_producto_imagenes (id_empresa,id_producto,orden,ruta,created_at,updated_at)
                    VALUES (?,?,?,?,{ahora},{ahora})"), (empresa, producto, posicion as u64, ruta))?;
            }
        }
        for (clave, foto) in existentes {
            if !self.orden.contains(&clave) {
                db.exec_drop("DELETE FROM inv_producto_imagenes WHERE id_empresa=? AND id_producto=? AND id=?",
                    (empresa, producto, foto.id))?;
                self.retiradas.push(foto.ruta.clone());
            }
        }
        Ok(())
    }

    pub(super) fn limpiar(self, raiz: &Path, empresa: u64, aplicado: bool) {
        if aplicado {
            let directorio = directorio(empresa);
            for ruta in self.retiradas {
                if let Some(destino) = ruta_segura(raiz, &directorio, &ruta) {
                    let _ = fs::remove_file(destino);
                }
            }
        } else {
            for destino in self.nuevas {
                let _ = fs::remove_file(destino);
            }
        }
    }
}

fn directorio(empresa: u64) -> String {
    format!("inventarios/{empresa}/productos")
}

fn escribir(raiz: &Path, empresa: u64, imagen: &Imagen) -> Result<(String, PathBuf), Error> {
    fs::create_dir_all(raiz).map_err(|_| ERROR_DISCO)?;
    let raiz = raiz.canonicalize().map_err(|_| ERROR_DISCO)?;
    let directorio = directorio(empresa);
    let mut carpeta = raiz;
    for parte in directorio.split('/') {
        carpeta.push(parte);
        match fs::create_dir(&carpeta) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(ERROR_DISCO),
        }
        if carpeta.canonicalize().map_err(|_| ERROR_DISCO)? != carpeta {
            return Err(ERROR_DISCO);
        }
    }
    let mut aleatorio = [0u8; 24];
    getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
    let nombre = aleatorio
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let nombre = format!("{nombre}.{}", imagen.extension);
    let destino = carpeta.join(&nombre);
    let mut archivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destino)
        .map_err(|_| ERROR_DISCO)?;
    if archivo
        .write_all(&imagen.bytes)
        .and_then(|()| archivo.sync_all())
        .is_err()
    {
        drop(archivo);
        let _ = fs::remove_file(&destino);
        return Err(ERROR_DISCO);
    }
    Ok((format!("{directorio}/{nombre}"), destino))
}
