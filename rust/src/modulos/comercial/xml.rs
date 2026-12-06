pub(in crate::modulos) struct Nodo<'a> {
    nombre: &'a str,
    pub texto: String,
    pub hijos: Vec<Nodo<'a>>,
}

impl<'a> Nodo<'a> {
    pub fn nombre(&self) -> &str {
        self.nombre.rsplit(':').next().unwrap()
    }

    pub fn hijo(&self, nombre: &str) -> Option<&Self> {
        self.hijos.iter().find(|nodo| nodo.nombre() == nombre)
    }

    pub fn valor(&self, nombre: &str) -> &str {
        self.hijo(nombre).map_or("", |nodo| nodo.texto.trim())
    }
}

pub(in crate::modulos) fn leer(xml: &str) -> Result<Nodo<'_>, &'static str> {
    if xml.len() > 1_048_576 || !xml.chars().all(caracter_xml) {
        return Err("El XML supera 1 MB o contiene caracteres inválidos.");
    }
    let mut lector = Lector {
        resto: xml.trim_start_matches('\u{feff}'),
        elementos: 0,
    };
    lector.entre_elementos()?;
    let raiz = lector.nodo(0)?;
    lector.entre_elementos()?;
    if !lector.resto.is_empty() {
        return Err("El archivo debe contener un solo documento XML.");
    }
    Ok(raiz)
}

struct Lector<'a> {
    resto: &'a str,
    elementos: usize,
}

const FORMATO: &str = "El XML contiene etiquetas incompletas o mal formadas.";

impl<'a> Lector<'a> {
    fn consumir(&mut self, prefijo: &str) -> bool {
        if let Some(resto) = self.resto.strip_prefix(prefijo) {
            self.resto = resto;
            true
        } else {
            false
        }
    }

    fn hasta(&mut self, fin: &str) -> Result<&'a str, &'static str> {
        let (contenido, resto) = self.resto.split_once(fin).ok_or(FORMATO)?;
        self.resto = resto;
        Ok(contenido)
    }

    fn comentario(&mut self) -> Result<(), &'static str> {
        let texto = self.hasta("-->")?;
        if texto.contains("--") || texto.ends_with('-') {
            return Err(FORMATO);
        }
        Ok(())
    }

    fn entre_elementos(&mut self) -> Result<(), &'static str> {
        loop {
            self.resto = self.resto.trim_start_matches(espacio);
            if self.consumir("<!--") {
                self.comentario()?;
            } else if self.consumir("<?") {
                self.hasta("?>")?;
            } else {
                return Ok(());
            }
        }
    }

    fn nombre(&mut self) -> Result<&'a str, &'static str> {
        let es_inicio = |c: u8| c.is_ascii_alphabetic() || c == b'_';
        if !self.resto.as_bytes().first().is_some_and(|c| es_inicio(*c)) {
            return Err(FORMATO);
        }
        let fin = self
            .resto
            .bytes()
            .take_while(|c| es_inicio(*c) || c.is_ascii_digit() || b"-.:".contains(c))
            .count();
        let (nombre, resto) = self.resto.split_at(fin);
        self.resto = resto;
        if let Some((_, local)) = nombre.split_once(':') {
            if !local.as_bytes().first().is_some_and(|c| es_inicio(*c)) || local.contains(':') {
                return Err(FORMATO);
            }
        }
        Ok(nombre)
    }

    fn nodo(&mut self, nivel: usize) -> Result<Nodo<'a>, &'static str> {
        if nivel >= 48 || self.elementos >= 35_000 {
            return Err("El XML supera el límite de profundidad o elementos.");
        }
        if self.resto.starts_with("<!") || !self.consumir("<") {
            return Err("El XML no admite DTD ni declaraciones de entidades.");
        }
        self.elementos += 1;
        let nombre = self.nombre()?;
        let mut nodo = Nodo {
            nombre,
            texto: String::new(),
            hijos: Vec::new(),
        };
        let mut atributos = std::collections::BTreeSet::new();
        loop {
            let anterior = self.resto.len();
            self.resto = self.resto.trim_start_matches(espacio);
            if self.consumir("/>") {
                return Ok(nodo);
            }
            if self.consumir(">") {
                break;
            }
            if anterior == self.resto.len()
                || !atributos.insert(self.nombre()?)
                || atributos.len() > 128
            {
                return Err(FORMATO);
            }
            self.resto = self.resto.trim_start_matches(espacio);
            if !self.consumir("=") {
                return Err(FORMATO);
            }
            self.resto = self.resto.trim_start_matches(espacio);
            let comilla = if self.consumir("\"") {
                "\""
            } else if self.consumir("'") {
                "'"
            } else {
                return Err(FORMATO);
            };
            let atributo = self.hasta(comilla)?;
            if atributo.contains('<') {
                return Err(FORMATO);
            }
            if atributo.contains('&') {
                decodificar(atributo, &mut String::new())?;
            }
        }
        loop {
            if self.consumir("</") {
                let cierre = self.nombre()?;
                self.resto = self.resto.trim_start_matches(espacio);
                if cierre != nombre || !self.consumir(">") {
                    return Err(FORMATO);
                }
                return Ok(nodo);
            }
            if self.consumir("<![CDATA[") {
                nodo.texto.push_str(self.hasta("]]>")?);
            } else if self.consumir("<!--") {
                self.comentario()?;
            } else if self.consumir("<?") {
                self.hasta("?>")?;
            } else if self.resto.starts_with('<') {
                nodo.hijos.push(self.nodo(nivel + 1)?);
            } else {
                let fin = self.resto.find('<').ok_or(FORMATO)?;
                let (contenido, resto) = self.resto.split_at(fin);
                if contenido.contains("]]>") {
                    return Err(FORMATO);
                }
                decodificar(contenido, &mut nodo.texto)?;
                self.resto = resto;
            }
        }
    }
}

fn espacio(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn caracter_xml(c: char) -> bool {
    matches!(c, '\t' | '\r' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn decodificar(mut texto: &str, resultado: &mut String) -> Result<(), &'static str> {
    const ENTIDAD: &str = "El XML tiene una entidad inválida.";
    while let Some((previo, entidad)) = texto.split_once('&') {
        resultado.push_str(previo);
        let (codigo, resto) = entidad.split_once(';').ok_or(ENTIDAD)?;
        let caracter = match codigo {
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            "lt" => '<',
            "gt" => '>',
            _ => {
                let (base, digitos) = if let Some(hex) = codigo.strip_prefix("#x") {
                    (16, hex)
                } else if let Some(decimal) = codigo.strip_prefix('#') {
                    (10, decimal)
                } else {
                    return Err(ENTIDAD);
                };
                if !digitos.bytes().all(|b| (b as char).is_digit(base)) {
                    return Err(ENTIDAD);
                }
                u32::from_str_radix(digitos, base)
                    .ok()
                    .and_then(char::from_u32)
                    .filter(|c| caracter_xml(*c))
                    .ok_or(ENTIDAD)?
            }
        };
        resultado.push(caracter);
        texto = resto;
    }
    resultado.push_str(texto);
    Ok(())
}
