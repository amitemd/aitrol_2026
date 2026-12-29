use std::{
    borrow::Cow,
    collections::HashMap,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

use serde_json::{Map, Value};

use crate::modulos::configuracion::importaciones::archivo;
use crate::persistencia::{Conexion, Consulta as _};

pub(crate) const PROVINCIAS: [&str; 24] = [
    "Azuay",
    "Bolivar",
    "Cañar",
    "Carchi",
    "Cotopaxi",
    "Chimborazo",
    "El_Oro",
    "Esmeraldas",
    "Galapagos",
    "Guayas",
    "Imbabura",
    "Loja",
    "Los_Rios",
    "Manabi",
    "Morona_Santiago",
    "Napo",
    "Orellana",
    "Pastaza",
    "Pichincha",
    "Santa_Elena",
    "Santo_Domingo",
    "Sucumbios",
    "Tungurahua",
    "Zamora_Chinchipe",
];
pub(crate) const PORTAL: &str =
    "https://srienlinea.sri.gob.ec/sri-en-linea/SriRucWeb/ConsultaRuc/Consultas/consultaRuc";
const FORMATO: &[u8; 8] = b"AITRUC01";
const CABECERA: u64 = 16;
const ENTRADA: u64 = 16;
const MAX_ARCHIVO: usize = 512 * 1024 * 1024;
const MAX_DESCOMPRIMIDO: usize = 1024 * 1024 * 1024;
const MAX_REGISTRO: u32 = 16_384;

const COLUMNAS: &[(&str, &[&str])] = &[
    (
        "estado",
        &[
            "estado_contribuyente",
            "estado_contribuyente_ruc",
            "estado_ruc",
        ],
    ),
    (
        "nombre_comercial",
        &["nombre_fantasia_comercial", "nombre_comercial"],
    ),
    ("clase", &["clase_contribuyente"]),
    ("tipo", &["tipo_contribuyente"]),
    (
        "obligado",
        &[
            "obligado",
            "obligado_contabilidad",
            "obligado_a_llevar_contabilidad",
        ],
    ),
    (
        "actividad",
        &[
            "actividad_economica",
            "actividad_economica_principal",
            "descripcion_actividad_economica",
        ],
    ),
    ("ciiu", &["codigo_ciiu", "codigo_actividad_economica"]),
    ("fecha_actualizacion", &["fecha_actualizacion"]),
    ("numero_establecimiento", &["numero_establecimiento"]),
    ("estado_establecimiento", &["estado_establecimiento"]),
    ("matriz", &["matriz", "es_matriz", "tipo_establecimiento"]),
    (
        "provincia",
        &[
            "descripcion_provincia_est",
            "provincia_establecimiento",
            "provincia",
        ],
    ),
    (
        "canton",
        &["descripcion_canton_est", "canton_establecimiento", "canton"],
    ),
    (
        "parroquia",
        &[
            "descripcion_parroquia_est",
            "parroquia_establecimiento",
            "parroquia",
        ],
    ),
    (
        "direccion",
        &[
            "direccion_completa",
            "direccion_establecimiento",
            "direccion_matriz",
            "domicilio_tributario",
            "direccion",
        ],
    ),
    ("regimen", &["regimen_tributario", "regimen"]),
    ("agente_retencion", &["agente_retencion"]),
    ("especial", &["especial", "contribuyente_especial"]),
];

struct Registro {
    prioridad: (u8, u32),
    datos: Vec<u8>,
}

#[derive(Default)]
struct Carga {
    registros: HashMap<u64, Registro>,
    omitidos: u64,
}

#[derive(Debug)]
pub(crate) struct Ficha {
    pub datos: Value,
    pub fuente: &'static str,
    pub dias_desde_carga: Option<u64>,
}

#[derive(Debug)]
pub(crate) struct Consulta {
    pub ficha: Option<Ficha>,
    pub provincias: usize,
    pub provincias_con_error: Vec<&'static str>,
}

fn invalido(mensaje: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, mensaje.into())
}

pub(crate) fn directorio(raiz: &Path) -> PathBuf {
    raiz.join("storage/app/private/catastro-sri")
}

fn indice(dir: &Path, provincia: &str) -> PathBuf {
    dir.join(format!("{}.ruc", archivo::normalizar(provincia)))
}

fn provincia(nombre: &str) -> io::Result<&'static str> {
    let nombre = archivo::normalizar(nombre);
    PROVINCIAS
        .iter()
        .copied()
        .find(|p| archivo::normalizar(p) == nombre)
        .ok_or_else(|| {
            invalido("Provincia desconocida. Usa el nombre que figura en el catastro del SRI.")
        })
}

fn ruc_numero(ruc: &str) -> Option<u64> {
    (ruc.len() == 13 && ruc.bytes().all(|b| b.is_ascii_digit()))
        .then(|| ruc.parse().ok())
        .flatten()
}

pub(crate) fn ruc_consulta(identificacion: &str) -> Option<String> {
    let identificacion = identificacion.trim();
    if !identificacion.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match identificacion.len() {
        10 => Some(format!("{identificacion}001")),
        13 => Some(identificacion.to_owned()),
        _ => None,
    }
}

impl Ficha {
    pub(crate) fn formulario(&self, ruc: &str) -> Value {
        let mut campos = Map::new();
        for campo in crate::modulos::empresas::CAMPOS {
            if matches!(
                campo.clave,
                "razon_social" | "nombre_comercial" | "direccion"
            ) {
                if let Some(valor) = self.datos[campo.clave].as_str().filter(|v| {
                    !v.is_empty()
                        && v.chars().count() <= campo.limite
                        && !v.chars().any(char::is_control)
                }) {
                    campos.insert(campo.clave.into(), Value::from(valor));
                }
            }
        }
        let ubicacion = ["provincia", "canton", "parroquia"]
            .iter()
            .filter_map(|clave| self.datos[*clave].as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        serde_json::json!({
            "ruc": ruc, "campos": campos, "fuente": self.fuente.replace('_', " "),
            "dias_desde_carga": self.dias_desde_carga, "estado": self.datos["estado"],
            "tipo": self.datos["tipo"], "clase": self.datos["clase"], "actividad": self.datos["actividad"],
            "obligado": self.datos["obligado"], "regimen": self.datos["regimen"],
            "numero_establecimiento": self.datos["numero_establecimiento"], "ubicacion": ubicacion,
            "fecha_actualizacion": self.datos["fecha_actualizacion"], "razon_social": self.datos["razon_social"],
        })
    }
}

fn decodificar(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(texto) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(texto);
    }
    // El SRI también ha distribuido catastros en Windows-1252.
    const CP1252: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    Cow::Owned(
        bytes
            .iter()
            .map(|b| match b {
                0x80..=0x9f => CP1252[usize::from(*b - 0x80)],
                _ => char::from(*b),
            })
            .collect(),
    )
}

fn campos(linea: &str, separador: char) -> Option<Vec<String>> {
    let linea = linea.trim_end_matches(['\r', '\n']);
    if !linea.contains('"') {
        return Some(linea.split(separador).map(str::to_owned).collect());
    }
    match archivo::csv(linea.as_bytes(), separador) {
        Ok(mut filas) if filas.len() == 1 => filas.pop(),
        // El formato plano separado por barras admite comillas en los nombres.
        _ if separador == '|' => Some(linea.split('|').map(str::to_owned).collect()),
        _ => None,
    }
}

fn limpiar(texto: &str) -> String {
    texto
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Carga {
    fn leer(&mut self, bytes: &[u8]) -> io::Result<bool> {
        let mut lineas = BufReader::new(bytes);
        let mut linea = Vec::new();
        let encabezado = loop {
            linea.clear();
            if lineas.read_until(b'\n', &mut linea)? == 0 {
                return Ok(false);
            }
            let texto = decodificar(&linea);
            if !texto.trim().is_empty() {
                break texto.trim_start_matches('\u{feff}').to_owned();
            }
        };
        let Some((separador, titulos, ruc, razon)) =
            ['|', ';', '\t', ','].into_iter().find_map(|separador| {
                let titulos = campos(&encabezado, separador)?
                    .iter()
                    .map(|v| archivo::normalizar(v))
                    .collect::<Vec<_>>();
                let ruc = titulos
                    .iter()
                    .position(|v| matches!(v.as_str(), "numero_ruc" | "ruc"))?;
                let razon = titulos.iter().position(|v| {
                    matches!(v.as_str(), "razon_social" | "razon_social_contribuyente")
                })?;
                Some((separador, titulos, ruc, razon))
            })
        else {
            return Ok(false);
        };
        let columnas: Vec<_> = COLUMNAS
            .iter()
            .filter_map(|(clave, alternativas)| {
                let pos = alternativas
                    .iter()
                    .find_map(|alias| titulos.iter().position(|v| v == alias))?;
                Some((*clave, pos))
            })
            .collect();

        loop {
            linea.clear();
            if lineas.read_until(b'\n', &mut linea)? == 0 {
                break;
            }
            let texto = decodificar(&linea);
            if texto.trim().is_empty() {
                continue;
            }
            let Some(fila) = campos(&texto, separador).filter(|f| f.len() == titulos.len()) else {
                self.omitidos += 1;
                continue;
            };
            let Some(numero) = ruc_numero(fila[ruc].trim()) else {
                self.omitidos += 1;
                continue;
            };
            let razon = limpiar(&fila[razon]);
            if razon.is_empty() {
                self.omitidos += 1;
                continue;
            }
            let mut datos = Map::from_iter([("razon_social".into(), Value::from(razon))]);
            for (clave, pos) in &columnas {
                let valor = limpiar(&fila[*pos]);
                if !valor.is_empty() {
                    datos.insert((*clave).into(), Value::from(valor));
                }
            }
            let prioridad = prioridad(&datos);
            if self
                .registros
                .get(&numero)
                .is_some_and(|r| r.prioridad <= prioridad)
            {
                continue;
            }
            let datos = serde_json::to_vec(&datos)?;
            if datos.len() > MAX_REGISTRO as usize {
                self.omitidos += 1;
                continue;
            }
            self.registros.insert(numero, Registro { prioridad, datos });
        }
        Ok(true)
    }
}

fn prioridad(datos: &Map<String, Value>) -> (u8, u32) {
    let leer = |campo| datos.get(campo).and_then(Value::as_str).unwrap_or("");
    let matriz = ["SI", "S", "1", "MATRIZ"]
        .iter()
        .any(|valor| leer("matriz").eq_ignore_ascii_case(valor));
    let abierto = leer("estado_establecimiento").eq_ignore_ascii_case("ABIERTO");
    let numero = leer("numero_establecimiento").parse().unwrap_or(u32::MAX);
    let orden = match (matriz, abierto, numero) {
        (true, _, _) => 0,
        (_, true, 1) => 1,
        (_, true, _) => 2,
        (_, _, 1) => 3,
        _ => 4,
    };
    (orden, numero)
}

fn temporal(dir: &Path, prefijo: &str) -> io::Result<PathBuf> {
    let mut nonce = [0; 8];
    getrandom::fill(&mut nonce)
        .map_err(|_| io::Error::other("No se pudo generar un nombre temporal."))?;
    Ok(dir.join(format!(".{prefijo}-{:016x}.tmp", u64::from_le_bytes(nonce))))
}

pub(crate) fn cargar(dir: &Path, provincia: &str, origen: &Path) -> io::Result<(usize, u64)> {
    let mut archivo = File::open(origen)?;
    if archivo.metadata()?.len() > MAX_ARCHIVO as u64 {
        return Err(invalido(
            "El archivo supera 512 MB. Usa el ZIP oficial de la provincia.",
        ));
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut archivo)
        .take((MAX_ARCHIVO + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ARCHIVO {
        return Err(invalido("El archivo supera 512 MB."));
    }
    let mut carga = Carga::default();
    let mut tablas = 0;
    if bytes.starts_with(b"PK\x03\x04") {
        archivo::tabulares_zip(&bytes, MAX_DESCOMPRIMIDO, |contenido| {
            tablas += usize::from(carga.leer(contenido)?);
            Ok(())
        })?;
    } else {
        tablas += usize::from(carga.leer(&bytes)?);
    }
    drop(bytes);
    if tablas == 0 || carga.registros.is_empty() {
        return Err(invalido(
            "No se encontraron RUC y razones sociales en el archivo del catastro.",
        ));
    }
    let cantidad = carga.registros.len();
    fs::create_dir_all(dir)?;
    let temp = temporal(dir, "indice")?;
    let resultado = escribir_indice(&temp, carga.registros)
        .and_then(|_| fs::rename(&temp, indice(dir, provincia)));
    if resultado.is_err() {
        let _ = fs::remove_file(&temp);
    }
    resultado?;
    Ok((cantidad, carga.omitidos))
}

fn escribir_indice(ruta: &Path, registros: HashMap<u64, Registro>) -> io::Result<()> {
    let mut registros: Vec<_> = registros.into_iter().collect();
    registros.sort_unstable_by_key(|(ruc, _)| *ruc);
    let mut archivo = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(ruta)?);
    archivo.write_all(FORMATO)?;
    archivo.write_all(&(registros.len() as u64).to_le_bytes())?;
    let inicio_datos = CABECERA + ENTRADA * registros.len() as u64;
    archivo.seek(SeekFrom::Start(inicio_datos))?;
    let mut offset = inicio_datos;
    let mut entradas = Vec::with_capacity(registros.len() * ENTRADA as usize);
    for (ruc, registro) in registros {
        entradas.extend_from_slice(&ruc.to_le_bytes());
        entradas.extend_from_slice(&offset.to_le_bytes());
        let largo = registro.datos.len() as u32;
        archivo.write_all(&largo.to_le_bytes())?;
        archivo.write_all(&registro.datos)?;
        offset += 4 + u64::from(largo);
    }
    archivo.seek(SeekFrom::Start(CABECERA))?;
    archivo.write_all(&entradas)?;
    archivo.flush()?;
    archivo.get_ref().sync_all()?;
    Ok(())
}

fn leer_u64(archivo: &mut File) -> io::Result<u64> {
    let mut bytes = [0; 8];
    archivo.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn abrir_indice(ruta: &Path) -> io::Result<(File, u64)> {
    let mut archivo = File::open(ruta)?;
    let mut formato = [0; 8];
    archivo.read_exact(&mut formato)?;
    let cantidad = leer_u64(&mut archivo)?;
    let largo = archivo.metadata()?.len();
    if &formato != FORMATO || cantidad > largo.saturating_sub(CABECERA) / ENTRADA {
        return Err(invalido(
            "El índice del catastro no es válido. Vuelve a cargar la provincia.",
        ));
    }
    Ok((archivo, cantidad))
}

/// Conserva el directorio global existente y agrega los contribuyentes nuevos por lotes.
fn sincronizar_personas(db: &mut Conexion, dir: &Path, provincia: &str) -> io::Result<u64> {
    let (archivo, cantidad) = abrir_indice(&indice(dir, provincia))?;
    let mut archivo = BufReader::new(archivo);
    let mut procesados = 0;
    while procesados < cantidad {
        let filas = (cantidad - procesados).min(1000);
        archivo.seek(SeekFrom::Start(CABECERA + procesados * ENTRADA))?;
        let mut entradas = vec![0; (filas * ENTRADA) as usize];
        archivo.read_exact(&mut entradas)?;
        let mut valores = Vec::with_capacity(filas as usize * 5);
        let mut posicion = CABECERA + (procesados + filas) * ENTRADA;
        for entrada in entradas.chunks_exact(ENTRADA as usize) {
            let ruc = u64::from_le_bytes(entrada[..8].try_into().unwrap());
            let offset = u64::from_le_bytes(entrada[8..].try_into().unwrap());
            if offset < CABECERA + cantidad * ENTRADA || ruc >= 10_000_000_000_000 {
                return Err(invalido("Entrada inválida en el índice del catastro."));
            }
            if posicion != offset {
                archivo.seek(SeekFrom::Start(offset))?;
            }
            let mut largo = [0; 4];
            archivo.read_exact(&mut largo)?;
            let largo = u32::from_le_bytes(largo);
            if largo > MAX_REGISTRO {
                return Err(invalido("El registro del catastro supera el límite."));
            }
            let mut datos = vec![0; largo as usize];
            archivo.read_exact(&mut datos)?;
            posicion = offset + 4 + u64::from(largo);
            let datos: Value = serde_json::from_slice(&datos)?;
            let nombre = datos["razon_social"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| invalido("El registro del catastro carece de razón social."))?;
            let nombre = nombre.chars().take(255).collect::<String>();
            let direccion = datos["direccion"]
                .as_str()
                .map(|s| s.chars().take(255).collect::<String>());
            valores.extend([
                mysql::Value::from(format!("{ruc:013}")),
                mysql::Value::from(nombre.clone()),
                mysql::Value::from(direccion.clone()),
                mysql::Value::from(nombre),
                mysql::Value::from(direccion),
            ]);
        }
        let grupo = "(2,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)";
        let conflicto = db.sql(
            "ON DUPLICATE KEY UPDATE
                updated_at=IF(nombre_catastro_sri IS NOT NULL AND (NOT (nombre_catastro_sri <=> VALUES(nombre_catastro_sri)) OR NOT (direccion_catastro_sri <=> VALUES(direccion_catastro_sri))),CURRENT_TIMESTAMP,updated_at),
                nombre=IF(nombre_catastro_sri IS NOT NULL AND nombre=nombre_catastro_sri,VALUES(nombre),nombre),
                direccion=IF(nombre_catastro_sri IS NOT NULL AND direccion <=> direccion_catastro_sri,VALUES(direccion),direccion),
                direccion_catastro_sri=IF(nombre_catastro_sri IS NOT NULL,VALUES(direccion_catastro_sri),direccion_catastro_sri),
                nombre_catastro_sri=IF(nombre_catastro_sri IS NOT NULL,VALUES(nombre_catastro_sri),nombre_catastro_sri)",
            "ON CONFLICT (id_tipo_identificacion,identificacion) DO UPDATE SET
                nombre=CASE WHEN personas.nombre=personas.nombre_catastro_sri THEN EXCLUDED.nombre ELSE personas.nombre END,
                direccion=CASE WHEN personas.direccion IS NOT DISTINCT FROM personas.direccion_catastro_sri THEN EXCLUDED.direccion ELSE personas.direccion END,
                nombre_catastro_sri=EXCLUDED.nombre_catastro_sri,
                direccion_catastro_sri=EXCLUDED.direccion_catastro_sri,
                updated_at=CURRENT_TIMESTAMP
                WHERE personas.nombre_catastro_sri IS NOT NULL AND
                    (personas.nombre_catastro_sri IS DISTINCT FROM EXCLUDED.nombre_catastro_sri OR
                     personas.direccion_catastro_sri IS DISTINCT FROM EXCLUDED.direccion_catastro_sri)",
        );
        let sql = format!(
            "INSERT INTO personas (id_tipo_identificacion,identificacion,nombre,direccion,nombre_catastro_sri,direccion_catastro_sri,created_at,updated_at) VALUES {} {conflicto}",
            vec![grupo; filas as usize].join(",")
        );
        db.exec_drop(&sql, mysql::Params::Positional(valores))
            .map_err(io::Error::other)?;
        procesados += filas;
    }
    Ok(procesados)
}

fn conexion_personas(raiz: &Path) -> io::Result<Conexion> {
    let perfil = crate::nativo::leer_perfil(&crate::nativo::perfil_local(raiz))?;
    Conexion::abrir(crate::nativo::configurar_base(&perfil)?).map_err(io::Error::other)
}

fn buscar_indice(archivo: &mut File, cantidad: u64, numero: u64) -> io::Result<Option<Value>> {
    let (mut inicio, mut fin) = (0, cantidad);
    while inicio < fin {
        let medio = inicio + (fin - inicio) / 2;
        archivo.seek(SeekFrom::Start(CABECERA + medio * ENTRADA))?;
        let ruc = leer_u64(archivo)?;
        match ruc.cmp(&numero) {
            std::cmp::Ordering::Less => inicio = medio + 1,
            std::cmp::Ordering::Greater => fin = medio,
            std::cmp::Ordering::Equal => {
                let offset = leer_u64(archivo)?;
                if offset < CABECERA + ENTRADA * cantidad || offset >= archivo.metadata()?.len() {
                    return Err(invalido(
                        "El índice del catastro contiene un registro inválido.",
                    ));
                }
                archivo.seek(SeekFrom::Start(offset))?;
                let mut largo = [0; 4];
                archivo.read_exact(&mut largo)?;
                let largo = u32::from_le_bytes(largo);
                if largo > MAX_REGISTRO {
                    return Err(invalido("El registro del catastro supera el límite."));
                }
                let mut datos = vec![0; largo as usize];
                archivo.read_exact(&mut datos)?;
                return Ok(Some(serde_json::from_slice(&datos)?));
            }
        }
    }
    Ok(None)
}

fn dias_desde_carga(archivo: &File) -> Option<u64> {
    Some(
        SystemTime::now()
            .duration_since(archivo.metadata().ok()?.modified().ok()?)
            .ok()?
            .as_secs()
            / 86_400,
    )
}

pub(crate) fn buscar(dir: &Path, ruc: &str) -> io::Result<Consulta> {
    let numero =
        ruc_numero(ruc).ok_or_else(|| invalido("El RUC debe tener exactamente 13 dígitos."))?;
    let mut consulta = Consulta {
        ficha: None,
        provincias: 0,
        provincias_con_error: Vec::new(),
    };
    let mut mejor = (u8::MAX, u32::MAX, u64::MAX);
    for provincia in PROVINCIAS {
        let (mut archivo, cantidad) = match abrir_indice(&indice(dir, provincia)) {
            Ok(indice) => indice,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                eprintln!("Catastro SRI: no se pudo abrir el índice de {provincia}: {error}");
                consulta.provincias_con_error.push(provincia);
                continue;
            }
        };
        let datos = match buscar_indice(&mut archivo, cantidad, numero) {
            Ok(None) => {
                consulta.provincias += 1;
                continue;
            }
            Ok(Some(Value::Object(datos))) => datos,
            Ok(Some(_)) => {
                eprintln!("Catastro SRI: registro inválido en {provincia}");
                consulta.provincias_con_error.push(provincia);
                continue;
            }
            Err(error) => {
                eprintln!("Catastro SRI: no se pudo leer el índice de {provincia}: {error}");
                consulta.provincias_con_error.push(provincia);
                continue;
            }
        };
        consulta.provincias += 1;
        let (orden, numero) = prioridad(&datos);
        let dias = dias_desde_carga(&archivo);
        let calidad = (orden, numero, dias.unwrap_or(u64::MAX));
        if calidad < mejor {
            mejor = calidad;
            consulta.ficha = Some(Ficha {
                datos: Value::Object(datos),
                fuente: provincia,
                dias_desde_carga: dias,
            });
        }
    }
    Ok(consulta)
}

pub(crate) fn consultar_json(dir: &Path, ruc: &str) -> io::Result<Value> {
    Ok(respuesta_formulario(buscar(dir, ruc)?, ruc))
}

pub(crate) fn consultar_alta(db: &mut Conexion, dir: &Path, ruc: &str) -> io::Result<Value> {
    let mut consulta = buscar(dir, ruc)?;
    // Un índice completo tiene prioridad. Si faltan provincias, usar exclusivamente
    // los datos públicos sincronizados del SRI, nunca los editados en Personas.
    if consulta.ficha.is_none() && consulta.provincias < PROVINCIAS.len() {
        let sincronizado: Option<(String, Option<String>)> = db
            .exec_first(
                "SELECT nombre_catastro_sri, direccion_catastro_sri FROM personas
                 WHERE id_tipo_identificacion=2 AND identificacion=?
                   AND nombre_catastro_sri IS NOT NULL AND TRIM(nombre_catastro_sri)<>''",
                (ruc,),
            )
            .map_err(io::Error::other)?;
        if let Some((nombre, direccion)) = sincronizado {
            consulta.ficha = Some(Ficha {
                datos: serde_json::json!({"razon_social": nombre, "direccion": direccion}),
                fuente: "SRI sincronizado",
                dias_desde_carga: None,
            });
        }
    }
    Ok(respuesta_formulario(consulta, ruc))
}

fn respuesta_formulario(consulta: Consulta, ruc: &str) -> Value {
    let estado = match &consulta.ficha {
        Some(_) => "encontrado",
        None if !consulta.provincias_con_error.is_empty() => "catastro_incompleto",
        None if consulta.provincias == 0 => "sin_catastro",
        None => "no_encontrado",
    };
    let mut respuesta = serde_json::json!({"estado": estado, "provincias": consulta.provincias});
    if !consulta.provincias_con_error.is_empty() {
        respuesta["provincias_con_error"] = serde_json::json!(consulta.provincias_con_error);
    }
    if let Some(ficha) = consulta.ficha {
        respuesta["datos"] = ficha.formulario(ruc);
    }
    respuesta
}

fn descargar(dir: &Path, provincia: &str) -> io::Result<(usize, u64)> {
    fs::create_dir_all(dir)?;
    let temp = temporal(dir, "descarga")?;
    let url = format!(
        "https://descargas.sri.gob.ec/download/datosAbiertos/SRI_RUC_{}.zip",
        provincia.replace('ñ', "%C3%B1")
    );
    #[cfg(windows)]
    let curl = PathBuf::from(
        std::env::var_os("SystemRoot").ok_or_else(|| invalido("No se encontró curl."))?,
    )
    .join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = PathBuf::from("/usr/bin/curl");
    let resultado = Command::new(curl)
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
            "900",
            "--max-filesize",
            &MAX_ARCHIVO.to_string(),
            "--output",
        ])
        .arg(&temp)
        .arg("--url")
        .arg(url)
        .status()
        .and_then(|estado| {
            if estado.success() {
                cargar(dir, provincia, &temp)
            } else {
                Err(io::Error::other(
                    "No se pudo descargar el catastro oficial.",
                ))
            }
        });
    let _ = fs::remove_file(temp);
    resultado
}

pub(crate) fn ejecutar(argumentos: impl Iterator<Item = OsString>) -> io::Result<()> {
    let raiz = std::env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    let dir = directorio(&raiz);
    let argumentos: Vec<_> = argumentos.collect();
    match argumentos.as_slice() {
        [accion] if accion == "consultar" => {
            let entrada: Value = serde_json::from_reader(io::stdin().lock().take(1024))?;
            let ruc = entrada["ruc"]
                .as_str()
                .and_then(ruc_consulta)
                .ok_or_else(|| invalido("Escribe exactamente 10 o 13 dígitos numéricos."))?;
            println!("{}", consultar_json(&dir, &ruc)?);
        }
        [accion] if accion == "estado" => {
            let mut total = 0;
            let mut errores = 0;
            println!("Directorio del catastro: {}", dir.display());
            for provincia in PROVINCIAS {
                match abrir_indice(&indice(&dir, provincia)) {
                    Ok((archivo, registros)) => {
                        total += 1;
                        println!(
                            "{}: {} RUC, cargado hace {} días",
                            provincia.replace('_', " "),
                            registros,
                            dias_desde_carga(&archivo).unwrap_or_default()
                        );
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        println!("{}: pendiente", provincia.replace('_', " "))
                    }
                    Err(error) => {
                        errores += 1;
                        eprintln!("{provincia}: {error}");
                    }
                }
            }
            println!("Cobertura: {total}/{} provincias.", PROVINCIAS.len());
            println!("Provincias con errores de lectura: {errores}.");
        }
        [accion, nombre, ruta] if accion == "cargar" => {
            let provincia = provincia(&nombre.to_string_lossy())?;
            let mut db = conexion_personas(&raiz)?;
            let (registros, omitidos) = cargar(&dir, provincia, Path::new(ruta))?;
            println!("{provincia}: {registros} RUC cargados, {omitidos} filas omitidas.");
            let total = sincronizar_personas(&mut db, &dir, provincia)?;
            println!("{provincia}: {total} RUC sincronizados con Personas.");
        }
        [accion, nombres @ ..]
            if (accion == "actualizar" || accion == "sincronizar-personas")
                && nombres.len() <= 1 =>
        {
            let provincias = if let Some(nombre) = nombres.first() {
                vec![provincia(&nombre.to_string_lossy())?]
            } else {
                PROVINCIAS.to_vec()
            };
            let mut db = conexion_personas(&raiz)?;
            let mut pendientes = Vec::new();
            for provincia in provincias {
                if accion == "actualizar" {
                    println!("Descargando catastro de {}...", provincia.replace('_', " "));
                    match descargar(&dir, provincia) {
                        Ok((registros, omitidos)) => {
                            println!("Listo: {registros} RUC, {omitidos} filas omitidas.")
                        }
                        Err(error) => {
                            eprintln!("{provincia}: {error}");
                            pendientes.push(provincia);
                            continue;
                        }
                    }
                }
                println!(
                    "Sincronizando Personas de {}...",
                    provincia.replace('_', " ")
                );
                match sincronizar_personas(&mut db, &dir, provincia) {
                    Ok(total) => println!("Listo: {total} RUC sincronizados con Personas."),
                    Err(error) => {
                        eprintln!("{provincia}: {error}");
                        pendientes.push(provincia);
                    }
                }
            }
            if !pendientes.is_empty() {
                return Err(io::Error::other(format!(
                    "No se completaron: {}. Puedes reintentar con sincronizar-personas para los archivos ya descargados.",
                    pendientes.join(", ")
                )));
            }
        }
        [] | [_] if argumentos.is_empty() || argumentos[0] == "ayuda" => {
            println!(
                "aitrol catastro-sri actualizar [provincia]\naitrol catastro-sri cargar provincia archivo.zip\naitrol catastro-sri sincronizar-personas [provincia]\naitrol catastro-sri estado\naitrol catastro-sri consultar (JSON por entrada estándar)"
            );
        }
        _ => return Err(invalido("Usa: aitrol catastro-sri ayuda")),
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable"]
    fn sincronizacion_personas_actualiza_catastro_y_conserva_datos_manuales() {
        let perfil = PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = crate::nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(crate::nativo::configurar_base(&valores).unwrap()).unwrap();
        db.exec_drop("CREATE TEMP TABLE personas (id_tipo_identificacion bigint NOT NULL, identificacion varchar(30) NOT NULL,
            nombre varchar(255) NOT NULL, direccion varchar(255), nombre_catastro_sri varchar(255), direccion_catastro_sri varchar(255),
            created_at timestamp, updated_at timestamp, UNIQUE (id_tipo_identificacion,identificacion))", ()).unwrap();
        db.exec_drop("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre) VALUES (2,'1790000000001','PERSONA EXISTENTE')", ()).unwrap();
        let dir = temporal(&std::env::temp_dir(), "aitrol-personas-catastro").unwrap();
        fs::create_dir(&dir).unwrap();
        let origen = dir.join("catastro.txt");
        fs::write(&origen, "NUMERO_RUC|RAZON_SOCIAL|DIRECCION_COMPLETA\n0912345678001|ORIGINAL|CALLE 1\n1790000000001|SRI|CALLE 2\n").unwrap();
        cargar(&dir, "Guayas", &origen).unwrap();
        assert_eq!(sincronizar_personas(&mut db, &dir, "Guayas").unwrap(), 2);
        assert_eq!(sincronizar_personas(&mut db, &dir, "Guayas").unwrap(), 2);
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM personas", ())
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            db.exec_first::<String, _>(
                "SELECT nombre FROM personas WHERE identificacion='1790000000001'",
                ()
            )
            .unwrap()
            .as_deref(),
            Some("PERSONA EXISTENTE")
        );
        db.exec_drop("UPDATE personas SET direccion='DIRECCION CONFIRMADA' WHERE identificacion='0912345678001'", ()).unwrap();
        fs::write(
            &origen,
            "NUMERO_RUC|RAZON_SOCIAL|DIRECCION_COMPLETA\n0912345678001|ACTUALIZADO|CALLE 3\n",
        )
        .unwrap();
        cargar(&dir, "Guayas", &origen).unwrap();
        assert_eq!(sincronizar_personas(&mut db, &dir, "Guayas").unwrap(), 1);
        assert_eq!(
            db.exec_first::<(String, String), _>(
                "SELECT nombre,direccion FROM personas WHERE identificacion='0912345678001'",
                ()
            )
            .unwrap(),
            Some(("ACTUALIZADO".into(), "DIRECCION CONFIRMADA".into()))
        );
        fs::remove_file(indice(&dir, "Guayas")).unwrap();
        let alta = consultar_alta(&mut db, &dir, "0912345678001").unwrap();
        assert_eq!(alta["estado"], "encontrado");
        assert_eq!(alta["datos"]["campos"], serde_json::json!({
            "razon_social": "ACTUALIZADO", "direccion": "CALLE 3"
        }));
        assert!(!alta.to_string().contains("DIRECCION CONFIRMADA"));
        assert_eq!(
            consultar_alta(&mut db, &dir, "1790000000001").unwrap()["estado"],
            "sin_catastro"
        );
        fs::remove_file(origen).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn consulta_admite_cedula_y_ruc_sin_perder_ceros() {
        assert_eq!(
            ruc_consulta(" 0912345678 ").as_deref(),
            Some("0912345678001")
        );
        assert_eq!(
            ruc_consulta("1790000000001").as_deref(),
            Some("1790000000001")
        );
        for invalido in [
            "",
            "123",
            "12345678901",
            "123456789012",
            "12345678901234",
            "012345678A",
        ] {
            assert_eq!(ruc_consulta(invalido), None);
        }
    }

    #[test]
    fn una_provincia_con_indice_danado_no_impide_consultar_las_demas() {
        let dir = temporal(&std::env::temp_dir(), "aitrol-catastro-incompleto").unwrap();
        fs::create_dir(&dir).unwrap();
        let origen = dir.join("catastro.txt");
        fs::write(
            &origen,
            "NUMERO_RUC|RAZON_SOCIAL\n0912345678001|EMPRESA DE PRUEBA\n",
        )
        .unwrap();
        cargar(&dir, "Guayas", &origen).unwrap();
        fs::write(indice(&dir, "Azuay"), b"AITRUC00").unwrap();
        let corrupto = Registro {
            prioridad: (0, 1),
            datos: b"json invalido".to_vec(),
        };
        escribir_indice(
            &indice(&dir, "Pichincha"),
            [(912_345_678_001u64, corrupto)].into(),
        )
        .unwrap();

        let encontrado = consultar_json(&dir, "0912345678001").unwrap();
        assert_eq!(encontrado["estado"], "encontrado");
        assert_eq!(
            encontrado["datos"]["campos"]["razon_social"],
            "EMPRESA DE PRUEBA"
        );
        assert_eq!(encontrado["provincias"], 1);
        assert_eq!(
            encontrado["provincias_con_error"],
            serde_json::json!(["Azuay", "Pichincha"])
        );
        let sin_resultado = consultar_json(&dir, "9999999999999").unwrap();
        assert_eq!(sin_resultado["estado"], "catastro_incompleto");
        assert_eq!(sin_resultado["provincias"], 2);
        assert_eq!(
            sin_resultado["provincias_con_error"],
            serde_json::json!(["Azuay"])
        );

        fs::remove_file(indice(&dir, "Guayas")).unwrap();
        fs::remove_file(indice(&dir, "Pichincha")).unwrap();
        let inaccesible = consultar_json(&dir, "0912345678001").unwrap();
        assert_eq!(inaccesible["estado"], "catastro_incompleto");
        assert_eq!(inaccesible["provincias"], 0);
        fs::remove_file(indice(&dir, "Azuay")).unwrap();
        fs::remove_file(origen).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn importa_el_catastro_y_conserva_el_indice_anterior_si_la_actualizacion_falla() {
        let dir = temporal(&std::env::temp_dir(), "aitrol-catastro-prueba").unwrap();
        fs::create_dir(&dir).unwrap();
        let origen = dir.join("catastro.txt");
        assert_eq!(
            consultar_json(&dir, "1790000000001").unwrap()["estado"],
            "sin_catastro"
        );
        let encabezado = "NUMERO_RUC|RAZON_SOCIAL|CODIGO_JURISDICCION|ESTADO_CONTRIBUYENTE|CLASE_CONTRIBUYENTE|FECHA_INICIO_ACTIVIDADES|FECHA_ACTUALIZACION|FECHA_SUSPENSION_DEFINITIVA|FECHA_REINICIO_ACTIVIDADES|OBLIGADO|TIPO_CONTRIBUYENTE|NUMERO_ESTABLECIMIENTO|NOMBRE_FANTASIA_COMERCIAL|ESTADO_ESTABLECIMIENTO|DESCRIPCION_PROVINCIA_EST|DESCRIPCION_CANTON_EST|DESCRIPCION_PARROQUIA_EST|CODIGO_CIIU|ACTIVIDAD_ECONOMICA|AGENTE_RETENCION|ESPECIAL";
        let contenido = format!(
            "{encabezado}\n1790000000001|EMPRESA DE PRUEBA|09|ACTIVO|GENERAL||2026-08-01|||SI|SOCIEDAD|002|SUCURSAL|CERRADO|GUAYAS|GUAYAQUIL|CENTRO|G4610|COMERCIO|NO|NO\n0912345678001|ANA PRUEBA|09|ACTIVO|GENERAL|||||NO|PERSONA NATURAL|001|TIENDA|ABIERTO|GUAYAS|GUAYAQUIL|CENTRO|G4610|VENTAS|NO|NO\n1790000000001|EMPRESA DE PRUEBA|09|ACTIVO|GENERAL||2026-08-01|||SI|SOCIEDAD|001|PRUEBA COMERCIAL|ABIERTO|GUAYAS|GUAYAQUIL|CENTRO|G4610|COMERCIO|NO|NO\n"
        );
        fs::write(&origen, contenido).unwrap();
        assert_eq!(cargar(&dir, "Guayas", &origen).unwrap(), (2, 0));
        let respuesta = consultar_json(&dir, "1790000000001").unwrap();
        assert_eq!(respuesta["estado"], "encontrado");
        assert_eq!(
            respuesta["datos"]["campos"]["razon_social"],
            "EMPRESA DE PRUEBA"
        );
        assert_eq!(
            consultar_json(&dir, "0999999999001").unwrap()["estado"],
            "no_encontrado"
        );
        let consulta = buscar(&dir, "1790000000001").unwrap();
        assert_eq!(consulta.provincias, 1);
        let ficha = consulta.ficha.unwrap();
        assert_eq!(ficha.fuente, "Guayas");
        assert_eq!(ficha.datos["nombre_comercial"], "PRUEBA COMERCIAL");
        let formulario = ficha.formulario("1790000000001");
        assert_eq!(formulario["campos"]["razon_social"], "EMPRESA DE PRUEBA");
        assert_eq!(formulario["ubicacion"], "GUAYAS / GUAYAQUIL / CENTRO");
        assert!(formulario["campos"].get("direccion").is_none());
        assert_eq!(
            buscar(&dir, "0912345678001").unwrap().ficha.unwrap().datos["nombre_comercial"],
            "TIENDA"
        );
        assert!(buscar(&dir, "9999999999999").unwrap().ficha.is_none());
        fs::write(&origen, b"archivo invalido").unwrap();
        assert!(cargar(&dir, "Guayas", &origen).is_err());
        assert!(buscar(&dir, "1790000000001").unwrap().ficha.is_some());
        fs::write(&origen, b"NUMERO_RUC|RAZON_SOCIAL|DIRECCION_COMPLETA\r\n1790000000001|COMPA\xd1IA NUEVA|CALLE DE PRUEBA\r\n").unwrap();
        assert_eq!(cargar(&dir, "Guayas", &origen).unwrap(), (1, 0));
        assert!(buscar(&dir, "0912345678001").unwrap().ficha.is_none());
        let ficha = buscar(&dir, "1790000000001").unwrap().ficha.unwrap();
        assert_eq!(ficha.datos["razon_social"], "COMPAÑIA NUEVA");
        assert_eq!(
            ficha.formulario("1790000000001")["campos"]["direccion"],
            "CALLE DE PRUEBA"
        );
        use base64::{Engine, engine::general_purpose::STANDARD};
        let zip = STANDARD.decode("UEsDBBQAAAAIAMFFk13pHp+JYwAAAHIAAAASAAAAU1JJX1JVQ19HdWF5YXMudHh0HYs7DoMwDEB3TsERArR8RicYyRLYyHEqlSUX8eFLWd+Hy4EqVUtyhUu4ZkkEu2M2WKUmYVOK5Yts6CxHVKwbsEEmuO09//MmLF0/vN7jNIfQ+akFI7QXnQ7J6CNuhLw+pPkBUEsBAhQAFAAAAAgAwUWTXeken4ljAAAAcgAAABIAAAAAAAAAAAAAAIABAAAAAFNSSV9SVUNfR3VheWFzLnR4dFBLBQYAAAAAAQABAEAAAACTAAAAAAA=").unwrap();
        fs::write(&origen, zip).unwrap();
        assert_eq!(cargar(&dir, "Guayas", &origen).unwrap(), (1, 0));
        assert_eq!(
            buscar(&dir, "0912345678001").unwrap().ficha.unwrap().datos["razon_social"],
            "PRUEBA ZIP"
        );
        fs::remove_file(indice(&dir, "Guayas")).unwrap();
        fs::remove_file(origen).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
