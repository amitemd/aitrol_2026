use std::collections::HashMap;

use miniz_oxide::inflate::decompress_to_vec_with_limit;

pub type Fila = HashMap<String, String>;
pub(super) const FILAS_PRODUCTOS: usize = 20_000;
pub(super) const FILAS_PERSONAS: usize = 1_048_575;
const XML_PRODUCTOS: usize = 48 * 1024 * 1024;
const XML_PERSONAS: usize = 512 * 1024 * 1024;
const CADENAS_PRODUCTOS: usize = 300_000;
const LIMITE_LIBRO: &str = "El libro Excel supera el límite de procesamiento.";
const LIMITE_FILAS: &str = "El archivo supera el límite de filas.";
const INVALIDO: &str = "El archivo Excel está dañado o usa un formato no compatible.";

/// Lee la primera hoja que contiene los encabezados de una plantilla de carga.
pub(super) fn leer_plantilla(bytes: &[u8], excel: bool, requeridas: &[&str], limite: usize) -> Result<Vec<Fila>, &'static str> {
    let detectar = |fila: &[String]| {
        let columnas: Vec<_> = fila.iter().map(|texto| super::iva::columna(normalizar(texto))).collect();
        requeridas.iter().all(|clave| columnas.iter().any(|c| c == clave)).then_some(columnas)
    };
    let obtener = |filas: Vec<Vec<String>>| -> Result<Option<Vec<Fila>>, &'static str> {
        let Some((indice, columnas)) = filas.iter().take(30).enumerate().find_map(|(i,f)| detectar(f).map(|c|(i,c))) else { return Ok(None); };
        let mut presupuesto = XML_PRODUCTOS;
        let mut datos = Vec::new();
        for fila in filas.into_iter().skip(indice+1) {
            if let Some(fila) = registro(fila,&columnas,&mut presupuesto)? {
                if datos.len() >= limite { return Err(LIMITE_FILAS); }
                datos.push(fila);
            }
        }
        Ok(Some(datos))
    };
    if !excel {
        return obtener(csv(bytes,';')?)?.ok_or("El archivo no contiene los encabezados requeridos de la plantilla.");
    }
    let libro = Libro::abrir(bytes)?;
    let compartidos = libro.entradas.iter().find(|(nombre,_)| *nombre=="xl/sharedStrings.xml")
        .map(|(_,entrada)| libro.xml(*entrada,XML_PRODUCTOS).and_then(|xml|cadenas(&xml, XML_PRODUCTOS, Some(CADENAS_PRODUCTOS)))).transpose()?.unwrap_or_default();
    let mut presupuesto=XML_PRODUCTOS;
    for &(nombre,entrada) in &libro.entradas {
        if !nombre.starts_with("xl/worksheets/") || !nombre.ends_with(".xml") || nombre["xl/worksheets/".len()..].contains('/') { continue; }
        presupuesto=presupuesto.checked_sub(entrada.descomprimido).ok_or(LIMITE_LIBRO)?;
        let xml=libro.xml(entrada,XML_PRODUCTOS)?;
        let mut filas=Vec::new();
        hoja(&xml,&compartidos,limite+30,XML_PRODUCTOS,|_,fila|{ filas.push(fila); Ok(()) })?;
        if let Some(datos)=obtener(filas)? { return Ok(datos); }
    }
    Err("El libro no contiene los encabezados requeridos de la plantilla.")
}

pub fn leer(bytes: &[u8], excel: bool, personas: bool) -> Result<Vec<Fila>, &'static str> {
    if !excel {
        return encabezados(csv(bytes, ';')?, personas)
            .ok_or("Se requieren las columnas Código, Nombre y Unidad.");
    }
    if personas {
        let libro = LibroPersonas::abrir(bytes)?;
        let mut filas = Vec::new();
        libro.recorrer(|fila| { filas.push(fila); Ok(()) })?;
        return Ok(filas);
    }
    let zip = Libro::abrir(bytes)?;
    if !zip
        .entradas
        .iter()
        .any(|(nombre, _)| *nombre == "xl/workbook.xml")
    {
        return Err(INVALIDO);
    }
    let mut presupuesto = XML_PRODUCTOS;
    let compartidos = zip
        .entradas
        .iter()
        .find(|(nombre, _)| *nombre == "xl/sharedStrings.xml")
        .map(|(_, entrada)| zip.xml(*entrada, XML_PRODUCTOS)
            .and_then(|xml| cadenas(&xml, XML_PRODUCTOS, Some(CADENAS_PRODUCTOS))))
        .transpose()?
        .unwrap_or_default();
    for &(nombre, entrada) in &zip.entradas {
        if nombre.starts_with("xl/worksheets/")
            && nombre.ends_with(".xml")
            && !nombre["xl/worksheets/".len()..].contains('/')
        {
            presupuesto = presupuesto
                .checked_sub(entrada.descomprimido)
                .ok_or(LIMITE_LIBRO)?;
            let datos = zip.xml(entrada, XML_PRODUCTOS)?;
            if let Some(registros) =
                leer_hoja(&datos, &compartidos, false, FILAS_PRODUCTOS, XML_PRODUCTOS)?
            {
                return Ok(registros);
            }
        }
    }
    Err("Se requieren las columnas Código, Nombre y Unidad.")
}

pub(super) struct LibroPersonas {
    hoja: String,
    compartidos: CadenasCompartidas,
    pub(super) total: usize,
}

impl LibroPersonas {
    pub(super) fn abrir(bytes: &[u8]) -> Result<Self, &'static str> {
        let zip = Libro::abrir(bytes)?;
        if !zip.entradas.iter().any(|(nombre, _)| *nombre == "xl/workbook.xml") {
            return Err(INVALIDO);
        }
        let mut presupuesto = XML_PERSONAS;
        let compartidos = zip.entradas.iter()
            .find(|(nombre, _)| *nombre == "xl/sharedStrings.xml")
            .map(|(_, entrada)| {
                presupuesto = presupuesto.checked_sub(entrada.descomprimido).ok_or(LIMITE_LIBRO)?;
                zip.xml(*entrada, XML_PERSONAS).and_then(|xml| cadenas(&xml, XML_PERSONAS, None))
            })
            .transpose()?
            .unwrap_or_default();
        for &(nombre, entrada) in &zip.entradas {
            if !nombre.starts_with("xl/worksheets/")
                || !nombre.ends_with(".xml")
                || nombre["xl/worksheets/".len()..].contains('/') {
                continue;
            }
            presupuesto = presupuesto.checked_sub(entrada.descomprimido).ok_or(LIMITE_LIBRO)?;
            let hoja = zip.xml(entrada, XML_PERSONAS)?;
            if let Some(total) = recorrer_personas(&hoja, &compartidos, |_| Ok(()))? {
                return Ok(Self { hoja, compartidos, total });
            }
        }
        Err("Se requieren las columnas Identificación y Nombres.")
    }

    pub(super) fn recorrer(&self, recibir: impl FnMut(Fila) -> Result<(), &'static str>) -> Result<(), &'static str> {
        if recorrer_personas(&self.hoja, &self.compartidos, recibir)? != Some(self.total) {
            return Err("El contenido del Excel no coincide con las filas detectadas.");
        }
        Ok(())
    }
}

fn recorrer_personas(
    datos: &str,
    compartidos: &CadenasCompartidas,
    mut recibir: impl FnMut(Fila) -> Result<(), &'static str>,
) -> Result<Option<usize>, &'static str> {
    let mut columnas: Option<Vec<String>> = None;
    let mut total = 0;
    hoja(datos, compartidos, FILAS_PERSONAS, XML_PERSONAS, |numero, fila| {
        if let Some(columnas) = &columnas {
            // Cada fila tiene un límite de memoria propio; los lotes se liberan después de guardarlos.
            let mut presupuesto = XML_PERSONAS;
            if let Some(registro) = registro(fila, columnas, &mut presupuesto)? {
                if total == FILAS_PERSONAS {
                    return Err(LIMITE_FILAS);
                }
                recibir(registro)?;
                total += 1;
            }
        } else if numero <= 30 {
            columnas = leer_columnas(&fila, true);
        }
        Ok(())
    })?;
    Ok(columnas.map(|_| total))
}

fn leer_hoja(
    datos: &str,
    compartidos: &CadenasCompartidas,
    personas: bool,
    limite_filas: usize,
    limite_xml: usize,
) -> Result<Option<Vec<Fila>>, &'static str> {
    let mut columnas: Option<Vec<String>> = None;
    let mut registros = Vec::new();
    let limite_decodificado = if personas { limite_xml } else { usize::MAX };
    let mut presupuesto_registros = limite_decodificado;
    hoja(
        datos,
        compartidos,
        limite_filas,
        limite_decodificado,
        |numero, fila| {
            if let Some(columnas) = &columnas {
                if let Some(fila) = registro(fila, columnas, &mut presupuesto_registros)? {
                    if registros.len() == limite_filas {
                        return Err(LIMITE_FILAS);
                    }
                    registros.push(fila);
                }
            } else if numero <= 30 {
                columnas = leer_columnas(&fila, personas);
            }
            Ok(())
        },
    )?;
    Ok(columnas.map(|_| registros))
}

fn encabezados(filas: Vec<Vec<String>>, personas: bool) -> Option<Vec<Fila>> {
    let (indice, columnas) = filas
        .iter()
        .take(30)
        .enumerate()
        .find_map(|(i, fila)| leer_columnas(fila, personas).map(|columnas| (i, columnas)))?;
    let mut presupuesto = usize::MAX;
    filas
        .into_iter()
        .skip(indice + 1)
        .filter_map(|fila| registro(fila, &columnas, &mut presupuesto).transpose())
        .collect::<Result<_, _>>()
        .ok()
}

fn leer_columnas(fila: &[String], personas: bool) -> Option<Vec<String>> {
    let crudas: Vec<_> = fila.iter().map(|s| normalizar(s)).collect();
    let formato_legacy = [
        "id",
        "nombre1",
        "nombre2",
        "apellido1",
        "apellido2",
        "telefono1",
        "telefono2",
        "telefono3",
    ]
    .iter()
    .all(|clave| crudas.iter().any(|s| s == clave));
    let columnas: Vec<_> = crudas
        .into_iter()
        .map(|nombre| match nombre.as_str() {
            "codigo_de_barras" | "codigo_barra" => "codigo_barras".into(),
            "unidad_de_medida" | "medida" => "unidad".into(),
            "tipo_de_producto" | "producto" => "tipo_producto".into(),
            "precio_de_venta" => "precio_venta".into(),
            "existencia_inicial" | "cantidad" => "cantidad_inicial".into(),
            "costo_unitario" | "costo_inicial" | "precio_compra" => "costo_unitario_inicial".into(),
            "fecha_de_vencimiento"
            | "fecha_expiracion"
            | "fecha_de_expiracion"
            | "vencimiento"
            | "expiracion" => "fecha_vencimiento".into(),
            "codigo_esterno" if !personas => "codigo_externo".into(),
            "id_de_producto_externo" | "id_codigo_externo" if !personas => {
                "id_producto_externo".into()
            }
            "origen_externo" if !personas => "sistema_externo".into(),
            "qr" if !personas => "codigo_qr".into(),
            "cedula"
            | "ruc"
            | "pasaporte"
            | "cedula_ruc"
            | "cedula_o_ruc"
            | "numero_documento"
            | "numero_de_documento"
            | "numero_identificacion"
            | "numero_de_identificacion"
            | "documento"
            | "ci"
            | "dni"
            | "cedula_paciente" => "identificacion".into(),
            "id" if personas && formato_legacy => "identificacion".into(),
            "nombres"
            | "nombre_completo"
            | "nombres_completos"
            | "nombres_y_apellidos"
            | "nombres_persona"
            | "nombre_paciente"
            | "paciente" => "nombre".into(),
            "apellidos" | "apellidos_persona" | "apellidos_paciente" => "apellido".into(),
            "tipo_identificacion"
            | "tipo_documento"
            | "tipo_de_identificacion"
            | "id_tipo_identificacion" => "tipo".into(),
            "nombre1" | "nombre_1" => "primer_nombre".into(),
            "nombre2" | "nombre_2" => "segundo_nombre".into(),
            "apellido1" | "apellido_1" => "primer_apellido".into(),
            "apellido2" | "apellido_2" => "segundo_apellido".into(),
            "telefono1" | "telefono_fijo" => "telefono".into(),
            "telefono2" | "telefono_movil" | "movil" => "celular".into(),
            "correo" | "correo_electronico" | "e_mail" => "email".into(),
            "domicilio" => "direccion".into(),
            "fecha_de_nacimiento" | "fechanacimiento" | "f_nacimiento" => "fecha_nacimiento".into(),
            _ if !personas => super::iva::columna(nombre),
            _ => nombre,
        })
        .collect();
    let tiene = |clave| columnas.iter().any(|s| s == clave);
    let valida = if personas {
        tiene("identificacion") && (tiene("nombre") || tiene("primer_nombre"))
    } else {
        tiene("codigo") && tiene("nombre") && tiene("unidad")
    };
    valida.then_some(columnas)
}

fn registro(
    fila: Vec<String>,
    columnas: &[String],
    presupuesto: &mut usize,
) -> Result<Option<Fila>, &'static str> {
    if !fila.iter().any(|valor| !valor.trim().is_empty()) {
        return Ok(None);
    }
    // Los nombres de columna y los valores compartidos se copian para cada registro.
    let mut registro = Fila::new();
    for (nombre, valor) in columnas.iter().zip(fila) {
        let texto = valor.trim();
        if !nombre.is_empty() && !texto.is_empty() {
            *presupuesto = presupuesto
                .checked_sub(nombre.len().saturating_add(texto.len()).saturating_add(64))
                .ok_or(LIMITE_LIBRO)?;
            let valor = if texto.len() == valor.len() {
                valor
            } else {
                texto.to_owned()
            };
            registro.insert(nombre.clone(), valor);
        }
    }
    Ok(Some(registro))
}

pub fn normalizar(valor: &str) -> String {
    let ascii: String = valor
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            _ => c,
        })
        .collect();
    ascii
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

pub(crate) fn csv(bytes: &[u8], separador: char) -> Result<Vec<Vec<String>>, &'static str> {
    let texto = std::str::from_utf8(bytes)
        .map_err(|_| "El CSV debe estar en UTF-8.")?
        .trim_start_matches('\u{feff}');
    let mut filas = Vec::new();
    let mut fila = Vec::new();
    let mut valor = String::new();
    let mut citado = false;
    let mut cerrado = false;
    let mut caracteres = texto.chars().peekable();
    while let Some(c) = caracteres.next() {
        if citado {
            if c == '"' {
                if caracteres.next_if_eq(&'"').is_some() {
                    valor.push('"');
                } else {
                    citado = false;
                    cerrado = true;
                }
            } else {
                valor.push(c);
            }
        } else {
            match c {
                '"' if valor.is_empty() && !cerrado => citado = true,
                _ if c == separador || matches!(c, '\r' | '\n') => {
                    fila.push(std::mem::take(&mut valor));
                    cerrado = false;
                    if c != separador {
                        if c == '\r' {
                            caracteres.next_if_eq(&'\n');
                        }
                        filas.push(std::mem::take(&mut fila));
                    }
                }
                '"' => return Err("Hay comillas inválidas en el CSV."),
                _ if cerrado => return Err("Hay datos después de cerrar un campo entre comillas."),
                _ => valor.push(c),
            }
        }
        if fila.len() > 256 || filas.len() > FILAS_PRODUCTOS + 30 {
            return Err("El archivo supera el límite de filas o columnas.");
        }
    }
    if citado {
        return Err("Falta cerrar un campo entre comillas.");
    }
    if !fila.is_empty() || !valor.is_empty() {
        fila.push(valor);
        filas.push(fila);
    }
    Ok(filas)
}

#[derive(Clone, Copy)]
struct Entrada {
    inicio: usize,
    comprimido: usize,
    descomprimido: usize,
    metodo: u16,
}

struct Libro<'a> {
    datos: &'a [u8],
    entradas: Vec<(&'a str, Entrada)>,
}

fn u16_en(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_en(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

impl<'a> Libro<'a> {
    fn abrir(datos: &'a [u8]) -> Result<Self, &'static str> {
        Self::abrir_con_nombres(datos, false)
    }

    fn abrir_con_nombres(datos: &'a [u8], tabulares: bool) -> Result<Self, &'static str> {
        let abrir = || -> Option<Self> {
            let ultimo = datos.len().checked_sub(22)?;
            let fin = (datos.len().saturating_sub(65_557)..=ultimo)
                .rev()
                .find(|&i| {
                    datos.get(i..i + 4) == Some(b"PK\x05\x06")
                        && u16_en(datos, i + 20)
                            .is_some_and(|l| i + 22 + usize::from(l) == datos.len())
                })?;
            if u32_en(datos, fin + 4)? != 0 {
                return None;
            }
            let cantidad = u16_en(datos, fin + 10)?;
            if cantidad > 512 || cantidad != u16_en(datos, fin + 8)? {
                return None;
            }
            let mut pos = u32_en(datos, fin + 16)?;
            if pos.checked_add(u32_en(datos, fin + 12)?)? != fin {
                return None;
            }
            let mut entradas = Vec::new();
            for _ in 0..cantidad {
                if datos.get(pos..pos + 4)? != b"PK\x01\x02" || u16_en(datos, pos + 8)? & 1 != 0 {
                    return None;
                }
                let largo = usize::from(u16_en(datos, pos + 28)?);
                let nombre_bytes = datos.get(pos + 46..pos + 46 + largo)?;
                let nombre = match std::str::from_utf8(nombre_bytes) {
                    Ok(nombre) => nombre,
                    // Los catastros antiguos pueden llevar nombres ZIP en CP437.
                    Err(_) if tabulares => std::str::from_utf8(nombre_bytes.get(largo.checked_sub(4)?..)?).unwrap_or(""),
                    Err(_) => return None,
                };
                let entrada = Entrada {
                    inicio: u32_en(datos, pos + 42)?,
                    comprimido: u32_en(datos, pos + 20)?,
                    descomprimido: u32_en(datos, pos + 24)?,
                    metodo: u16_en(datos, pos + 10)?,
                };
                entradas.push((nombre, entrada));
                pos += 46
                    + largo
                    + usize::from(u16_en(datos, pos + 30)?)
                    + usize::from(u16_en(datos, pos + 32)?);
                if pos > fin {
                    return None;
                }
            }
            Some(Self { datos, entradas })
        };
        abrir().ok_or(INVALIDO)
    }

    fn xml(&self, e: Entrada, limite: usize) -> Result<String, &'static str> {
        String::from_utf8(self.descomprimir(e, limite)?).map_err(|_| INVALIDO)
    }

    fn descomprimir(&self, e: Entrada, limite: usize) -> Result<Vec<u8>, &'static str> {
        if e.descomprimido > limite || self.datos.get(e.inicio..e.inicio + 4) != Some(b"PK\x03\x04")
        {
            return Err(INVALIDO);
        }
        let inicio = e.inicio
            + 30
            + usize::from(u16_en(self.datos, e.inicio + 26).ok_or(INVALIDO)?)
            + usize::from(u16_en(self.datos, e.inicio + 28).ok_or(INVALIDO)?);
        let bytes = self
            .datos
            .get(inicio..inicio + e.comprimido)
            .ok_or(INVALIDO)?;
        let xml = match e.metodo {
            0 => bytes.to_vec(),
            8 => decompress_to_vec_with_limit(bytes, e.descomprimido).map_err(|_| INVALIDO)?,
            _ => return Err(INVALIDO),
        };
        if xml.len() != e.descomprimido {
            return Err(INVALIDO);
        }
        Ok(xml)
    }
}

/// Lee los archivos tabulares del ZIP sin extraer nombres o rutas al disco.
pub(crate) fn tabulares_zip(
    datos: &[u8],
    limite: usize,
    mut procesar: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let invalido = |mensaje: &'static str| std::io::Error::new(std::io::ErrorKind::InvalidData, mensaje);
    let zip = Libro::abrir_con_nombres(datos, true).map_err(invalido)?;
    let mut restante = limite;
    let mut encontrados = 0;
    for (nombre, entrada) in &zip.entradas {
        let nombre = nombre.to_ascii_lowercase();
        if !nombre.ends_with(".txt") && !nombre.ends_with(".csv") {
            continue;
        }
        let contenido = zip.descomprimir(*entrada, restante).map_err(invalido)?;
        restante -= contenido.len();
        procesar(&contenido)?;
        encontrados += 1;
    }
    if encontrados == 0 {
        return Err(invalido("El ZIP no contiene archivos CSV o TXT."));
    }
    Ok(())
}

pub(crate) fn archivos_zip<const N: usize>(
    datos: &[u8],
    nombres: [&str; N],
    limite: usize,
) -> Result<[Vec<u8>; N], &'static str> {
    let zip = Libro::abrir(datos).map_err(|_| "El archivo ZIP no es válido.")?;
    let mut restante = limite;
    let mut archivos = Vec::with_capacity(N);
    for buscado in nombres {
        let mut entradas = zip.entradas.iter().filter(|(nombre, _)| {
            nombre
                .rsplit('/')
                .next()
                .is_some_and(|nombre| nombre.eq_ignore_ascii_case(buscado))
        });
        let (_, entrada) = entradas
            .next()
            .ok_or("Falta un archivo requerido en el ZIP.")?;
        if entradas.next().is_some() {
            return Err("El ZIP contiene archivos requeridos duplicados.");
        }
        let contenido = zip
            .descomprimir(*entrada, restante)
            .map_err(|_| "El ZIP está dañado o supera el límite de procesamiento.")?;
        restante -= contenido.len();
        archivos.push(contenido);
    }
    archivos
        .try_into()
        .map_err(|_| "No se pudieron recuperar los archivos del ZIP.")
}

enum Nodo<'a> {
    Inicio(&'a str, &'a str),
    Fin(&'a str),
    Texto(&'a str),
}

fn xml(
    mut resto: &str,
    mut ver: impl FnMut(Nodo<'_>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    while !resto.is_empty() {
        let Some((texto, etiqueta)) = resto.split_once('<') else {
            break;
        };
        if !texto.is_empty() {
            ver(Nodo::Texto(texto))?;
        }
        if let Some(comentario) = etiqueta.strip_prefix("!--") {
            resto = comentario.split_once("-->").ok_or(INVALIDO)?.1;
            continue;
        }
        let (etiqueta, siguiente) = etiqueta.split_once('>').ok_or(INVALIDO)?;
        resto = siguiente;
        if etiqueta.starts_with('?') {
            continue;
        }
        if etiqueta.starts_with('!') {
            return Err(INVALIDO);
        }
        if let Some(fin) = etiqueta.strip_prefix('/') {
            ver(Nodo::Fin(fin.trim().rsplit(':').next().ok_or(INVALIDO)?))?;
        } else {
            let vacio = etiqueta.ends_with('/');
            let etiqueta = etiqueta.trim_end_matches('/').trim();
            let corte = etiqueta.find(char::is_whitespace).unwrap_or(etiqueta.len());
            let nombre = etiqueta[..corte].rsplit(':').next().ok_or(INVALIDO)?;
            ver(Nodo::Inicio(nombre, &etiqueta[corte..]))?;
            if vacio {
                ver(Nodo::Fin(nombre))?;
            }
        }
    }
    Ok(())
}

fn atributo<'a>(mut texto: &'a str, clave: &str) -> Option<&'a str> {
    while !texto.trim().is_empty() {
        let (nombre, valor) = texto.trim_start().split_once('=')?;
        let valor = valor.trim_start();
        let comilla = valor.chars().next()?;
        if !matches!(comilla, '\'' | '"') {
            return None;
        }
        let (valor, resto) = valor[1..].split_once(comilla)?;
        if nombre.trim() == clave {
            return Some(valor);
        }
        texto = resto;
    }
    None
}

fn entidades(texto: &str, salida: &mut String) -> Result<(), &'static str> {
    let mut resto = texto;
    while let Some((antes, entidad)) = resto.split_once('&') {
        salida.push_str(antes);
        let (entidad, despues) = entidad.split_once(';').ok_or(INVALIDO)?;
        let valor = match entidad {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let numero = if let Some(hex) = entidad.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16)
                } else {
                    entidad.strip_prefix('#').ok_or(INVALIDO)?.parse()
                };
                char::from_u32(numero.map_err(|_| INVALIDO)?)
                    .filter(|c| *c != '\0')
                    .ok_or(INVALIDO)?
            }
        };
        salida.push(valor);
        resto = despues;
    }
    salida.push_str(resto);
    Ok(())
}

#[derive(Default)]
struct CadenasCompartidas {
    texto: String,
    finales: Vec<u32>,
}

impl CadenasCompartidas {
    fn get(&self, indice: usize) -> Option<&str> {
        let fin = *self.finales.get(indice)? as usize;
        let inicio = if indice == 0 { 0 } else { self.finales[indice - 1] as usize };
        self.texto.get(inicio..fin)
    }
}

fn cadenas(datos: &str, limite_bytes: usize, limite_cadenas: Option<usize>) -> Result<CadenasCompartidas, &'static str> {
    let mut cadenas = CadenasCompartidas::default();
    let mut leer = false;
    let mut fonetica = false;
    xml(datos, |nodo| {
        match nodo {
            Nodo::Inicio("rPh", _) => fonetica = true,
            Nodo::Fin("rPh") => fonetica = false,
            Nodo::Inicio("t", _) if !fonetica => leer = true,
            Nodo::Fin("t") => leer = false,
            Nodo::Texto(s) if leer => entidades(s, &mut cadenas.texto)?,
            Nodo::Fin("si") => {
                if limite_cadenas.is_some_and(|limite| cadenas.finales.len() >= limite) {
                    return Err("El libro contiene demasiadas cadenas.");
                }
                let bytes_indice = (cadenas.finales.len() + 1).saturating_mul(std::mem::size_of::<u32>());
                if cadenas.texto.len().saturating_add(bytes_indice) > limite_bytes {
                    return Err(LIMITE_LIBRO);
                }
                cadenas.finales.push(u32::try_from(cadenas.texto.len()).map_err(|_| LIMITE_LIBRO)?);
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(cadenas)
}

fn hoja(
    datos: &str,
    cadenas: &CadenasCompartidas,
    limite_filas: usize,
    limite_decodificado: usize,
    mut recibir: impl FnMut(usize, Vec<String>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let mut filas = 0;
    let mut bytes_fila = 0_usize;
    let mut fila = Vec::new();
    let mut tipo = String::new();
    let mut valor = String::new();
    let mut columna = 0;
    let mut leer = false;
    let mut dentro = false;
    xml(datos, |nodo| {
        match nodo {
            Nodo::Inicio("row", _) => dentro = true,
            Nodo::Inicio("c", attrs) if dentro => {
                columna = atributo(attrs, "r")
                    .and_then(|r| {
                        let n = r
                            .bytes()
                            .take_while(u8::is_ascii_uppercase)
                            .try_fold(0_usize, |n, b| {
                                n.checked_mul(26)?.checked_add(usize::from(b - b'A' + 1))
                            })?;
                        n.checked_sub(1)
                    })
                    .unwrap_or(fila.len());
                tipo.clear();
                tipo.push_str(atributo(attrs, "t").unwrap_or(""));
                valor.clear();
            }
            Nodo::Inicio("t" | "v", _) if dentro => leer = true,
            Nodo::Fin("t" | "v") => leer = false,
            Nodo::Texto(s) if leer => entidades(s, &mut valor)?,
            Nodo::Fin("c") if dentro && columna < 256 => {
                if fila.len() <= columna {
                    fila.resize_with(columna + 1, String::new);
                }
                let texto = match tipo.as_str() {
                    "s" => cadenas
                        .get(valor.parse::<usize>().map_err(|_| INVALIDO)?)
                        .ok_or(INVALIDO)?,
                    "e" => "",
                    _ => &valor,
                };
                bytes_fila = bytes_fila.saturating_add(texto.len());
                if bytes_fila > limite_decodificado {
                    return Err(LIMITE_LIBRO);
                }
                fila[columna].clear();
                fila[columna].push_str(texto);
            }
            Nodo::Fin("row") => {
                dentro = false;
                filas += 1;
                if filas > limite_filas + 30 {
                    return Err(LIMITE_FILAS);
                }
                recibir(filas, std::mem::take(&mut fila))?;
                bytes_fila = 0;
            }
            _ => {}
        }
        Ok(())
    })
}

#[cfg(test)]
pub(super) fn libro_personas_prueba(identificacion: &str, filas: usize, relleno: usize) -> Vec<u8> {
    use crate::consola::zip_prueba;
    use std::fmt::Write as _;
    let mut textos = String::from("<sst>");
    for numero in 0..300_001 {
        write!(textos, "<si><t>Registro {numero}</t></si>").unwrap();
    }
    textos.push_str("<si><t>Persona de prueba compartida</t></si></sst>");
    let mut hoja = String::from("<worksheet><sheetData><row><c r='A1'><v>Identificación</v></c><c r='B1'><v>Nombres</v></c></row>");
    for numero in 2..filas + 2 {
        write!(hoja, "<row><c r='A{numero}' t='inlineStr'><is><t>{identificacion}</t></is></c><c r='B{numero}' t='s'><v>300001</v></c></row>").unwrap();
    }
    hoja.push_str("</sheetData></worksheet>");
    let mut partes = vec![
        zip_prueba("xl/workbook.xml", b"<workbook/>", true),
        zip_prueba("xl/sharedStrings.xml", textos.as_bytes(), true),
        zip_prueba("xl/worksheets/sheet1.xml", hoja.as_bytes(), true),
    ];
    if relleno > 0 {
        partes.push(zip_prueba("xl/media/prueba.bin", &vec![0; relleno], false));
    }
    let mut libro = Vec::new();
    let mut central = Vec::new();
    let cantidad = partes.len() as u16;
    for parte in partes {
        let fin = parte.len() - 22;
        let inicio = u32_en(&parte, fin + 16).unwrap();
        let mut entrada = parte[inicio..fin].to_vec();
        entrada[42..46].copy_from_slice(&(libro.len() as u32).to_le_bytes());
        libro.extend_from_slice(&parte[..inicio]);
        central.extend(entrada);
    }
    let inicio = libro.len() as u32;
    let largo = central.len() as u32;
    libro.extend(central);
    libro.extend(b"PK\x05\x06\0\0\0\0");
    libro.extend(cantidad.to_le_bytes());
    libro.extend(cantidad.to_le_bytes());
    libro.extend(largo.to_le_bytes());
    libro.extend(inicio.to_le_bytes());
    libro.extend([0, 0]);
    libro
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn usa_el_libro_original_y_lee_csv_citado() {
        let plantilla = super::super::PLANTILLA;
        assert!(leer(plantilla, true, false).is_ok());
        let filas = leer(
            "Código;Nombre;Unidad\r\nA1;\"Ejemplo; \"\"caja\"\"\";UND".as_bytes(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(filas[0]["nombre"], "Ejemplo; \"caja\"");
    }

    #[test]
    fn interpreta_celdas_compartidas_y_texto_de_personas() {
        let compartidas =
            cadenas("<sst><si><t>Identificación</t></si><si><t>Nombres</t></si></sst>", XML_PERSONAS, None).unwrap();
        let archivo = r#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
            <row><c r="A2" t="inlineStr"><is><t>0123456789</t></is></c>
            <c r="B2" t="inlineStr"><is><t>Ana &amp; María</t></is></c></row></sheetData></worksheet>"#;
        let filas = leer_hoja(archivo, &compartidas, true, FILAS_PERSONAS, XML_PERSONAS)
            .unwrap()
            .unwrap();
        assert_eq!(filas[0]["identificacion"], "0123456789");
        assert_eq!(filas[0]["nombre"], "Ana & María");
    }

    #[test]
    fn admite_mas_de_ciento_cincuenta_mil_personas_y_rechaza_el_exceso() {
        let fila = "<row><c><v>0123456789</v></c><c><v>Prueba</v></c></row>";
        let archivo = format!(
            "<worksheet><sheetData><row><c><v>Identificación</v></c><c><v>Nombres</v></c></row>{}</sheetData></worksheet>",
            fila.repeat(150_001),
        );
        let compartidas = CadenasCompartidas::default();
        let filas = leer_hoja(&archivo, &compartidas, true, FILAS_PERSONAS, XML_PERSONAS)
            .unwrap()
            .unwrap();
        assert_eq!(filas.len(), 150_001);
        assert_eq!(filas.last().unwrap()["identificacion"], "0123456789");
        assert_eq!(
            leer_hoja(&archivo, &compartidas, true, FILAS_PRODUCTOS, XML_PRODUCTOS),
            Err(LIMITE_FILAS),
        );
    }

    #[test]
    fn limita_la_expansion_de_los_valores_compartidos_al_formar_registros() {
        let archivo = "<worksheet><row><c><v>Identificación</v></c><c><v>Nombres</v></c></row><row><c t='s'><v>0</v></c><c t='s'><v>0</v></c></row></worksheet>";
        let compartidas = cadenas(&format!("<sst><si><t>{}</t></si></sst>", "x".repeat(64)), XML_PERSONAS, None).unwrap();
        assert_eq!(
            leer_hoja(archivo, &compartidas, true, FILAS_PERSONAS, 200),
            Err(LIMITE_LIBRO),
        );
    }

    #[test]
    fn lee_personas_con_mas_de_trescientas_mil_cadenas_compartidas() {
        let bytes = libro_personas_prueba("PRUEBA001", 2, 0);
        let libro = LibroPersonas::abrir(&bytes).unwrap();
        assert_eq!(libro.compartidos.finales.len(), 300_002);
        assert_eq!(libro.total, 2);
        let mut recibidas = 0;
        libro.recorrer(|fila| {
            assert_eq!(fila["identificacion"], "PRUEBA001");
            assert_eq!(fila["nombre"], "Persona de prueba compartida");
            recibidas += 1;
            Ok(())
        }).unwrap();
        assert_eq!(recibidas, 2);
        let texto = format!("<sst>{}</sst>", "<si><t>X</t></si>".repeat(300_001));
        assert!(cadenas(&texto, XML_PRODUCTOS, Some(CADENAS_PRODUCTOS)).is_err());
    }
}
