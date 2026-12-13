use aes::{
    Aes256,
    cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

const MAX_CONTENIDO: usize = 2 * 1024 * 1024;
type Autenticador = Hmac<Sha256>;

pub(crate) struct CifradoClinico {
    claves: Vec<[u8; 32]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CifradoInvalido;

impl CifradoClinico {
    pub(crate) fn nuevo(clave: &str, anteriores: &str) -> Result<Self, CifradoInvalido> {
        let claves = std::iter::once(clave)
            .chain(
                anteriores
                    .split(',')
                    .map(str::trim)
                    .filter(|valor| !valor.is_empty()),
            )
            .map(|valor| {
                let bytes = if let Some(encoded) = valor.strip_prefix("base64:") {
                    STANDARD.decode(encoded).map_err(|_| CifradoInvalido)?
                } else {
                    valor.as_bytes().to_vec()
                };
                bytes.try_into().map_err(|_| CifradoInvalido)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { claves })
    }

    pub(crate) fn abrir(&self, contenido: &str) -> Result<Value, CifradoInvalido> {
        let plano = self.descifrar(contenido, MAX_CONTENIDO)?;
        let mut lector = LectorPhp {
            datos: &plano,
            posicion: 0,
        };
        let valor = lector.valor(0)?;
        if lector.posicion != plano.len() {
            return Err(CifradoInvalido);
        }
        Ok(valor)
    }

    pub(super) fn descifrar(
        &self,
        contenido: &str,
        maximo: usize,
    ) -> Result<Vec<u8>, CifradoInvalido> {
        if contenido.len() > maximo {
            return Err(CifradoInvalido);
        }
        let datos: Value =
            serde_json::from_slice(&decodificar(contenido)?).map_err(|_| CifradoInvalido)?;
        let iv = datos["iv"].as_str().ok_or(CifradoInvalido)?;
        let valor = datos["value"].as_str().ok_or(CifradoInvalido)?;
        let firma = datos["mac"].as_str().ok_or(CifradoInvalido)?;
        if !datos["tag"].is_null() && datos["tag"].as_str() != Some("") {
            return Err(CifradoInvalido);
        }
        let firma = firma_hex(firma)?;
        let clave = self
            .claves
            .iter()
            .find(|clave| autenticar(clave, iv, valor).verify_slice(&firma).is_ok())
            .ok_or(CifradoInvalido)?;
        let iv: [u8; 16] = decodificar(iv)?.try_into().map_err(|_| CifradoInvalido)?;
        let mut bytes = decodificar(valor)?;
        let longitud = cbc::Decryptor::<Aes256>::new(clave.into(), (&iv).into())
            .decrypt_padded_mut::<Pkcs7>(&mut bytes)
            .map_err(|_| CifradoInvalido)?
            .len();
        bytes.truncate(longitud);
        Ok(bytes)
    }

    pub(super) fn sellar<'a>(
        &self,
        campos: impl ExactSizeIterator<Item = (&'a str, &'a Value)>,
    ) -> Result<String, CifradoInvalido> {
        let mut plano = format!("a:{}:{{", campos.len());
        for (campo, valor) in campos {
            cadena_php(&mut plano, campo);
            escribir_php(&mut plano, valor, 0)?;
        }
        plano.push('}');
        self.cifrar(plano.into_bytes())
    }

    pub(crate) fn sellar_valor(&self, valor: &Value) -> Result<String, CifradoInvalido> {
        let mut plano = String::new();
        escribir_php(&mut plano, valor, 0)?;
        self.cifrar(plano.into_bytes())
    }

    pub(crate) fn abrir_certificado(&self, contenido: &str) -> Result<Value, CifradoInvalido> {
        serde_json::from_slice(&self.descifrar(contenido, MAX_CONTENIDO)?).map_err(|_| CifradoInvalido)
    }

    pub(crate) fn cifrar(&self, mut bytes: Vec<u8>) -> Result<String, CifradoInvalido> {
        let mut iv = [0u8; 16];
        getrandom::fill(&mut iv).map_err(|_| CifradoInvalido)?;
        let clave = &self.claves[0];
        let longitud = bytes.len();
        bytes.resize(longitud + 16, 0);
        let valor = STANDARD.encode(
            cbc::Encryptor::<Aes256>::new(clave.into(), (&iv).into())
                .encrypt_padded_mut::<Pkcs7>(&mut bytes, longitud)
                .map_err(|_| CifradoInvalido)?,
        );
        let iv = STANDARD.encode(iv);
        let mac = autenticar(clave, &iv, &valor).finalize().into_bytes();
        let firma: String = mac.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(STANDARD.encode(json!({"iv":iv,"value":valor,"mac":firma,"tag":""}).to_string()))
    }
}

fn autenticar(clave: &[u8; 32], iv: &str, valor: &str) -> Autenticador {
    let mut mac = Autenticador::new_from_slice(clave).expect("HMAC admite una clave de 32 bytes");
    mac.update(iv.as_bytes());
    mac.update(valor.as_bytes());
    mac
}

fn decodificar(valor: &str) -> Result<Vec<u8>, CifradoInvalido> {
    STANDARD.decode(valor).map_err(|_| CifradoInvalido)
}

fn firma_hex(texto: &str) -> Result<[u8; 32], CifradoInvalido> {
    if texto.len() != 64 || !texto.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CifradoInvalido);
    }
    let mut firma = [0; 32];
    for (indice, byte) in firma.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&texto[indice * 2..indice * 2 + 2], 16)
            .map_err(|_| CifradoInvalido)?;
    }
    Ok(firma)
}

fn cadena_php(salida: &mut String, texto: &str) {
    use std::fmt::Write;
    write!(salida, "s:{}:\"{texto}\";", texto.len()).unwrap();
}

fn escribir_php(salida: &mut String, valor: &Value, nivel: u8) -> Result<(), CifradoInvalido> {
    use std::fmt::Write;
    if nivel > 16 {
        return Err(CifradoInvalido);
    }
    match valor {
        Value::String(texto) => cadena_php(salida, texto),
        Value::Null => salida.push_str("N;"),
        Value::Bool(valor) => write!(salida, "b:{};", u8::from(*valor)).unwrap(),
        Value::Number(valor) => match valor.as_i64() {
            Some(entero) => write!(salida, "i:{entero};").unwrap(),
            None => write!(salida, "d:{valor};").unwrap(),
        },
        Value::Array(elementos) => {
            write!(salida, "a:{}:{{", elementos.len()).unwrap();
            for (indice, elemento) in elementos.iter().enumerate() {
                write!(salida, "i:{indice};").unwrap();
                escribir_php(salida, elemento, nivel + 1)?;
            }
            salida.push('}');
        }
        Value::Object(elementos) => {
            write!(salida, "a:{}:{{", elementos.len()).unwrap();
            for (clave, elemento) in elementos {
                cadena_php(salida, clave);
                escribir_php(salida, elemento, nivel + 1)?;
            }
            salida.push('}');
        }
    }
    Ok(())
}

struct LectorPhp<'a> {
    datos: &'a [u8],
    posicion: usize,
}

impl<'a> LectorPhp<'a> {
    fn tomar(&mut self, longitud: usize) -> Result<&'a [u8], CifradoInvalido> {
        let fin = self.posicion.checked_add(longitud).ok_or(CifradoInvalido)?;
        let parte = self.datos.get(self.posicion..fin).ok_or(CifradoInvalido)?;
        self.posicion = fin;
        Ok(parte)
    }

    fn esperar(&mut self, literal: &[u8]) -> Result<(), CifradoInvalido> {
        if self.tomar(literal.len())? != literal {
            return Err(CifradoInvalido);
        }
        Ok(())
    }

    fn campo(&mut self, finalizador: u8) -> Result<&'a str, CifradoInvalido> {
        let longitud = self.datos[self.posicion..]
            .iter()
            .position(|&byte| byte == finalizador)
            .ok_or(CifradoInvalido)?;
        let valor = std::str::from_utf8(self.tomar(longitud)?).map_err(|_| CifradoInvalido)?;
        self.tomar(1)?;
        Ok(valor)
    }

    fn valor(&mut self, profundidad: u8) -> Result<Value, CifradoInvalido> {
        if profundidad > 16 {
            return Err(CifradoInvalido);
        }
        let tipo = self.tomar(1)?[0];
        if tipo == b'N' {
            self.esperar(b";")?;
            return Ok(Value::Null);
        }
        self.esperar(b":")?;
        match tipo {
            b's' => {
                let longitud = self
                    .campo(b':')?
                    .parse::<usize>()
                    .map_err(|_| CifradoInvalido)?;
                self.esperar(b"\"")?;
                let texto =
                    std::str::from_utf8(self.tomar(longitud)?).map_err(|_| CifradoInvalido)?;
                self.esperar(b"\";")?;
                Ok(Value::String(texto.into()))
            }
            b'i' => Ok(json!(
                self.campo(b';')?
                    .parse::<i64>()
                    .map_err(|_| CifradoInvalido)?
            )),
            b'd' => {
                let valor = self
                    .campo(b';')?
                    .parse::<f64>()
                    .map_err(|_| CifradoInvalido)?;
                if !valor.is_finite() {
                    return Err(CifradoInvalido);
                }
                Ok(json!(valor))
            }
            b'b' => match self.campo(b';')? {
                "0" => Ok(json!(false)),
                "1" => Ok(json!(true)),
                _ => Err(CifradoInvalido),
            },
            b'a' => self.arreglo(profundidad),
            _ => Err(CifradoInvalido),
        }
    }

    fn arreglo(&mut self, profundidad: u8) -> Result<Value, CifradoInvalido> {
        let longitud = self
            .campo(b':')?
            .parse::<usize>()
            .map_err(|_| CifradoInvalido)?;
        if longitud > 4096 {
            return Err(CifradoInvalido);
        }
        self.esperar(b"{")?;
        let mut pares = Vec::with_capacity(longitud);
        for _ in 0..longitud {
            let clave = self.valor(profundidad + 1)?;
            let valor = self.valor(profundidad + 1)?;
            pares.push((clave, valor));
        }
        self.esperar(b"}")?;
        if pares
            .iter()
            .enumerate()
            .all(|(indice, (clave, _))| clave.as_u64() == Some(indice as u64))
        {
            return Ok(Value::Array(
                pares.into_iter().map(|(_, valor)| valor).collect(),
            ));
        }
        let campos = pares
            .into_iter()
            .map(|(clave, valor)| {
                let nombre = clave
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| clave.as_i64().map(|entero| entero.to_string()))
                    .ok_or(CifradoInvalido)?;
                Ok((nombre, valor))
            })
            .collect::<Result<_, _>>()?;
        Ok(Value::Object(campos))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn autentica_contenido_y_admite_rotacion_de_clave() {
        let anterior = "A".repeat(32);
        let nueva = "B".repeat(32);
        let original = CifradoClinico::nuevo(&anterior, "").unwrap();
        let rotado = CifradoClinico::nuevo(&nueva, &anterior).unwrap();
        let datos = json!({"amb_motivo": "Seguimiento clínico", "amb_cie10": ["A00"]});
        let contenido = original
            .sellar(
                datos
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(clave, valor)| (clave.as_str(), valor)),
            )
            .unwrap();
        assert_eq!(rotado.abrir(&contenido).unwrap(), datos);
        assert!(
            CifradoClinico::nuevo(&nueva, "")
                .unwrap()
                .abrir(&contenido)
                .is_err()
        );

        let mut sobre: Value = serde_json::from_slice(&decodificar(&contenido).unwrap()).unwrap();
        let valor = sobre["value"].as_str().unwrap();
        let inicial = if valor.starts_with('A') { "B" } else { "A" };
        sobre["value"] = json!(format!("{inicial}{}", &valor[1..]));
        assert!(rotado.abrir(&STANDARD.encode(sobre.to_string())).is_err());
    }
}
