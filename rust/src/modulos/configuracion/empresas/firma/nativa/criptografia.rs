//! Operaciones criptográficas del estándar fiscal delegadas a OpenSSL 3.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_long, c_ulong, c_void},
    path::Path,
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};

use super::{Biblioteca, Fallo, Recurso, biblioteca};

type Puntero = *mut c_void;
type Liberar = unsafe extern "C" fn(Puntero);
type Obtener = unsafe extern "C" fn(Puntero) -> Puntero;

pub(super) struct Motor {
    biblioteca: Biblioteca,
}

pub(super) struct Credencial<'a> {
    llave: Recurso,
    _certificado: Recurso,
    _motor: &'a Motor,
    pub(super) vence: i64,
    pub(super) der: Vec<u8>,
    pub(super) serie: String,
    pub(super) emisor: String,
    pub(super) modulo: Vec<u8>,
    pub(super) exponente: Vec<u8>,
    pub(super) hora: String,
}

fn error(mensaje: impl Into<String>) -> Fallo {
    Fallo::nuevo("firma", mensaje)
}
fn invalida() -> Fallo {
    error("No se pudo abrir el certificado PKCS#12 o la clave no corresponde.")
}

#[repr(C)]
#[derive(Default)]
struct Tiempo {
    segundo: c_int,
    minuto: c_int,
    hora: c_int,
    dia: c_int,
    mes: c_int,
    anio: c_int,
    semana: c_int,
    dia_anio: c_int,
    horario: c_int,
    #[cfg(target_os = "linux")]
    desplazamiento: c_long,
    #[cfg(target_os = "linux")]
    zona: *const c_char,
}

impl Tiempo {
    fn unix(&self) -> Option<i64> {
        let anio = i64::from(self.anio) + 1900;
        let dias_antes = |anio: i64| {
            let previo = anio - 1;
            365 * previo + previo.div_euclid(4) - previo.div_euclid(100) + previo.div_euclid(400)
        };
        let bisiesto = anio % 4 == 0 && (anio % 100 != 0 || anio % 400 == 0);
        let meses = [
            31,
            if bisiesto { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        let mes = usize::try_from(self.mes).ok().filter(|m| *m < 12)?;
        if !(1..=meses[mes]).contains(&self.dia)
            || !(0..=23).contains(&self.hora)
            || !(0..=59).contains(&self.minuto)
            || !(0..=60).contains(&self.segundo)
        {
            return None;
        }
        let dias = dias_antes(anio) - dias_antes(1970)
            + i64::from(meses[..mes].iter().sum::<c_int>() + self.dia - 1);
        Some(dias * 86400 + i64::from(self.hora * 3600 + self.minuto * 60 + self.segundo))
    }

    fn iso(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.anio + 1900,
            self.mes + 1,
            self.dia,
            self.hora,
            self.minuto,
            self.segundo
        )
    }
}

impl Motor {
    pub(super) fn abrir(proyecto: &Path) -> Result<Self, Fallo> {
        Ok(Self {
            biblioteca: biblioteca(
                proyecto,
                "AITROL_LIBCRYPTO",
                "libcrypto.so.3",
                "libcrypto-3-x64.dll",
                "firma",
            )?,
        })
    }

    pub(super) fn credencial(&self, datos: &Value) -> Result<Credencial<'_>, Fallo> {
        let archivo = datos["pkcs12"]
            .as_str()
            .and_then(|v| STANDARD.decode(v).ok())
            .filter(|v| !v.is_empty() && v.len() <= 2 * 1024 * 1024)
            .ok_or_else(invalida)?;
        let clave =
            CString::new(datos["clave"].as_str().ok_or_else(invalida)?).map_err(|_| invalida())?;
        let b = &self.biblioteca;
        let leer = simbolo!(
            b,
            c"d2i_PKCS12",
            unsafe extern "C" fn(*mut Puntero, *mut *const u8, c_long) -> Puntero,
            "firma"
        );
        let liberar = simbolo!(b, c"PKCS12_free", Liberar, "firma");
        let parsear = simbolo!(
            b,
            c"PKCS12_parse",
            unsafe extern "C" fn(
                Puntero,
                *const c_char,
                *mut Puntero,
                *mut Puntero,
                *mut Puntero,
            ) -> c_int,
            "firma"
        );
        let liberar_llave = simbolo!(b, c"EVP_PKEY_free", Liberar, "firma");
        let liberar_cert = simbolo!(b, c"X509_free", Liberar, "firma");
        let mut inicio = archivo.as_ptr();
        let p12 = Recurso::nuevo(
            unsafe { leer(ptr::null_mut(), &mut inicio, archivo.len() as c_long) },
            liberar,
            invalida(),
        )?;
        let mut llave = ptr::null_mut();
        let mut cert = ptr::null_mut();
        let resultado = unsafe {
            parsear(
                p12.ptr(),
                clave.as_ptr(),
                &mut llave,
                &mut cert,
                ptr::null_mut(),
            )
        };
        if resultado != 1 || llave.is_null() || cert.is_null() {
            if !llave.is_null() {
                unsafe { liberar_llave(llave) }
            }
            if !cert.is_null() {
                unsafe { liberar_cert(cert) }
            }
            return Err(invalida());
        }
        let llave = Recurso::nuevo(llave, liberar_llave, invalida())?;
        let certificado = Recurso::nuevo(cert, liberar_cert, invalida())?;
        let verificar = simbolo!(
            b,
            c"X509_check_private_key",
            unsafe extern "C" fn(Puntero, Puntero) -> c_int,
            "firma"
        );
        if unsafe { verificar(certificado.ptr(), llave.ptr()) } != 1 {
            return Err(invalida());
        }
        let es_rsa = simbolo!(
            b,
            c"EVP_PKEY_is_a",
            unsafe extern "C" fn(Puntero, *const c_char) -> c_int,
            "firma"
        );
        if unsafe { es_rsa(llave.ptr(), c"RSA".as_ptr()) } != 1 {
            return Err(error(
                "La firma electrónica requiere un certificado con clave RSA.",
            ));
        }
        let desde = simbolo!(b, c"X509_get0_notBefore", Obtener, "firma");
        let hasta = simbolo!(b, c"X509_get0_notAfter", Obtener, "firma");
        let (desde, hasta) = unsafe { (desde(certificado.ptr()), hasta(certificado.ptr())) };
        if desde.is_null() || hasta.is_null() {
            return Err(error("No se pudo leer la vigencia del certificado."));
        }
        let inicio = self
            .tiempo(desde)?
            .unix()
            .ok_or_else(|| error("No se pudo leer la vigencia del certificado."))?;
        let vence = self
            .tiempo(hasta)?
            .unix()
            .ok_or_else(|| error("No se pudo leer la vigencia del certificado."))?;
        let ahora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| error("Revisa la hora del servidor."))?
            .as_secs() as i64;
        if inicio > ahora {
            return Err(error("El certificado todavía no está vigente."));
        }
        if vence <= ahora {
            return Err(error("El certificado de firma está vencido."));
        }
        let hora = self.tiempo(ptr::null_mut())?.iso();
        let der = self.der(certificado.ptr())?;
        let serie = self.serie(certificado.ptr())?;
        let emisor = self.emisor(certificado.ptr())?;
        let modulo = self.parametro_rsa(llave.ptr(), c"n")?;
        let exponente = self.parametro_rsa(llave.ptr(), c"e")?;
        Ok(Credencial {
            llave,
            _certificado: certificado,
            _motor: self,
            vence,
            der,
            serie,
            emisor,
            modulo,
            exponente,
            hora,
        })
    }

    fn tiempo(&self, asn1: Puntero) -> Result<Tiempo, Fallo> {
        let convertir = simbolo!(
            self.biblioteca,
            c"ASN1_TIME_to_tm",
            unsafe extern "C" fn(Puntero, *mut Tiempo) -> c_int,
            "firma"
        );
        let mut tiempo = Tiempo::default();
        if unsafe { convertir(asn1, &mut tiempo) } != 1 {
            return Err(error("No se pudo leer la vigencia del certificado."));
        }
        Ok(tiempo)
    }

    fn der(&self, cert: Puntero) -> Result<Vec<u8>, Fallo> {
        let codificar = simbolo!(
            self.biblioteca,
            c"i2d_X509",
            unsafe extern "C" fn(Puntero, *mut *mut u8) -> c_int,
            "firma"
        );
        let longitud = unsafe { codificar(cert, ptr::null_mut()) };
        if !(1..=1024 * 1024).contains(&longitud) {
            return Err(error("No se pudo codificar el certificado."));
        }
        let mut bytes = vec![0; longitud as usize];
        let mut cursor = bytes.as_mut_ptr();
        if unsafe { codificar(cert, &mut cursor) } != longitud {
            return Err(error("No se pudo codificar el certificado."));
        }
        Ok(bytes)
    }

    fn serie(&self, cert: Puntero) -> Result<String, Fallo> {
        let numero = simbolo!(self.biblioteca, c"X509_get_serialNumber", Obtener, "firma");
        let entero = simbolo!(
            self.biblioteca,
            c"ASN1_INTEGER_to_BN",
            unsafe extern "C" fn(Puntero, Puntero) -> Puntero,
            "firma"
        );
        let liberar = simbolo!(self.biblioteca, c"BN_free", Liberar, "firma");
        let decimal = simbolo!(
            self.biblioteca,
            c"BN_bn2dec",
            unsafe extern "C" fn(Puntero) -> *mut c_char,
            "firma"
        );
        let liberar_texto = simbolo!(
            self.biblioteca,
            c"CRYPTO_free",
            unsafe extern "C" fn(Puntero, *const c_char, c_int),
            "firma"
        );
        let bn = Recurso::nuevo(
            unsafe { entero(numero(cert), ptr::null_mut()) },
            liberar,
            error("No se pudo interpretar el número de serie."),
        )?;
        let texto = unsafe { decimal(bn.ptr()) };
        if texto.is_null() {
            return Err(error("No se pudo interpretar el número de serie."));
        }
        let serie = unsafe { CStr::from_ptr(texto) }
            .to_string_lossy()
            .into_owned();
        unsafe { liberar_texto(texto.cast(), ptr::null(), 0) };
        if serie.is_empty() || serie.len() > 49 || !serie.bytes().all(|b| b.is_ascii_digit()) {
            return Err(error(
                "No se pudo interpretar el número de serie del certificado.",
            ));
        }
        Ok(serie)
    }

    fn emisor(&self, cert: Puntero) -> Result<String, Fallo> {
        let nombre = simbolo!(self.biblioteca, c"X509_get_issuer_name", Obtener, "firma");
        let memoria = simbolo!(
            self.biblioteca,
            c"BIO_s_mem",
            unsafe extern "C" fn() -> Puntero,
            "firma"
        );
        let nuevo = simbolo!(self.biblioteca, c"BIO_new", Obtener, "firma");
        let liberar = simbolo!(self.biblioteca, c"BIO_free_all", Liberar, "firma");
        let imprimir = simbolo!(
            self.biblioteca,
            c"X509_NAME_print_ex",
            unsafe extern "C" fn(Puntero, Puntero, c_int, c_ulong) -> c_int,
            "firma"
        );
        let leer = simbolo!(
            self.biblioteca,
            c"BIO_read",
            unsafe extern "C" fn(Puntero, *mut u8, c_int) -> c_int,
            "firma"
        );
        let bio = Recurso::nuevo(
            unsafe { nuevo(memoria()) },
            liberar,
            error("No se pudo leer el emisor del certificado."),
        )?;
        // XN_FLAG_RFC2253 de OpenSSL, con los caracteres UTF-8 conservados.
        const RFC2253: c_ulong = 0x01110317 & !0x4;
        let longitud = unsafe { imprimir(bio.ptr(), nombre(cert), 0, RFC2253) };
        if !(1..=65536).contains(&longitud) {
            return Err(error("No se pudo leer el emisor del certificado."));
        }
        let mut bytes = vec![0; longitud as usize];
        if unsafe { leer(bio.ptr(), bytes.as_mut_ptr(), longitud) } != longitud {
            return Err(error("No se pudo leer el emisor del certificado."));
        }
        String::from_utf8(bytes)
            .map_err(|_| error("El emisor del certificado no tiene un nombre válido."))
    }

    fn parametro_rsa(&self, llave: Puntero, nombre: &CStr) -> Result<Vec<u8>, Fallo> {
        let parametro = simbolo!(
            self.biblioteca,
            c"EVP_PKEY_get_bn_param",
            unsafe extern "C" fn(Puntero, *const c_char, *mut Puntero) -> c_int,
            "firma"
        );
        let liberar = simbolo!(self.biblioteca, c"BN_free", Liberar, "firma");
        let bits = simbolo!(
            self.biblioteca,
            c"BN_num_bits",
            unsafe extern "C" fn(Puntero) -> c_int,
            "firma"
        );
        let binario = simbolo!(
            self.biblioteca,
            c"BN_bn2bin",
            unsafe extern "C" fn(Puntero, *mut u8) -> c_int,
            "firma"
        );
        let mut valor = ptr::null_mut();
        let resultado = unsafe { parametro(llave, nombre.as_ptr(), &mut valor) };
        if resultado != 1 {
            if !valor.is_null() {
                unsafe { liberar(valor) }
            }
            return Err(error("No se pudo leer la clave pública RSA."));
        }
        let bn = Recurso::nuevo(
            valor,
            liberar,
            error("No se pudo leer la clave pública RSA."),
        )?;
        let longitud = (unsafe { bits(bn.ptr()) } + 7) / 8;
        if !(1..=16384).contains(&longitud) {
            return Err(error("La clave pública RSA no es válida."));
        }
        let mut bytes = vec![0; longitud as usize];
        if unsafe { binario(bn.ptr(), bytes.as_mut_ptr()) } != longitud {
            return Err(error("No se pudo leer la clave pública RSA."));
        }
        Ok(bytes)
    }

    pub(super) fn digest(&self, bytes: &[u8]) -> Result<String, Fallo> {
        let sha1 = simbolo!(
            self.biblioteca,
            c"EVP_sha1",
            unsafe extern "C" fn() -> Puntero,
            "firma"
        );
        let digest = simbolo!(
            self.biblioteca,
            c"EVP_Digest",
            unsafe extern "C" fn(*const u8, usize, *mut u8, *mut u32, Puntero, Puntero) -> c_int,
            "firma"
        );
        let mut salida = [0u8; 64];
        let mut longitud = 0;
        if unsafe {
            digest(
                bytes.as_ptr(),
                bytes.len(),
                salida.as_mut_ptr(),
                &mut longitud,
                sha1(),
                ptr::null_mut(),
            )
        } != 1
            || longitud != 20
        {
            return Err(error(
                "No se pudo calcular el resumen SHA-1 del comprobante.",
            ));
        }
        Ok(STANDARD.encode(&salida[..20]))
    }

    pub(super) fn firmar(
        &self,
        credencial: &Credencial<'_>,
        bytes: &[u8],
    ) -> Result<String, Fallo> {
        let b = &self.biblioteca;
        let nuevo = simbolo!(
            b,
            c"EVP_MD_CTX_new",
            unsafe extern "C" fn() -> Puntero,
            "firma"
        );
        let liberar = simbolo!(b, c"EVP_MD_CTX_free", Liberar, "firma");
        let sha1 = simbolo!(b, c"EVP_sha1", unsafe extern "C" fn() -> Puntero, "firma");
        let iniciar = simbolo!(
            b,
            c"EVP_DigestSignInit",
            unsafe extern "C" fn(Puntero, *mut Puntero, Puntero, Puntero, Puntero) -> c_int,
            "firma"
        );
        let firmar = simbolo!(
            b,
            c"EVP_DigestSign",
            unsafe extern "C" fn(Puntero, *mut u8, *mut usize, *const u8, usize) -> c_int,
            "firma"
        );
        let limpiar = simbolo!(b, c"ERR_clear_error", unsafe extern "C" fn(), "firma");
        let contexto = Recurso::nuevo(
            unsafe { nuevo() },
            liberar,
            error("No se pudo preparar la firma RSA."),
        )?;
        unsafe { limpiar() };
        if unsafe {
            iniciar(
                contexto.ptr(),
                ptr::null_mut(),
                sha1(),
                ptr::null_mut(),
                credencial.llave.ptr(),
            )
        } != 1
        {
            return Err(self.error_firma());
        }
        let mut longitud = 0;
        if unsafe {
            firmar(
                contexto.ptr(),
                ptr::null_mut(),
                &mut longitud,
                bytes.as_ptr(),
                bytes.len(),
            )
        } != 1
            || !(1..=16384).contains(&longitud)
        {
            return Err(self.error_firma());
        }
        let mut salida = vec![0; longitud];
        if unsafe {
            firmar(
                contexto.ptr(),
                salida.as_mut_ptr(),
                &mut longitud,
                bytes.as_ptr(),
                bytes.len(),
            )
        } != 1
            || longitud > salida.len()
        {
            return Err(self.error_firma());
        }
        Ok(STANDARD.encode(&salida[..longitud]))
    }

    fn error_firma(&self) -> Fallo {
        let resultado = (|| -> Result<bool, Fallo> {
            let obtener = simbolo!(
                self.biblioteca,
                c"ERR_get_error",
                unsafe extern "C" fn() -> c_ulong,
                "firma"
            );
            let razon = simbolo!(
                self.biblioteca,
                c"ERR_reason_error_string",
                unsafe extern "C" fn(c_ulong) -> *const c_char,
                "firma"
            );
            let mut bloqueada = false;
            loop {
                let codigo = unsafe { obtener() };
                if codigo == 0 {
                    break;
                }
                let texto = unsafe { razon(codigo) };
                if !texto.is_null() {
                    let texto = unsafe { CStr::from_ptr(texto) }
                        .to_string_lossy()
                        .to_lowercase();
                    bloqueada |= matches!(
                        texto.as_str(),
                        "invalid digest"
                            | "digest not allowed"
                            | "digest not supported"
                            | "unsupported digest"
                    );
                }
            }
            Ok(bloqueada)
        })();
        if matches!(resultado, Ok(true)) {
            let mut fallo = error(
                "La configuración criptográfica del servidor no permite la firma RSA-SHA1 que exige el SRI.",
            );
            fallo.sha1_bloqueado = true;
            fallo
        } else {
            error(
                "OpenSSL abrió el certificado, pero no pudo usar su clave RSA para firmar el comprobante.",
            )
        }
    }
}
