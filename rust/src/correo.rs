use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    credenciales::{self, CodigoRecuperacion},
    persistencia::Conexion,
};

#[derive(Clone, Default)]
pub(crate) struct Configuracion {
    transporte: Option<Transporte>,
    remitente: String,
}

#[derive(Clone)]
enum Transporte {
    Sendmail(PathBuf),
    Smtp(Smtp),
}

#[derive(Clone)]
struct Smtp {
    curl: PathBuf,
    url: String,
    usuario: String,
    clave: String,
}

impl Smtp {
    fn ejecutable() -> Option<PathBuf> {
        let ruta = if cfg!(windows) {
            PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe")
        } else {
            PathBuf::from("/usr/bin/curl")
        };
        (ruta.is_absolute() && ruta.is_file()).then_some(ruta)
    }

    fn leer(valor: &impl Fn(&str) -> String) -> Option<Self> {
        let curl = Self::ejecutable()?;
        let host = valor("MAIL_HOST");
        let puerto = valor("MAIL_PORT").parse::<u16>().ok().filter(|p| *p > 0)?;
        let esquema = valor("MAIL_SCHEME");
        let cifrado = valor("MAIL_ENCRYPTION");
        let esquema = match esquema.as_str() {
            "smtp" => "smtp",
            "smtps" => "smtps",
            "" | "null" if puerto == 465 || cifrado == "ssl" => "smtps",
            "" | "null" => "smtp",
            _ => return None,
        };
        let opcional = |c: &str| {
            let v = valor(c);
            if v == "null" { String::new() } else { v }
        };
        let usuario = opcional("MAIL_USERNAME");
        let clave = opcional("MAIL_PASSWORD");
        if host.is_empty()
            || host.len() > 253
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            || usuario.is_empty() != clave.is_empty()
            || usuario.contains(':')
            || usuario.chars().any(char::is_control)
            || clave.chars().any(char::is_control)
        {
            return None;
        }
        Some(Self {
            curl,
            url: format!("{esquema}://{host}:{puerto}"),
            usuario,
            clave,
        })
    }

    fn enviar(&self, remitente: &str, destinatario: &str, mensaje: &[u8]) -> io::Result<()> {
        let mut aleatorio = [0u8; 16];
        getrandom::fill(&mut aleatorio)
            .map_err(|_| io::Error::other("No se pudo preparar el correo"))?;
        let nombre: String = aleatorio.iter().map(|b| format!("{b:02x}")).collect();
        let ruta = std::env::temp_dir().join(format!("aitrol-correo-{nombre}.eml"));
        let mut opciones = OpenOptions::new();
        opciones.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.mode(0o600);
        }
        let mut archivo = opciones.open(&ruta)?;
        let resultado = (|| {
            let segundos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_secs();
            let dominio = remitente.split_once('@').unwrap().1;
            write!(
                archivo,
                "Date: {}\r\nMessage-ID: <{nombre}@{dominio}>\r\n",
                fecha_correo(segundos)
            )?;
            archivo.write_all(mensaje)?;
            drop(archivo);
            // La configuración llega por stdin para mantener la contraseña fuera de los argumentos.
            let mut proceso = Command::new(&self.curl)
                .args([
                    "--disable",
                    "--silent",
                    "--connect-timeout",
                    "5",
                    "--max-time",
                    "15",
                    "--ssl-reqd",
                    "--proto",
                    "=smtp,smtps",
                    "--config",
                    "-",
                    "--mail-from",
                    remitente,
                    "--mail-rcpt",
                    destinatario,
                    "--upload-file",
                ])
                .arg(&ruta)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            let mut entrada = proceso
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("Correo saliente no disponible"))?;
            let escrito = (|| {
                writeln!(entrada, "url = {}", citar_curl(&self.url))?;
                if !self.usuario.is_empty() {
                    writeln!(
                        entrada,
                        "user = {}",
                        citar_curl(&format!("{}:{}", self.usuario, self.clave))
                    )?;
                }
                Ok::<_, io::Error>(())
            })();
            drop(entrada);
            let estado = proceso.wait()?;
            escrito?;
            if !estado.success() {
                return Err(io::Error::other("No se pudo enviar el correo"));
            }
            Ok(())
        })();
        let _ = fs::remove_file(ruta);
        resultado
    }
}

fn citar_curl(valor: &str) -> String {
    format!("\"{}\"", valor.replace('\\', "\\\\").replace('"', "\\\""))
}

fn fecha_correo(segundos: u64) -> String {
    let dias = segundos / 86400;
    let semana = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(dias % 7) as usize];
    let meses = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let bisiesto = |anio: u64| {
        anio.is_multiple_of(4) && (!anio.is_multiple_of(100) || anio.is_multiple_of(400))
    };
    let mut restantes = dias;
    let mut anio = 1970;
    while restantes >= 365 + u64::from(bisiesto(anio)) {
        restantes -= 365 + u64::from(bisiesto(anio));
        anio += 1;
    }
    let dias_mes = [
        31,
        28 + u64::from(bisiesto(anio)),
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
    let mut mes = 0;
    while restantes >= dias_mes[mes] {
        restantes -= dias_mes[mes];
        mes += 1;
    }
    format!(
        "{semana}, {:02} {} {anio:04} {:02}:{:02}:{:02} +0000",
        restantes + 1,
        meses[mes],
        segundos / 3600 % 24,
        segundos / 60 % 60,
        segundos % 60
    )
}

impl Configuracion {
    pub(crate) fn leer(valor: impl Fn(&str) -> String) -> Self {
        let remitente = valor("MAIL_FROM_ADDRESS");
        let configurado = valor("AITROL_SENDMAIL_PATH");
        let transporte = if !credenciales::correo_valido(&remitente) {
            None
        } else if !configurado.is_empty() {
            Some(PathBuf::from(configurado))
                .filter(|p| p.is_absolute() && p.is_file())
                .map(Transporte::Sendmail)
        } else if valor("MAIL_MAILER") == "sendmail" && cfg!(target_os = "linux") {
            Some(PathBuf::from("/usr/sbin/sendmail"))
                .filter(|p| p.is_file())
                .map(Transporte::Sendmail)
        } else if valor("MAIL_MAILER") == "smtp" {
            Smtp::leer(&valor).map(Transporte::Smtp)
        } else {
            None
        };
        Self {
            transporte,
            remitente,
        }
    }

    pub(crate) fn disponible(&self) -> bool {
        self.transporte.is_some()
    }

    fn enviar_recuperacion(
        &self,
        destinatario: &str,
        origen: &str,
        codigo: &str,
    ) -> io::Result<()> {
        if !credenciales::correo_valido(destinatario)
            || !codigo.bytes().all(|b| b.is_ascii_hexdigit())
            || !origen.starts_with("http")
            || origen.chars().any(char::is_control)
        {
            return Err(io::Error::other("Dirección de correo inválida"));
        }
        // El enlace sólo se construye con el origen configurado, no con la cabecera Host.
        let enlace = format!(
            "{}/reset-password/{codigo}?email={}",
            origen.trim_end_matches('/'),
            codificar(destinatario)
        );
        self.enviar(destinatario,"Aitrol - Recuperación de acceso",&format!("Usa este enlace para establecer tu contraseña de Aitrol. Vence en 60 minutos y solo se puede usar una vez.\n\n{enlace}\n\nSi no solicitaste el cambio, ignora este mensaje.\n"))
    }

    pub(crate) fn enviar(&self, destinatario: &str, asunto: &str, mensaje: &str) -> io::Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if !credenciales::correo_valido(destinatario)
            || asunto.is_empty()
            || asunto.chars().count() > 160
            || asunto.chars().any(char::is_control)
            || mensaje.is_empty()
            || mensaje.chars().count() > 5000
            || mensaje.contains('\0')
        {
            return Err(io::Error::other("Datos del correo inválidos"));
        }
        let transporte = self
            .transporte
            .as_ref()
            .ok_or_else(|| io::Error::other("Correo saliente no configurado"))?;
        let mut palabras = Vec::new();
        let mut palabra = String::new();
        for c in asunto.chars() {
            if palabra.len() + c.len_utf8() > 36 {
                palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&palabra)));
                palabra.clear();
            }
            palabra.push(c);
        }
        if !palabra.is_empty() {
            palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(palabra)));
        }
        let asunto = palabras.join("\r\n ");
        let cuerpo = STANDARD.encode(mensaje.replace("\r\n", "\n").replace('\n', "\r\n"));
        let mut correo = Vec::new();
        write!(
            correo,
            "From: {}\r\nTo: {}\r\nSubject: {asunto}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",
            self.remitente, destinatario
        )?;
        for linea in cuerpo.as_bytes().chunks(76) {
            correo.write_all(linea)?;
            correo.write_all(b"\r\n")?;
        }
        let transporte = match transporte {
            Transporte::Smtp(smtp) => return smtp.enviar(&self.remitente, destinatario, &correo),
            Transporte::Sendmail(ruta) => ruta,
        };
        let mut comando = if cfg!(target_os = "linux") {
            let mut c = Command::new("/usr/bin/timeout");
            c.args(["--kill-after=1s", "15s"]).arg(transporte);
            c
        } else {
            Command::new(transporte)
        };
        let mut proceso = comando
            .args(["-i", "-t"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut entrada = proceso
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Correo saliente no disponible"))?;
        let escrito = entrada.write_all(&correo);
        drop(entrada);
        let estado = proceso.wait()?;
        escrito?;
        if !estado.success() {
            return Err(io::Error::other("No se pudo enviar el correo"));
        }
        Ok(())
    }

    pub(crate) fn invitar(
        &self,
        db: &mut Conexion,
        correo: &str,
        origen: &str,
    ) -> mysql::Result<&'static str> {
        if !self.disponible() {
            return Ok("Configura el correo saliente para enviar la invitación.");
        }
        match credenciales::emitir_recuperacion(db, correo, true)? {
            CodigoRecuperacion::Emitido(codigo) => Ok(
                if self.enviar_recuperacion(correo, origen, &codigo).is_ok() {
                    "Se envió el enlace para crear la contraseña."
                } else {
                    "El servidor de correo rechazó el envío. Puedes reenviar la invitación."
                },
            ),
            CodigoRecuperacion::Espera => Ok("Espera un minuto antes de enviar otro enlace."),
            CodigoRecuperacion::NoDisponible => {
                Ok("La invitación quedó pendiente. Puedes reenviarla desde la lista de usuarios.")
            }
        }
    }
}

pub(crate) fn codificar(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn smtp_requiere_configuracion_completa_y_cifrado() {
        assert_eq!(fecha_correo(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert_eq!(fecha_correo(1709210096), "Thu, 29 Feb 2024 12:34:56 +0000");
        let mut valores = HashMap::from([
            ("MAIL_MAILER", "smtp"),
            ("MAIL_HOST", "smtp.example.invalid"),
            ("MAIL_PORT", "587"),
            ("MAIL_USERNAME", "correo@example.invalid"),
            ("MAIL_PASSWORD", r#"clave:"simulada\"#),
            ("MAIL_FROM_ADDRESS", "correo@example.invalid"),
        ]);
        let leer = |valores: &HashMap<&str, &str>| {
            Configuracion::leer(|k| valores.get(k).copied().unwrap_or_default().into())
        };
        let config = leer(&valores);
        if Smtp::ejecutable().is_some() {
            let Some(Transporte::Smtp(smtp)) = config.transporte else {
                panic!("SMTP con configuración completa debe estar disponible");
            };
            assert_eq!(smtp.url, "smtp://smtp.example.invalid:587");
            assert_eq!(citar_curl(&smtp.clave), r#""clave:\"simulada\\""#);
            valores.insert("MAIL_PORT", "465");
            let Some(Transporte::Smtp(smtp)) = leer(&valores).transporte else {
                panic!("SMTP implícito debe estar disponible");
            };
            assert_eq!(smtp.url, "smtps://smtp.example.invalid:465");
        }
        valores.remove("MAIL_PASSWORD");
        assert!(!leer(&valores).disponible());
        valores.insert("MAIL_PASSWORD", "simulada");
        valores.insert("MAIL_HOST", "https://smtp.example.invalid");
        assert!(!leer(&valores).disponible());
        valores.insert("MAIL_HOST", "smtp.example.invalid");
        valores.insert("MAIL_FROM_ADDRESS", "correo inválido");
        assert!(!leer(&valores).disponible());
    }
}
