//! Lectura incremental de una entrada ZIP sin extraer rutas al sistema de archivos.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use miniz_oxide::{
    DataFormat, MZFlush, MZStatus,
    inflate::stream::{InflateState, inflate},
};

const MAX_DIRECTORIO: usize = 4 * 1024 * 1024;
const BLOQUE: usize = 64 * 1024;

fn invalido() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "El archivo ZIP está dañado o no es compatible.",
    )
}

fn u16_en(datos: &[u8], inicio: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(
        datos
            .get(inicio..inicio + 2)
            .ok_or_else(invalido)?
            .try_into()
            .unwrap(),
    ))
}

fn u32_en(datos: &[u8], inicio: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        datos
            .get(inicio..inicio + 4)
            .ok_or_else(invalido)?
            .try_into()
            .unwrap(),
    ))
}

struct Entrada {
    metodo: u16,
    crc: u32,
    comprimido: u64,
    descomprimido: u64,
    local: u64,
}

fn buscar(archivo: &mut File, nombre: &str, limite: u64) -> io::Result<Entrada> {
    let longitud = archivo.metadata()?.len();
    if !(22..=u64::from(u32::MAX)).contains(&longitud) {
        return Err(invalido());
    }
    let largo = longitud.min(65_557) as usize;
    let mut cola = vec![0; largo];
    archivo.seek(SeekFrom::End(-(largo as i64)))?;
    archivo.read_exact(&mut cola)?;
    let fin = (0..=largo - 22)
        .rev()
        .find(|&pos| {
            cola.get(pos..pos + 4) == Some(b"PK\x05\x06")
                && u16_en(&cola, pos + 20).is_ok_and(|n| pos + 22 + usize::from(n) == largo)
        })
        .ok_or_else(invalido)?;
    let cantidad = u16_en(&cola, fin + 10)?;
    if u32_en(&cola, fin + 4)? != 0
        || cantidad == 0
        || cantidad > 512
        || cantidad != u16_en(&cola, fin + 8)?
    {
        return Err(invalido());
    }
    let tam = u32_en(&cola, fin + 12)? as usize;
    let inicio = u64::from(u32_en(&cola, fin + 16)?);
    if tam > MAX_DIRECTORIO || inicio + tam as u64 != longitud - largo as u64 + fin as u64 {
        return Err(invalido());
    }
    archivo.seek(SeekFrom::Start(inicio))?;
    let mut directorio = vec![0; tam];
    archivo.read_exact(&mut directorio)?;
    let mut pos = 0;
    let mut encontrada = None;
    for _ in 0..cantidad {
        if directorio.get(pos..pos + 4) != Some(b"PK\x01\x02") {
            return Err(invalido());
        }
        let largo_nombre = usize::from(u16_en(&directorio, pos + 28)?);
        let largo_extra = usize::from(u16_en(&directorio, pos + 30)?);
        let comentario = usize::from(u16_en(&directorio, pos + 32)?);
        let siguiente = pos + 46 + largo_nombre + largo_extra + comentario;
        if siguiente > directorio.len() {
            return Err(invalido());
        }
        if directorio.get(pos + 46..pos + 46 + largo_nombre) == Some(nombre.as_bytes()) {
            let banderas = u16_en(&directorio, pos + 8)?;
            let entrada = Entrada {
                metodo: u16_en(&directorio, pos + 10)?,
                crc: u32_en(&directorio, pos + 16)?,
                comprimido: u64::from(u32_en(&directorio, pos + 20)?),
                descomprimido: u64::from(u32_en(&directorio, pos + 24)?),
                local: u64::from(u32_en(&directorio, pos + 42)?),
            };
            if banderas & 1 != 0
                || u16_en(&directorio, pos + 34)? != 0
                || encontrada.is_some()
                || !matches!(entrada.metodo, 0 | 8)
                || entrada.descomprimido == 0
                || entrada.descomprimido > limite
                || entrada.comprimido == 0
                || entrada.local + 30 + entrada.comprimido > inicio
                || entrada.metodo == 0 && entrada.comprimido != entrada.descomprimido
            {
                return Err(invalido());
            }
            encontrada = Some(entrada);
        }
        pos = siguiente;
    }
    if pos != directorio.len() {
        return Err(invalido());
    }
    let entrada = encontrada.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Falta el archivo requerido dentro del ZIP.",
        )
    })?;
    archivo.seek(SeekFrom::Start(entrada.local))?;
    let mut cabecera = [0; 30];
    archivo.read_exact(&mut cabecera)?;
    let largo_nombre = usize::from(u16_en(&cabecera, 26)?);
    let extra = u64::from(u16_en(&cabecera, 28)?);
    if &cabecera[..4] != b"PK\x03\x04"
        || u16_en(&cabecera, 6)? & 1 != 0
        || u16_en(&cabecera, 8)? != entrada.metodo
        || largo_nombre != nombre.len()
        || entrada.local + 30 + largo_nombre as u64 + extra + entrada.comprimido > inicio
    {
        return Err(invalido());
    }
    let mut local = vec![0; largo_nombre];
    archivo.read_exact(&mut local)?;
    if local != nombre.as_bytes() {
        return Err(invalido());
    }
    archivo.seek(SeekFrom::Current(extra as i64))?;
    Ok(entrada)
}

const fn tabla_crc() -> [u32; 256] {
    let mut tabla = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut valor = i as u32;
        let mut bit = 0;
        while bit < 8 {
            valor = if valor & 1 == 1 {
                (valor >> 1) ^ 0xedb8_8320
            } else {
                valor >> 1
            };
            bit += 1;
        }
        tabla[i] = valor;
        i += 1;
    }
    tabla
}

const CRC: [u32; 256] = tabla_crc();

fn actualizar_crc(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc = (crc >> 8) ^ CRC[((crc ^ u32::from(byte)) & 0xff) as usize];
    }
    crc
}

/// Invoca al lector con bloques sin conservar toda la entrada descomprimida.
pub(super) fn procesar(
    ruta: &Path,
    nombre: &str,
    limite: u64,
    mut recibir: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let mut archivo = File::open(ruta)?;
    let entrada = buscar(&mut archivo, nombre, limite)?;
    let mut comprimido = archivo.take(entrada.comprimido);
    let mut bytes = vec![0; BLOQUE];
    let mut total = 0u64;
    let mut crc = u32::MAX;
    let mut procesar_bloque = |bloque: &[u8]| -> io::Result<()> {
        total += bloque.len() as u64;
        if total > entrada.descomprimido {
            return Err(invalido());
        }
        crc = actualizar_crc(crc, bloque);
        recibir(bloque)
    };
    if entrada.metodo == 0 {
        loop {
            let n = comprimido.read(&mut bytes)?;
            if n == 0 {
                break;
            }
            procesar_bloque(&bytes[..n])?;
        }
    } else {
        let mut estado = InflateState::new_boxed(DataFormat::Raw);
        let mut salida = vec![0; BLOQUE];
        let mut inicio = 0;
        let mut fin = 0;
        loop {
            if inicio == fin {
                fin = comprimido.read(&mut bytes)?;
                inicio = 0;
            }
            let resultado = inflate(&mut estado, &bytes[inicio..fin], &mut salida, MZFlush::None);
            inicio += resultado.bytes_consumed;
            let estado = resultado.status.map_err(|_| invalido())?;
            if resultado.bytes_written > 0 {
                procesar_bloque(&salida[..resultado.bytes_written])?;
            }
            if estado == MZStatus::StreamEnd {
                if inicio != fin {
                    return Err(invalido());
                }
                break;
            }
            if resultado.bytes_consumed == 0 && resultado.bytes_written == 0 {
                return Err(invalido());
            }
        }
    }
    if comprimido.limit() != 0 || total != entrada.descomprimido || !crc != entrada.crc {
        return Err(invalido());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn zip_prueba(nombre: &str, datos: &[u8], comprimir: bool) -> Vec<u8> {
    let contenido = if comprimir {
        miniz_oxide::deflate::compress_to_vec(datos, 6)
    } else {
        datos.to_vec()
    };
    let metodo = if comprimir { 8u16 } else { 0u16 };
    let crc = !actualizar_crc(u32::MAX, datos);
    let largo = nombre.len() as u16;
    let comprimido = contenido.len() as u32;
    let descomprimido = datos.len() as u32;
    let mut zip = vec![0; 30];
    zip[..4].copy_from_slice(b"PK\x03\x04");
    zip[4..6].copy_from_slice(&20u16.to_le_bytes());
    zip[8..10].copy_from_slice(&metodo.to_le_bytes());
    zip[14..18].copy_from_slice(&crc.to_le_bytes());
    zip[18..22].copy_from_slice(&comprimido.to_le_bytes());
    zip[22..26].copy_from_slice(&descomprimido.to_le_bytes());
    zip[26..28].copy_from_slice(&largo.to_le_bytes());
    zip.extend(nombre.as_bytes());
    zip.extend(contenido);
    let inicio = zip.len() as u32;
    let mut central = vec![0; 46];
    central[..4].copy_from_slice(b"PK\x01\x02");
    central[4..6].copy_from_slice(&20u16.to_le_bytes());
    central[6..8].copy_from_slice(&20u16.to_le_bytes());
    central[10..12].copy_from_slice(&metodo.to_le_bytes());
    central[16..20].copy_from_slice(&crc.to_le_bytes());
    central[20..24].copy_from_slice(&comprimido.to_le_bytes());
    central[24..28].copy_from_slice(&descomprimido.to_le_bytes());
    central[28..30].copy_from_slice(&largo.to_le_bytes());
    zip.extend(central);
    zip.extend(nombre.as_bytes());
    let tam = zip.len() as u32 - inicio;
    zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    zip.extend(tam.to_le_bytes());
    zip.extend(inicio.to_le_bytes());
    zip.extend([0, 0]);
    zip
}
