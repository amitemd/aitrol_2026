//! Actualiza el catálogo de ubicaciones desde los archivos públicos de GeoNames.
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
};

use mysql::{Params, Value as Sql};

use super::{entrada, falla_base, transaccion, zip_archivo};
use crate::{
    credenciales,
    persistencia::{Conexion, Consulta},
};

pub(super) const USO: &str = "ubicaciones:importar [--directorio=carpeta] [--completo]";
const MAX_TEXTO: u64 = 32 * 1024 * 1024;
const MAX_ZIP: u64 = 1024 * 1024 * 1024;
const MAX_CIUDADES: u64 = 4_000_000_000;
const MAX_LINEA: usize = 64 * 1024;
const LOTE: usize = 500;

pub(super) struct Solicitud {
    directorio: Option<PathBuf>,
    completo: bool,
}

impl Solicitud {
    pub(super) fn leer(argumentos: &[String]) -> io::Result<Self> {
        let mut completo = false;
        let mut directorio = None;
        let mut argumentos = argumentos.iter();
        while let Some(argumento) = argumentos.next() {
            match argumento.as_str() {
                "--completo" if !completo => completo = true,
                "--directorio" if directorio.is_none() => {
                    let ruta = argumentos
                        .next()
                        .filter(|s| !s.is_empty() && !s.starts_with("--"))
                        .ok_or_else(|| entrada(USO))?;
                    directorio = Some(PathBuf::from(ruta));
                }
                a if a.starts_with("--directorio=") && directorio.is_none() && a.len() > 13 => {
                    directorio = Some(PathBuf::from(&a[13..]))
                }
                _ => return Err(entrada(USO)),
            }
        }
        Ok(Self {
            directorio,
            completo,
        })
    }

    pub(super) fn ejecutar(self, db: &mut Conexion, proyecto: &Path) -> io::Result<[u64; 3]> {
        let automatico = self.directorio.is_none();
        let directorio = self
            .directorio
            .unwrap_or_else(|| proyecto.join("storage/app/private/geonames"));
        let ciudades = if self.completo {
            "allCountries"
        } else {
            "cities500"
        };
        let zip = format!("{ciudades}.zip");
        for (nombre, limite) in [
            ("countryInfo.txt", MAX_TEXTO),
            ("admin1CodesASCII.txt", MAX_TEXTO),
            (zip.as_str(), MAX_ZIP),
        ] {
            if automatico {
                descargar(&directorio, nombre, limite)?;
            }
            validar_archivo(&directorio.join(nombre), nombre, limite)?;
        }
        importar(db, &directorio, ciudades)
    }
}

fn validar_archivo(ruta: &Path, nombre: &str, limite: u64) -> io::Result<()> {
    let meta = fs::metadata(ruta).map_err(|_| entrada(&format!("Falta el archivo {nombre}.")))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limite {
        return Err(entrada(&format!(
            "El archivo {nombre} está vacío o supera el límite permitido."
        )));
    }
    Ok(())
}

fn descargar(directorio: &Path, nombre: &str, limite: u64) -> io::Result<()> {
    fs::create_dir_all(directorio)?;
    let destino = directorio.join(nombre);
    if validar_archivo(&destino, nombre, limite).is_ok() {
        return Ok(());
    }
    let temporal = directorio.join(format!(
        "{nombre}.{}.tmp",
        credenciales::secreto_recuperacion().map_err(|_| falla_base())?
    ));
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporal)?;
    #[cfg(windows)]
    let curl = PathBuf::from(
        std::env::var_os("SystemRoot").ok_or_else(|| entrada("No se encontró curl."))?,
    )
    .join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = PathBuf::from("/usr/bin/curl");
    let resultado = (|| -> io::Result<()> {
        let estado = Command::new(curl)
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--location",
                "--max-redirs",
                "3",
                "--connect-timeout",
                "20",
                "--max-time",
                "1200",
                "--max-filesize",
                &limite.to_string(),
                "--output",
            ])
            .arg(&temporal)
            .arg("--url")
            .arg(format!(
                "https://download.geonames.org/export/dump/{nombre}"
            ))
            .status()?;
        if !estado.success() {
            return Err(entrada(&format!(
                "No se pudo descargar {nombre} de GeoNames."
            )));
        }
        validar_archivo(&temporal, nombre, limite)?;
        OpenOptions::new().write(true).open(&temporal)?.sync_all()?;
        // Una descarga simultánea válida ya satisface el trabajo.
        if validar_archivo(&destino, nombre, limite).is_ok() {
            return Ok(());
        }
        fs::rename(&temporal, &destino)?;
        Ok(())
    })();
    let _ = fs::remove_file(temporal);
    resultado
}

struct Lineas<F> {
    pendiente: Vec<u8>,
    recibir: F,
}

impl<F: FnMut(&str) -> io::Result<()>> Lineas<F> {
    fn nueva(recibir: F) -> Self {
        Self {
            pendiente: Vec::new(),
            recibir,
        }
    }

    fn bloque(&mut self, mut datos: &[u8]) -> io::Result<()> {
        while !datos.is_empty() {
            if let Some(fin) = datos.iter().position(|&b| b == b'\n') {
                if self.pendiente.len() + fin > MAX_LINEA {
                    return Err(entrada("Una fila de GeoNames supera el límite permitido."));
                }
                self.pendiente.extend(&datos[..fin]);
                self.fin_linea()?;
                datos = &datos[fin + 1..];
            } else {
                if self.pendiente.len() + datos.len() > MAX_LINEA {
                    return Err(entrada("Una fila de GeoNames supera el límite permitido."));
                }
                self.pendiente.extend(datos);
                break;
            }
        }
        Ok(())
    }

    fn fin_linea(&mut self) -> io::Result<()> {
        let linea = std::str::from_utf8(&self.pendiente)
            .map_err(|_| entrada("El catálogo GeoNames debe estar en UTF-8."))?
            .trim_end_matches('\r')
            .trim_start_matches('\u{feff}');
        if !linea.is_empty() && !linea.starts_with('#') {
            (self.recibir)(linea)?;
        }
        self.pendiente.clear();
        Ok(())
    }
}

fn texto(ruta: &Path, recibir: impl FnMut(&str) -> io::Result<()>) -> io::Result<()> {
    let mut f = File::open(ruta)?.take(MAX_TEXTO + 1);
    let mut lineas = Lineas::nueva(recibir);
    let mut bloque = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut bloque)?;
        if n == 0 {
            break;
        }
        lineas.bloque(&bloque[..n])?;
    }
    if f.limit() == 0 {
        return Err(entrada("El catálogo supera el límite de procesamiento."));
    }
    lineas.fin_linea()
}

fn truncar(nombre: &str) -> String {
    nombre.chars().take(120).collect()
}

fn clave(nombre: &str) -> String {
    let normalizado: String = nombre
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'ā' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'ē' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'ī' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' | 'ō' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'ū' => 'u',
            'ñ' | 'ń' => 'n',
            'ç' | 'č' => 'c',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ł' => 'l',
            'ý' | 'ÿ' => 'y',
            otro => otro,
        })
        .collect();
    let nombre = ["provincia del ", "provincia de ", "provincia "]
        .iter()
        .find_map(|prefijo| normalizado.strip_prefix(prefijo))
        .unwrap_or(&normalizado);
    nombre
        .strip_suffix(" province")
        .unwrap_or(nombre)
        .trim()
        .to_owned()
}

fn provincia(db: &mut Conexion, pais: u64, nombre: &str) -> io::Result<u64> {
    let nombre = truncar(nombre);
    let sql = db.sql(
        "INSERT IGNORE INTO provincias (id_pais,nombre) VALUES (?,?)",
        "INSERT INTO provincias (id_pais,nombre) VALUES (?,?) ON CONFLICT DO NOTHING",
    );
    db.exec_drop(sql, (pais, &nombre))
        .map_err(|_| falla_base())?;
    db.exec_first(
        "SELECT id FROM provincias WHERE id_pais=? AND nombre=?",
        (pais, &nombre),
    )
    .map_err(|_| falla_base())?
    .ok_or_else(falla_base)
}

fn guardar_ciudades(db: &mut Conexion, lote: &mut Vec<(u64, String)>) -> io::Result<()> {
    if lote.is_empty() {
        return Ok(());
    }
    let valores = std::iter::repeat_n("(?,?)", lote.len())
        .collect::<Vec<_>>()
        .join(",");
    let maria = matches!(db, Conexion::Maria(_));
    let sql = if maria {
        format!("INSERT IGNORE INTO ciudades(id_provincia,nombre) VALUES {valores}")
    } else {
        format!("INSERT INTO ciudades(id_provincia,nombre) VALUES {valores} ON CONFLICT DO NOTHING")
    };
    let parametros: Vec<Sql> = lote
        .drain(..)
        .flat_map(|(id, nombre)| [id.into(), nombre.into()])
        .collect();
    db.exec_drop(&sql, Params::Positional(parametros))
        .map_err(|_| falla_base())
}

fn importar(db: &mut Conexion, directorio: &Path, archivo_ciudades: &str) -> io::Result<[u64; 3]> {
    transaccion(db, |db| {
        if !matches!(db, Conexion::Maria(_)) {
            db.exec_drop(
                "LOCK TABLE paises,provincias,ciudades IN SHARE ROW EXCLUSIVE MODE",
                (),
            )
            .map_err(|_| falla_base())?;
        } else {
            db.exec_first::<u64, _>("SELECT id FROM paises ORDER BY id LIMIT 1 FOR UPDATE", ())
                .map_err(|_| falla_base())?;
        }
        let mut paises: HashMap<String, u64> = db
            .exec::<(String, u64), _>("SELECT codigo,id FROM paises", ())
            .map_err(|_| falla_base())?
            .into_iter()
            .collect();
        let mut filas_paises = 0;
        texto(&directorio.join("countryInfo.txt"), |linea| {
            let campos: Vec<_> = linea.split('\t').collect();
            let (codigo, nombre) = (
                campos.first().copied().unwrap_or_default(),
                campos.get(4).copied().unwrap_or_default(),
            );
            if codigo.len() != 2
                || !codigo.bytes().all(|b| b.is_ascii_uppercase())
                || nombre.is_empty()
            {
                return Ok(());
            }
            filas_paises += 1;
            if paises.contains_key(codigo) {
                return Ok(());
            }
            let truncado = truncar(nombre);
            let nombre = if db
                .exec_first::<u64, _>("SELECT id FROM paises WHERE nombre=?", (&truncado,))
                .map_err(|_| falla_base())?
                .is_some()
            {
                format!(
                    "{} ({codigo})",
                    nombre.chars().take(115).collect::<String>()
                )
            } else {
                truncado
            };
            let sql = db.sql(
                "INSERT IGNORE INTO paises(codigo,nombre) VALUES (?,?)",
                "INSERT INTO paises(codigo,nombre) VALUES (?,?) ON CONFLICT DO NOTHING",
            );
            db.exec_drop(sql, (codigo, &nombre))
                .map_err(|_| falla_base())?;
            let id: u64 = db
                .exec_first("SELECT id FROM paises WHERE codigo=?", (codigo,))
                .map_err(|_| falla_base())?
                .ok_or_else(falla_base)?;
            paises.insert(codigo.into(), id);
            Ok(())
        })?;
        if filas_paises == 0 {
            return Err(entrada("GeoNames no contiene países utilizables."));
        }
        let mut existentes: HashMap<(u64, String), u64> = db
            .exec::<(u64, u64, String), _>(
                "SELECT id,id_pais,nombre FROM provincias ORDER BY id DESC",
                (),
            )
            .map_err(|_| falla_base())?
            .into_iter()
            .map(|(id, pais, nombre)| ((pais, clave(&nombre)), id))
            .collect();
        let mut provincias = HashMap::new();
        texto(&directorio.join("admin1CodesASCII.txt"), |linea| {
            let campos: Vec<_> = linea.split('\t').collect();
            let (codigo, nombre) = (
                campos.first().copied().unwrap_or_default(),
                campos.get(1).copied().unwrap_or_default(),
            );
            let Some((codigo_pais, _)) = codigo.split_once('.') else {
                return Ok(());
            };
            let Some(&pais) = paises.get(codigo_pais).filter(|_| !nombre.is_empty()) else {
                return Ok(());
            };
            let llave = (pais, clave(nombre));
            let ascii = campos.get(2).map(|n| (pais, clave(n)));
            let id = if let Some(&id) = existentes
                .get(&llave)
                .or_else(|| ascii.as_ref().and_then(|k| existentes.get(k)))
            {
                id
            } else {
                provincia(db, pais, nombre)?
            };
            existentes.insert(llave, id);
            provincias.insert(codigo.to_owned(), id);
            Ok(())
        })?;
        if provincias.is_empty() {
            return Err(entrada("GeoNames no contiene provincias utilizables."));
        }
        let mut lote = Vec::with_capacity(LOTE);
        let mut total = 0u64;
        let mut lineas = Lineas::nueva(|linea: &str| {
            let campos: Vec<_> = linea.split('\t').collect();
            let (nombre, clase, codigo_pais, admin) = (
                campos.get(1).copied().unwrap_or_default(),
                campos.get(6).copied().unwrap_or_default(),
                campos.get(8).copied().unwrap_or_default(),
                campos.get(10).copied().unwrap_or_default(),
            );
            let Some(&pais) = paises
                .get(codigo_pais)
                .filter(|_| clase == "P" && !nombre.is_empty())
            else {
                return Ok(());
            };
            let codigo = format!("{codigo_pais}.{admin}");
            let id = if let Some(&id) = provincias.get(&codigo) {
                id
            } else {
                let fallback = format!("{codigo_pais}.??");
                if let Some(&id) = provincias.get(&fallback) {
                    id
                } else {
                    let id = provincia(db, pais, "Sin división administrativa")?;
                    provincias.insert(fallback, id);
                    id
                }
            };
            lote.push((id, truncar(nombre)));
            total += 1;
            if lote.len() == LOTE {
                guardar_ciudades(db, &mut lote)?;
            }
            Ok(())
        });
        zip_archivo::procesar(
            &directorio.join(format!("{archivo_ciudades}.zip")),
            &format!("{archivo_ciudades}.txt"),
            MAX_CIUDADES,
            |bloque| lineas.bloque(bloque),
        )?;
        lineas.fin_linea()?;
        drop(lineas);
        if total == 0 {
            return Err(entrada("GeoNames no contiene ciudades utilizables."));
        }
        guardar_ciudades(db, &mut lote)?;
        let mut conteo = [0; 3];
        for (indice, tabla) in ["paises", "provincias", "ciudades"].iter().enumerate() {
            conteo[indice] = db
                .exec_first::<u64, _>(format!("SELECT COUNT(*) FROM {tabla}"), ())
                .map_err(|_| falla_base())?
                .ok_or_else(falla_base)?;
        }
        Ok(conteo)
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn procesa_utf8_en_bloques_y_normaliza_provincias() {
        let mut filas = Vec::new();
        let mut lineas = Lineas::nueva(|s: &str| {
            filas.push(s.to_owned());
            Ok(())
        });
        let texto = "# comentario\r\nGuayas\r\nSão Paulo\nSin salto".as_bytes();
        for bloque in texto.chunks(3) {
            lineas.bloque(bloque).unwrap();
        }
        lineas.fin_linea().unwrap();
        drop(lineas);
        assert_eq!(filas, ["Guayas", "São Paulo", "Sin salto"]);
        assert_eq!(clave("Provincia del Guayás"), clave("Guayas Province"));
        assert_ne!(clave("東京"), clave("大阪"));
        let mut lineas = Lineas::nueva(|_: &str| Ok(()));
        assert!(lineas.bloque(&vec![b'a'; MAX_LINEA + 1]).is_err());
    }
}
